//! Export settings and Import settings (#678): what the settings window
//! shows. The file itself is `aa-engine`'s `settings_file`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The parts of a settings file the writer can take or leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SettingsSection {
    /// The writer's versions of the planning methods.
    Methods,
    /// Model providers and the default model.
    Models,
    /// S3 bucket, region, and prefix.
    Backup,
    /// Contact details for manuscripts.
    Contact,
}

/// What importing one item would do on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SettingsEffect {
    Add,
    Change,
    Same,
    /// Not imported. The detail says why.
    Skip,
}

/// What Export settings would put in the file now. No keys, ever.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SettingsFileSummary {
    /// Planning methods with a saved version, by name.
    pub methods: Vec<String>,
    /// Saved providers with their model, the default first.
    pub models: Vec<String>,
    /// The S3 bucket, empty when none is set.
    pub backup: String,
    /// Contact details are filled in. They go in only when ticked.
    pub has_contact: bool,
    /// What is left out of an item, such as a sign-in inside an address.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SettingsChange {
    pub section: SettingsSection,
    pub label: String,
    pub effect: SettingsEffect,
    pub detail: String,
}

/// What a settings file would do here. Nothing has changed yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SettingsFilePreview {
    /// Import refuses a file that no longer matches this.
    pub hash: String,
    pub exported_at: String,
    pub changes: Vec<SettingsChange>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SettingsImportResult {
    /// What was added or changed.
    pub applied: Vec<SettingsChange>,
    /// Providers, and S3, that still need a key on this device.
    pub need_keys: Vec<String>,
}
