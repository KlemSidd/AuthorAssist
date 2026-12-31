//! Map AuthorAssist provider ids onto Rig clients. Keys stay in-process.
//!
//! Two routes reach a model (design § Model access). This module is the
//! in-app route only: the writer's API key or a local endpoint. A vendor
//! subscription never comes through here; it reaches a universe from that
//! vendor's own client over MCP.

use std::collections::BTreeMap;
use std::error::Error as StdError;
use std::time::Duration;

use rig_agent::agent::AgentBuilder;
use rig_core::http_client::{self, HeaderMap, HttpClientExt, LazyBody, MultipartForm, Request};
use rig_core::providers::{anthropic, gemini, ollama, openai, xai};
use rig_reqwest::ReqwestClient;

use crate::error::{Error, Result};

/// How long a job waits for the next byte from a model.
///
/// A local prefill of about 32K tokens can sit silent for minutes, and
/// generation may be only ~16 tokens/s after that. The client allows that
/// silence, then fails if the server stays quiet for half an hour. On Linux,
/// reqwest's default `TCP_USER_TIMEOUT` is 30s; this client raises it to the
/// same budget so a slow upload is not force-closed.
pub const MODEL_SILENCE: Duration = Duration::from_secs(30 * 60);

#[derive(Clone)]
pub struct ProviderRuntime {
    pub provider: String,
    pub model_id: String,
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    /// Request format of a custom endpoint: `openai-completions` (default),
    /// `openai-responses`, `anthropic-messages`, or `ollama`.
    pub api_family: Option<String>,
    /// Bedrock settings for the AWS client builder. Never copied into the process environment.
    pub env: BTreeMap<String, String>,
}

/// A URL without its user info or query, which can carry a key.
fn redact_url(url: &str) -> String {
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    match without_query.split_once("://") {
        // Everything up to the last `@` is user info, even when a password
        // holds a `/`. Model endpoint paths do not contain `@`.
        Some((scheme, rest)) => format!("{scheme}://{}", rest.rsplit('@').next().unwrap_or(rest)),
        None => without_query.to_string(),
    }
}

/// Never prints the API key or Bedrock setting values; `env` shows its keys only.
impl std::fmt::Debug for ProviderRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderRuntime")
            .field("provider", &self.provider)
            .field("model_id", &self.model_id)
            .field("api_key", &self.api_key.as_ref().map(|_| "[redacted]"))
            .field("base_url", &self.base_url.as_deref().map(redact_url))
            .field("api_family", &self.api_family)
            .field("env", &self.env.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Matches every model host. Reqwest's retry scope is per host, and this
/// client is only used for model calls.
struct AnyModelHost;

impl PartialEq<&str> for AnyModelHost {
    fn eq(&self, _host: &&str) -> bool {
        true
    }
}

/// True when the server never answered and the failure is a dropped socket,
/// not a timeout. A timeout already waited out [`MODEL_SILENCE`].
fn transport_blip(err: &(dyn StdError + 'static)) -> bool {
    let mut current = Some(err);
    while let Some(err) = current {
        if let Some(reqwest_err) = err.downcast_ref::<reqwest::Error>() {
            return !reqwest_err.is_timeout()
                && (reqwest_err.is_connect() || reqwest_err.is_request() || reqwest_err.is_body());
        }
        current = err.source();
    }
    false
}

/// HTTP client for model calls. No total deadline. A read may sit quiet for
/// [`MODEL_SILENCE`] before the first token, then stream slowly. A socket that
/// drops before any HTTP status is sent once more. A silence that already
/// lasted [`MODEL_SILENCE`] is not retried.
pub fn patient_http_client() -> Result<reqwest::Client> {
    let retry = reqwest::retry::for_host(AnyModelHost)
        .no_budget()
        .max_retries_per_request(2)
        .classify_fn(|attempt| {
            if attempt.status().is_some() {
                return attempt.success();
            }
            if attempt.error().is_some_and(transport_blip) {
                attempt.retryable()
            } else {
                attempt.success()
            }
        });
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(MODEL_SILENCE)
        .pool_idle_timeout(Duration::from_secs(90))
        .retry(retry);
    #[cfg(any(target_os = "android", target_os = "linux"))]
    {
        builder = builder.tcp_user_timeout(MODEL_SILENCE);
    }
    builder.build().map_err(|e| Error::Provider(e.to_string()))
}

fn env_value<'a>(rt: &'a ProviderRuntime, key: &str) -> Option<&'a str> {
    rt.env
        .get(key)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != "$KEYCHAIN")
}

pub fn require_key(rt: &ProviderRuntime) -> Result<String> {
    optional_key(rt).ok_or_else(|| Error::Provider("Add a key in Settings.".into()))
}

/// The key, if one is set. A local endpoint may run without one.
pub fn optional_key(rt: &ProviderRuntime) -> Option<String> {
    rt.api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "$KEYCHAIN")
        .map(str::to_string)
}

fn env_set(rt: &ProviderRuntime, key: &str) -> bool {
    env_value(rt, key).is_some()
}

/// Bedrock reads profile, keys, or a bearer token from `ProviderRuntime`, not `api_key`.
pub fn require_bedrock(rt: &ProviderRuntime) -> Result<()> {
    if env_set(rt, "AWS_BEDROCK_SKIP_AUTH") {
        return Ok(());
    }
    if env_set(rt, "AWS_PROFILE")
        || (env_set(rt, "AWS_ACCESS_KEY_ID") && env_set(rt, "AWS_SECRET_ACCESS_KEY"))
        || env_set(rt, "AWS_BEARER_TOKEN_BEDROCK")
    {
        return Ok(());
    }
    Err(Error::Provider("Add a key in Settings.".into()))
}

/// Build a Rig Bedrock runtime from `runtime.env`. Does not read or write process env.
pub async fn bedrock_rig_client(
    rt: &ProviderRuntime,
) -> Result<rig_bedrock::client::BedrockRuntime> {
    require_bedrock(rt)?;
    let region = env_value(rt, "AWS_REGION").unwrap_or("us-east-1");
    let mut conf = aws_sdk_bedrockruntime::Config::builder()
        .behavior_version_latest()
        .region(aws_config::Region::new(region.to_string()));
    if let Some(url) = env_value(rt, "AWS_ENDPOINT_URL_BEDROCK_RUNTIME") {
        conf = conf.endpoint_url(url);
    }
    if let (Some(id), Some(secret)) = (
        env_value(rt, "AWS_ACCESS_KEY_ID"),
        env_value(rt, "AWS_SECRET_ACCESS_KEY"),
    ) {
        conf = conf.credentials_provider(aws_credential_types::Credentials::new(
            id,
            secret,
            None,
            None,
            "authorassist",
        ));
    } else if let Some(profile) = env_value(rt, "AWS_PROFILE") {
        conf = conf.credentials_provider(
            aws_config::profile::ProfileFileCredentialsProvider::builder()
                .profile_name(profile)
                .build(),
        );
    }
    if let Some(token) = env_value(rt, "AWS_BEARER_TOKEN_BEDROCK") {
        conf = conf.bearer_token(aws_credential_types::Token::new(token, None));
    }
    let aws = aws_sdk_bedrockruntime::Client::from_conf(conf.build());
    Ok(rig_bedrock::client::BedrockRuntime::from(aws))
}

/// Request formats a custom endpoint may speak.
pub const REQUEST_FORMATS: [&str; 4] = [
    "openai-completions",
    "openai-responses",
    "anthropic-messages",
    "ollama",
];

/// Provider ids with a fixed vendor endpoint. Anything else is a custom endpoint.
pub const NAMED_PROVIDERS: [&str; 6] = [
    "xai",
    "anthropic",
    "openai",
    "gemini",
    "openrouter",
    "amazon-bedrock",
];

/// Output budget for an Anthropic-format request. The Messages API requires
/// `max_tokens`, and Rig only knows a default for some model ids. Story chat
/// sets its own reserve on top of this.
pub const ANTHROPIC_MAX_TOKENS: u64 = 8_192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    OpenAiCompletions,
    OpenAiResponses,
    AnthropicMessages,
    Ollama,
}

impl Format {
    /// Parse a stored request format. Empty means chat completions, which is
    /// what llama.cpp, vLLM, LM Studio, and Ollama serve at `/v1/chat/completions`.
    pub fn parse(raw: Option<&str>) -> Result<Self> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            None | Some("openai-completions") => Ok(Self::OpenAiCompletions),
            Some("openai-responses") => Ok(Self::OpenAiResponses),
            Some("anthropic-messages") => Ok(Self::AnthropicMessages),
            Some("ollama") => Ok(Self::Ollama),
            Some(other) => Err(Error::Provider(format!(
                "unknown request format {other}; use {}",
                REQUEST_FORMATS.join(", ")
            ))),
        }
    }
}

/// Which Rig client a runtime maps to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Xai,
    OpenRouter,
    Bedrock,
    Anthropic,
    OpenAi,
    Gemini,
    Custom(Format),
}

/// Map a runtime onto a route. Before the named Anthropic, OpenAI, and Gemini
/// providers existed, a custom endpoint could be saved under one of those ids.
/// Such a setting still carries its request format, so it stays a custom
/// endpoint. Settings clears the format when a named provider is saved.
pub fn route(rt: &ProviderRuntime) -> Result<Route> {
    let legacy_custom = rt
        .api_family
        .as_deref()
        .is_some_and(|f| !f.trim().is_empty());
    Ok(match rt.provider.as_str() {
        "xai" => Route::Xai,
        "openrouter" => Route::OpenRouter,
        "amazon-bedrock" => Route::Bedrock,
        "anthropic" if !legacy_custom => Route::Anthropic,
        "openai" if !legacy_custom => Route::OpenAi,
        "gemini" if !legacy_custom => Route::Gemini,
        _ => Route::Custom(Format::parse(rt.api_family.as_deref())?),
    })
}

/// What a pasted key looks like when it is not an API key.
///
/// AuthorAssist never stores a subscription token (design § Model access).
/// Returns the message to show, or `None` when the value may be an API key.
pub fn subscription_token_refusal(provider: &str, key: &str) -> Option<String> {
    let key = key.trim();
    let connect = "To use a subscription, connect that vendor's own app in Settings → MCP server.";
    if key.starts_with("sk-ant-oat") || key.starts_with("sk-ant-ort") {
        return Some(format!(
            "This is a Claude subscription token, not an API key. AuthorAssist uses an Anthropic API key from console.anthropic.com. A Claude subscription connects through Claude Code or Claude Desktop. {connect}"
        ));
    }
    if key.starts_with("ya29.") || key.starts_with("1//") {
        return Some(format!(
            "This is a Google sign-in token, not an API key. AuthorAssist uses a Gemini API key from Google AI Studio. A Google AI subscription connects through Gemini CLI. {connect}"
        ));
    }
    // A ChatGPT sign-in is a JWT. OpenAI API keys start with `sk-`.
    if provider == "openai" && key.starts_with("eyJ") && key.matches('.').count() == 2 {
        return Some(format!(
            "This is a ChatGPT sign-in token, not an API key. AuthorAssist uses an OpenAI API key from platform.openai.com. A ChatGPT subscription connects through Codex. {connect}"
        ));
    }
    None
}

/// Remove every credential in `rt` from `message`. Some providers put the key
/// in the request URL (Gemini's `?key=`), and transport errors quote the URL.
/// Errors go to the webview, which never sees a key.
pub fn redact(rt: &ProviderRuntime, message: &str) -> String {
    let mut out = message.to_string();
    let mut secrets: Vec<&str> = Vec::new();
    if let Some(k) = rt.api_key.as_deref() {
        secrets.push(k.trim());
    }
    for name in [
        "AWS_SECRET_ACCESS_KEY",
        "AWS_ACCESS_KEY_ID",
        "AWS_BEARER_TOKEN_BEDROCK",
    ] {
        if let Some(v) = rt.env.get(name) {
            secrets.push(v.trim());
        }
    }
    for secret in secrets {
        if secret.len() >= 4 {
            out = out.replace(secret, "[redacted]");
        }
    }
    out
}

/// HTTP client for custom endpoints. Drops an auth header that carries no
/// key, so a keyless local server sees no `Authorization` or `x-api-key`.
#[derive(Clone, Debug)]
pub struct EndpointHttp(ReqwestClient);

fn strip_empty_auth(headers: &mut HeaderMap) {
    let empty_bearer = headers
        .get(reqwest::header::AUTHORIZATION)
        .is_some_and(|v| v.as_bytes().trim_ascii() == b"Bearer");
    if empty_bearer {
        headers.remove(reqwest::header::AUTHORIZATION);
    }
    if headers
        .get("x-api-key")
        .is_some_and(|v| v.as_bytes().trim_ascii().is_empty())
    {
        headers.remove("x-api-key");
    }
}

impl HttpClientExt for EndpointHttp {
    fn send(
        &self,
        mut req: Request<bytes::Bytes>,
    ) -> impl std::future::Future<Output = http_client::Result<http::Response<LazyBody>>> + Send + 'static
    {
        strip_empty_auth(req.headers_mut());
        self.0.send(req)
    }

    fn send_multipart(
        &self,
        mut req: Request<MultipartForm>,
    ) -> impl std::future::Future<Output = http_client::Result<http::Response<LazyBody>>> + Send + 'static
    {
        strip_empty_auth(req.headers_mut());
        self.0.send_multipart(req)
    }

    fn send_streaming(
        &self,
        mut req: Request<bytes::Bytes>,
    ) -> impl std::future::Future<Output = http_client::Result<http_client::StreamingResponse>> + Send
    {
        strip_empty_auth(req.headers_mut());
        self.0.send_streaming(req)
    }
}

fn custom_base(rt: &ProviderRuntime) -> Result<String> {
    rt.base_url
        .as_deref()
        .map(|s| s.trim().trim_end_matches('/'))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| Error::Provider("A local or custom endpoint needs a base URL.".into()))
}

/// Ollama's native API lives at `/api/chat` under the server root. Accept a
/// URL that ends in `/v1` or `/api` too.
fn ollama_root(base: &str) -> &str {
    base.strip_suffix("/v1")
        .or_else(|| base.strip_suffix("/api"))
        .unwrap_or(base)
}

/// Responses API request options for OpenAI: nothing is stored on OpenAI's
/// side, so reasoning is carried in the request as encrypted content.
pub fn openai_responses_params() -> serde_json::Value {
    serde_json::json!({ "store": false, "include": ["reasoning.encrypted_content"] })
}

fn rig_http() -> Result<ReqwestClient> {
    patient_http_client().map(ReqwestClient::from)
}

/// OpenAI-shaped completion model on the patient HTTP client.
fn openai_agent(
    dialect: &openai::wire::Dialect,
    key: &str,
    base: Option<&str>,
    route: Option<openai::Route>,
    http: impl HttpClientExt + 'static,
    model: &str,
) -> AgentBuilder {
    let mut config = openai::OpenAIConfig::with_key(dialect, key);
    if let Some(url) = base {
        config = config.with_base_url(url);
    }
    if let Some(route) = route {
        config = config.with_route(route);
    }
    AgentBuilder::new(config.connect(http).completion(model))
}

fn anthropic_agent(
    key: &str,
    base: Option<&str>,
    http: impl HttpClientExt + 'static,
    model: &str,
) -> AgentBuilder {
    let mut config = anthropic::AnthropicConfig::with_key(&anthropic::ANTHROPIC, key);
    if let Some(url) = base {
        config = config.with_base_url(url);
    }
    AgentBuilder::new(config.connect(http).completion(model)).max_tokens(ANTHROPIC_MAX_TOKENS)
}

fn gemini_agent(
    key: &str,
    base: Option<&str>,
    http: impl HttpClientExt + 'static,
    model: &str,
) -> AgentBuilder {
    let mut config = gemini::GeminiConfig::new(key);
    if let Some(url) = base {
        config = config.with_base_url(url);
    }
    AgentBuilder::new(config.connect(http).completion(model))
}

/// A Rig agent builder for the configured provider. The caller attaches the
/// packaged preamble and tools. No hosted vendor tool is ever enabled.
pub async fn agent_builder(rt: &ProviderRuntime) -> Result<AgentBuilder> {
    builder_at(rt, None).await
}

/// [`agent_builder`] with the vendor endpoint replaced, for tests against a
/// fake server.
pub(crate) async fn builder_at(
    rt: &ProviderRuntime,
    vendor_base: Option<&str>,
) -> Result<AgentBuilder> {
    let model = rt.model_id.as_str();
    Ok(match route(rt)? {
        Route::Xai => openai_agent(
            &xai::DIALECT,
            &require_key(rt)?,
            vendor_base,
            None,
            rig_http()?,
            model,
        ),
        Route::OpenRouter => openai_agent(
            &openai::wire::OPENROUTER,
            &require_key(rt)?,
            vendor_base,
            None,
            rig_http()?,
            model,
        ),
        Route::Bedrock => AgentBuilder::new(bedrock_rig_client(rt).await?.completion(model)),
        Route::Anthropic => anthropic_agent(&require_key(rt)?, vendor_base, rig_http()?, model),
        Route::OpenAi => openai_agent(
            &openai::wire::OPENAI,
            &require_key(rt)?,
            vendor_base,
            None,
            rig_http()?,
            model,
        )
        .additional_params(openai_responses_params()),
        Route::Gemini => gemini_agent(&require_key(rt)?, vendor_base, rig_http()?, model),
        Route::Custom(format) => {
            let base = custom_base(rt)?;
            let key = optional_key(rt).unwrap_or_default();
            let http = EndpointHttp(rig_http()?);
            match format {
                Format::OpenAiCompletions => openai_agent(
                    &openai::wire::OPENAI,
                    &key,
                    Some(&base),
                    Some(openai::Route::Chat),
                    http,
                    model,
                ),
                Format::OpenAiResponses => openai_agent(
                    &openai::wire::OPENAI,
                    &key,
                    Some(&base),
                    Some(openai::Route::Responses),
                    http,
                    model,
                ),
                Format::AnthropicMessages => anthropic_agent(&key, Some(&base), http, model),
                Format::Ollama => {
                    let mut config = ollama::OllamaConfig::new().with_base_url(ollama_root(&base));
                    if !key.is_empty() {
                        config = config.with_api_key(key);
                    }
                    AgentBuilder::new(config.connect(http).native_completion(model))
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt(env: BTreeMap<String, String>) -> ProviderRuntime {
        ProviderRuntime {
            provider: "amazon-bedrock".into(),
            model_id: "us.anthropic.claude-sonnet-4-20250514-v1:0".into(),
            api_key: None,
            base_url: None,
            api_family: None,
            env,
        }
    }

    #[test]
    fn debug_redacts_api_key_and_env() {
        let mut env = BTreeMap::new();
        env.insert("AWS_SECRET_ACCESS_KEY".into(), "aws-secret-value".into());
        let mut runtime = rt(env);
        runtime.api_key = Some("sk-test-secret".into());
        runtime.base_url = Some("https://user:url/secret@llm.example/v1?key=query-secret".into());
        let text = format!("{runtime:?}");
        assert!(text.contains("https://llm.example/v1"), "{text}");
        assert!(
            !text.contains("url/secret") && !text.contains("query-secret"),
            "{text}"
        );
        assert!(text.contains("amazon-bedrock"), "{text}");
        assert!(text.contains("AWS_SECRET_ACCESS_KEY"), "{text}");
        assert!(!text.contains("sk-test-secret"), "{text}");
        assert!(!text.contains("aws-secret-value"), "{text}");
    }

    #[test]
    fn bedrock_missing_creds_prompts_settings() {
        let err = require_bedrock(&rt(BTreeMap::new())).unwrap_err();
        assert!(err.to_string().contains("Settings"), "{err}");
    }

    #[test]
    fn bedrock_keys_are_ready() {
        let mut env = BTreeMap::new();
        env.insert("AWS_REGION".into(), "us-east-1".into());
        env.insert("AWS_ACCESS_KEY_ID".into(), "AKIAEXAMPLE".into());
        env.insert("AWS_SECRET_ACCESS_KEY".into(), "secret".into());
        assert!(require_bedrock(&rt(env)).is_ok());
    }

    #[tokio::test]
    async fn bedrock_client_does_not_write_process_env() {
        let preexisting = std::env::var("AWS_SECRET_ACCESS_KEY").ok();
        std::env::set_var("AWS_SECRET_ACCESS_KEY", "preexisting-secret");
        let mut env = BTreeMap::new();
        env.insert("AWS_REGION".into(), "us-west-2".into());
        env.insert("AWS_ACCESS_KEY_ID".into(), "AKIAEXAMPLE".into());
        env.insert("AWS_SECRET_ACCESS_KEY".into(), "job-secret".into());
        env.insert("AWS_BEARER_TOKEN_BEDROCK".into(), "bearer-token".into());
        env.insert(
            "AWS_ENDPOINT_URL_BEDROCK_RUNTIME".into(),
            "https://example.invalid".into(),
        );
        let client = bedrock_rig_client(&rt(env)).await.unwrap();
        drop(client);
        assert_eq!(
            std::env::var("AWS_SECRET_ACCESS_KEY").ok().as_deref(),
            Some("preexisting-secret")
        );
        assert_ne!(
            std::env::var("AWS_ACCESS_KEY_ID").ok().as_deref(),
            Some("AKIAEXAMPLE")
        );
        match preexisting {
            Some(v) => std::env::set_var("AWS_SECRET_ACCESS_KEY", v),
            None => std::env::remove_var("AWS_SECRET_ACCESS_KEY"),
        }
    }

    #[test]
    fn bedrock_profile_and_bearer_are_ready() {
        let mut profile = BTreeMap::new();
        profile.insert("AWS_PROFILE".into(), "authorassist".into());
        assert!(require_bedrock(&rt(profile)).is_ok());
        let mut bearer = BTreeMap::new();
        bearer.insert("AWS_BEARER_TOKEN_BEDROCK".into(), "token".into());
        assert!(require_bedrock(&rt(bearer)).is_ok());
    }

    #[test]
    fn model_silence_covers_a_long_local_prefill() {
        assert!(MODEL_SILENCE >= Duration::from_secs(15 * 60));
    }

    /// Run with `--ignored`. A server waits 40s before the first byte. The job
    /// client must still be waiting. This guards a short read timeout; a 40s
    /// silence is not cut off by the Linux `TCP_USER_TIMEOUT` default either.
    #[tokio::test]
    #[ignore = "sleeps 40s"]
    async fn patient_client_waits_out_a_quiet_response() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(5))).ok();
            let mut buf = [0u8; 2048];
            let _ = std::io::Read::read(&mut sock, &mut buf);
            std::thread::sleep(Duration::from_secs(40));
            let body = b"ok";
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = std::io::Write::write_all(&mut sock, head.as_bytes());
            let _ = std::io::Write::write_all(&mut sock, body);
        });
        let client = patient_http_client().unwrap();
        let started = std::time::Instant::now();
        let response = client
            .get(format!("http://127.0.0.1:{port}/v1/models"))
            .send()
            .await
            .expect("quiet response should survive a 40s silence");
        assert!(response.status().is_success());
        assert!(
            started.elapsed() >= Duration::from_secs(35),
            "{:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn patient_client_retries_a_dropped_connection() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(2))).ok();
            let mut buf = [0u8; 4096];
            let _ = std::io::Read::read(&mut sock, &mut buf);
            drop(sock);
            let (mut sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(2))).ok();
            let _ = std::io::Read::read(&mut sock, &mut buf);
            let body = b"ok";
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = std::io::Write::write_all(&mut sock, head.as_bytes());
            let _ = std::io::Write::write_all(&mut sock, body);
        });
        let client = patient_http_client().unwrap();
        let response = client
            .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
            .body("{\"messages\":[]}")
            .send()
            .await
            .expect("a dropped socket before any status should be retried");
        assert!(response.status().is_success());
        assert_eq!(response.text().await.unwrap(), "ok");
    }

    // ---- fake endpoints (#321–#325). No test calls a vendor. ----

    struct Seen {
        head: String,
        body: String,
    }

    fn read_request(sock: &mut std::net::TcpStream) -> Seen {
        use std::io::Read;
        sock.set_read_timeout(Some(Duration::from_secs(10))).ok();
        let mut buf = Vec::new();
        let mut tmp = [0u8; 8192];
        let mut header_end = 0usize;
        loop {
            let n = sock.read(&mut tmp).unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = i + 4;
                break;
            }
        }
        let head = String::from_utf8_lossy(&buf[..header_end.min(buf.len())]).to_string();
        let len = head
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())
                    .flatten()
            })
            .unwrap_or(0);
        while header_end > 0 && buf.len() < header_end + len {
            let n = sock.read(&mut tmp).unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        let body = String::from_utf8_lossy(&buf[header_end.min(buf.len())..]).to_string();
        Seen { head, body }
    }

    /// One request, one canned answer.
    fn serve(
        status: &'static str,
        content_type: &'static str,
        body: &'static str,
    ) -> (String, std::sync::mpsc::Receiver<Seen>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let seen = read_request(&mut sock);
            let _ = tx.send(seen);
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            use std::io::Write;
            let _ = sock.write_all(head.as_bytes());
            let _ = sock.write_all(body.as_bytes());
        });
        (format!("http://127.0.0.1:{port}"), rx)
    }

    fn named(provider: &str, key: &str) -> ProviderRuntime {
        ProviderRuntime {
            provider: provider.into(),
            model_id: "test-model".into(),
            api_key: Some(key.into()),
            base_url: None,
            api_family: None,
            env: BTreeMap::new(),
        }
    }

    fn custom(base: &str, format: &str, key: Option<&str>) -> ProviderRuntime {
        ProviderRuntime {
            provider: "custom".into(),
            model_id: "local-model".into(),
            api_key: key.map(str::to_string),
            base_url: Some(base.into()),
            api_family: Some(format.into()),
            env: BTreeMap::new(),
        }
    }

    fn header<'a>(seen: &'a Seen, name: &str) -> Option<&'a str> {
        seen.head.lines().find_map(|line| {
            let (n, v) = line.split_once(':')?;
            n.eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }

    fn first_line(seen: &Seen) -> &str {
        seen.head.lines().next().unwrap_or("")
    }

    const SSE: &str = "text/event-stream";

    const CHAT_TOOL: &str = "\
data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"connection_check\",\"arguments\":\"{}\"}}]},\"finish_reason\":null}]}\n\n\
data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n\
data: [DONE]\n\n";

    const CHAT_TEXT: &str = "\
data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\n\
data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
data: [DONE]\n\n";

    const RESPONSES_TOOL: &str = "\
data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"sequence_number\":1,\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"call_1\",\"name\":\"connection_check\",\"arguments\":\"\",\"status\":\"in_progress\"}}\n\n\
data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"output_index\":0,\"sequence_number\":2,\"delta\":\"{}\"}\n\n\
data: {\"type\":\"response.output_item.done\",\"output_index\":0,\"sequence_number\":3,\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"call_1\",\"name\":\"connection_check\",\"arguments\":\"{}\",\"status\":\"completed\"}}\n\n\
data: {\"type\":\"response.completed\",\"sequence_number\":4,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":0,\"status\":\"completed\",\"model\":\"m\",\"output\":[{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"call_1\",\"name\":\"connection_check\",\"arguments\":\"{}\",\"status\":\"completed\"}],\"tools\":[]}}\n\n";

    const ANTHROPIC_TOOL: &str = "\
event: message_start\n\
data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[],\"model\":\"m\",\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n\
event: content_block_start\n\
data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"connection_check\",\"input\":{}}}\n\n\
event: content_block_delta\n\
data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{}\"}}\n\n\
event: content_block_stop\n\
data: {\"type\":\"content_block_stop\",\"index\":0}\n\n\
event: message_delta\n\
data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":1}}\n\n\
event: message_stop\n\
data: {\"type\":\"message_stop\"}\n\n";

    const GEMINI_TOOL: &str = "\
data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"connection_check\",\"args\":{}}}],\"role\":\"model\"},\"finishReason\":\"STOP\",\"index\":0}],\"usageMetadata\":{\"promptTokenCount\":1,\"candidatesTokenCount\":1,\"totalTokenCount\":2}}\n\n";

    const OLLAMA_TOOL: &str = "\
{\"model\":\"m\",\"created_at\":\"2026-01-01T00:00:00Z\",\"message\":{\"role\":\"assistant\",\"content\":\"\",\"tool_calls\":[{\"function\":{\"name\":\"connection_check\",\"arguments\":{}}}]},\"done\":false}\n\
{\"model\":\"m\",\"created_at\":\"2026-01-01T00:00:00Z\",\"message\":{\"role\":\"assistant\",\"content\":\"\"},\"done\":true,\"done_reason\":\"stop\",\"total_duration\":1,\"load_duration\":1,\"prompt_eval_count\":1,\"prompt_eval_duration\":1,\"eval_count\":1,\"eval_duration\":1}\n";

    use crate::probe::{probe_at, ProbeOutcome};

    #[test]
    fn named_ids_route_to_their_vendor() {
        assert_eq!(route(&named("anthropic", "k")).unwrap(), Route::Anthropic);
        assert_eq!(route(&named("openai", "k")).unwrap(), Route::OpenAi);
        assert_eq!(route(&named("gemini", "k")).unwrap(), Route::Gemini);
        assert_eq!(route(&named("xai", "k")).unwrap(), Route::Xai);
    }

    #[test]
    fn a_legacy_custom_endpoint_named_openai_stays_custom() {
        let mut rt = custom("http://127.0.0.1:9/v1", "openai-completions", Some("k"));
        rt.provider = "openai".into();
        assert_eq!(
            route(&rt).unwrap(),
            Route::Custom(Format::OpenAiCompletions)
        );
    }

    #[test]
    fn every_request_format_parses() {
        for raw in REQUEST_FORMATS {
            assert!(Format::parse(Some(raw)).is_ok(), "{raw}");
        }
        assert_eq!(Format::parse(None).unwrap(), Format::OpenAiCompletions);
        assert!(Format::parse(Some("xml-rpc")).is_err());
    }

    #[test]
    fn subscription_tokens_are_refused() {
        let claude = subscription_token_refusal("anthropic", "sk-ant-oat01-abcdef").unwrap();
        assert!(claude.contains("Claude Code"), "{claude}");
        assert!(claude.contains("Settings → MCP server"), "{claude}");
        assert!(subscription_token_refusal("custom", "sk-ant-oat01-abc").is_some());
        let google = subscription_token_refusal("gemini", "ya29.a0AfH6SM").unwrap();
        assert!(google.contains("Gemini CLI"), "{google}");
        let chatgpt = subscription_token_refusal("openai", "eyJhbGciOi.eyJzdWIi.c2ln").unwrap();
        assert!(chatgpt.contains("Codex"), "{chatgpt}");
        assert!(subscription_token_refusal("anthropic", "sk-ant-api03-abcdef").is_none());
        assert!(subscription_token_refusal("openai", "sk-proj-abcdef").is_none());
        assert!(subscription_token_refusal("gemini", "AIzaSyExample").is_none());
    }

    #[test]
    fn redact_removes_keys() {
        let rt = named("gemini", "AIzaSySecretKey");
        let out = redact(
            &rt,
            "error for url (http://h/v1beta/models/x?key=AIzaSySecretKey)",
        );
        assert!(!out.contains("AIzaSySecretKey"), "{out}");
        assert!(out.contains("[redacted]"), "{out}");
    }

    #[tokio::test]
    async fn anthropic_key_posts_messages_with_api_key_header() {
        let (base, rx) = serve("200 OK", SSE, ANTHROPIC_TOOL);
        let rt = named("anthropic", "sk-ant-api03-test");
        let outcome = probe_at(&rt, Some(&base)).await;
        let seen = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(
            first_line(&seen).starts_with("POST /v1/messages"),
            "{}",
            seen.head
        );
        assert_eq!(header(&seen, "x-api-key"), Some("sk-ant-api03-test"));
        assert!(header(&seen, "authorization").is_none());
        let body: serde_json::Value = serde_json::from_str(&seen.body).unwrap();
        assert_eq!(body["max_tokens"], ANTHROPIC_MAX_TOKENS);
        assert_eq!(outcome, ProbeOutcome::Called);
    }

    #[tokio::test]
    async fn openai_key_uses_responses_without_storage_or_hosted_tools() {
        let (base, rx) = serve("200 OK", SSE, RESPONSES_TOOL);
        let rt = named("openai", "sk-proj-test");
        let outcome = probe_at(&rt, Some(&format!("{base}/v1"))).await;
        let seen = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(
            first_line(&seen).starts_with("POST /v1/responses"),
            "{}",
            seen.head
        );
        assert_eq!(header(&seen, "authorization"), Some("Bearer sk-proj-test"));
        let body: serde_json::Value = serde_json::from_str(&seen.body).unwrap();
        assert_eq!(body["store"], false, "{body}");
        let tools = body["tools"].as_array().cloned().unwrap_or_default();
        assert_eq!(tools.len(), 1, "{body}");
        assert!(
            tools.iter().all(|t| t["type"] == "function"),
            "only packaged function tools: {body}"
        );
        assert_eq!(outcome, ProbeOutcome::Called);
    }

    #[tokio::test]
    async fn gemini_key_posts_generate_content() {
        let (base, rx) = serve("200 OK", SSE, GEMINI_TOOL);
        let rt = named("gemini", "AIzaSyTestKey");
        let outcome = probe_at(&rt, Some(&base)).await;
        let seen = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(
            first_line(&seen).contains("/v1beta/models/test-model:streamGenerateContent"),
            "{}",
            seen.head
        );
        assert_eq!(outcome, ProbeOutcome::Called);
    }

    #[tokio::test]
    async fn gemini_errors_never_carry_the_key() {
        let (base, _rx) = serve(
            "400 Bad Request",
            "application/json",
            "{\"error\":{\"code\":400,\"message\":\"bad\",\"status\":\"INVALID_ARGUMENT\"}}",
        );
        let rt = named("gemini", "AIzaSyLeakCheck");
        match probe_at(&rt, Some(&base)).await {
            ProbeOutcome::Failed { message } => {
                assert!(!message.contains("AIzaSyLeakCheck"), "{message}")
            }
            other => panic!("expected a failure, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn local_completions_without_a_key_sends_no_auth() {
        let (base, rx) = serve("200 OK", SSE, CHAT_TOOL);
        let rt = custom(&format!("{base}/v1"), "openai-completions", None);
        let outcome = probe_at(&rt, None).await;
        let seen = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(
            first_line(&seen).starts_with("POST /v1/chat/completions"),
            "{}",
            seen.head
        );
        assert!(header(&seen, "authorization").is_none(), "{}", seen.head);
        assert_eq!(outcome, ProbeOutcome::Called);
    }

    #[tokio::test]
    async fn local_completions_with_a_key_sends_bearer() {
        let (base, rx) = serve("200 OK", SSE, CHAT_TOOL);
        let rt = custom(
            &format!("{base}/v1"),
            "openai-completions",
            Some("local-key"),
        );
        let _ = probe_at(&rt, None).await;
        let seen = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert_eq!(header(&seen, "authorization"), Some("Bearer local-key"));
    }

    #[tokio::test]
    async fn local_responses_without_a_key_sends_no_auth() {
        let (base, rx) = serve("200 OK", SSE, RESPONSES_TOOL);
        let rt = custom(&format!("{base}/v1"), "openai-responses", None);
        let outcome = probe_at(&rt, None).await;
        let seen = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(
            first_line(&seen).starts_with("POST /v1/responses"),
            "{}",
            seen.head
        );
        assert!(header(&seen, "authorization").is_none(), "{}", seen.head);
        assert_eq!(outcome, ProbeOutcome::Called);
    }

    #[tokio::test]
    async fn local_anthropic_messages_without_a_key_sends_no_auth() {
        let (base, rx) = serve("200 OK", SSE, ANTHROPIC_TOOL);
        let rt = custom(&format!("{base}/v1"), "anthropic-messages", None);
        let outcome = probe_at(&rt, None).await;
        let seen = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(
            first_line(&seen).starts_with("POST /v1/messages"),
            "{}",
            seen.head
        );
        assert!(header(&seen, "x-api-key").is_none(), "{}", seen.head);
        assert!(header(&seen, "authorization").is_none(), "{}", seen.head);
        assert_eq!(outcome, ProbeOutcome::Called);
    }

    #[tokio::test]
    async fn local_ollama_posts_api_chat_without_auth() {
        let (base, rx) = serve("200 OK", "application/x-ndjson", OLLAMA_TOOL);
        let rt = custom(&format!("{base}/v1"), "ollama", None);
        let outcome = probe_at(&rt, None).await;
        let seen = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(
            first_line(&seen).starts_with("POST /api/chat"),
            "{}",
            seen.head
        );
        assert!(header(&seen, "authorization").is_none(), "{}", seen.head);
        assert_eq!(outcome, ProbeOutcome::Called);
    }

    #[tokio::test]
    async fn probe_reports_a_model_that_answers_without_the_tool() {
        let (base, rx) = serve("200 OK", SSE, CHAT_TEXT);
        let rt = custom(&format!("{base}/v1"), "openai-completions", None);
        let outcome = probe_at(&rt, None).await;
        let seen = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(seen.body.contains("connection_check"), "{}", seen.body);
        assert_eq!(outcome, ProbeOutcome::NoToolCall);
    }

    #[tokio::test]
    async fn probe_reports_the_provider_error() {
        let (base, _rx) = serve(
            "401 Unauthorized",
            "application/json",
            "{\"error\":{\"message\":\"Incorrect API key provided\",\"type\":\"invalid_request_error\"}}",
        );
        let rt = custom(
            &format!("{base}/v1"),
            "openai-completions",
            Some("wrong-key"),
        );
        match probe_at(&rt, None).await {
            ProbeOutcome::Failed { message } => {
                assert!(message.contains("Incorrect API key"), "{message}");
                assert!(!message.contains("wrong-key"), "{message}");
            }
            other => panic!("expected a failure, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn probe_sends_no_manuscript() {
        let (base, rx) = serve("200 OK", SSE, CHAT_TOOL);
        let rt = custom(&format!("{base}/v1"), "openai-completions", None);
        let _ = probe_at(&rt, None).await;
        let seen = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        let body: serde_json::Value = serde_json::from_str(&seen.body).unwrap();
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2, "{body}");
        assert_eq!(body["tools"].as_array().unwrap().len(), 1, "{body}");
    }
}
