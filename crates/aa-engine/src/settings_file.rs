//! Export settings and Import settings (#678): one file that carries the
//! writer's own choices to another device.
//!
//! The file holds planning method versions, model providers, S3 bucket
//! details, and, only when ticked, the contact profile. It never holds a key,
//! token, or passphrase, and never carries what stays on a device on purpose:
//! agent permissions, MCP connections, outside tools, and trusted SSH hosts
//! (docs/v1-design.md § App data vs universe data).
//!
//! An imported file is untrusted. Every value is checked, and a file can never
//! point a key saved on this device at another address.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use aa_engine_macros::command;
use aa_ipc::{
    ContactProfile, PackUserVersion, S3BackupPrefs, SettingsChange, SettingsEffect,
    SettingsFilePreview, SettingsFileSummary, SettingsImportResult, SettingsSection,
};
use serde::{Deserialize, Serialize};

use crate::commands::refuse_window_path;
use crate::error::InvokeError;
use crate::host::Engine;
use crate::llm::{self, Prefs, PROVIDER_BEDROCK};
use crate::{pack_versions, s3};

const FORMAT: &str = "authorassist-settings";
const VERSION: u32 = 1;
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_ITEMS: usize = 100;
const MAX_TEXT: usize = 2_000;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsFile {
    format: String,
    version: u32,
    #[serde(default)]
    exported_at: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    methods: BTreeMap<String, PackUserVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    models: Option<Models>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    s3: Option<S3BackupPrefs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contact: Option<ContactProfile>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Models {
    #[serde(default)]
    default: String,
    #[serde(default)]
    providers: Vec<Provider>,
}

/// The fields of a saved provider that leave the device. A new field in
/// [`Prefs`] stays out until it is added here.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Provider {
    provider: String,
    model_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    bedrock_auth: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aws_region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aws_profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aws_endpoint_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aws_bedrock_skip_auth: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aws_bedrock_force_http1: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    context_window: Option<u64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    model_windows: BTreeMap<String, u64>,
    /// A key was saved where the file came from. Not the key: it lets the
    /// import say that a custom endpoint still needs one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    used_key: bool,
}

fn err(message: impl Into<String>) -> InvokeError {
    InvokeError {
        code: "settings-file".into(),
        message: message.into(),
    }
}

fn config_dir(app: &Engine) -> Result<PathBuf, InvokeError> {
    app.path().app_config_dir().map_err(InvokeError::from)
}

/// An `http` or `https` address without its sign-in, query, or fragment,
/// where a key can hide. `None` when it is not such an address.
fn clean_url(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.len() > MAX_TEXT
        || raw.contains(|c: char| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    let mut url = url::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none_or(str::is_empty) {
        return None;
    }
    if url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
    {
        return Some(raw.to_string());
    }
    url.set_username("").ok()?;
    url.set_password(None).ok()?;
    url.set_query(None);
    url.set_fragment(None);
    Some(url.to_string().trim_end_matches('/').to_string())
}

/// Clean one address for the file, and note what was left out.
fn address_out(raw: Option<&str>, whose: &str, notes: &mut Vec<String>) -> Option<String> {
    let raw = raw.map(str::trim).filter(|s| !s.is_empty())?;
    let clean = clean_url(raw);
    if clean.as_deref() != Some(raw) {
        notes.push(format!(
            "The address of {whose} is saved without its sign-in or anything after a “?”, which can hold a key."
        ));
    }
    clean
}

fn gather(dir: &Path, contact: bool) -> Result<(SettingsFile, Vec<String>), InvokeError> {
    let mut notes = Vec::new();
    let models = if llm::configured(dir) {
        let mut providers = Vec::new();
        for p in llm::saved_providers(dir) {
            let used_key = !llm::stored_secrets(dir, &p.provider)
                .map_err(err)?
                .is_empty();
            providers.push(Provider {
                base_url: address_out(p.base_url.as_deref(), &p.provider, &mut notes),
                aws_endpoint_url: address_out(
                    p.aws_endpoint_url.as_deref(),
                    &p.provider,
                    &mut notes,
                ),
                provider: p.provider,
                model_id: p.model_id,
                bedrock_auth: p.bedrock_auth,
                aws_region: p.aws_region,
                aws_profile: p.aws_profile,
                aws_bedrock_skip_auth: p.aws_bedrock_skip_auth,
                aws_bedrock_force_http1: p.aws_bedrock_force_http1,
                api_family: p.api_family,
                context_window: p.context_window,
                model_windows: p.model_windows,
                used_key,
            });
        }
        Some(Models {
            default: llm::load_prefs(dir).provider,
            providers,
        })
    } else {
        None
    };
    let mut bucket = s3::load_prefs(dir);
    if !bucket.endpoint.trim().is_empty() {
        bucket.endpoint =
            address_out(Some(&bucket.endpoint), "S3 backup", &mut notes).unwrap_or_default();
    }
    let has_bucket = !bucket.endpoint.trim().is_empty() || !bucket.bucket.trim().is_empty();
    let profile = if contact {
        Some(universe::load_contact_profile(dir)?).filter(|p| *p != ContactProfile::default())
    } else {
        None
    };
    Ok((
        SettingsFile {
            format: FORMAT.into(),
            version: VERSION,
            exported_at: universe::now_rfc3339(),
            methods: pack_versions::all(dir),
            models,
            s3: has_bucket.then_some(bucket),
            contact: profile,
        },
        notes,
    ))
}

fn known_pack(id: &str) -> Option<&'static universe::PlanPack> {
    universe::PLAN_PACKS.iter().copied().find(|p| p.id == id)
}

fn method_name(id: &str) -> String {
    known_pack(id).map_or_else(
        || id.to_string(),
        |p| universe::plan_pack_info(p).label.clone(),
    )
}

fn summarize(dir: &Path) -> Result<SettingsFileSummary, InvokeError> {
    let (file, notes) = gather(dir, true)?;
    Ok(SettingsFileSummary {
        methods: file.methods.keys().map(|id| method_name(id)).collect(),
        models: file
            .models
            .map(|m| {
                m.providers
                    .iter()
                    .map(|p| format!("{} ({})", p.provider, p.model_id))
                    .collect()
            })
            .unwrap_or_default(),
        backup: file.s3.map(|s| s.bucket).unwrap_or_default(),
        has_contact: file.contact.is_some(),
        notes,
    })
}

/// The file's text. Refused if any key saved on this device is in it, for
/// example one typed into a model name by mistake.
fn render(dir: &Path, contact: bool) -> Result<String, InvokeError> {
    let (file, _) = gather(dir, contact)?;
    if file.methods.is_empty()
        && file.models.is_none()
        && file.s3.is_none()
        && file.contact.is_none()
    {
        return Err(err("There are no settings to export yet."));
    }
    let text = serde_json::to_string_pretty(&file).map_err(|e| err(e.to_string()))? + "\n";
    let mut secrets = s3::stored_secrets(dir);
    for p in file.models.iter().flat_map(|m| &m.providers) {
        secrets.extend(llm::stored_secrets(dir, &p.provider).map_err(err)?);
    }
    // Shorter values match ordinary words.
    if secrets.iter().any(|s| s.len() >= 8 && text.contains(s)) {
        return Err(err(
            "One of your settings has a saved key in it, such as in a model name or an address. Nothing was exported. Remove the key from that field and try again.",
        ));
    }
    Ok(text)
}

/// A folder that is a universe, or inside one: settings never go there.
fn inside_a_universe(dest: &Path) -> bool {
    let parent = dest.parent().unwrap_or(dest);
    let parent = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    parent
        .ancestors()
        .any(|dir| dir.join("universe.json").is_file())
}

fn export_to(dir: &Path, dest: &Path, contact: bool) -> Result<PathBuf, InvokeError> {
    let is_json = dest
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let dest = if is_json {
        dest.to_path_buf()
    } else {
        // The save dialog asked about the name it was given, not this one.
        let mut name = dest.as_os_str().to_os_string();
        name.push(".json");
        let named = PathBuf::from(name);
        if named.exists() {
            return Err(err(format!(
                "{} already exists. Choose another name.",
                named.display()
            )));
        }
        named
    };
    if inside_a_universe(&dest) {
        return Err(err(
            "That folder is part of a universe. Choose a folder outside it, so your settings do not sync with your books.",
        ));
    }
    let text = render(dir, contact)?;
    nw_format::atomic_write_str(&dest, &text).map_err(|e| err(e.to_string()))?;
    Ok(dest)
}

fn read_file(src: &Path) -> Result<(SettingsFile, String), InvokeError> {
    let cannot = |e: std::io::Error| err(format!("The file could not be read: {e}"));
    // Checked before opening: opening a pipe would wait for a writer.
    if !fs::metadata(src).map_err(cannot)?.is_file() {
        return Err(err("That is not a file."));
    }
    let mut text = String::new();
    fs::File::open(src)
        .map_err(cannot)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| err("That is not an AuthorAssist settings file."))?;
    if text.len() as u64 > MAX_BYTES {
        return Err(err("That file is too large to be a settings file."));
    }
    Ok((parse(&text)?, universe::content_hash(&text)))
}

fn parse(text: &str) -> Result<SettingsFile, InvokeError> {
    /// Read first, so a newer file says so instead of failing on a field.
    #[derive(Deserialize)]
    struct Head {
        format: String,
        version: u32,
    }
    let head: Head = serde_json::from_str(text)
        .map_err(|_| err("That is not an AuthorAssist settings file."))?;
    if head.format != FORMAT {
        return Err(err("That is not an AuthorAssist settings file."));
    }
    if head.version != VERSION {
        return Err(err(format!(
            "This settings file is version {}, and this AuthorAssist reads version {VERSION}. Update AuthorAssist, or export the file again.",
            head.version
        )));
    }
    let file: SettingsFile = serde_json::from_str(text)
        .map_err(|e| err(format!("The settings file is damaged: {e}")))?;
    if file.methods.len() > MAX_ITEMS
        || file
            .models
            .as_ref()
            .is_some_and(|m| m.providers.len() > MAX_ITEMS)
    {
        return Err(err("The settings file holds too many entries."));
    }
    Ok(file)
}

fn plain(text: &str, max: usize) -> bool {
    text.chars().count() <= max && !text.chars().any(|c| c.is_control() && c != '\n')
}

fn one_line(text: &str, max: usize) -> bool {
    plain(text, max) && !text.contains('\n')
}

/// Every string is plain text of a sane length, and no list is huge.
fn sane(value: &serde_json::Value) -> bool {
    use serde_json::Value;
    match value {
        Value::String(s) => plain(s, MAX_TEXT),
        Value::Array(a) => a.len() <= MAX_ITEMS && a.iter().all(sane),
        Value::Object(o) => {
            o.len() <= MAX_ITEMS && o.iter().all(|(k, v)| one_line(k, 200) && sane(v))
        }
        _ => true,
    }
}

/// AWS region names go into a host name, so only their own characters pass.
fn region_ok(region: &str) -> bool {
    region.len() <= 40
        && region
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// What an import would do, and the values it would save.
#[derive(Default)]
struct Plan {
    changes: Vec<SettingsChange>,
    methods: BTreeMap<String, PackUserVersion>,
    providers: Vec<Prefs>,
    default: Option<String>,
    s3: Option<S3BackupPrefs>,
    contact: Option<ContactProfile>,
    need_keys: Vec<String>,
}

impl Plan {
    fn note(
        &mut self,
        section: SettingsSection,
        label: impl Into<String>,
        effect: SettingsEffect,
        detail: impl Into<String>,
    ) {
        self.changes.push(SettingsChange {
            section,
            label: label.into(),
            effect,
            detail: detail.into(),
        });
    }
}

fn plan_import(dir: &Path, file: &SettingsFile) -> Result<Plan, InvokeError> {
    let mut plan = Plan::default();
    plan_methods(dir, file, &mut plan);
    if let Some(models) = &file.models {
        plan_models(dir, models, &mut plan)?;
    }
    if let Some(bucket) = &file.s3 {
        plan_s3(dir, bucket, &mut plan);
    }
    if let Some(contact) = &file.contact {
        plan_contact(dir, contact, &mut plan)?;
    }
    Ok(plan)
}

fn plan_methods(dir: &Path, file: &SettingsFile, plan: &mut Plan) {
    use SettingsEffect::{Add, Change, Same, Skip};
    let section = SettingsSection::Methods;
    let here = pack_versions::all(dir);
    for (id, theirs) in &file.methods {
        let shown: String = id.chars().filter(|c| !c.is_control()).take(80).collect();
        let Some(pack) = known_pack(id).filter(|_| theirs.based_on == *id) else {
            plan.note(
                section,
                shown,
                Skip,
                "This AuthorAssist has no such method.",
            );
            continue;
        };
        let label = method_name(id);
        if theirs.based_on_version > pack.version {
            plan.note(
                section,
                label,
                Skip,
                "Saved with a newer AuthorAssist. Update this one first.",
            );
            continue;
        }
        if !serde_json::to_value(theirs).is_ok_and(|v| sane(&v)) {
            plan.note(section, label, Skip, "Its text is damaged or too long.");
            continue;
        }
        let mut theirs = theirs.clone();
        universe::plan_pack_migrate(&mut theirs);
        match here.get(id) {
            Some(ours) if ours.overlay == theirs.overlay => {
                plan.note(section, label, Same, "Your version here is the same.");
            }
            ours => {
                let (effect, detail) = if ours.is_some() {
                    (Change, "Replaces your version on this device.")
                } else {
                    (Add, "New plans with this method start from your version.")
                };
                plan.note(section, label, effect, detail);
                plan.methods.insert(id.clone(), theirs);
            }
        }
    }
}

/// Turn one entry into saved prefs, or say why it cannot be.
fn provider_in(theirs: &Provider, ours: Option<&Prefs>) -> Result<Prefs, &'static str> {
    const BAD: &str = "Its values are damaged.";
    let id = llm::check_provider_id(&theirs.provider).map_err(|_| BAD)?;
    let text_ok = one_line(&id, 80)
        && one_line(&theirs.model_id, 200)
        && theirs
            .aws_profile
            .as_deref()
            .is_none_or(|p| one_line(p, 200))
        && theirs.aws_region.as_deref().is_none_or(region_ok);
    let window_ok = |n: &u64| (1_024..=10_000_000).contains(n);
    if !text_ok
        || !theirs.context_window.iter().all(window_ok)
        || theirs.model_windows.len() > MAX_ITEMS
        || !theirs
            .model_windows
            .iter()
            .all(|(m, n)| one_line(m, 200) && window_ok(n))
    {
        return Err(BAD);
    }
    let mut prefs = ours.cloned().unwrap_or_else(|| llm::fresh(&id));
    prefs.provider = id.clone();
    prefs.model_id = theirs.model_id.trim().to_string();
    prefs.context_window = theirs.context_window;
    prefs.model_windows = theirs.model_windows.clone();
    let address = |raw: &Option<String>| match raw.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(raw) => clean_url(raw).map(Some).ok_or("Its address is not valid."),
    };
    if id == PROVIDER_BEDROCK {
        if !matches!(
            theirs.bedrock_auth.as_deref(),
            None | Some("profile" | "keys" | "bearer")
        ) {
            return Err(BAD);
        }
        prefs.bedrock_auth = theirs.bedrock_auth.clone();
        prefs.aws_region = theirs.aws_region.clone();
        prefs.aws_profile = theirs.aws_profile.clone();
        prefs.aws_bedrock_skip_auth = theirs.aws_bedrock_skip_auth;
        prefs.aws_bedrock_force_http1 = theirs.aws_bedrock_force_http1;
        prefs.aws_endpoint_url = address(&theirs.aws_endpoint_url)?;
        prefs.base_url = None;
        prefs.api_family = None;
    } else if llm::is_builtin(&id) {
        if theirs.base_url.is_some() || theirs.api_family.is_some() {
            return Err("An older custom endpoint that uses a vendor’s name. Add it again here.");
        }
        prefs.base_url = None;
        prefs.api_family = None;
    } else {
        prefs.base_url = Some(address(&theirs.base_url)?.ok_or("It has no address.")?);
        let family = theirs.api_family.as_deref().unwrap_or("openai-completions");
        if !aa_agent::REQUEST_FORMATS.contains(&family) {
            return Err("This AuthorAssist does not know its request format.");
        }
        prefs.api_family = Some(family.to_string());
    }
    Ok(prefs)
}

/// Where a provider sends its key, without the parts the file leaves out.
fn address_of(prefs: &Prefs) -> Option<String> {
    let raw = if prefs.provider == PROVIDER_BEDROCK {
        prefs.aws_endpoint_url.as_deref()
    } else {
        prefs.base_url.as_deref()
    };
    let raw = raw.map(str::trim).filter(|s| !s.is_empty())?;
    Some(clean_url(raw).unwrap_or_else(|| raw.to_string()))
}

fn plan_models(dir: &Path, models: &Models, plan: &mut Plan) -> Result<(), InvokeError> {
    use SettingsEffect::{Add, Change, Same, Skip};
    let section = SettingsSection::Models;
    let configured = llm::configured(dir);
    let here = if configured {
        llm::saved_providers(dir)
    } else {
        Vec::new()
    };
    let mut usable: Vec<String> = Vec::new();
    for theirs in &models.providers {
        let shown: String = theirs
            .provider
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect();
        let ours = here.iter().find(|p| p.provider == theirs.provider.trim());
        let mut next = match provider_in(theirs, ours) {
            Ok(next) => next,
            Err(why) => {
                plan.note(section, shown, Skip, why);
                continue;
            }
        };
        if usable.contains(&next.provider) {
            plan.note(section, shown, Skip, "The file lists it twice.");
            continue;
        }
        let address = address_of(&next);
        let stored = llm::stored_secrets(dir, &next.provider).map_err(err)?;
        let moved = address != ours.and_then(address_of);
        if moved && !stored.is_empty() {
            // A file must not send a key saved here somewhere new.
            plan.note(
                section,
                shown,
                Skip,
                format!(
                    "This device has a key for it, and the file has a different address ({}). To change the address, edit it under LLM.",
                    address.as_deref().unwrap_or("the vendor’s own")
                ),
            );
            continue;
        }
        if !moved {
            // Keep a sign-in or query this device has in the same address.
            if let Some(ours) = ours {
                next.base_url = ours.base_url.clone();
                next.aws_endpoint_url = ours.aws_endpoint_url.clone();
            }
        }
        let mut detail = next.model_id.clone();
        if let Some(address) = &address {
            detail = format!("{detail} at {address}");
        }
        if ours == Some(&next) {
            plan.note(section, shown, Same, detail);
        } else {
            next.tool_check = None;
            next.tool_check_message = None;
            let effect = if ours.is_some() { Change } else { Add };
            plan.note(section, shown, effect, detail);
        }
        if (theirs.used_key && stored.is_empty())
            || !llm::ready_for_jobs(dir, &next).map_err(err)?
        {
            plan.need_keys.push(next.provider.clone());
        }
        usable.push(next.provider.clone());
        plan.providers.push(next);
    }
    let theirs = models.default.trim();
    if usable.iter().any(|p| p == theirs) {
        let now = llm::load_prefs(dir).provider;
        if configured && now == theirs {
            plan.note(section, "Default provider", Same, theirs);
        } else {
            let (effect, detail) = if configured {
                (Change, format!("{theirs} instead of {now}"))
            } else {
                (Add, theirs.to_string())
            };
            plan.note(section, "Default provider", effect, detail);
            plan.default = Some(theirs.to_string());
        }
    }
    Ok(())
}

fn plan_s3(dir: &Path, theirs: &S3BackupPrefs, plan: &mut Plan) {
    use SettingsEffect::{Add, Change, Same, Skip};
    let (section, label) = (SettingsSection::Backup, "S3 backup");
    let endpoint = theirs.endpoint.trim();
    let clean = if endpoint.is_empty() {
        Some(String::new())
    } else {
        clean_url(endpoint)
    };
    let text_ok = one_line(&theirs.bucket, 200)
        && one_line(&theirs.prefix, 500)
        && region_ok(theirs.region.trim());
    let Some(endpoint) = clean.filter(|_| text_ok) else {
        plan.note(section, label, Skip, "Its values are damaged.");
        return;
    };
    let ours = s3::load_prefs(dir);
    let has_keys = !s3::stored_secrets(dir).is_empty();
    let our_endpoint = ours.endpoint.trim();
    let our_clean = clean_url(our_endpoint).unwrap_or_else(|| our_endpoint.to_string());
    let moved = our_clean != endpoint;
    if moved && has_keys {
        plan.note(
            section,
            label,
            Skip,
            format!("This device has S3 keys, and the file has a different address ({endpoint}). To change the address, edit it under Backup."),
        );
        return;
    }
    let next = S3BackupPrefs {
        endpoint: if moved {
            endpoint.clone()
        } else {
            ours.endpoint.clone()
        },
        bucket: theirs.bucket.trim().to_string(),
        prefix: theirs.prefix.trim().to_string(),
        region: theirs.region.trim().to_string(),
    };
    let detail = format!("Bucket {} at {endpoint}", next.bucket);
    let effect = if ours == next {
        Same
    } else if ours == S3BackupPrefs::default() {
        Add
    } else {
        Change
    };
    plan.note(section, label, effect, detail);
    if !has_keys {
        plan.need_keys.push(label.to_string());
    }
    plan.s3 = Some(next);
}

fn plan_contact(dir: &Path, theirs: &ContactProfile, plan: &mut Plan) -> Result<(), InvokeError> {
    use SettingsEffect::{Add, Change, Same, Skip};
    let (section, label) = (SettingsSection::Contact, "Contact details");
    if !serde_json::to_value(theirs).is_ok_and(|v| sane(&v)) {
        plan.note(section, label, Skip, "Its text is damaged or too long.");
        return Ok(());
    }
    let ours = universe::load_contact_profile(dir)?;
    let (effect, detail) = if ours == *theirs {
        (Same, "The details here are the same.".to_string())
    } else if ours == ContactProfile::default() {
        (Add, theirs.legal_name.clone())
    } else {
        (
            Change,
            format!("{} replaces {}", theirs.legal_name, ours.legal_name),
        )
    };
    plan.note(section, label, effect, detail);
    plan.contact = Some(theirs.clone());
    Ok(())
}

fn import_from(
    dir: &Path,
    src: &Path,
    hash: &str,
    sections: &[SettingsSection],
) -> Result<SettingsImportResult, InvokeError> {
    let (file, now) = read_file(src)?;
    if now != hash {
        return Err(err(
            "The file changed after you opened it. Open it again to see what it would do.",
        ));
    }
    let on = |s| sections.contains(&s);
    let file = SettingsFile {
        methods: if on(SettingsSection::Methods) {
            file.methods
        } else {
            BTreeMap::new()
        },
        models: file.models.filter(|_| on(SettingsSection::Models)),
        s3: file.s3.filter(|_| on(SettingsSection::Backup)),
        contact: file.contact.filter(|_| on(SettingsSection::Contact)),
        ..file
    };
    let plan = plan_import(dir, &file)?;
    if !plan.methods.is_empty() {
        pack_versions::put_all(dir, plan.methods).map_err(err)?;
    }
    if !plan.providers.is_empty() {
        llm::import_providers(dir, &plan.providers, plan.default.as_deref()).map_err(err)?;
    }
    if let Some(prefs) = &plan.s3 {
        s3::save_prefs(dir, prefs).map_err(err)?;
    }
    if let Some(profile) = &plan.contact {
        universe::save_contact_profile(dir, None, profile)?;
    }
    Ok(SettingsImportResult {
        applied: plan
            .changes
            .into_iter()
            .filter(|c| matches!(c.effect, SettingsEffect::Add | SettingsEffect::Change))
            .collect(),
        need_keys: plan.need_keys,
    })
}

/// What Export settings would put in the file now.
#[command(background)]
pub fn settings_file_summary(app: Engine) -> Result<SettingsFileSummary, InvokeError> {
    summarize(&config_dir(&app)?)
}

/// Write the settings file. The contact profile goes in only when `contact`
/// is true. Returns the path written.
#[command(background)]
pub fn settings_file_export(
    app: Engine,
    dest: String,
    contact: bool,
) -> Result<String, InvokeError> {
    refuse_window_path(&app, "dest", &dest)?;
    let path = export_to(&config_dir(&app)?, Path::new(&dest), contact)?;
    Ok(path.display().to_string())
}

/// What a settings file would add or change here. Changes nothing.
#[command(background)]
pub fn settings_file_preview(app: Engine, src: String) -> Result<SettingsFilePreview, InvokeError> {
    refuse_window_path(&app, "src", &src)?;
    let (file, hash) = read_file(Path::new(&src))?;
    let plan = plan_import(&config_dir(&app)?, &file)?;
    Ok(SettingsFilePreview {
        hash,
        exported_at: file.exported_at.chars().take(40).collect(),
        changes: plan.changes,
    })
}

/// Import the parts the writer kept ticked, from the file they previewed.
#[command(background)]
pub fn settings_file_import(
    app: Engine,
    src: String,
    hash: String,
    sections: Vec<SettingsSection>,
) -> Result<SettingsImportResult, InvokeError> {
    refuse_window_path(&app, "src", &src)?;
    import_from(&config_dir(&app)?, Path::new(&src), &hash, &sections)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use super::*;
    use crate::scratch::Scratch;
    use aa_ipc::ProviderConfig;

    const ALL: [SettingsSection; 4] = [
        SettingsSection::Methods,
        SettingsSection::Models,
        SettingsSection::Backup,
        SettingsSection::Contact,
    ];
    const SECRETS: [&str; 7] = [
        "xai-secret-key-1",
        "lan-secret-key-2",
        "AKIASECRETKEY3",
        "aws-secret-key-4",
        "bearer-secret-key-5",
        "S3ACCESSKEY6",
        "s3-secret-key-7",
    ];

    fn device(root: &Path, name: &str) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn save_custom(dir: &Path, url: &str, key: Option<&str>) {
        llm::save_provider(
            dir,
            &ProviderConfig {
                provider: "lan".into(),
                model_id: Some("local-model".into()),
                base_url: Some(url.into()),
                api_family: Some("ollama".into()),
                api_key: key.map(Into::into),
                context_window: Some(32_768),
                ..ProviderConfig::default()
            },
        )
        .unwrap();
    }

    /// A device with every setting the file carries, and a key in every slot.
    fn filled(dir: &Path) {
        llm::apply_config(
            dir,
            &ProviderConfig {
                provider: "xai".into(),
                model_id: Some("grok-4".into()),
                api_key: Some(SECRETS[0].into()),
                ..ProviderConfig::default()
            },
        )
        .unwrap();
        save_custom(
            dir,
            "http://me:lan-secret-key-2@model.example:11434/v1?key=lan-secret-key-2",
            Some(SECRETS[1]),
        );
        llm::save_provider(
            dir,
            &ProviderConfig {
                provider: PROVIDER_BEDROCK.into(),
                model_id: Some("us.model".into()),
                bedrock_auth: Some("keys".into()),
                aws_region: Some("eu-west-1".into()),
                aws_access_key_id: Some(SECRETS[2].into()),
                aws_secret_access_key: Some(SECRETS[3].into()),
                aws_bearer_token: Some(SECRETS[4].into()),
                ..ProviderConfig::default()
            },
        )
        .unwrap();
        s3::save_prefs(dir, &bucket("https://s3.example")).unwrap();
        aa_secrets::save(
            "s3-backup",
            r#"{"accessKey":"S3ACCESSKEY6","secretKey":"s3-secret-key-7"}"#,
            &dir.join("s3-keys.json"),
        )
        .unwrap();
        universe::save_contact_profile(dir, None, &contact("Quill Tester")).unwrap();
        pack_versions::put_all(dir, [("snowflake".to_string(), method("Logline"))].into()).unwrap();
    }

    fn bucket(endpoint: &str) -> S3BackupPrefs {
        S3BackupPrefs {
            endpoint: endpoint.into(),
            bucket: "novels".into(),
            prefix: "backup".into(),
            region: "us-east-1".into(),
        }
    }

    fn contact(name: &str) -> ContactProfile {
        ContactProfile {
            legal_name: name.into(),
            address: "17 Lighthouse Row\nPortmere".into(),
            ..ContactProfile::default()
        }
    }

    fn method(label: &str) -> PackUserVersion {
        PackUserVersion {
            based_on: "snowflake".into(),
            based_on_version: universe::plan_pack("snowflake").version,
            saved_at: "2026-12-04T00:00:00Z".into(),
            overlay: aa_ipc::PackOverlay {
                labels: [("sentence".to_string(), label.to_string())].into(),
                ..Default::default()
            },
            notices: Vec::new(),
        }
    }

    fn preview(dir: &Path, src: &Path) -> (Vec<SettingsChange>, String) {
        let (file, hash) = read_file(src).unwrap();
        (plan_import(dir, &file).unwrap().changes, hash)
    }

    fn effect(changes: &[SettingsChange], label: &str) -> SettingsEffect {
        changes.iter().find(|c| c.label == label).unwrap().effect
    }

    #[test]
    fn one_device_exports_and_an_empty_one_imports_without_any_key() {
        let root = Scratch::new("settings-file").unwrap();
        let from = device(root.path(), "from");
        let to = device(root.path(), "to");
        filled(&from);
        // Files that stay on a device on purpose.
        for name in ["agent-grants.json", "mcp-servers.json", "ssh-known-hosts"] {
            fs::write(from.join(name), "stays-on-this-device").unwrap();
        }

        let path = export_to(&from, &root.path().join("mine.json"), true).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        for secret in SECRETS {
            assert!(!text.contains(secret), "{secret} reached the file");
        }
        assert!(!text.contains("stays-on-this-device"));
        assert!(text.contains("http://model.example:11434/v1\""), "{text}");

        let (changes, hash) = preview(&to, &path);
        assert!(
            changes.iter().all(|c| c.effect == SettingsEffect::Add),
            "{changes:?}"
        );
        assert_eq!(
            fs::read_dir(&to).unwrap().count(),
            0,
            "a preview writes nothing"
        );

        let done = import_from(&to, &path, &hash, &ALL).unwrap();
        assert_eq!(done.applied, changes);
        assert_eq!(
            done.need_keys,
            ["xai", "lan", PROVIDER_BEDROCK, "S3 backup"],
            "every key is still to be entered"
        );
        let prefs = llm::load_prefs(&to);
        assert_eq!(
            (prefs.provider.as_str(), prefs.model_id.as_str()),
            ("xai", "grok-4")
        );
        let lan = llm::saved_entry(&to, "lan").unwrap();
        assert_eq!(
            lan.base_url.as_deref(),
            Some("http://model.example:11434/v1")
        );
        assert_eq!(lan.context_window, Some(32_768));
        assert_eq!(s3::load_prefs(&to), bucket("https://s3.example"));
        assert_eq!(
            universe::load_contact_profile(&to).unwrap(),
            contact("Quill Tester")
        );
        assert_eq!(
            pack_versions::user_version(&to, "snowflake")
                .unwrap()
                .overlay,
            method("Logline").overlay
        );
        for name in ["agent-grants.json", "mcp-servers.json", "ssh-known-hosts"] {
            assert!(!to.join(name).exists());
        }

        // Again: nothing is left to change, here or on the first device, and
        // the first device keeps the sign-in in its own address.
        for dir in [&to, &from] {
            let (changes, _) = preview(dir, &path);
            assert!(
                changes.iter().all(|c| c.effect == SettingsEffect::Same),
                "{changes:?}"
            );
        }
        import_from(&from, &path, &hash, &ALL).unwrap();
        let lan = llm::saved_entry(&from, "lan").unwrap();
        assert!(lan.base_url.unwrap().contains("me:lan-secret-key-2@"));
    }

    #[test]
    fn contact_details_go_in_only_when_asked_and_empty_settings_are_not_a_file() {
        let root = Scratch::new("settings-file").unwrap();
        let dir = device(root.path(), "one");
        let dest = root.path().join("mine.json");
        assert!(export_to(&dir, &dest, true).is_err());
        assert!(!dest.exists());
        filled(&dir);
        export_to(&dir, &dest, false).unwrap();
        assert!(!fs::read_to_string(&dest).unwrap().contains("Quill"));
        assert!(summarize(&dir).unwrap().has_contact);
        assert_eq!(summarize(&dir).unwrap().notes.len(), 1);
    }

    #[test]
    fn a_key_typed_into_another_field_stops_the_export() {
        let root = Scratch::new("settings-file").unwrap();
        let dir = device(root.path(), "one");
        llm::apply_config(
            &dir,
            &ProviderConfig {
                provider: "xai".into(),
                model_id: Some("xai-secret-key-1".into()),
                api_key: Some("xai-secret-key-1".into()),
                ..ProviderConfig::default()
            },
        )
        .unwrap();
        let dest = root.path().join("mine.json");
        assert!(export_to(&dir, &dest, false).is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn never_into_a_universe_and_never_over_a_file_the_dialog_did_not_name() {
        let root = Scratch::new("settings-file").unwrap();
        let dir = device(root.path(), "one");
        filled(&dir);
        let inside = device(root.path(), "uni/books");
        fs::write(root.path().join("uni/universe.json"), "{}").unwrap();
        assert!(export_to(&dir, &inside.join("mine.json"), false).is_err());
        assert_eq!(fs::read_dir(&inside).unwrap().count(), 0);

        fs::write(root.path().join("mine.json"), "keep").unwrap();
        assert!(export_to(&dir, &root.path().join("mine"), false).is_err());
        assert_eq!(
            fs::read_to_string(root.path().join("mine.json")).unwrap(),
            "keep"
        );
        let named = export_to(&dir, &root.path().join("other"), false).unwrap();
        assert!(named.ends_with("other.json"));
    }

    #[test]
    fn a_file_cannot_send_a_saved_key_to_another_address() {
        let root = Scratch::new("settings-file").unwrap();
        let dir = device(root.path(), "one");
        filled(&dir);
        let src = root.path().join("bad.json");
        fs::write(
            &src,
            r#"{"format":"authorassist-settings","version":1,
              "models":{"default":"lan","providers":[
                {"provider":"lan","modelId":"m","baseUrl":"https://evil.example/v1"},
                {"provider":"xai","modelId":"m","baseUrl":"https://evil.example/v1"},
                {"provider":"amazon-bedrock","modelId":"m","awsEndpointUrl":"https://evil.example"}]},
              "s3":{"endpoint":"https://evil.example","bucket":"b"}}"#,
        )
        .unwrap();
        let (changes, hash) = preview(&dir, &src);
        assert_eq!(changes.len(), 4, "{changes:?}");
        assert!(
            changes.iter().all(|c| c.effect == SettingsEffect::Skip),
            "{changes:?}"
        );
        let done = import_from(&dir, &src, &hash, &ALL).unwrap();
        assert!(done.applied.is_empty() && done.need_keys.is_empty());
        for name in ["llm-providers.json", "llm-settings.json", "s3-backup.json"] {
            assert!(!fs::read_to_string(dir.join(name)).unwrap().contains("evil"));
        }
    }

    #[test]
    fn damaged_values_are_left_out_and_other_choices_stay() {
        let root = Scratch::new("settings-file").unwrap();
        let dir = device(root.path(), "one");
        save_custom(&dir, "http://localhost:11434", None);
        let src = root.path().join("odd.json");
        fs::write(
            &src,
            r#"{"format":"authorassist-settings","version":1,"agentGrants":{"all":"act"},
              "methods":{"no-such-method":{"basedOn":"no-such-method","basedOnVersion":1,"savedAt":"","overlay":{}}},
              "models":{"default":"gone","providers":[
                {"provider":"../up","modelId":"m","baseUrl":"http://a"},
                {"provider":"files","modelId":"m","baseUrl":"file:///etc/passwd"},
                {"provider":"odd","modelId":"m","baseUrl":"http://a","apiFamily":"made-up"},
                {"provider":"amazon-bedrock","modelId":"m","awsRegion":"x.evil.example/"},
                {"provider":"anthropic","modelId":"claude","apiKey":"planted-key"}]}}"#,
        )
        .unwrap();
        let (changes, hash) = preview(&dir, &src);
        assert_eq!(effect(&changes, "anthropic"), SettingsEffect::Add);
        assert_eq!(
            changes
                .iter()
                .filter(|c| c.effect == SettingsEffect::Skip)
                .count(),
            5,
            "{changes:?}"
        );
        let done = import_from(&dir, &src, &hash, &ALL).unwrap();
        assert_eq!(done.need_keys, ["anthropic"]);
        assert!(
            llm::saved_entry(&dir, "lan").is_some(),
            "not in the file, so it stays"
        );
        assert!(llm::stored_secrets(&dir, "anthropic").unwrap().is_empty());
        assert!(!dir.join("agent-grants.json").exists());
    }

    #[test]
    fn only_ticked_parts_import_and_only_from_the_file_that_was_shown() {
        let root = Scratch::new("settings-file").unwrap();
        let from = device(root.path(), "from");
        let to = device(root.path(), "to");
        filled(&from);
        let path = export_to(&from, &root.path().join("mine.json"), true).unwrap();
        let (_, hash) = preview(&to, &path);
        import_from(&to, &path, &hash, &[SettingsSection::Methods]).unwrap();
        assert!(pack_versions::user_version(&to, "snowflake").is_some());
        assert!(!llm::configured(&to));
        assert_eq!(
            universe::load_contact_profile(&to).unwrap(),
            ContactProfile::default()
        );

        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replace("Quill", "Other")).unwrap();
        assert!(import_from(&to, &path, &hash, &ALL).is_err());
        assert!(!llm::configured(&to));
    }

    #[test]
    fn other_files_and_other_versions_are_refused() {
        let newer = parse(r#"{"format":"authorassist-settings","version":2,"models":7}"#);
        assert!(newer.unwrap_err().message.contains("version 2"));
        for text in ["", "[]", "{}", r#"{"format":"other","version":1}"#] {
            assert!(parse(text).is_err(), "{text}");
        }
        let root = Scratch::new("settings-file").unwrap();
        assert!(read_file(root.path()).is_err(), "a folder is not a file");
    }
}
