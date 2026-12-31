//! LLM provider settings: OS keychain / Android Keystore + 0600 app-data fallback.
//!
//! Never the universe git repo. Never `"$KEYCHAIN"` in `auth.json`.
//! Keys stay in-process for Rig. Bedrock: process env only. Android never
//! writes a plaintext fallback file.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use aa_ipc::{ProviderConfig, ProviderStatus};
use serde::{Deserialize, Serialize};

pub const PROVIDER_XAI: &str = "xai";
pub const PROVIDER_OPENROUTER: &str = "openrouter";
pub const PROVIDER_BEDROCK: &str = "amazon-bedrock";
pub const PROVIDER_ANTHROPIC: &str = "anthropic";
pub const PROVIDER_OPENAI: &str = "openai";
pub const PROVIDER_GEMINI: &str = "gemini";
pub const DEFAULT_MODEL_XAI: &str = "grok-4.7";
pub const DEFAULT_MODEL_ANTHROPIC: &str = "claude-sonnet-5-5";
pub const DEFAULT_MODEL_OPENAI: &str = "gpt-5";
pub const DEFAULT_MODEL_GEMINI: &str = "gemini-2.5-pro";
pub const DEFAULT_MODEL_OPENROUTER: &str = "anthropic/claude-sonnet-5";
pub const DEFAULT_MODEL_BEDROCK: &str = "us.anthropic.claude-sonnet-5";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSecret {
    pub api_key: String,
}

impl std::fmt::Debug for FileSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileSecret")
            .field("api_key", &"[redacted]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Prefs {
    pub provider: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bedrock_auth: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_endpoint_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_bedrock_skip_auth: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_bedrock_force_http1: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_family: Option<String>,
    /// Story chat context window override in tokens (design § Story chat).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    /// Last tool-calling probe for this provider and model (#325):
    /// `called`, `no-tool-call`, or `failed`. Cleared on every save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_check: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_check_message: Option<String>,
    /// Model ids this install used with this provider, newest first
    /// (design § In-panel configuration).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_models: Vec<String>,
    /// Context window overrides for model ids other than `model_id`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_windows: BTreeMap<String, u64>,
}

/// Every saved provider (design § In-panel configuration). The default's
/// prefs also live in `llm-settings.json`, which jobs read.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedProviders {
    #[serde(default)]
    providers: Vec<Prefs>,
}

const RECENT_MODELS: usize = 8;

fn fallback_path(app_config_dir: &Path, name: &str) -> PathBuf {
    app_config_dir.join(format!("{name}.json"))
}

fn prefs_path(app_config_dir: impl AsRef<Path>) -> PathBuf {
    app_config_dir.as_ref().join("llm-settings.json")
}

/// A provider with a fixed vendor endpoint. Any other id is a local or
/// custom endpoint.
pub fn is_builtin(provider: &str) -> bool {
    aa_agent::NAMED_PROVIDERS.contains(&provider)
}

pub fn default_model_for(provider: &str) -> &'static str {
    match provider {
        PROVIDER_OPENROUTER => DEFAULT_MODEL_OPENROUTER,
        PROVIDER_BEDROCK => DEFAULT_MODEL_BEDROCK,
        PROVIDER_XAI => DEFAULT_MODEL_XAI,
        PROVIDER_ANTHROPIC => DEFAULT_MODEL_ANTHROPIC,
        PROVIDER_OPENAI => DEFAULT_MODEL_OPENAI,
        PROVIDER_GEMINI => DEFAULT_MODEL_GEMINI,
        // A custom endpoint has no catalog id. Settings shows an empty field.
        _ => "",
    }
}

fn api_key_slot(provider: &str) -> String {
    match provider {
        PROVIDER_XAI => "xai-api-key".into(),
        PROVIDER_OPENROUTER => "openrouter-api-key".into(),
        other => format!("{other}-api-key"),
    }
}

fn reject_keychain(value: &str) -> Result<(), String> {
    if value.trim() == "$KEYCHAIN" {
        return Err("do not store $KEYCHAIN; paste the real credential".into());
    }
    Ok(())
}

fn unpack_llm(blob: &str) -> Option<String> {
    if let Ok(secret) = serde_json::from_str::<FileSecret>(blob) {
        if secret.api_key.is_empty() || secret.api_key == "$KEYCHAIN" {
            return None;
        }
        return Some(secret.api_key);
    }
    let t = blob.trim();
    if t.is_empty() || t == "$KEYCHAIN" {
        None
    } else {
        Some(t.to_string())
    }
}

pub fn save_secret(app_config_dir: &Path, slot: &str, value: &str) -> Result<(), String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("credential is empty".into());
    }
    reject_keychain(value)?;
    let blob = serde_json::to_string(&FileSecret {
        api_key: value.to_string(),
    })
    .map_err(|e| e.to_string())?;
    aa_secrets::save(slot, &blob, &fallback_path(app_config_dir, slot)).map_err(|e| e.to_string())
}

pub fn load_secret(app_config_dir: &Path, slot: &str) -> Result<Option<String>, String> {
    Ok(aa_secrets::load(slot, &fallback_path(app_config_dir, slot))
        .map_err(|e| e.to_string())?
        .and_then(|blob| unpack_llm(&blob)))
}

pub fn clear_secret(app_config_dir: &Path, slot: &str) -> Result<(), String> {
    aa_secrets::clear(slot, &fallback_path(app_config_dir, slot)).map_err(|e| e.to_string())
}

pub fn load_prefs(app_config_dir: impl AsRef<Path>) -> Prefs {
    let path = prefs_path(&app_config_dir);
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(p) = serde_json::from_str::<Prefs>(&text) {
            // Keep a saved model id, including an older catalog id. An empty
            // model stays empty so a custom endpoint is not rewritten to xAI.
            if !p.provider.trim().is_empty() {
                return p;
            }
        }
    }
    default_prefs()
}

fn default_prefs() -> Prefs {
    Prefs {
        provider: PROVIDER_XAI.into(),
        model_id: DEFAULT_MODEL_XAI.into(),
        bedrock_auth: None,
        aws_region: None,
        aws_profile: None,
        aws_endpoint_url: None,
        aws_bedrock_skip_auth: None,
        aws_bedrock_force_http1: None,
        base_url: None,
        api_family: None,
        context_window: None,
        tool_check: None,
        tool_check_message: None,
        recent_models: Vec::new(),
        model_windows: BTreeMap::new(),
    }
}

fn save_prefs(app_config_dir: &Path, prefs: &Prefs) -> Result<(), String> {
    fs::create_dir_all(app_config_dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(prefs).map_err(|e| e.to_string())?;
    if text.contains("$KEYCHAIN") {
        return Err("do not store $KEYCHAIN".into());
    }
    fs::write(prefs_path(app_config_dir), text + "\n").map_err(|e| e.to_string())
}

/// A local or custom endpoint is an `http` or `https` URL. Loopback and LAN
/// hosts are allowed: a writer's own model server is the point.
fn check_endpoint_url(raw: &str) -> Result<(), String> {
    let lower = raw.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
        .ok_or_else(|| "The endpoint URL must start with http:// or https://.".to_string())?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || host.contains(char::is_whitespace) || raw.contains('\0') {
        return Err("The endpoint URL needs a host, such as http://localhost:11434.".into());
    }
    Ok(())
}

fn normalize_provider(raw: &str) -> Result<String, String> {
    let p = raw.trim();
    if p.is_empty() {
        return Err("provider is empty".into());
    }
    reject_keychain(p)?;
    if p.contains('/') || p.contains('\\') || p.contains('\0') || p.contains("..") {
        return Err("invalid provider id".into());
    }
    Ok(p.to_string())
}

/// Save `config` and make it the default provider. A provider saved before
/// keeps its other fields; a new one starts from the current default.
pub fn apply_config(app_config_dir: &Path, config: &ProviderConfig) -> Result<Prefs, String> {
    let provider = normalize_provider(&config.provider)?;
    let base = saved_entry(app_config_dir, &provider).unwrap_or_else(|| load_prefs(app_config_dir));
    let prefs = merge_config(app_config_dir, base, &provider, config)?;
    save_prefs(app_config_dir, &prefs)?;
    upsert_saved(app_config_dir, &prefs)?;
    Ok(prefs)
}

/// Save `config` as a provider without changing the default. Saving the
/// default provider this way updates the default too.
pub fn save_provider(app_config_dir: &Path, config: &ProviderConfig) -> Result<Prefs, String> {
    let provider = normalize_provider(&config.provider)?;
    if provider == load_prefs(app_config_dir).provider {
        return apply_config(app_config_dir, config);
    }
    let base = saved_entry(app_config_dir, &provider).unwrap_or_else(|| fresh_prefs(&provider));
    let prefs = merge_config(app_config_dir, base, &provider, config)?;
    upsert_saved(app_config_dir, &prefs)?;
    Ok(prefs)
}

fn fresh_prefs(provider: &str) -> Prefs {
    Prefs {
        provider: provider.to_string(),
        model_id: default_model_for(provider).to_string(),
        ..default_prefs()
    }
}

fn merge_config(
    app_config_dir: &Path,
    mut prefs: Prefs,
    provider: &str,
    config: &ProviderConfig,
) -> Result<Prefs, String> {
    let provider = provider.to_string();
    prefs.provider = provider.clone();
    let model = config
        .model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_model_for(&provider));
    prefs.model_id = model.to_string();
    prefs.tool_check = None;
    prefs.tool_check_message = None;

    if let Some(key) = config.api_key.as_deref() {
        if let Some(refusal) = aa_agent::subscription_token_refusal(&provider, key) {
            return Err(refusal);
        }
    }

    if is_builtin(&provider) && provider != PROVIDER_BEDROCK {
        // A named provider talks to its vendor. A leftover custom URL or
        // request format would turn it back into a custom endpoint.
        prefs.base_url = None;
        prefs.api_family = None;
    }

    if provider == PROVIDER_BEDROCK {
        if let Some(mode) = config
            .bedrock_auth
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            prefs.bedrock_auth = Some(mode.to_string());
        }
        if prefs.bedrock_auth.is_none() {
            prefs.bedrock_auth = Some("profile".into());
        }
        if let Some(r) = config
            .aws_region
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            prefs.aws_region = Some(r.to_string());
        }
        if prefs.aws_region.is_none() {
            prefs.aws_region = Some("us-east-1".into());
        }
        if let Some(p) = config.aws_profile.as_deref() {
            let p = p.trim();
            prefs.aws_profile = if p.is_empty() {
                None
            } else {
                Some(p.to_string())
            };
        }
        if let Some(u) = config.aws_endpoint_url.as_deref() {
            let u = u.trim();
            reject_keychain(u)?;
            prefs.aws_endpoint_url = if u.is_empty() {
                None
            } else {
                Some(u.to_string())
            };
        }
        if let Some(v) = config.aws_bedrock_skip_auth {
            prefs.aws_bedrock_skip_auth = Some(v);
        }
        if let Some(v) = config.aws_bedrock_force_http1 {
            prefs.aws_bedrock_force_http1 = Some(v);
        }
        if let Some(id) = config
            .aws_access_key_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            save_secret(app_config_dir, "bedrock-access-key-id", id)?;
        }
        if let Some(sec) = config
            .aws_secret_access_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            save_secret(app_config_dir, "bedrock-secret-access-key", sec)?;
        }
        if let Some(tok) = config
            .aws_bearer_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            save_secret(app_config_dir, "bedrock-bearer", tok)?;
        }
    } else if !is_builtin(&provider) {
        let base = config
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or(prefs.base_url.as_deref());
        let base =
            base.ok_or_else(|| "A local or custom endpoint needs a base URL.".to_string())?;
        reject_keychain(base)?;
        check_endpoint_url(base)?;
        prefs.base_url = Some(base.to_string());
        let family = config
            .api_family
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("openai-completions");
        if !aa_agent::REQUEST_FORMATS.contains(&family) {
            return Err(format!(
                "unknown request format {family}; use {}",
                aa_agent::REQUEST_FORMATS.join(", ")
            ));
        }
        prefs.api_family = Some(family.to_string());
    }

    if let Some(window) = config.context_window {
        if window != 0 && !(1_024..=10_000_000).contains(&window) {
            return Err("the context window must be from 1,024 to 10,000,000 tokens".into());
        }
        prefs.context_window = (window != 0).then_some(window);
    }

    if let Some(key) = config
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if provider != PROVIDER_BEDROCK {
            save_secret(app_config_dir, &api_key_slot(&provider), key)?;
        }
    }

    Ok(prefs)
}

fn saved_path(app_config_dir: &Path) -> PathBuf {
    app_config_dir.join("llm-providers.json")
}

fn read_saved(app_config_dir: &Path) -> SavedProviders {
    fs::read_to_string(saved_path(app_config_dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn write_saved(app_config_dir: &Path, saved: &SavedProviders) -> Result<(), String> {
    fs::create_dir_all(app_config_dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(saved).map_err(|e| e.to_string())?;
    if text.contains("$KEYCHAIN") {
        return Err("do not store $KEYCHAIN".into());
    }
    fs::write(saved_path(app_config_dir), text + "\n").map_err(|e| e.to_string())
}

/// Every saved provider, the default first. The default comes from
/// `llm-settings.json`, so an install from before saved providers shows its
/// one provider with nothing to re-enter.
pub fn saved_providers(app_config_dir: &Path) -> Vec<Prefs> {
    let default = load_prefs(app_config_dir);
    let mut out = vec![default.clone()];
    for p in read_saved(app_config_dir).providers {
        if p.provider != default.provider && !out.iter().any(|q| q.provider == p.provider) {
            out.push(p);
        }
    }
    out
}

/// The saved prefs for `provider`, if it was saved.
pub fn saved_entry(app_config_dir: &Path, provider: &str) -> Option<Prefs> {
    saved_providers(app_config_dir)
        .into_iter()
        .find(|p| p.provider == provider)
}

fn upsert_saved(app_config_dir: &Path, prefs: &Prefs) -> Result<(), String> {
    let mut saved = read_saved(app_config_dir);
    saved.providers.retain(|p| p.provider != prefs.provider);
    saved.providers.push(prefs.clone());
    write_saved(app_config_dir, &saved)
}

/// Write one saved entry back, and the default file when it is the default.
fn store_entry(app_config_dir: &Path, prefs: &Prefs) -> Result<(), String> {
    if prefs.provider == load_prefs(app_config_dir).provider {
        save_prefs(app_config_dir, prefs)?;
    }
    upsert_saved(app_config_dir, prefs)
}

/// Make a saved provider the default for jobs and new sessions.
pub fn make_default(app_config_dir: &Path, provider: &str) -> Result<Prefs, String> {
    let current = load_prefs(app_config_dir);
    let entry = saved_entry(app_config_dir, provider)
        .ok_or_else(|| format!("{provider} is not a saved provider"))?;
    // Keep the old default in the list.
    upsert_saved(app_config_dir, &current)?;
    save_prefs(app_config_dir, &entry)?;
    upsert_saved(app_config_dir, &entry)?;
    Ok(entry)
}

/// The writer saved at least one provider here. Without one, [`load_prefs`]
/// answers with a built-in default nobody chose.
pub(crate) fn configured(app_config_dir: &Path) -> bool {
    prefs_path(app_config_dir).is_file() || !read_saved(app_config_dir).providers.is_empty()
}

/// Every credential stored for `provider`, whether or not it is saved.
pub(crate) fn stored_secrets(app_config_dir: &Path, provider: &str) -> Result<Vec<String>, String> {
    let slots = if provider == PROVIDER_BEDROCK {
        vec![
            "bedrock-access-key-id".to_string(),
            "bedrock-secret-access-key".to_string(),
            "bedrock-bearer".to_string(),
        ]
    } else {
        vec![api_key_slot(provider)]
    };
    let mut out = Vec::new();
    for slot in slots {
        out.extend(load_secret(app_config_dir, &slot)?);
    }
    Ok(out)
}

/// Save imported providers, already checked by `settings_file`, and make
/// `default` the default when it is given. Providers not named stay.
pub(crate) fn import_providers(
    app_config_dir: &Path,
    entries: &[Prefs],
    default: Option<&str>,
) -> Result<(), String> {
    let mut saved = read_saved(app_config_dir);
    if configured(app_config_dir) {
        let current = load_prefs(app_config_dir);
        saved.providers.retain(|p| p.provider != current.provider);
        saved.providers.push(current);
    }
    for entry in entries {
        saved.providers.retain(|p| p.provider != entry.provider);
        saved.providers.push(entry.clone());
    }
    let id = match default {
        Some(id) => id.to_string(),
        None => load_prefs(app_config_dir).provider,
    };
    let chosen = saved.providers.iter().find(|p| p.provider == id).cloned();
    write_saved(app_config_dir, &saved)?;
    match chosen {
        Some(prefs) => save_prefs(app_config_dir, &prefs),
        None => Ok(()),
    }
}

pub(crate) fn fresh(provider: &str) -> Prefs {
    fresh_prefs(provider)
}

pub(crate) fn check_provider_id(raw: &str) -> Result<String, String> {
    normalize_provider(raw)
}

fn clear_secrets_for(app_config_dir: &Path, prefs: &Prefs) -> Result<(), String> {
    if prefs.provider == PROVIDER_BEDROCK {
        clear_secret(app_config_dir, "bedrock-access-key-id")?;
        clear_secret(app_config_dir, "bedrock-secret-access-key")?;
        clear_secret(app_config_dir, "bedrock-bearer")?;
    } else {
        clear_secret(app_config_dir, &api_key_slot(&prefs.provider))?;
    }
    Ok(())
}

/// Remove a saved provider and its keychain entries. The default cannot be
/// removed; make another provider the default first.
pub fn remove_provider(app_config_dir: &Path, provider: &str) -> Result<(), String> {
    if provider == load_prefs(app_config_dir).provider {
        return Err("Make another provider the default before removing this one.".into());
    }
    let mut saved = read_saved(app_config_dir);
    let Some(entry) = saved
        .providers
        .iter()
        .find(|p| p.provider == provider)
        .cloned()
    else {
        return Err(format!("{provider} is not a saved provider"));
    };
    saved.providers.retain(|p| p.provider != provider);
    write_saved(app_config_dir, &saved)?;
    clear_secrets_for(app_config_dir, &entry)
}

/// The override for `model` on this provider, if the writer set one.
pub fn window_override(prefs: &Prefs, model: &str) -> Option<u64> {
    if model == prefs.model_id {
        prefs
            .context_window
            .or_else(|| prefs.model_windows.get(model).copied())
    } else {
        prefs.model_windows.get(model).copied()
    }
}

/// Set or clear (`None` or 0) the window override for one provider and model.
pub fn set_window(
    app_config_dir: &Path,
    provider: &str,
    model: &str,
    window: Option<u64>,
) -> Result<Prefs, String> {
    let window = window.filter(|n| *n != 0);
    if let Some(n) = window {
        if !(1_024..=10_000_000).contains(&n) {
            return Err("the context window must be from 1,024 to 10,000,000 tokens".into());
        }
    }
    let model = model.trim();
    if model.is_empty() || model.len() > 200 {
        return Err("model id is empty or too long".into());
    }
    let mut prefs = saved_entry(app_config_dir, provider)
        .ok_or_else(|| format!("{provider} is not a saved provider"))?;
    if model == prefs.model_id {
        prefs.context_window = window;
        prefs.model_windows.remove(model);
    } else {
        match window {
            Some(n) => {
                prefs.model_windows.insert(model.to_string(), n);
            }
            None => {
                prefs.model_windows.remove(model);
            }
        }
    }
    store_entry(app_config_dir, &prefs)?;
    Ok(prefs)
}

/// Remember a model id used with a provider, newest first.
pub fn note_model(app_config_dir: &Path, provider: &str, model: &str) -> Result<(), String> {
    let model = model.trim();
    let Some(mut prefs) = saved_entry(app_config_dir, provider) else {
        return Ok(());
    };
    if model.is_empty() || prefs.recent_models.first().is_some_and(|m| m == model) {
        return Ok(());
    }
    prefs.recent_models.retain(|m| m != model);
    prefs.recent_models.insert(0, model.to_string());
    prefs.recent_models.truncate(RECENT_MODELS);
    store_entry(app_config_dir, &prefs)
}

/// Prefs for a session's choice: that saved provider with the session's
/// model id. `None` is the default provider. A provider that is not saved
/// is refused.
pub fn prefs_for_session(
    app_config_dir: &Path,
    model: Option<&aa_ipc::StoryModel>,
) -> Result<Prefs, String> {
    let Some(m) = model else {
        return Ok(load_prefs(app_config_dir));
    };
    let mut prefs = saved_entry(app_config_dir, &m.provider).ok_or_else(|| {
        format!(
            "{} is not a saved provider. Add it in Settings → LLM or pick another model.",
            m.provider
        )
    })?;
    let window = window_override(&prefs, &m.model_id);
    prefs.model_id = m.model_id.clone();
    prefs.context_window = window;
    Ok(prefs)
}

pub fn bedrock_ready(app_config_dir: &Path, prefs: &Prefs) -> Result<bool, String> {
    if prefs.aws_bedrock_skip_auth == Some(true) {
        return Ok(true);
    }
    match prefs.bedrock_auth.as_deref().unwrap_or("profile") {
        "profile" => Ok(prefs
            .aws_profile
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_some()),
        "keys" => Ok(
            load_secret(app_config_dir, "bedrock-access-key-id")?.is_some()
                && load_secret(app_config_dir, "bedrock-secret-access-key")?.is_some(),
        ),
        "bearer" => Ok(load_secret(app_config_dir, "bedrock-bearer")?.is_some()),
        other => Err(format!("unknown Bedrock auth mode {other}")),
    }
}

/// True when the saved provider is a local or custom endpoint. A named id
/// saved with a request format is an older custom endpoint.
pub fn is_custom(prefs: &Prefs) -> bool {
    !is_builtin(&prefs.provider)
        || (prefs.provider != PROVIDER_BEDROCK
            && prefs
                .api_family
                .as_deref()
                .is_some_and(|f| !f.trim().is_empty()))
}

pub fn ready_for_jobs(app_config_dir: &Path, prefs: &Prefs) -> Result<bool, String> {
    if prefs.provider == PROVIDER_BEDROCK {
        bedrock_ready(app_config_dir, prefs)
    } else if is_custom(prefs) {
        // The key is optional for a local endpoint. The URL is not.
        Ok(prefs
            .base_url
            .as_deref()
            .is_some_and(|u| !u.trim().is_empty()))
    } else {
        Ok(load_secret(app_config_dir, &api_key_slot(&prefs.provider))?.is_some())
    }
}

pub fn status(app_config_dir: impl AsRef<Path>) -> Result<ProviderStatus, String> {
    let dir = app_config_dir.as_ref();
    let prefs = load_prefs(dir);
    status_of(dir, &prefs, true)
}

/// Every saved provider's status, the default first.
pub fn statuses(app_config_dir: &Path) -> Result<Vec<ProviderStatus>, String> {
    saved_providers(app_config_dir)
        .iter()
        .enumerate()
        .map(|(i, p)| status_of(app_config_dir, p, i == 0))
        .collect()
}

fn status_of(dir: &Path, prefs: &Prefs, is_default: bool) -> Result<ProviderStatus, String> {
    Ok(ProviderStatus {
        provider: prefs.provider.clone(),
        model_id: prefs.model_id.clone(),
        has_key: ready_for_jobs(dir, prefs)?,
        bedrock_auth: prefs.bedrock_auth.clone(),
        aws_region: prefs.aws_region.clone(),
        aws_profile: prefs.aws_profile.clone(),
        aws_endpoint_url: prefs.aws_endpoint_url.clone(),
        aws_bedrock_skip_auth: prefs.aws_bedrock_skip_auth,
        aws_bedrock_force_http1: prefs.aws_bedrock_force_http1,
        base_url: prefs.base_url.clone(),
        api_family: prefs.api_family.clone(),
        context_window: prefs.context_window,
        tool_check: prefs.tool_check.clone(),
        tool_check_message: prefs.tool_check_message.clone(),
        mcp_available: cfg!(not(target_os = "android")),
        is_default,
        recent_models: prefs.recent_models.clone(),
        model_windows: prefs.model_windows.clone(),
    })
}

/// Everything a Rig call needs, loaded in-process from app-data and the
/// keychain. Never sent to the webview.
pub fn runtime(app_config_dir: &Path, prefs: &Prefs) -> Result<aa_agent::ProviderRuntime, String> {
    let keys = runtime_api_keys(app_config_dir, prefs)?;
    let env = runtime_env(app_config_dir, prefs)?;
    Ok(aa_agent::ProviderRuntime {
        provider: prefs.provider.clone(),
        model_id: prefs.model_id.clone(),
        api_key: keys
            .get(&prefs.provider)
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        base_url: prefs.base_url.clone(),
        api_family: prefs.api_family.clone(),
        env,
    })
}

/// Record a tool-calling probe result for the saved provider.
pub fn save_tool_check(
    app_config_dir: &Path,
    outcome: &aa_agent::ProbeOutcome,
) -> Result<(), String> {
    let mut prefs = load_prefs(app_config_dir);
    let (check, message) = match outcome {
        aa_agent::ProbeOutcome::Called => ("called", None),
        aa_agent::ProbeOutcome::NoToolCall => ("no-tool-call", None),
        aa_agent::ProbeOutcome::Failed { message } => ("failed", Some(message.clone())),
    };
    prefs.tool_check = Some(check.to_string());
    prefs.tool_check_message = message;
    save_prefs(app_config_dir, &prefs)
}

pub fn runtime_api_keys(
    app_config_dir: &Path,
    prefs: &Prefs,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let mut out = serde_json::Map::new();
    if prefs.provider == PROVIDER_BEDROCK {
        return Ok(out);
    }
    if let Some(key) = load_secret(app_config_dir, &api_key_slot(&prefs.provider))? {
        out.insert(prefs.provider.clone(), serde_json::Value::String(key));
    }
    Ok(out)
}

pub fn runtime_env(
    app_config_dir: &Path,
    prefs: &Prefs,
) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    if prefs.provider != PROVIDER_BEDROCK {
        return Ok(out);
    }
    let region = prefs
        .aws_region
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("us-east-1");
    out.insert("AWS_REGION".into(), region.to_string());
    match prefs.bedrock_auth.as_deref().unwrap_or("profile") {
        "profile" => {
            if let Some(p) = prefs
                .aws_profile
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                out.insert("AWS_PROFILE".into(), p.to_string());
            }
        }
        "keys" => {
            if let Some(id) = load_secret(app_config_dir, "bedrock-access-key-id")? {
                out.insert("AWS_ACCESS_KEY_ID".into(), id);
            }
            if let Some(sec) = load_secret(app_config_dir, "bedrock-secret-access-key")? {
                out.insert("AWS_SECRET_ACCESS_KEY".into(), sec);
            }
        }
        "bearer" => {
            if let Some(tok) = load_secret(app_config_dir, "bedrock-bearer")? {
                out.insert("AWS_BEARER_TOKEN_BEDROCK".into(), tok);
            }
        }
        _ => {}
    }
    if let Some(u) = prefs
        .aws_endpoint_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.insert("AWS_ENDPOINT_URL_BEDROCK_RUNTIME".into(), u.to_string());
    }
    if prefs.aws_bedrock_skip_auth == Some(true) {
        out.insert("AWS_BEDROCK_SKIP_AUTH".into(), "1".into());
    }
    if prefs.aws_bedrock_force_http1 == Some(true) {
        out.insert("AWS_BEDROCK_FORCE_HTTP1".into(), "1".into());
    }
    for v in out.values() {
        if v == "$KEYCHAIN" {
            return Err("do not store $KEYCHAIN".into());
        }
    }
    Ok(out)
}

pub fn clear_current_secrets(app_config_dir: &Path) -> Result<(), String> {
    clear_secrets_for(app_config_dir, &load_prefs(app_config_dir))
}

/// Clear one saved provider's keychain entries.
pub fn clear_provider_secrets(app_config_dir: &Path, provider: &str) -> Result<(), String> {
    let prefs = saved_entry(app_config_dir, provider)
        .ok_or_else(|| format!("{provider} is not a saved provider"))?;
    clear_secrets_for(app_config_dir, &prefs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-llm-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn file_store_roundtrip_and_mode() {
        let dir = tmp();
        assert!(load_secret(&dir, "xai-api-key").unwrap().is_none());
        save_secret(&dir, "xai-api-key", "xai-test-key").unwrap();
        assert_eq!(
            load_secret(&dir, "xai-api-key").unwrap().as_deref(),
            Some("xai-test-key")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("xai-api-key.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        clear_secret(&dir, "xai-api-key").unwrap();
        assert!(load_secret(&dir, "xai-api-key").unwrap().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn debug_redacts_key() {
        let s = FileSecret {
            api_key: "xai-secret".into(),
        };
        let text = format!("{s:?}");
        assert!(!text.contains("xai-secret"), "{text}");
        assert!(text.contains("[redacted]"), "{text}");
    }

    #[test]
    fn default_model_for_uses_the_current_catalog() {
        assert_eq!(default_model_for(PROVIDER_XAI), "grok-4.7");
        assert_eq!(DEFAULT_MODEL_XAI, "grok-4.7");
        assert_eq!(
            default_model_for(PROVIDER_OPENROUTER),
            "anthropic/claude-sonnet-5"
        );
        assert_eq!(
            default_model_for(PROVIDER_BEDROCK),
            "us.anthropic.claude-sonnet-5"
        );
        assert_eq!(default_model_for("custom"), "");
    }

    #[test]
    fn saved_model_id_is_not_rewritten() {
        let dir = tmp();
        fs::write(
            prefs_path(&dir),
            "{\"provider\":\"xai\",\"modelId\":\"grok-4\"}\n",
        )
        .unwrap();
        let p = load_prefs(&dir);
        assert_eq!(p.provider, "xai");
        assert_eq!(p.model_id, "grok-4");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefs_default_and_roundtrip() {
        let dir = tmp();
        let p = load_prefs(&dir);
        assert_eq!(p.provider, "xai");
        assert_eq!(p.model_id, DEFAULT_MODEL_XAI);
        apply_config(
            &dir,
            &ProviderConfig {
                provider: "xai".into(),
                model_id: Some("grok-4".into()),
                ..ProviderConfig::default()
            },
        )
        .unwrap();
        let again = load_prefs(&dir);
        assert_eq!(again.model_id, "grok-4");
        let text = fs::read_to_string(prefs_path(&dir)).unwrap();
        assert!(!text.contains("$KEYCHAIN"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn runtime_keys_omit_missing() {
        let dir = tmp();
        let prefs = load_prefs(&dir);
        let map = runtime_api_keys(&dir, &prefs).unwrap();
        assert!(map.is_empty());
        save_secret(&dir, "xai-api-key", "k").unwrap();
        let map = runtime_api_keys(&dir, &prefs).unwrap();
        assert_eq!(map.get("xai").and_then(|v| v.as_str()), Some("k"));
        assert_ne!(map.get("xai").and_then(|v| v.as_str()), Some("$KEYCHAIN"));
        let err = save_secret(&dir, "xai-api-key", "$KEYCHAIN").unwrap_err();
        assert!(err.contains("$KEYCHAIN"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn android_save_does_not_write_plaintext_or_replica() {
        let dir = tmp();
        let replica = dir.join("universes").join("u1");
        fs::create_dir_all(&replica).unwrap();
        let fallback = replica.join("xai-api-key.json");
        let slot = format!("xai-api-key-llm-{}", std::process::id());
        aa_secrets::save_on(
            aa_secrets::Platform::Android,
            &slot,
            r#"{"apiKey":"k"}"#,
            &fallback,
        )
        .unwrap();
        assert!(!fallback.exists());
        assert!(load_secret(&replica, "xai-api-key").unwrap().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn openrouter_and_custom_models_json() {
        let dir = tmp();
        let prefs = apply_config(
            &dir,
            &ProviderConfig {
                provider: "openrouter".into(),
                model_id: Some("anthropic/claude-sonnet-4".into()),
                api_key: Some("or-secret".into()),
                ..ProviderConfig::default()
            },
        )
        .unwrap();
        assert_eq!(prefs.provider, "openrouter");
        assert!(ready_for_jobs(&dir, &prefs).unwrap());
        let keys = runtime_api_keys(&dir, &prefs).unwrap();
        assert_eq!(
            keys.get("openrouter").and_then(|v| v.as_str()),
            Some("or-secret")
        );
        let prefs_text = fs::read_to_string(dir.join("llm-settings.json")).unwrap();
        assert!(!prefs_text.contains("or-secret"));
        assert!(!prefs_text.contains("$KEYCHAIN"));
        assert!(!prefs_text.contains("\"apiKey\""));

        apply_config(
            &dir,
            &ProviderConfig {
                provider: "corp-proxy".into(),
                model_id: Some("local-model".into()),
                api_key: Some("proxy-key".into()),
                base_url: Some("https://llm.example.internal/v1".into()),
                api_family: Some("openai-completions".into()),
                ..ProviderConfig::default()
            },
        )
        .unwrap();
        let prefs_text = fs::read_to_string(dir.join("llm-settings.json")).unwrap();
        assert!(prefs_text.contains("https://llm.example.internal/v1"));
        assert!(prefs_text.contains("corp-proxy"));
        assert!(prefs_text.contains("local-model"));
        assert!(!prefs_text.contains("proxy-key"));
        assert!(!prefs_text.contains("\"apiKey\""));
        let _ = fs::remove_dir_all(&dir);
    }

    fn cfg(provider: &str) -> ProviderConfig {
        ProviderConfig {
            provider: provider.into(),
            ..ProviderConfig::default()
        }
    }

    #[test]
    fn named_providers_store_a_key_like_the_others() {
        for (provider, key) in [
            (PROVIDER_ANTHROPIC, "sk-ant-api03-secret"),
            (PROVIDER_OPENAI, "sk-proj-secret"),
            (PROVIDER_GEMINI, "AIzaSySecret"),
        ] {
            let dir = tmp();
            let prefs = apply_config(
                &dir,
                &ProviderConfig {
                    api_key: Some(key.into()),
                    ..cfg(provider)
                },
            )
            .unwrap();
            assert_eq!(prefs.model_id, default_model_for(provider), "{provider}");
            assert!(ready_for_jobs(&dir, &prefs).unwrap(), "{provider}");
            assert!(!is_custom(&prefs), "{provider}");
            let text = fs::read_to_string(prefs_path(&dir)).unwrap();
            assert!(!text.contains(key), "{provider}: {text}");
            let st = status(&dir).unwrap();
            assert!(st.has_key);
            assert!(!serde_json::to_string(&st).unwrap().contains(key));
            let rt = runtime(&dir, &prefs).unwrap();
            assert_eq!(rt.api_key.as_deref(), Some(key));
            assert_eq!(
                aa_agent::route(&rt).unwrap(),
                match provider {
                    PROVIDER_ANTHROPIC => aa_agent::Route::Anthropic,
                    PROVIDER_OPENAI => aa_agent::Route::OpenAi,
                    _ => aa_agent::Route::Gemini,
                }
            );
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_subscription_token_is_refused_before_it_is_stored() {
        let dir = tmp();
        let err = apply_config(
            &dir,
            &ProviderConfig {
                api_key: Some("sk-ant-oat01-subscription".into()),
                ..cfg(PROVIDER_ANTHROPIC)
            },
        )
        .unwrap_err();
        assert!(err.contains("Claude Code"), "{err}");
        assert!(load_secret(&dir, &api_key_slot(PROVIDER_ANTHROPIC))
            .unwrap()
            .is_none());
        assert!(!prefs_path(&dir).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_named_provider_drops_a_leftover_custom_url() {
        let dir = tmp();
        apply_config(
            &dir,
            &ProviderConfig {
                base_url: Some("http://127.0.0.1:8080/v1".into()),
                api_family: Some("openai-completions".into()),
                ..cfg("lab")
            },
        )
        .unwrap();
        let prefs = apply_config(&dir, &cfg(PROVIDER_OPENAI)).unwrap();
        assert!(prefs.base_url.is_none());
        assert!(prefs.api_family.is_none());
        assert!(!is_custom(&prefs));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_local_endpoint_runs_without_a_key() {
        let dir = tmp();
        let prefs = apply_config(
            &dir,
            &ProviderConfig {
                model_id: Some("qwen3".into()),
                base_url: Some("http://192.168.1.20:11434".into()),
                api_family: Some("ollama".into()),
                ..cfg("custom")
            },
        )
        .unwrap();
        assert!(is_custom(&prefs));
        assert!(ready_for_jobs(&dir, &prefs).unwrap());
        let rt = runtime(&dir, &prefs).unwrap();
        assert!(rt.api_key.is_none());
        assert_eq!(
            aa_agent::route(&rt).unwrap(),
            aa_agent::Route::Custom(aa_agent::Format::Ollama)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_request_format_saves_and_others_are_refused() {
        for format in aa_agent::REQUEST_FORMATS {
            let dir = tmp();
            let prefs = apply_config(
                &dir,
                &ProviderConfig {
                    base_url: Some("http://localhost:8080/v1".into()),
                    api_family: Some(format.into()),
                    ..cfg("custom")
                },
            )
            .unwrap();
            assert_eq!(prefs.api_family.as_deref(), Some(format));
            let _ = fs::remove_dir_all(&dir);
        }
        let dir = tmp();
        let err = apply_config(
            &dir,
            &ProviderConfig {
                base_url: Some("http://localhost:8080/v1".into()),
                api_family: Some("xml-rpc".into()),
                ..cfg("custom")
            },
        )
        .unwrap_err();
        assert!(err.contains("ollama"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_endpoint_url_must_be_http() {
        assert!(check_endpoint_url("http://localhost:11434").is_ok());
        assert!(check_endpoint_url("https://10.0.0.5/v1").is_ok());
        assert!(check_endpoint_url("ftp://host").is_err());
        assert!(check_endpoint_url("localhost:8080").is_err());
        assert!(check_endpoint_url("http:///v1").is_err());
    }

    #[test]
    fn older_custom_settings_load_unchanged() {
        let dir = tmp();
        fs::write(
            prefs_path(&dir),
            "{\"provider\":\"openai\",\"modelId\":\"local\",\"baseUrl\":\"http://127.0.0.1:8080/v1\",\"apiFamily\":\"openai-completions\"}\n",
        )
        .unwrap();
        save_secret(&dir, "openai-api-key", "local-key").unwrap();
        let prefs = load_prefs(&dir);
        assert!(is_custom(&prefs));
        let rt = runtime(&dir, &prefs).unwrap();
        assert_eq!(
            aa_agent::route(&rt).unwrap(),
            aa_agent::Route::Custom(aa_agent::Format::OpenAiCompletions)
        );
        assert_eq!(rt.api_key.as_deref(), Some("local-key"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tool_check_is_kept_until_the_next_save() {
        let dir = tmp();
        apply_config(
            &dir,
            &ProviderConfig {
                api_key: Some("xai-k".into()),
                ..cfg(PROVIDER_XAI)
            },
        )
        .unwrap();
        save_tool_check(&dir, &aa_agent::ProbeOutcome::NoToolCall).unwrap();
        assert_eq!(
            status(&dir).unwrap().tool_check.as_deref(),
            Some("no-tool-call")
        );
        apply_config(&dir, &cfg(PROVIDER_XAI)).unwrap();
        assert!(status(&dir).unwrap().tool_check.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bedrock_env_is_process_only() {
        let dir = tmp();
        let prefs = apply_config(
            &dir,
            &ProviderConfig {
                provider: PROVIDER_BEDROCK.into(),
                model_id: Some("us.anthropic.claude-sonnet-4-20250514-v1:0".into()),
                bedrock_auth: Some("keys".into()),
                aws_region: Some("us-west-2".into()),
                aws_access_key_id: Some("AKIAEXAMPLE".into()),
                aws_secret_access_key: Some("aws-secret".into()),
                aws_endpoint_url: Some("https://my.corp.proxy/bedrock".into()),
                aws_bedrock_force_http1: Some(true),
                ..ProviderConfig::default()
            },
        )
        .unwrap();
        assert!(ready_for_jobs(&dir, &prefs).unwrap());
        let keys = runtime_api_keys(&dir, &prefs).unwrap();
        assert!(keys.is_empty());
        let env = runtime_env(&dir, &prefs).unwrap();
        assert_eq!(env.get("AWS_REGION").map(String::as_str), Some("us-west-2"));
        assert_eq!(
            env.get("AWS_ACCESS_KEY_ID").map(String::as_str),
            Some("AKIAEXAMPLE")
        );
        assert_eq!(
            env.get("AWS_SECRET_ACCESS_KEY").map(String::as_str),
            Some("aws-secret")
        );
        assert_eq!(
            env.get("AWS_ENDPOINT_URL_BEDROCK_RUNTIME")
                .map(String::as_str),
            Some("https://my.corp.proxy/bedrock")
        );
        assert_eq!(
            env.get("AWS_BEDROCK_FORCE_HTTP1").map(String::as_str),
            Some("1")
        );
        let settings = fs::read_to_string(prefs_path(&dir)).unwrap();
        assert!(!settings.contains("aws-secret"));
        assert!(!settings.contains("AKIAEXAMPLE"));
        assert!(!settings.contains("$KEYCHAIN"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_keychain_token_everywhere() {
        let dir = tmp();
        let err = apply_config(
            &dir,
            &ProviderConfig {
                provider: "xai".into(),
                api_key: Some("$KEYCHAIN".into()),
                ..ProviderConfig::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("$KEYCHAIN"), "{err}");
        let err = apply_config(
            &dir,
            &ProviderConfig {
                provider: "custom".into(),
                base_url: Some("$KEYCHAIN".into()),
                ..ProviderConfig::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("$KEYCHAIN"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_install_from_before_saved_providers_lists_its_one_provider() {
        let dir = tmp();
        fs::write(
            dir.join("llm-settings.json"),
            r#"{"provider":"anthropic","modelId":"claude-sonnet-5-5","contextWindow":150000}"#,
        )
        .unwrap();
        let list = statuses(&dir).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].provider, "anthropic");
        assert!(list[0].is_default);
        assert_eq!(list[0].context_window, Some(150_000));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_a_second_provider_keeps_the_default_and_its_own_key() {
        let dir = tmp();
        apply_config(
            &dir,
            &ProviderConfig {
                api_key: Some("xai-one".into()),
                ..cfg(PROVIDER_XAI)
            },
        )
        .unwrap();
        save_provider(
            &dir,
            &ProviderConfig {
                api_key: Some("anthropic-two".into()),
                model_id: Some("claude-opus-5-5".into()),
                ..cfg(PROVIDER_ANTHROPIC)
            },
        )
        .unwrap();
        assert_eq!(
            load_prefs(&dir).provider,
            PROVIDER_XAI,
            "the default is unchanged"
        );
        let list = statuses(&dir).unwrap();
        assert_eq!(list.len(), 2);
        assert!(list[0].is_default && !list[1].is_default);
        assert!(list.iter().all(|s| s.has_key));
        let anthropic = saved_entry(&dir, PROVIDER_ANTHROPIC).unwrap();
        assert_eq!(anthropic.model_id, "claude-opus-5-5");
        let keys = runtime_api_keys(&dir, &anthropic).unwrap();
        assert_eq!(
            keys.get(PROVIDER_ANTHROPIC).and_then(|v| v.as_str()),
            Some("anthropic-two")
        );
        let saved = fs::read_to_string(dir.join("llm-providers.json")).unwrap();
        assert!(!saved.contains("anthropic-two") && !saved.contains("xai-one"));
        assert!(!saved.contains("\"apiKey\""));

        make_default(&dir, PROVIDER_ANTHROPIC).unwrap();
        assert_eq!(load_prefs(&dir).provider, PROVIDER_ANTHROPIC);
        assert_eq!(load_prefs(&dir).model_id, "claude-opus-5-5");
        let list = statuses(&dir).unwrap();
        assert_eq!(list[0].provider, PROVIDER_ANTHROPIC);
        assert!(list
            .iter()
            .any(|s| s.provider == PROVIDER_XAI && !s.is_default));

        assert!(
            remove_provider(&dir, PROVIDER_ANTHROPIC).is_err(),
            "not the default"
        );
        remove_provider(&dir, PROVIDER_XAI).unwrap();
        assert!(load_secret(&dir, &api_key_slot(PROVIDER_XAI))
            .unwrap()
            .is_none());
        assert_eq!(statuses(&dir).unwrap().len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn switching_the_default_back_restores_that_providers_fields() {
        let dir = tmp();
        apply_config(
            &dir,
            &ProviderConfig {
                model_id: Some("qwen3".into()),
                base_url: Some("http://127.0.0.1:11434".into()),
                api_family: Some("ollama".into()),
                ..cfg("lab")
            },
        )
        .unwrap();
        apply_config(&dir, &cfg(PROVIDER_OPENAI)).unwrap();
        let lab = apply_config(&dir, &cfg("lab")).unwrap();
        assert_eq!(lab.base_url.as_deref(), Some("http://127.0.0.1:11434"));
        assert_eq!(lab.model_id, default_model_for("lab"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn window_overrides_are_per_provider_and_model() {
        let dir = tmp();
        apply_config(&dir, &cfg(PROVIDER_XAI)).unwrap();
        set_window(&dir, PROVIDER_XAI, "grok-4.7", Some(100_000)).unwrap();
        set_window(&dir, PROVIDER_XAI, "grok-code-fast", Some(64_000)).unwrap();
        let p = load_prefs(&dir);
        assert_eq!(p.context_window, Some(100_000));
        assert_eq!(window_override(&p, "grok-code-fast"), Some(64_000));
        assert_eq!(window_override(&p, "grok-3"), None);
        assert!(set_window(&dir, PROVIDER_XAI, "grok-3", Some(10)).is_err());
        set_window(&dir, PROVIDER_XAI, "grok-code-fast", None).unwrap();
        assert_eq!(window_override(&load_prefs(&dir), "grok-code-fast"), None);
        assert!(set_window(&dir, "nobody", "m", Some(8_192)).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_uses_its_saved_provider_and_model_or_is_refused() {
        let dir = tmp();
        apply_config(&dir, &cfg(PROVIDER_XAI)).unwrap();
        save_provider(&dir, &cfg(PROVIDER_ANTHROPIC)).unwrap();
        set_window(&dir, PROVIDER_ANTHROPIC, "claude-haiku-5-5", Some(50_000)).unwrap();
        let m = aa_ipc::StoryModel {
            provider: PROVIDER_ANTHROPIC.into(),
            model_id: "claude-haiku-5-5".into(),
        };
        let p = prefs_for_session(&dir, Some(&m)).unwrap();
        assert_eq!(p.provider, PROVIDER_ANTHROPIC);
        assert_eq!(p.model_id, "claude-haiku-5-5");
        assert_eq!(p.context_window, Some(50_000));
        assert_eq!(
            prefs_for_session(&dir, None).unwrap().provider,
            PROVIDER_XAI
        );
        let missing = aa_ipc::StoryModel {
            provider: "openai".into(),
            model_id: "gpt-5".into(),
        };
        assert!(prefs_for_session(&dir, Some(&missing))
            .unwrap_err()
            .contains("not a saved provider"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_models_are_newest_first_and_capped() {
        let dir = tmp();
        apply_config(&dir, &cfg(PROVIDER_XAI)).unwrap();
        for i in 0..10 {
            note_model(&dir, PROVIDER_XAI, &format!("m{i}")).unwrap();
        }
        note_model(&dir, PROVIDER_XAI, "m3").unwrap();
        let p = load_prefs(&dir);
        assert_eq!(p.recent_models.first().map(String::as_str), Some("m3"));
        assert_eq!(p.recent_models.len(), RECENT_MODELS);
        assert_eq!(p.recent_models.iter().filter(|m| *m == "m3").count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
