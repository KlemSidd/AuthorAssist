//! `books/<slug>/work.json`: form, level labels, node roles, and release data.
//!
//! A missing file is a novel with today's labels. Every struct keeps keys this
//! build does not know, so a newer build's fields survive a save.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const WORK_SCHEMA_VERSION: u32 = 1;
/// Labels are writer data. They are capped so a label cannot grow a prompt.
pub const WORK_LABEL_MAX: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum WorkForm {
    #[default]
    Novel,
    Novella,
    Novelette,
    ShortStory,
    Flash,
    Serial,
    Collection,
    Custom,
}

impl WorkForm {
    pub const ALL: [WorkForm; 8] = [
        WorkForm::Novel,
        WorkForm::Novella,
        WorkForm::Novelette,
        WorkForm::ShortStory,
        WorkForm::Flash,
        WorkForm::Serial,
        WorkForm::Collection,
        WorkForm::Custom,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            WorkForm::Novel => "novel",
            WorkForm::Novella => "novella",
            WorkForm::Novelette => "novelette",
            WorkForm::ShortStory => "short-story",
            WorkForm::Flash => "flash",
            WorkForm::Serial => "serial",
            WorkForm::Collection => "collection",
            WorkForm::Custom => "custom",
        }
    }

    pub fn parse(text: &str) -> Option<WorkForm> {
        WorkForm::ALL.into_iter().find(|f| f.as_str() == text)
    }
}

/// How a `collection` is built. Absent means written as one, unless
/// `members` is not empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum CollectionKind {
    WrittenAsOne,
    Compiled,
}

/// One of the five fixed structural slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum WorkLevelKind {
    /// FOLDER under the Novel root.
    Group,
    /// H1 file: title page or partition.
    Title,
    /// H2: the numbered unit.
    Unit,
    /// H3: the story-time slot.
    Scene,
    /// H4.
    Section,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct WorkLevel {
    pub label: String,
    #[serde(rename = "use")]
    pub use_: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbered: Option<bool>,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl WorkLevel {
    pub fn new(label: &str, use_: bool) -> Self {
        WorkLevel {
            label: label.to_string(),
            use_,
            numbered: None,
            extra: serde_json::Map::new(),
        }
    }

    pub fn numbered(mut self) -> Self {
        self.numbered = Some(true);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct WorkLevels {
    pub group: WorkLevel,
    pub title: WorkLevel,
    pub unit: WorkLevel,
    pub scene: WorkLevel,
    pub section: WorkLevel,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl WorkLevels {
    pub fn get(&self, kind: WorkLevelKind) -> &WorkLevel {
        match kind {
            WorkLevelKind::Group => &self.group,
            WorkLevelKind::Title => &self.title,
            WorkLevelKind::Unit => &self.unit,
            WorkLevelKind::Scene => &self.scene,
            WorkLevelKind::Section => &self.section,
        }
    }

    pub fn get_mut(&mut self, kind: WorkLevelKind) -> &mut WorkLevel {
        match kind {
            WorkLevelKind::Group => &mut self.group,
            WorkLevelKind::Title => &mut self.title,
            WorkLevelKind::Unit => &mut self.unit,
            WorkLevelKind::Scene => &mut self.scene,
            WorkLevelKind::Section => &mut self.section,
        }
    }
}

/// How a serial omnibus (finished book) orders its episodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum OmnibusOrder {
    /// Release order: the default (design § Export by form).
    #[default]
    Release,
    /// Outline (story) order.
    Story,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum LengthScheme {
    /// Nebula bands with flash under 1,000 words (FDD11).
    #[default]
    Sfwa,
    /// Same bands, flash under 1,000 words.
    #[serde(rename = "flash-1000")]
    Flash1000,
    /// Same bands, flash under 1,500 words.
    #[serde(rename = "flash-1500")]
    Flash1500,
    /// No category label.
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum LengthCategory {
    Flash,
    ShortStory,
    Novelette,
    Novella,
    Novel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum NodeRole {
    FrontMatter,
    BackMatter,
    Recap,
    AuthorNote,
    Story,
    /// A Snowflake plan note (outside the Novel root).
    Plan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum ReleaseState {
    #[default]
    Draft,
    Scheduled,
    Published,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseLink {
    pub label: String,
    pub url: String,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Release record of one `unit` (episode). Times are RFC 3339 UTC.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    #[serde(default)]
    pub state: ReleaseState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    /// `sha256:<hex>` of the body when marked published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<ReleaseLink>>,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Work-level release position across works.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct Publication {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Per-handle metadata. Keys of `WorkMeta.nodes` are item handles.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct NodeMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<NodeRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_words: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Release>,
    /// Episode handles a `recap` document summarizes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recap_of: Option<Vec<String>>,
    /// Plan step id a `plan` note belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_step: Option<String>,
    /// Scene-list row id this item was built from or linked to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_row: Option<String>,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl NodeMeta {
    /// Nothing worth keeping on disk.
    pub fn is_empty(&self) -> bool {
        self.role.is_none()
            && self.target_words.is_none()
            && self.release.is_none()
            && self.recap_of.is_none()
            && self.plan_step.is_none()
            && self.plan_row.is_none()
            && self.extra.is_empty()
    }
}

/// One member of a compiled collection. No per-story byline (FDD10).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct WorkMember {
    pub book_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_override: Option<String>,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct WorkMeta {
    pub schema_version: u32,
    pub form: WorkForm,
    pub levels: WorkLevels,
    #[serde(default)]
    pub length_scheme: LengthScheme,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_words: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publication: Option<Publication>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_kind: Option<CollectionKind>,
    /// Serial omnibus order in the finished book. Absent means release order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omnibus_order: Option<OmnibusOrder>,
    #[serde(default)]
    pub nodes: BTreeMap<String, NodeMeta>,
    #[serde(default)]
    pub members: Vec<WorkMember>,
    /// The Snowflake plan (`docs/snowflake-design.md`). Absent means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<crate::PlanMeta>,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl WorkMeta {
    /// A compiled collection lists members and holds no prose of its own.
    pub fn is_compiled(&self) -> bool {
        self.form == WorkForm::Collection
            && (self.collection_kind == Some(CollectionKind::Compiled) || !self.members.is_empty())
    }

    pub fn role(&self, handle: &str) -> Option<NodeRole> {
        self.nodes.get(handle).and_then(|n| n.role)
    }

    pub fn release(&self, handle: &str) -> Option<&Release> {
        self.nodes.get(handle).and_then(|n| n.release.as_ref())
    }
}

/// `work_get` reply: the record plus whether a file backs it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct WorkInfo {
    pub book_id: String,
    /// `false` means no `work.json`: a novel with today's labels.
    pub stored: bool,
    pub work: WorkMeta,
    /// `false` on Android, which shows labels read-only.
    #[serde(default = "yes")]
    pub editable: bool,
}

fn yes() -> bool {
    true
}

/// What New work offers. Each preset maps to a form and a seed outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum WorkPreset {
    #[default]
    Novel,
    Novella,
    Novelette,
    ShortStory,
    Flash,
    Serial,
    /// A collection written as one project, a folder per story.
    Collection,
    /// A collection that lists existing works and copies no text.
    CompiledCollection,
    Custom,
}

impl WorkPreset {
    pub fn form(self) -> WorkForm {
        match self {
            WorkPreset::Novel => WorkForm::Novel,
            WorkPreset::Novella => WorkForm::Novella,
            WorkPreset::Novelette => WorkForm::Novelette,
            WorkPreset::ShortStory => WorkForm::ShortStory,
            WorkPreset::Flash => WorkForm::Flash,
            WorkPreset::Serial => WorkForm::Serial,
            WorkPreset::Collection | WorkPreset::CompiledCollection => WorkForm::Collection,
            WorkPreset::Custom => WorkForm::Custom,
        }
    }

    pub fn collection_kind(self) -> Option<CollectionKind> {
        match self {
            WorkPreset::Collection => Some(CollectionKind::WrittenAsOne),
            WorkPreset::CompiledCollection => Some(CollectionKind::Compiled),
            _ => None,
        }
    }
}

/// "Published through": the published unit with the highest release position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PublishedThrough {
    pub handle: String,
    pub name: String,
    /// 1-based release number.
    pub number: u32,
}

/// Work summary for the status bar and the reading-order view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct WorkStatus {
    pub book_id: String,
    /// `false` when there is no `work.json`. The status bar then shows
    /// nothing new.
    pub stored: bool,
    pub form: WorkForm,
    /// Active documents under the Novel root, minus the title page and the
    /// front matter, back matter, recap, and author-note roles.
    pub counted_words: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_category: Option<LengthCategory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_words: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_through: Option<PublishedThrough>,
    pub levels: WorkLevels,
    /// Published episodes edited since Mark published (non-blocking warning).
    #[serde(default)]
    pub published_edits: Vec<PublishedEdit>,
}

/// Standard-manuscript contact details. Stored in app-data
/// (`contact-profile.json`), never in the universe or a remote (FDD7).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase", default)]
pub struct ContactProfile {
    pub legal_name: String,
    /// One line per address line.
    pub address: String,
    pub phone: String,
    pub email: String,
    /// The name on the title page. Empty means the legal name.
    pub byline: String,
    /// For the running header. Empty means the last word of the byline.
    pub surname: String,
    /// One word of the title for the running header.
    pub keyword: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum ManuscriptFormat {
    #[default]
    Docx,
    Odt,
}

/// Shunn modern (Times New Roman) or classic (Courier).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum ManuscriptVariant {
    #[default]
    Modern,
    Classic,
}

/// One work in standard manuscript format, written outside the replica.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ManuscriptSpec {
    pub book_id: String,
    #[serde(default)]
    pub format: ManuscriptFormat,
    #[serde(default)]
    pub variant: ManuscriptVariant,
    /// A centered END after the last line.
    #[serde(default)]
    pub end_mark: bool,
}

/// One release transition on a `unit` (episode). User IPC only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum ReleaseChange {
    /// Back to draft from scheduled.
    Draft,
    #[serde(rename_all = "camelCase")]
    Schedule { at: String },
    /// Stores the body hash so a later edit can warn (FDD8).
    #[serde(rename_all = "camelCase")]
    Publish {
        at: String,
        #[serde(default)]
        links: Vec<ReleaseLink>,
    },
    /// Published back to draft. Keeps the release index.
    Unpublish,
    /// Replace the links on a published episode.
    #[serde(rename_all = "camelCase")]
    Links { links: Vec<ReleaseLink> },
}

/// A published episode whose text changed after Mark published.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PublishedEdit {
    pub unit: String,
    pub name: String,
    /// The episode and every document under it.
    pub handles: Vec<String>,
}

/// One row of the Release panel, in release order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseRow {
    pub handle: String,
    pub name: String,
    /// 1-based release number.
    pub number: u32,
    /// 0-based position in the outline among units (story order).
    pub story_position: u32,
    pub release: Release,
    pub edited_since_publish: bool,
}

/// One work in the reading-order view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ReadingOrderRow {
    pub book_id: String,
    pub title: String,
    pub form: WorkForm,
    /// `books[].order`.
    pub story_order: u32,
    /// 1-based position by release order across works.
    pub release_position: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publication: Option<Publication>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_through: Option<PublishedThrough>,
}

/// A place a progression can apply from: a group, unit, or scene, resolved
/// to its first story-time slot. The picker writes `{bookId, sceneHandle}`
/// with this handle and never a `sceneOrder`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct StoryPoint {
    /// The outline item (group, unit, or scene document).
    pub node: String,
    /// Handle of the item's first story-time slot.
    pub scene_handle: String,
    pub level: WorkLevelKind,
    /// "Season One › Episode 3", using the work's labels.
    pub label: String,
    pub depth: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum InstallmentFormat {
    #[default]
    Md,
    Html,
    Txt,
    Docx,
}

/// Which episodes to write, by release number (1-based).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum InstallmentSelect {
    /// Inclusive release-number range.
    #[serde(rename_all = "camelCase")]
    Range { from: u32, to: u32 },
    /// Every episode in the scheduled state.
    Scheduled,
    /// Every episode after the last exported release number.
    #[serde(rename_all = "camelCase")]
    Since { after: u32 },
}

/// Per-installment export of a serial (FDD12, FDD13): one file per episode in
/// release order, generic and paste-ready, never into the replica.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct InstallmentSpec {
    pub book_id: String,
    #[serde(default)]
    pub format: InstallmentFormat,
    pub select: InstallmentSelect,
    /// "Episode 7: Title" by release number.
    #[serde(default)]
    pub numbered_titles: bool,
    /// The episode's recap document first.
    #[serde(default)]
    pub recap_first: bool,
    /// Author-note documents at the end.
    #[serde(default)]
    pub author_notes: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct InstallmentWritten {
    pub files: Vec<String>,
    /// Highest release number written, for "since the last export".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_number: Option<u32>,
}
