//! Published context windows (issue #473).
//!
//! Story chat asks a provider for the context length when that provider's API
//! publishes one. The parsers here are pure. The fetch never fails a send:
//! a missing field, a dead endpoint, and a missing key all become a cacheable
//! outcome, and the caller falls through to the built-in table or the guess.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value};

use crate::provider::{optional_key, ProviderRuntime};

const MAX_BODY: usize = 8 * 1024 * 1024;
const REPORTED_TTL: u64 = 24 * 60 * 60;
const FAILURE_TTL: u64 = 60 * 60;
const CACHE_FILE: &str = "model-windows-reported.json";

/// What one lookup of a model's context length found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowQuery {
    /// The provider published this length, in tokens.
    Reported(u64),
    /// The call reached the provider and it did not publish a length.
    Unlisted,
    /// The call did not complete. Try again after a short wait.
    Unreachable,
}

/// A cached lookup. [`CachedWindow::Miss`] means the caller should ask again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CachedWindow {
    Miss,
    Reported(u64),
    /// A fresh unlisted or unreachable entry. There is no number to use.
    NoneYet,
}

/// OpenAI and Bedrock do not publish a context length on the calls this app
/// can make. Every other provider is asked.
pub fn asks_for_window(provider: &str) -> bool {
    !matches!(provider, "openai" | "amazon-bedrock")
}

/// Read a cached lookup. `now` is seconds since the Unix epoch.
pub fn cached_window(dir: &Path, provider: &str, model: &str, now: u64) -> CachedWindow {
    let Some(entry) = read_cache(dir).get(&cache_key(provider, model)).cloned() else {
        return CachedWindow::Miss;
    };
    let ttl = if entry.kind == "unreachable" {
        FAILURE_TTL
    } else {
        REPORTED_TTL
    };
    if now.saturating_sub(entry.at) >= ttl {
        return CachedWindow::Miss;
    }
    match entry.window {
        Some(n) if n > 0 && entry.kind == "reported" => CachedWindow::Reported(n),
        _ => CachedWindow::NoneYet,
    }
}

/// Remember one lookup beside the other app-data settings. Not the replica,
/// and not the writer's override.
pub fn store_window_query(
    dir: &Path,
    provider: &str,
    model: &str,
    query: WindowQuery,
    now: u64,
) -> std::io::Result<()> {
    if provider.is_empty() || model.is_empty() {
        return Ok(());
    }
    let mut cache = read_cache(dir);
    let (kind, window) = match query {
        WindowQuery::Reported(n) if n > 0 => ("reported", Some(n)),
        WindowQuery::Reported(_) | WindowQuery::Unlisted => ("unlisted", None),
        WindowQuery::Unreachable => ("unreachable", None),
    };
    cache.insert(
        cache_key(provider, model),
        CacheEntry {
            window,
            at: now,
            kind: kind.to_string(),
        },
    );
    write_cache(dir, &cache)
}

/// Ask the provider. Never includes a key in the URL. A provider that does
/// not publish a length returns [`WindowQuery::Unlisted`] without a request.
pub async fn fetch_context_window(rt: &ProviderRuntime) -> WindowQuery {
    if !asks_for_window(&rt.provider) || rt.model_id.trim().is_empty() {
        return WindowQuery::Unlisted;
    }
    let client = match metadata_client() {
        Ok(client) => client,
        Err(_) => return WindowQuery::Unreachable,
    };
    match rt.provider.as_str() {
        "xai" => {
            authed_list(
                &client,
                "https://api.x.ai/v1/models",
                Auth::Bearer,
                rt,
                ListKind::Context,
                false,
            )
            .await
        }
        "openrouter" => {
            authed_list(
                &client,
                "https://openrouter.ai/api/v1/models",
                Auth::Bearer,
                rt,
                ListKind::Context,
                false,
            )
            .await
        }
        "anthropic" => {
            authed_list(
                &client,
                "https://api.anthropic.com/v1/models",
                Auth::Anthropic,
                rt,
                ListKind::MaxInput,
                false,
            )
            .await
        }
        "gemini" => gemini_model(&client, rt).await,
        _ => custom_endpoint(&client, rt).await,
    }
}

/// Length from an OpenAI-style models list, or an Anthropic models list.
pub fn context_length_from_list(
    body: &str,
    model: &str,
    kind: ListKind,
    only_one: bool,
) -> Option<u64> {
    let value: Value = serde_json::from_str(body).ok()?;
    let models = model_objects(&value);
    let matched = models.iter().find_map(|obj| {
        let id = obj.get("id").and_then(|v| v.as_str()).unwrap_or("");
        same_model(model, id)
            .then(|| object_length(obj, kind))
            .flatten()
    });
    if matched.is_some() {
        return matched;
    }
    if only_one && models.len() == 1 {
        return models.first().and_then(|obj| object_length(obj, kind));
    }
    None
}

/// Length from one Gemini model resource (`inputTokenLimit`).
pub fn context_length_from_gemini(body: &str) -> Option<u64> {
    let value: Value = serde_json::from_str(body).ok()?;
    json_u64(value.get("inputTokenLimit")?)
}

/// Length from Ollama `POST /api/show`. A running `num_ctx` wins over the
/// architecture's context length, because that is the limit the server loaded.
pub fn context_length_from_ollama(body: &str) -> Option<u64> {
    let value: Value = serde_json::from_str(body).ok()?;
    if let Some(n) = value
        .get("parameters")
        .and_then(|v| v.as_str())
        .and_then(num_ctx)
    {
        return Some(n);
    }
    value
        .get("model_info")
        .and_then(|v| v.as_object())
        .and_then(|obj| {
            obj.iter().find_map(|(key, value)| {
                (key == "context_length" || key.ends_with(".context_length"))
                    .then(|| json_u64(value))
                    .flatten()
            })
        })
}

/// Which field a models list uses for the context window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    /// `context_length`, and the local-server names for the same number.
    Context,
    /// Anthropic `max_input_tokens`.
    MaxInput,
}

#[derive(Clone, Copy)]
enum Auth {
    Bearer,
    Anthropic,
    Gemini,
}

fn metadata_client() -> Result<reqwest::Client, ()> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| ())
}

async fn authed_list(
    client: &reqwest::Client,
    url: &str,
    auth: Auth,
    rt: &ProviderRuntime,
    kind: ListKind,
    only_one: bool,
) -> WindowQuery {
    let Some(key) = optional_key(rt) else {
        return WindowQuery::Unreachable;
    };
    let text = match get_text(client, url, auth, &key).await {
        Ok(text) => text,
        Err(query) => return query,
    };
    match context_length_from_list(&text, &rt.model_id, kind, only_one) {
        Some(n) => WindowQuery::Reported(n),
        None => WindowQuery::Unlisted,
    }
}

async fn gemini_model(client: &reqwest::Client, rt: &ProviderRuntime) -> WindowQuery {
    let Some(key) = optional_key(rt) else {
        return WindowQuery::Unreachable;
    };
    let id = rt.model_id.trim().trim_start_matches("models/");
    let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{id}");
    let text = match get_text(client, &url, Auth::Gemini, &key).await {
        Ok(text) => text,
        Err(query) => return query,
    };
    match context_length_from_gemini(&text) {
        Some(n) => WindowQuery::Reported(n),
        None => WindowQuery::Unlisted,
    }
}

async fn custom_endpoint(client: &reqwest::Client, rt: &ProviderRuntime) -> WindowQuery {
    let Some(base) = rt
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return WindowQuery::Unreachable;
    };
    let family = rt.api_family.as_deref().unwrap_or("openai-completions");
    if family == "ollama" {
        let url = format!("{}/api/show", ollama_origin(base));
        let text = match post_json(
            client,
            &url,
            serde_json::json!({ "name": rt.model_id.trim() }),
        )
        .await
        {
            Ok(text) => text,
            Err(query) => return query,
        };
        return match context_length_from_ollama(&text) {
            Some(n) => WindowQuery::Reported(n),
            None => WindowQuery::Unlisted,
        };
    }
    let kind = if family == "anthropic-messages" {
        ListKind::MaxInput
    } else {
        ListKind::Context
    };
    let auth = if family == "anthropic-messages" {
        Auth::Anthropic
    } else {
        Auth::Bearer
    };
    let url = openai_models_url(base);
    let key = optional_key(rt).unwrap_or_default();
    let text = match get_text(client, &url, auth, &key).await {
        Ok(text) => text,
        Err(query) => return query,
    };
    match context_length_from_list(&text, &rt.model_id, kind, true) {
        Some(n) => WindowQuery::Reported(n),
        None => WindowQuery::Unlisted,
    }
}

async fn get_text(
    client: &reqwest::Client,
    url: &str,
    auth: Auth,
    key: &str,
) -> Result<String, WindowQuery> {
    let mut req = client.get(url);
    req = apply_auth(req, auth, key);
    read_response(req.send().await.map_err(|_| WindowQuery::Unreachable)?).await
}

async fn post_json(
    client: &reqwest::Client,
    url: &str,
    body: Value,
) -> Result<String, WindowQuery> {
    let req = client.post(url).json(&body);
    read_response(req.send().await.map_err(|_| WindowQuery::Unreachable)?).await
}

fn apply_auth(req: reqwest::RequestBuilder, auth: Auth, key: &str) -> reqwest::RequestBuilder {
    if key.is_empty() {
        return req;
    }
    match auth {
        Auth::Bearer => req.header(reqwest::header::AUTHORIZATION, format!("Bearer {key}")),
        Auth::Anthropic => req
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01"),
        Auth::Gemini => req.header("x-goog-api-key", key),
    }
}

async fn read_response(resp: reqwest::Response) -> Result<String, WindowQuery> {
    if !resp.status().is_success() {
        return Err(WindowQuery::Unreachable);
    }
    let bytes = resp.bytes().await.map_err(|_| WindowQuery::Unreachable)?;
    if bytes.len() > MAX_BODY {
        return Err(WindowQuery::Unreachable);
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| WindowQuery::Unreachable)
}

fn openai_models_url(base: &str) -> String {
    let base = base.trim_end_matches('/');
    if base.ends_with("/models") {
        base.to_string()
    } else if base.ends_with("/v1") {
        format!("{base}/models")
    } else {
        format!("{base}/v1/models")
    }
}

fn ollama_origin(base: &str) -> String {
    let base = base.trim_end_matches('/');
    base.strip_suffix("/v1")
        .unwrap_or(base)
        .trim_end_matches('/')
        .to_string()
}

fn model_objects(value: &Value) -> Vec<&Map<String, Value>> {
    let array = value
        .get("data")
        .or_else(|| value.get("models"))
        .and_then(Value::as_array)
        .or_else(|| value.as_array());
    array
        .map(|items| items.iter().filter_map(Value::as_object).collect())
        .unwrap_or_default()
}

fn same_model(want: &str, got: &str) -> bool {
    let want = want.trim().trim_start_matches("models/");
    let got = got.trim().trim_start_matches("models/");
    !want.is_empty() && want.eq_ignore_ascii_case(got)
}

fn object_length(obj: &Map<String, Value>, kind: ListKind) -> Option<u64> {
    let fields: &[&str] = match kind {
        ListKind::MaxInput => &["max_input_tokens"],
        ListKind::Context => &[
            "context_length",
            "max_model_len",
            "max_context_length",
            "n_ctx",
        ],
    };
    for field in fields {
        if let Some(n) = obj.get(*field).and_then(json_u64) {
            return Some(n);
        }
    }
    if kind == ListKind::Context {
        if let Some(meta) = obj.get("meta").and_then(Value::as_object) {
            for field in ["n_ctx", "n_ctx_train", "context_length"] {
                if let Some(n) = meta.get(field).and_then(json_u64) {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn json_u64(value: &Value) -> Option<u64> {
    if let Some(n) = value.as_u64() {
        return (n > 0).then_some(n);
    }
    if let Some(n) = value.as_i64() {
        return (n > 0).then_some(n as u64);
    }
    let n = value.as_f64()?;
    (n > 0.0 && n.is_finite() && n <= u64::MAX as f64).then_some(n as u64)
}

fn num_ctx(parameters: &str) -> Option<u64> {
    for line in parameters.split(['\n', ',']) {
        let Some(rest) = line.trim().strip_prefix("num_ctx") else {
            continue;
        };
        let Ok(n) = rest.split_whitespace().next().unwrap_or("").parse::<u64>() else {
            continue;
        };
        if n > 0 {
            return Some(n);
        }
    }
    None
}

fn cache_key(provider: &str, model: &str) -> String {
    format!("{provider}\n{model}")
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CacheEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    window: Option<u64>,
    at: u64,
    kind: String,
}

fn cache_path(dir: &Path) -> PathBuf {
    dir.join(CACHE_FILE)
}

fn read_cache(dir: &Path) -> std::collections::BTreeMap<String, CacheEntry> {
    let Ok(text) = fs::read_to_string(cache_path(dir)) else {
        return std::collections::BTreeMap::new();
    };
    serde_json::from_str::<std::collections::BTreeMap<String, CacheEntry>>(&text)
        .unwrap_or_default()
}

fn write_cache(
    dir: &Path,
    cache: &std::collections::BTreeMap<String, CacheEntry>,
) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = cache_path(dir);
    let body = serde_json::to_vec_pretty(cache).unwrap_or_default();
    nw_format::atomic_write(path, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_and_bedrock_are_not_asked() {
        assert!(!asks_for_window("openai"));
        assert!(!asks_for_window("amazon-bedrock"));
        assert!(asks_for_window("xai"));
        assert!(asks_for_window("anthropic"));
        assert!(asks_for_window("gemini"));
        assert!(asks_for_window("openrouter"));
        assert!(asks_for_window("custom"));
    }

    #[test]
    fn list_parsers_match_the_model_and_ignore_a_missing_field() {
        let xai = r#"{"data":[
            {"id":"grok-4.7","context_length":500000},
            {"id":"grok-imagine-image","context_length":1024}
        ]}"#;
        assert_eq!(
            context_length_from_list(xai, "grok-4.7", ListKind::Context, false),
            Some(500_000)
        );
        assert_eq!(
            context_length_from_list(xai, "missing", ListKind::Context, false),
            None
        );

        let anthropic = r#"{"data":[{"id":"claude-sonnet-5","max_input_tokens":1000000}]}"#;
        assert_eq!(
            context_length_from_list(anthropic, "claude-sonnet-5", ListKind::MaxInput, false),
            Some(1_000_000)
        );
        assert_eq!(
            context_length_from_list(anthropic, "claude-sonnet-5", ListKind::Context, false),
            None
        );

        let local = r#"{"data":[{"id":"Qwen3","meta":{"n_ctx_train":262144}}]}"#;
        assert_eq!(
            context_length_from_list(local, "other-name", ListKind::Context, true),
            Some(262_144)
        );
        assert_eq!(
            context_length_from_list(local, "other-name", ListKind::Context, false),
            None
        );
    }

    #[test]
    fn gemini_and_ollama_bodies_yield_a_length() {
        assert_eq!(
            context_length_from_gemini(
                r#"{"name":"models/gemini-2.5-pro","inputTokenLimit":1048576}"#
            ),
            Some(1_048_576)
        );
        assert_eq!(
            context_length_from_ollama(
                r#"{"parameters":"num_ctx 8192\nstop  \n","model_info":{"qwen.context_length":32768}}"#
            ),
            Some(8_192)
        );
        assert_eq!(
            context_length_from_ollama(r#"{"model_info":{"llama.context_length":131072}}"#),
            Some(131_072)
        );
    }

    #[test]
    fn a_reported_window_is_cached_and_a_failure_expires_sooner() {
        let dir = std::env::temp_dir().join(format!(
            "aa-window-cache-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        store_window_query(
            &dir,
            "xai",
            "grok-4.7",
            WindowQuery::Reported(500_000),
            1_000,
        )
        .unwrap();
        assert_eq!(
            cached_window(&dir, "xai", "grok-4.7", 1_000 + REPORTED_TTL - 1),
            CachedWindow::Reported(500_000)
        );
        assert_eq!(
            cached_window(&dir, "xai", "grok-4.7", 1_000 + REPORTED_TTL),
            CachedWindow::Miss
        );

        store_window_query(&dir, "custom", "local", WindowQuery::Unlisted, 1_000).unwrap();
        assert_eq!(
            cached_window(&dir, "custom", "local", 1_000 + 10),
            CachedWindow::NoneYet
        );

        store_window_query(&dir, "xai", "grok-4.7", WindowQuery::Unreachable, 5_000).unwrap();
        assert_eq!(
            cached_window(&dir, "xai", "grok-4.7", 5_000 + FAILURE_TTL - 1),
            CachedWindow::NoneYet
        );
        assert_eq!(
            cached_window(&dir, "xai", "grok-4.7", 5_000 + FAILURE_TTL),
            CachedWindow::Miss
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn model_urls_follow_the_configured_base() {
        assert_eq!(
            openai_models_url("http://127.0.0.1:8080/v1"),
            "http://127.0.0.1:8080/v1/models"
        );
        assert_eq!(
            openai_models_url("http://127.0.0.1:11434"),
            "http://127.0.0.1:11434/v1/models"
        );
        assert_eq!(
            ollama_origin("http://127.0.0.1:11434/v1"),
            "http://127.0.0.1:11434"
        );
    }
}
