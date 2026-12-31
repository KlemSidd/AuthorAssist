#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable,
        clippy::indexing_slicing,
        clippy::get_unwrap,
    )
)]

//! Serde twins of `packages/schemas/*.json`.
//!
//! JSON uses camelCase. Unknown fields are preserved only where the schema
//! allows `additionalProperties` (universe, `books[]` entries, Compendium overlay).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

mod grants;
mod plan;
mod settings_file;
mod story;
mod work;
pub use grants::*;
pub use plan::*;
pub use settings_file::*;
pub use story::*;
pub use work::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ModelRef {
    pub provider: String,
    pub id: String,
}

/// Cross-device write lease at the replica root (`lease.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct Lease {
    pub schema_version: u32,
    pub device_id: String,
    pub name: String,
    /// RFC 3339 UTC. Empty or expired means no holder.
    pub until: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct LeaseStatus {
    pub ours: bool,
    pub name: String,
    pub until: String,
}

/// Open-universe payload for `universe_open` / `universe_create`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct UniverseDto {
    pub path: String,
    pub universe: Universe,
}

/// One row in app-data `recents.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct RecentDto {
    pub path: String,
    pub name: String,
    pub id: String,
    pub opened_at: String,
}

/// One book on a library shelf. Built from `universe.json`. `id` is not shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LibraryBookDto {
    pub id: String,
    pub title: String,
}

/// One shelf on the library bookcase.
/// `id` is the series id. `id` and `name` are empty on the unnamed shelf: every
/// book when the universe has no series, else the books no series lists.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LibraryShelfDto {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub books: Vec<LibraryBookDto>,
}

/// One universe as a bookcase. Built from `universe.json` only.
/// `id` opens the universe and is not shown. One entry per series.
/// Missing series metadata is one shelf in `books[]` order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LibraryCaseDto {
    pub name: String,
    pub id: String,
    pub opened_at: String,
    pub shelves: Vec<LibraryShelfDto>,
}

/// One shelf of books that already belong to the universe.
/// `book_ids` are `books[].id` values, in shelf order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SeriesRef {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub book_ids: Vec<String>,
    /// Keys this build does not know. Kept so a save does not drop them.
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct Universe {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    pub books: Vec<BookRef>,
    /// Shelves of existing books. Absent or empty means one shelf in `books[]` order.
    /// A book id belongs to the first shelf that lists it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<Vec<SeriesRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compendium_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compendium_folders: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<UniverseSettings>,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct BookRef {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub order: u32,
    pub path: String,
    /// Per-book keys this build does not know (the schema allows them). Kept
    /// so an older build never drops a newer build's fields on save.
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl BookRef {
    /// The work this one is a new version of (`books[].versionOf`,
    /// docs/snowflake-design.md SD9). Kept in the catch-all so an older
    /// build keeps it on save.
    pub fn version_of(&self) -> Option<&str> {
        self.extra
            .get("versionOf")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
    }

    pub fn set_version_of(&mut self, source: Option<&str>) {
        match source {
            Some(id) => {
                self.extra.insert(
                    "versionOf".into(),
                    serde_json::Value::String(id.to_string()),
                );
            }
            None => {
                self.extra.remove("versionOf");
            }
        }
    }
}

/// Reading-copy EPUB from `epub_export`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EpubExport {
    pub epub: String,
    pub warnings: Vec<String>,
}

/// Result of `book_create`.
pub type BookDto = BookRef;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ItemCreate {
    #[serde(default)]
    pub parent: Option<String>,
    pub item_type: String,
    pub class: String,
    #[serde(default)]
    pub layout: Option<String>,
    pub name: String,
    /// `H1` title page, `H2` chapter, `H3` scene. Omitted FILE seeds as `H3`.
    #[serde(default)]
    pub heading: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ItemSplit {
    pub book_id: String,
    pub handle: String,
    pub expected_hash: String,
    pub above: String,
    pub below: String,
    pub kind: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ItemSplitResult {
    pub item: ItemDto,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ItemDto {
    pub handle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub order: i32,
    pub item_type: String,
    pub class: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word_count: Option<u64>,
    /// First heading in the `.nwd` (`H1`–`H4`, or `H0` if none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
}

/// One title, act, chapter, or scene on the book board.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct BoardCard {
    pub handle: String,
    /// `title`, `act`, `chapter`, or `scene`.
    pub role: String,
    pub name: String,
    /// First synopsis line, otherwise the first short line. Blank for folders.
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    /// The work's word for this card's level ("Chapter", "Episode", ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Role from `work.json` (recap, author note, story, front or back matter).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_role: Option<NodeRole>,
    /// `%Story.hook:` note. Shown on the card, never exported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<String>,
    /// Words in this document (nwx meta), or the sum for a folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_words: Option<u64>,
    /// Number readers see, by release order, when the unit level is numbered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_state: Option<ReleaseState>,
    /// A published episode whose body changed since Mark published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_edit: Option<bool>,
}

/// A chapter slot and the scene cards inside it, in outline order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct BoardChapter {
    pub card: BoardCard,
    pub scenes: Vec<BoardCard>,
}

/// One vertical band. `act` is empty for a run of chapters on the novel root.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct BoardBand {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub act: Option<BoardCard>,
    pub chapters: Vec<BoardChapter>,
}

/// Act, chapter, and scene board for one book's novel root.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct BookBoard {
    pub novel_root: String,
    pub novel_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<BoardCard>,
    pub bands: Vec<BoardBand>,
    /// The work's form. `novel` when there is no `work.json`.
    #[serde(default)]
    pub form: WorkForm,
    /// A `work.json` backs this board. Without one the board shows exactly
    /// today's strings: no word badges, targets, or release chips.
    #[serde(default)]
    pub stored: bool,
    /// Level labels and use flags. Today's novel labels when there is no `work.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_labels: Option<WorkLevels>,
    /// Levels the outline uses or the work turns on, in slot order.
    #[serde(default)]
    pub levels_in_use: Vec<WorkLevelKind>,
    /// The unit level is unused: scene cards render as one flat strip.
    #[serde(default)]
    pub flat: bool,
}

/// One outline row in the universe Holdings project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct HoldingsItem {
    pub handle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub order: i32,
    pub item_type: String,
    pub class: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    /// First synopsis line, otherwise the first short line. Blank for folders.
    pub description: String,
}

/// Holdings outline. `present` is false until the first collection or Set aside.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct HoldingsTree {
    pub present: bool,
    pub items: Vec<HoldingsItem>,
}

/// A progression clock that will move when a scene leaves its book.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct FactRetarget {
    pub entry_name: String,
    pub fact: String,
    /// Scene the fact will attach to. Empty when the book has no scene left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_name: Option<String>,
}

/// Stub tree row for a FILE with an on-disk `.nwd`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DocStub {
    pub book_id: String,
    pub handle: String,
    pub name: String,
    pub rel: String,
}

/// Body text plus optimistic-concurrency hash (recovery headers stripped).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct NwdRead {
    pub rel: String,
    pub text: String,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct WriteAck {
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct InterchangePreview {
    pub title: Option<String>,
    pub chapters: Vec<InterchangeChapterPreview>,
    pub has_scenes: bool,
    /// What an import would not copy. `None` when it copies everything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<InterchangeLeftOut>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct InterchangeLeftOut {
    pub comments: u32,
    pub deletions: u32,
    pub pictures: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct InterchangeChapterPreview {
    pub name: String,
    pub words: u64,
    pub scenes: Vec<InterchangeScenePreview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub act: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct InterchangeScenePreview {
    pub name: String,
    pub words: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct InterchangeImportSpec {
    pub place: String,
    #[serde(default)]
    pub book_id: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub split_scenes: bool,
    #[serde(default)]
    pub comp_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct InterchangeImportResult {
    pub book_id: Option<String>,
    pub created: u32,
    pub rels: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct OrphanNwd {
    pub book_id: String,
    pub handle: String,
    pub rel: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct FsChanged {
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DiagMetrics {
    pub jobs: u64,
    pub job_ms: u64,
    pub apply_ok: u64,
    pub apply_fail: u64,
    pub sync_conflicts: u64,
    pub nwx_errors: u64,
    pub sidecar_restarts: u64,
    /// MCP server tool calls since process start. Missing in older snapshots is zero.
    #[serde(default)]
    pub mcp_calls: u64,
    /// MCP server tool calls that failed. Missing in older snapshots is zero.
    #[serde(default)]
    pub mcp_errors: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DiagSnapshot {
    pub lines: Vec<String>,
    pub metrics: DiagMetrics,
}

/// English dialect for the local spelling checker. Stored on the universe so Sync carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, TS)]
#[serde(rename_all = "lowercase")]
pub enum SpellDialect {
    #[default]
    American,
    British,
    Canadian,
    Australian,
    Indian,
}

/// One spelling underline. Offsets are UTF-16, the same units CodeMirror uses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SpellHit {
    pub from: u32,
    pub to: u32,
    pub word: String,
    pub suggestions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct UniverseSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generate_stub_notes: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_chats: Option<CommitChats>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<ModelRef>,
    /// Missing means on. The writer can turn underlines off without deleting their word list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_dialect: Option<SpellDialect>,
    /// Words this universe accepts on top of English and the Compendium.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_words: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, TS)]
#[serde(rename_all = "lowercase")]
pub enum CommitChats {
    None,
    #[default]
    Research,
    All,
}

fn default_true() -> bool {
    true
}

/// Default loopback port for `mcpServerHttp`. The listener still binds `127.0.0.1` only.
pub const MCP_HTTP_PORT_DEFAULT: u16 = 8756;

fn default_mcp_http_port() -> u16 {
    MCP_HTTP_PORT_DEFAULT
}

/// App-install policy in app-data `settings.flags.json` (not universe.json).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct FeatureFlags {
    #[serde(default = "default_true")]
    pub jobs_enabled: bool,
    #[serde(default = "default_true")]
    pub workshop_enabled: bool,
    #[serde(default = "default_true")]
    pub github_easy_button: bool,
    /// Desktop MCP server. Missing or `{}` stays off so existing installs do not listen.
    #[serde(default)]
    pub mcp_server: bool,
    /// Outside MCP tools for Workshop. Missing or `{}` stays off.
    #[serde(default)]
    pub mcp_client: bool,
    /// Loopback Streamable HTTP. Missing or `{}` stays off. The bind address is always `127.0.0.1`.
    #[serde(default)]
    pub mcp_server_http: bool,
    /// TCP port for the loopback listener. Ignored while `mcpServerHttp` is off.
    #[serde(default = "default_mcp_http_port")]
    pub mcp_http_port: u16,
    /// The Story chat workspace (design § Story chat). Missing means on.
    #[serde(default = "default_true")]
    pub story_chat_enabled: bool,
}

impl Default for FeatureFlags {
    fn default() -> Self {
        Self {
            jobs_enabled: true,
            workshop_enabled: true,
            github_easy_button: true,
            mcp_server: false,
            mcp_client: false,
            mcp_server_http: false,
            mcp_http_port: MCP_HTTP_PORT_DEFAULT,
            story_chat_enabled: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SceneSlot {
    pub scene_handle: String,
    pub scene_order: u32,
    pub heading_path: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct IndexTag {
    pub name: String,
    pub handle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct IndexDiagnostic {
    pub code: String,
    pub severity: String,
    pub message: String,
    pub handle: String,
    pub line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_col: Option<u32>,
}

/// Rebuildable cache at `.authorassist/index/<bookId>.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct BookIndex {
    pub schema_version: u32,
    pub book_id: String,
    pub book_order: u32,
    pub scenes: Vec<SceneSlot>,
    pub tags: Vec<IndexTag>,
    pub diagnostics: Vec<IndexDiagnostic>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct StoryTime {
    pub book_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub book_order: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_order: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_path: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct Progression {
    pub id: String,
    pub field: String,
    pub value: serde_json::Value,
    pub applies_from: StoryTime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applies_until: Option<StoryTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CompendiumRelation {
    pub id: String,
    pub kind: String,
    pub target_type: String,
    pub target_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CompendiumImage {
    /// Replica-relative path (`compendium/.../slug.png`). Never outside the jail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    /// Detailed visual brief for later AI image generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Overlay JSON for one Compendium entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CompendiumEntry {
    pub schema_version: u32,
    pub id: String,
    #[serde(rename = "type")]
    pub type_: String,
    pub name: String,
    pub slug: String,
    pub nwd: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_in_ai: Option<bool>,
    /// Portrait / reference still. `description` is the brief for a future
    /// image-generation job; not generated in v1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<CompendiumImage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<CompendiumRelation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub progressions: Vec<Progression>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Row from `compendium_list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CompendiumMeta {
    pub id: String,
    #[serde(rename = "type")]
    pub type_: String,
    pub name: String,
    pub slug: String,
    pub include_in_ai: bool,
    pub nwd: String,
}

/// Overlay plus companion `.nwd` body. Each file has its own
/// optimistic-concurrency hash: `hash` names the `.nwd` text and `entry_hash`
/// the overlay `.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CompendiumRead {
    pub entry: CompendiumEntry,
    pub nwd: String,
    pub hash: String,
    pub entry_hash: String,
}

/// Field values resolved at a story-time (`compendium_resolve`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CompendiumResolved {
    pub id: String,
    pub book_id: String,
    pub fields: serde_json::Map<String, serde_json::Value>,
}

/// One Compendium entry as of a story-time, for the scene chrome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CompendiumFact {
    pub id: String,
    #[serde(rename = "type")]
    pub type_: String,
    pub name: String,
    /// Covering progression, or the static fields when none cover this moment.
    pub line: String,
}

/// Book slot and the facts that apply while a scene is open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct StorySlice {
    pub book_title: String,
    /// 0-based index order when `known` is true. Omitted when the scene is not in the index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_order: Option<u32>,
    pub known: bool,
    pub facts: Vec<CompendiumFact>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum FindingSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum FindingCode {
    Contradiction,
    #[serde(rename = "missing-insert")]
    MissingInsert,
    #[serde(rename = "stale-reference")]
    StaleReference,
    #[serde(rename = "unknown-tag")]
    UnknownTag,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_col: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub severity: FindingSeverity,
    pub code: FindingCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<StoryTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compendium_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum JobName {
    Extract,
    Check,
    Workshop,
    #[serde(rename = "git-merge")]
    GitMerge,
    /// A patch queued by an outside MCP client. Not a Rig job.
    Mcp,
    /// The narrow recap-drafting job (FD4): one recap-role document.
    Recap,
    /// A story chat turn (design § Story chat). Not a `JobSpec`, so MCP
    /// `job_start` cannot run it. Names a pasted chat span and a chat's patch.
    StoryChat,
    /// Selection rewrite (design § Selection rewrite). Not a `JobSpec` and
    /// never a patch: names the span the writer applied in the editor.
    Rewrite,
    /// An in-app planning coach (docs/writing-methods.md WM1): names its
    /// patches and accepted plan text for every method. Not a `JobSpec`.
    /// `"snowflake"`, the name before 2026-12-04, still parses.
    #[serde(alias = "snowflake")]
    Plan,
}

/// Where an outside MCP client queued a patch. `connection_label` is the
/// name the writer gave the connection. `client_name` and `client_version`
/// are self-reported at initialize.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PatchOrigin {
    pub kind: PatchOriginKind,
    pub connection_id: String,
    pub connection_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PatchOriginKind {
    Mcp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PatchStatus {
    Pending,
    Accepted,
    Rejected,
    Conflict,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PatchKind {
    Compendium,
    Manuscript,
    Finding,
    /// Create, rename, move, split, delete, or trash a book, item, or holding.
    /// `files` stays empty. Accept runs [`StructureOp`].
    Structure,
}

/// One structure change. Accept runs the same universe function as the
/// matching command. The model does not supply project-file bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum StructureOp {
    BookCreate {
        title: String,
        slug: String,
        /// Series shelf and story-order place (Snowflake scenario B).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        place: Option<WorkPlace>,
    },
    BookDelete {
        book_id: String,
    },
    /// Add an empty series shelf.
    SeriesCreate {
        name: String,
    },
    SeriesRename {
        series_id: String,
        name: String,
    },
    /// Drop a shelf. Its books stay in the universe.
    SeriesRemove {
        series_id: String,
    },
    /// Put a book on a shelf at `index` among the books that shelf shows, or
    /// off every shelf when `series_id` is absent. Shelf order only; story
    /// order does not change.
    SeriesPlaceBook {
        book_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        series_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        index: Option<u32>,
    },
    ItemCreate {
        book_id: String,
        spec: ItemCreate,
    },
    ItemSplit {
        spec: ItemSplit,
    },
    ItemMove {
        book_id: String,
        handle: String,
        new_parent: String,
        new_order: i32,
    },
    ItemRename {
        book_id: String,
        handle: String,
        name: String,
    },
    ItemDelete {
        book_id: String,
        handle: String,
    },
    ItemEmptyTrash {
        book_id: String,
    },
    HoldingsCreateCollection {
        name: String,
    },
    HoldingsCreateSnippet {
        parent: String,
        name: String,
    },
    HoldingsSetAside {
        book_id: String,
        handle: String,
        collection: String,
    },
    HoldingsMoveToBook {
        source_book_id: String,
        handle: String,
        dest_book_id: String,
        parent: String,
    },
    HoldingsDelete {
        handle: String,
    },
    HoldingsEmptyTrash,
    HoldingsBookFromCollection {
        collection: String,
        title: String,
    },
    OrphanDelete {
        rel: String,
    },
    OrphanRestore {
        book_id: String,
        handle: String,
    },
    /// Copy a portrait beside the sheet. Accept runs `set_image`. The live
    /// command stays off the server.
    CompendiumSetImage {
        id: String,
        source: String,
    },
    /// Start a Snowflake plan (`plan_start`).
    PlanStart {
        spec: PlanStart,
    },
    /// Add a custom plan step and its note (`plan_add_step`).
    PlanAddStep {
        book_id: String,
        label: String,
    },
    /// Scene-list rows from the outline (`plan_import_outline`).
    PlanImportOutline {
        book_id: String,
    },
    /// Chapters and scenes from scene-list rows (`plan_build_outline`).
    PlanBuildOutline {
        book_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        row_ids: Option<Vec<String>>,
    },
    /// Move what a build created to Trash (`plan_unbuild`).
    PlanUnbuild {
        book_id: String,
        handles: Vec<String>,
    },
    /// Flash: the step 1 sentence as the piece's synopsis (`plan_flash_synopsis`).
    PlanFlashSynopsis {
        book_id: String,
    },
    /// Scenario C: a new version that reads its source (`plan_new_version`).
    PlanNewVersion {
        spec: PlanNewVersion,
    },
    /// Drop plan state and roles; notes, fields, and scenes stay (`plan_remove`).
    PlanRemove {
        book_id: String,
    },
    /// One plan-state change an agent asked for (SD12 Propose).
    PlanState {
        book_id: String,
        change: PlanStateChange,
    },
}

impl StructureOp {
    /// The work a Planning record acts on. `None` for every other op.
    pub fn plan_book(&self) -> Option<&str> {
        match self {
            StructureOp::PlanStart { spec } => Some(&spec.book_id),
            StructureOp::PlanNewVersion { spec } => Some(&spec.source_book_id),
            StructureOp::PlanAddStep { book_id, .. }
            | StructureOp::PlanImportOutline { book_id }
            | StructureOp::PlanBuildOutline { book_id, .. }
            | StructureOp::PlanUnbuild { book_id, .. }
            | StructureOp::PlanFlashSynopsis { book_id }
            | StructureOp::PlanRemove { book_id }
            | StructureOp::PlanState { book_id, .. } => Some(book_id),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PatchAuthor {
    Agent,
    User,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PatchFile {
    pub path: String,
    pub base_hash: String,
    pub proposed_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    pub new_file: bool,
    pub delete_file: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PatchRecord {
    pub schema_version: u32,
    pub id: String,
    pub created_at: String,
    pub job: JobName,
    pub status: PatchStatus,
    pub kind: PatchKind,
    pub files: Vec<PatchFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<PatchAuthor>,
    /// Required when `job` is `mcp`. Refused on every other job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<PatchOrigin>,
    /// Set when `kind` is `structure`. Empty for every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<StructureOp>,
}

/// One file from the merge view after hunk edits (`patch_apply`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedFile {
    pub path: String,
    pub text: String,
}

/// Result of applying every non-stale pending patch (`patch_apply_remaining`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ApplyRemainingReport {
    pub accepted: u32,
    pub skipped_stale: u32,
    pub ids: Vec<String>,
    pub paths: Vec<String>,
}

/// Current on-disk bytes for a patch file, for the merge view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PatchOriginal {
    pub path: String,
    pub text: String,
    pub hash: String,
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PatchPreview {
    pub record: PatchRecord,
    pub originals: Vec<PatchOriginal>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum SyncMode {
    Sync,
    GetLatest,
    SaveToRemote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum SyncChip {
    Off,
    Ahead,
    Behind,
    Conflict,
    Synced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum ConflictKind {
    Nwd,
    Json,
    Universe,
    Nwx,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ConflictedPath {
    pub path: String,
    pub kind: ConflictKind,
    pub ours: String,
    pub theirs: String,
    pub binary: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub chip: SyncChip,
    pub remote_url: Option<String>,
    pub last_snapshot: Option<String>,
    pub identity_needed: bool,
    pub dirty: bool,
    pub conflicts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease: Option<LeaseStatus>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub mode: SyncMode,
    pub committed: bool,
    pub snapshot: Option<String>,
    pub fetched: bool,
    pub pushed: bool,
    pub status: SyncStatus,
    pub conflicts: Vec<ConflictedPath>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ExtractInput {
    #[serde(rename = "type")]
    pub type_: ExtractKind,
    #[serde(default)]
    pub scene_path: Option<String>,
    #[serde(default)]
    pub transcript_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum ExtractKind {
    Extract,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum CheckKind {
    Check,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum CheckScope {
    Scene,
    Impact,
    /// Findings only: a recap against the episodes it retells (`recapOf`).
    Recap,
    /// Every slot in one episode or story.
    Installment,
    /// Findings only: a work's Snowflake plan notes against each other and
    /// the step 3 cast (docs/snowflake-design.md § Plan Check).
    Plan,
    /// Findings only, opt-in: a work's draft against its plan (linked scenes
    /// against their scene-list rows, quarters against the step 2 disasters).
    #[serde(rename = "plan-vs-draft")]
    PlanVsDraft,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CheckFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<CheckScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compendium_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CheckInput {
    #[serde(rename = "type")]
    pub type_: CheckKind,
    /// The document to check. `itemPath` is accepted as an alias: the item
    /// may be a scene, an episode, or a recap.
    #[serde(default, alias = "itemPath")]
    pub scene_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<CheckFilter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum WorkshopKind {
    Workshop,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopInput {
    #[serde(rename = "type")]
    pub type_: WorkshopKind,
    pub user_message: String,
}

/// LLM provider settings. Secrets are never serialized back in `ProviderStatus`.
#[derive(Clone, PartialEq, Serialize, Deserialize, Default, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Bedrock: `profile` | `keys` | `bearer`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bedrock_auth: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_access_key_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_secret_access_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_bearer_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_endpoint_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_bedrock_skip_auth: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_bedrock_force_http1: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// Request format of a local or custom endpoint: `openai-completions`
    /// (default), `openai-responses`, `anthropic-messages`, or `ollama`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_family: Option<String>,
    /// Context window override in tokens (story chat). 0 clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

impl std::fmt::Debug for ProviderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderConfig")
            .field("provider", &self.provider)
            .field("model_id", &self.model_id)
            .field("api_key", &self.api_key.as_ref().map(|_| "[redacted]"))
            .field("bedrock_auth", &self.bedrock_auth)
            .field("aws_region", &self.aws_region)
            .field("aws_profile", &self.aws_profile)
            .field(
                "aws_access_key_id",
                &self.aws_access_key_id.as_ref().map(|_| "[redacted]"),
            )
            .field(
                "aws_secret_access_key",
                &self.aws_secret_access_key.as_ref().map(|_| "[redacted]"),
            )
            .field(
                "aws_bearer_token",
                &self.aws_bearer_token.as_ref().map(|_| "[redacted]"),
            )
            .field("aws_endpoint_url", &self.aws_endpoint_url)
            .field("aws_bedrock_skip_auth", &self.aws_bedrock_skip_auth)
            .field("aws_bedrock_force_http1", &self.aws_bedrock_force_http1)
            .field("base_url", &self.base_url)
            .field("api_family", &self.api_family)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub provider: String,
    pub model_id: String,
    pub has_key: bool,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    /// Last tool-calling probe: `called`, `no-tool-call`, or `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_check: Option<String>,
    /// The provider's error when `tool_check` is `failed`. Keys removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_check_message: Option<String>,
    /// False on Android: the phone has no MCP server, so a subscription
    /// cannot reach a universe there.
    #[serde(default)]
    pub mcp_available: bool,
    /// This saved provider is the default for jobs and new sessions.
    #[serde(default)]
    pub is_default: bool,
    /// Model ids this install used with this provider, newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_models: Vec<String>,
    /// Context window overrides for other model ids of this provider.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub model_windows: std::collections::BTreeMap<String, u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ChatSession {
    pub file: String,
    pub job: String,
    pub tag: String,
    #[serde(default)]
    pub produced_accepted_canon: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ChatIndex {
    pub schema_version: u32,
    pub sessions: Vec<ChatSession>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ImportedChat {
    pub path: String,
    pub name: String,
}

/// Editor buffer to flush under `write_mu` before a job or Sync snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DirtyFile {
    pub rel: String,
    pub text: String,
    pub expected_hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct JobStartResult {
    pub id: String,
    pub frozen: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct JobStatus {
    pub running: bool,
    #[serde(default)]
    pub syncing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub frozen: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "job", rename_all = "lowercase", deny_unknown_fields)]
pub enum JobSpec {
    Extract {
        model: ModelRef,
        #[serde(default, rename = "explicitCompendiumIds")]
        explicit_compendium_ids: Vec<String>,
        input: ExtractInput,
    },
    Check {
        model: ModelRef,
        #[serde(default, rename = "explicitCompendiumIds")]
        explicit_compendium_ids: Vec<String>,
        input: CheckInput,
    },
    Workshop {
        model: ModelRef,
        #[serde(default, rename = "explicitCompendiumIds")]
        explicit_compendium_ids: Vec<String>,
        /// `<serverId>/<tool>` ids. Rust resolves them against Settings.
        /// The webview cannot pass a command.
        #[serde(default, rename = "externalTools")]
        external_tools: Vec<String>,
        input: WorkshopInput,
    },
    /// Drafts only the body of one existing recap-role document in a serial
    /// (FD4). No outside tools.
    Recap { model: ModelRef, input: RecapInput },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RecapKind {
    Recap,
}

/// The Recap job's input: which recap document, for which episode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecapInput {
    #[serde(rename = "type")]
    pub type_: RecapKind,
    pub book_id: String,
    /// `books/<slug>/content/<handle>.nwd` of a recap-role document.
    pub recap_path: String,
    /// Handle of the episode the recap opens.
    pub for_episode: String,
    /// Episode handles to retell. Default: the recap's `recapOf`, else the
    /// 1–3 episodes released immediately before `forEpisode`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_episodes: Option<Vec<String>>,
    /// Default 150–300; the tool refuses more than 1,000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_words: Option<u32>,
}

/// One approved outside tool the Workshop dock can tick.
/// `id` is `<serverId>/<tool>`. This is not a command line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OutsideToolChoice {
    pub id: String,
    pub server_label: String,
    pub tool: String,
}

fn skip_false(v: &bool) -> bool {
    !*v
}

/// Closed set of book-text sources (`docs/addressing-ai.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum AttributionSource {
    Boilerplate,
    User,
    Paste,
    ToolingSoftware,
    ToolingAiMl,
    ToolingLlm,
    Compendium,
    Imported,
}

impl AttributionSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Boilerplate => "boilerplate",
            Self::User => "user",
            Self::Paste => "paste",
            Self::ToolingSoftware => "tooling-software",
            Self::ToolingAiMl => "tooling-ai-ml",
            Self::ToolingLlm => "tooling-llm",
            Self::Compendium => "compendium",
            Self::Imported => "imported",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum AttributionOp {
    Create,
    Observe,
    Insert,
    Delete,
    Replace,
    Undo,
    Redo,
    Accept,
    Reject,
    Policy,
    BlockedPaste,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum AttributionReason {
    HashMismatch,
    Import,
    MissingMap,
    ExternalWatch,
    Restore,
    SyncRebase,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionPolicy {
    pub schema_version: u32,
    pub universe_id: String,
    pub disable_paste: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

impl AttributionPolicy {
    pub fn default_for(universe_id: impl Into<String>) -> Self {
        Self {
            schema_version: 1,
            universe_id: universe_id.into(),
            disable_paste: false,
            updated_at: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionPolicyPatch {
    pub disable_paste: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionSpan {
    pub start: u64,
    pub end: u64,
    pub source: AttributionSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<JobName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "skip_false")]
    pub checked_against_compendium: bool,
    /// Set only when `job` is `mcp`. Part of provenance, so two connections
    /// never coalesce into one span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<PatchOrigin>,
}

impl AttributionSpan {
    pub fn provenance_eq(&self, other: &Self) -> bool {
        self.source == other.source
            && self.patch_id == other.patch_id
            && self.job == other.job
            && self.session_id == other.session_id
            && self.checked_against_compendium == other.checked_against_compendium
            && self.origin == other.origin
    }

    pub fn with_range(&self, start: u64, end: u64) -> Self {
        let mut s = self.clone();
        s.start = start;
        s.end = end;
        s
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionSpanMap {
    pub schema_version: u32,
    pub universe_id: String,
    pub book_id: String,
    pub path: String,
    pub body_hash: String,
    pub scalar_len: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    pub spans: Vec<AttributionSpan>,
    /// Scalars that entered this file under each source since the map's last
    /// reset (`docs/addressing-ai.md` § Visibility). Deletes do not subtract.
    /// Empty on maps written before the field existed: read as the current counts.
    #[serde(default)]
    pub entered: Vec<AttributionSourceCount>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionEvent {
    pub schema_version: u32,
    pub id: String,
    pub ts: String,
    pub universe_id: String,
    pub device_id: String,
    pub op: AttributionOp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<AttributionSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub book_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_len: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_len: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_hash_after: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<JobName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "skip_false")]
    pub checked_against_compendium: bool,
    /// Set only on accept and reject of a `job: mcp` record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<PatchOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<AttributionPolicyPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<AttributionReason>,
}

/// One classified editor change (Unicode scalar offsets).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionChange {
    pub from: u64,
    pub to: u64,
    pub insert_len: u64,
    pub source: AttributionSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<AttributionOp>,
    /// Only `story-chat`: text pasted from a story chat answer (`tooling-llm`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<JobName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionFileCounts {
    pub path: String,
    pub book_id: String,
    pub scalar_len: u64,
    pub counts: Vec<AttributionSourceCount>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionSourceCount {
    pub source: AttributionSource,
    pub scalars: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionInspect {
    pub policy: AttributionPolicy,
    pub files: Vec<AttributionFileCounts>,
    pub events: Vec<AttributionEvent>,
}

/// Words in one source (a word belongs to the source of its first scalar).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionWordCount {
    pub source: AttributionSource,
    pub words: u64,
}

/// One tracked scene in the attribution report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionReportFile {
    pub path: String,
    /// The 13-hex file handle, to match the outline.
    pub handle: String,
    pub words: Vec<AttributionWordCount>,
    /// Surviving scalars by source.
    pub scalars: Vec<AttributionSourceCount>,
    /// Scalars that entered by source (see `AttributionSpanMap::entered`).
    pub entered: Vec<AttributionSourceCount>,
    /// The body on disk no longer matches the map; counted as imported until
    /// the scene is opened again.
    pub stale: bool,
}

/// Words by source for every tracked scene of one book.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AttributionReport {
    pub book_id: String,
    pub files: Vec<AttributionReportFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct S3BackupPrefs {
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub bucket: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub region: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct S3BackupStatus {
    pub configured: bool,
    pub has_keys: bool,
    pub endpoint: String,
    pub bucket: String,
    pub prefix: String,
    pub region: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct S3SnapshotInfo {
    pub id: String,
    pub created_at: String,
    pub universe_id: String,
    pub universe_name: String,
    pub has_attribution: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DriveStatus {
    pub signed_in: bool,
    pub pkce_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

/// One universe that has a backup in the writer's S3 bucket or Drive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct RemoteUniverse {
    /// What to pass back to open it: an S3 prefix or a Drive file id.
    pub key: String,
    /// Absent only under a custom S3 prefix written by an older version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub universe_id: Option<String>,
    /// Absent for backups made by older versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub latest_snapshot_id: String,
    /// RFC 3339, or empty when it is not known.
    pub latest_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn examples_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/schemas/examples")
    }

    fn read_example(name: &str) -> String {
        fs::read_to_string(examples_dir().join(name)).unwrap()
    }

    #[test]
    fn book_index_example() {
        let i: BookIndex = serde_json::from_str(&read_example("book-index.json")).unwrap();
        assert_eq!(i.book_id, "tiny-book");
        assert_eq!(i.scenes[0].scene_order, 0);
        assert_eq!(i.tags[0].name, "Jane");
        assert_eq!(i.diagnostics[0].code, "unknown-tag");
    }

    #[test]
    fn universe_example() {
        let u: Universe = serde_json::from_str(&read_example("universe.json")).unwrap();
        assert_eq!(u.name, "Ember Sea");
        assert_eq!(u.books[0].order, 1);
    }

    #[test]
    fn book_ref_keeps_unknown_keys_round_trip() {
        let raw = serde_json::json!({
            "id": "the-wake",
            "slug": "the-wake",
            "title": "The Wake",
            "order": 1,
            "path": "books/the-wake",
            "isbn": "978-0-306-40615-7",
            "futureScalar": "x",
            "futureNested": { "form": "serial", "levels": [1, 2] },
            "futureList": [true, null, { "k": 1.5 }]
        });
        let mut book: BookRef = serde_json::from_value(raw.clone()).unwrap();
        // A removed field (#562) is an unknown key like any other until
        // opening the universe strips it.
        assert_eq!(book.extra.len(), 4);
        assert!(book.extra.contains_key("isbn"));
        assert_eq!(serde_json::to_value(&book).unwrap(), raw);

        book.title = "The Long Wake".into();
        let saved = serde_json::to_value(&book).unwrap();
        assert_eq!(saved["title"], "The Long Wake");
        for key in ["futureScalar", "futureNested", "futureList"] {
            assert_eq!(saved[key], raw[key], "{key}");
        }
    }

    #[test]
    fn book_ref_ts_type_has_no_extra() {
        let ts = BookRef::decl(&ts_rs::Config::new().with_large_int("number"));
        assert!(!ts.contains("extra"), "{ts}");
    }

    #[test]
    fn feature_flags_default_true() {
        let f: FeatureFlags = serde_json::from_str("{}").unwrap();
        assert!(f.jobs_enabled && f.workshop_enabled && f.github_easy_button);
        let off: FeatureFlags = serde_json::from_str(r#"{"jobsEnabled":false}"#).unwrap();
        assert!(!off.jobs_enabled);
        assert!(off.workshop_enabled);
    }

    #[test]
    fn compendium_example() {
        let e: CompendiumEntry =
            serde_json::from_str(&read_example("compendium-entry.json")).unwrap();
        assert_eq!(e.slug, "mara");
        assert_eq!(e.progressions[0].applies_from.book_id, "02-the-tide");
        assert_eq!(e.nwd, "compendium/characters/mara.nwd");
    }

    #[test]
    fn structure_op_fields_are_camel_case() {
        let op = StructureOp::ItemMove {
            book_id: "wake".into(),
            handle: "scene".into(),
            new_parent: "chapter".into(),
            new_order: 2,
        };
        let json = serde_json::to_value(&op).unwrap();
        assert_eq!(json["op"], "itemMove");
        assert_eq!(json["bookId"], "wake");
        assert_eq!(json["newParent"], "chapter");
        assert_eq!(json["newOrder"], 2);
        assert!(json.get("book_id").is_none());
    }

    #[test]
    fn patch_example() {
        let raw = read_example("patch-record.json");
        let p: PatchRecord = serde_json::from_str(&raw).unwrap();
        assert_eq!(p.kind, PatchKind::Compendium);
        assert_eq!(p.files.len(), 2);
        assert_eq!(p.job, JobName::Extract);
        assert!(p.origin.is_none());
        let again = serde_json::to_value(&p).unwrap();
        assert!(again.get("origin").is_none());
        assert_eq!(again["job"], "extract");
    }

    #[test]
    fn existing_jobs_round_trip_without_origin() {
        for job in ["extract", "check", "workshop", "git-merge"] {
            let raw = format!(
                r#"{{"schemaVersion":1,"id":"pat_1","createdAt":"2026-09-02T12:34:56Z","job":"{job}","status":"pending","kind":"finding","files":[]}}"#
            );
            let rec: PatchRecord = serde_json::from_str(&raw).unwrap();
            assert!(rec.origin.is_none(), "{job}");
            let out = serde_json::to_value(&rec).unwrap();
            assert!(out.get("origin").is_none(), "{job}");
            assert_eq!(out["job"], job);
            let back: PatchRecord = serde_json::from_value(out).unwrap();
            assert_eq!(back, rec);
        }
    }

    #[test]
    fn finding_example() {
        let f: Finding = serde_json::from_str(&read_example("finding.json")).unwrap();
        assert_eq!(f.severity, FindingSeverity::Error);
        assert_eq!(f.code, FindingCode::Contradiction);
        assert_eq!(
            f.at.as_ref().unwrap().scene_handle.as_deref(),
            Some("a1b2c3d4e5f6a")
        );
    }

    #[test]
    fn unknown_finding_code_is_other() {
        let f: Finding = serde_json::from_str(
            r#"{"id":"fnd_x","severity":"info","code":"made-up","message":"n"}"#,
        )
        .unwrap();
        assert_eq!(f.code, FindingCode::Other);
        assert_eq!(f.severity, FindingSeverity::Info);
    }

    #[test]
    fn job_specs() {
        let extract: JobSpec = serde_json::from_str(&read_example("job-extract.json")).unwrap();
        assert!(matches!(extract, JobSpec::Extract { .. }));
        let check: JobSpec = serde_json::from_str(&read_example("job-check.json")).unwrap();
        match check {
            JobSpec::Check { input, .. } => {
                assert_eq!(input.filter.unwrap().scope, Some(CheckScope::Impact));
            }
            _ => panic!("expected check"),
        }
        let workshop: JobSpec = serde_json::from_str(&read_example("job-workshop.json")).unwrap();
        assert!(matches!(workshop, JobSpec::Workshop { .. }));
    }

    #[test]
    fn attribution_examples() {
        let p: AttributionPolicy =
            serde_json::from_str(&read_example("attribution-policy.json")).unwrap();
        assert!(!p.disable_paste);
        let m: AttributionSpanMap =
            serde_json::from_str(&read_example("attribution-spans.json")).unwrap();
        assert_eq!(m.spans[0].source, AttributionSource::Boilerplate);
        let e: AttributionEvent =
            serde_json::from_str(&read_example("attribution-event.json")).unwrap();
        assert_eq!(e.op, AttributionOp::Insert);
        assert_eq!(e.source, Some(AttributionSource::User));
    }

    #[test]
    fn provider_config_debug_redacts_key() {
        let cfg = ProviderConfig {
            provider: "xai".into(),
            model_id: Some("grok-4".into()),
            api_key: Some("xai-secret".into()),
            aws_secret_access_key: Some("aws-secret".into()),
            aws_bearer_token: Some("bedrock-bearer".into()),
            ..ProviderConfig::default()
        };
        let s = format!("{cfg:?}");
        assert!(!s.contains("xai-secret"), "{s}");
        assert!(!s.contains("aws-secret"), "{s}");
        assert!(!s.contains("bedrock-bearer"), "{s}");
        assert!(s.contains("[redacted]"), "{s}");
    }

    #[test]
    fn chats_index_example() {
        let c: ChatIndex = serde_json::from_str(&read_example("chats-index.json")).unwrap();
        assert_eq!(c.schema_version, 1);
        assert_eq!(c.sessions[0].job, "extract");
        assert_eq!(c.sessions[0].tag, "research");
    }

    fn ipc_typescript() -> String {
        let cfg = ts_rs::Config::new().with_large_int("number");
        let mut out = String::from(
            "// Generated from crates/aa-ipc by `cargo test -p aa-ipc ipc_typescript_is_fresh`.\n// Do not edit by hand.\n\n",
        );
        macro_rules! emit {
            ($($t:ty),* $(,)?) => {$({
                let decl = <$t as ts_rs::TS>::decl(&cfg);
                out.push_str("export ");
                out.push_str(decl.trim_end());
                out.push_str("\n\n");
            })*};
        }
        emit!(
            serde_json::Value,
            ModelRef,
            Lease,
            LeaseStatus,
            UniverseDto,
            RecentDto,
            LibraryBookDto,
            LibraryShelfDto,
            LibraryCaseDto,
            SeriesRef,
            Universe,
            BookRef,
            EpubExport,
            ItemCreate,
            ItemSplit,
            ItemSplitResult,
            ItemDto,
            BoardCard,
            BoardChapter,
            BoardBand,
            BookBoard,
            WorkForm,
            CollectionKind,
            WorkLevelKind,
            WorkLevel,
            WorkLevels,
            OmnibusOrder,
            LengthScheme,
            LengthCategory,
            NodeRole,
            ReleaseState,
            ReleaseLink,
            Release,
            Publication,
            NodeMeta,
            WorkMember,
            WorkMeta,
            PlanStepState,
            PlanSizing,
            PlanStep,
            PlanMeta,
            PlanStart,
            PlanStepStatus,
            PlanCastFill,
            PlanCastMember,
            PlanStatus,
            PlanTargets,
            PlanStepPreview,
            PlanPreview,
            PlanDraftSummary,
            PlanCheckLevel,
            PlanCheck,
            PlanSceneRow,
            PlanMethodRef,
            PlanBuildItem,
            PlanBuildSkip,
            PlanBuildPreview,
            PlanBuiltScene,
            PlanBuildResult,
            PlanUpstreamChange,
            PlanWhatChanged,
            PlanRowState,
            PlanRowLink,
            PlanDraftScene,
            PlanWorkRef,
            PlanNewVersion,
            PlanNewVersionResult,
            PlanCopiedDoc,
            WorkPlace,
            PlanStateChange,
            PlanScope,
            PlanShapeInfo,
            PackOverlay,
            PackAddedStep,
            PackUserVersion,
            PackVersionInfo,
            SettingsSection,
            SettingsEffect,
            SettingsFileSummary,
            SettingsChange,
            SettingsFilePreview,
            SettingsImportResult,
            PlanTest,
            PlanStepEdit,
            PlanPackInfo,
            PlanColumnInfo,
            PlanFieldInfo,
            AgentLevel,
            GrantStore,
            Surface,
            SurfaceGrants,
            AgentGrantsView,
            AgentLevels,
            ActivityPage,
            AgentActivity,
            KeptNote,
            WorkInfo,
            WorkPreset,
            PublishedThrough,
            WorkStatus,
            ContactProfile,
            ManuscriptFormat,
            ManuscriptVariant,
            ManuscriptSpec,
            ReleaseChange,
            PublishedEdit,
            ReleaseRow,
            ReadingOrderRow,
            StoryPoint,
            InstallmentFormat,
            InstallmentSelect,
            InstallmentSpec,
            InstallmentWritten,
            HoldingsItem,
            HoldingsTree,
            FactRetarget,
            DocStub,
            NwdRead,
            WriteAck,
            InterchangePreview,
            InterchangeLeftOut,
            InterchangeChapterPreview,
            InterchangeScenePreview,
            InterchangeImportSpec,
            InterchangeImportResult,
            OrphanNwd,
            FsChanged,
            DiagMetrics,
            DiagSnapshot,
            UniverseSettings,
            SpellDialect,
            SpellHit,
            CommitChats,
            FeatureFlags,
            SceneSlot,
            IndexTag,
            IndexDiagnostic,
            BookIndex,
            StoryTime,
            Progression,
            CompendiumRelation,
            CompendiumImage,
            CompendiumEntry,
            CompendiumMeta,
            CompendiumRead,
            CompendiumResolved,
            CompendiumFact,
            StorySlice,
            FindingSeverity,
            FindingCode,
            Span,
            Finding,
            JobName,
            PatchOrigin,
            PatchOriginKind,
            PatchStatus,
            PatchKind,
            StructureOp,
            PatchAuthor,
            PatchFile,
            PatchRecord,
            ResolvedFile,
            ApplyRemainingReport,
            PatchOriginal,
            PatchPreview,
            SyncMode,
            SyncChip,
            ConflictKind,
            ConflictedPath,
            SyncStatus,
            SyncReport,
            ExtractInput,
            ExtractKind,
            CheckKind,
            CheckScope,
            CheckFilter,
            CheckInput,
            WorkshopKind,
            WorkshopInput,
            ProviderConfig,
            ProviderStatus,
            ChatSession,
            ChatIndex,
            ImportedChat,
            StoryAttachmentKind,
            StoryAttachment,
            StorySourceKind,
            StorySource,
            StoryCatalog,
            StoryAnchor,
            PackStatus,
            PackEntry,
            PackReport,
            StoryRole,
            StoryTurn,
            StorySession,
            StorySessionMeta,
            StorySessionKind,
            StoryPlan,
            StoryModel,
            ReserveSize,
            RewritePreset,
            RewriteRequest,
            RewriteResult,
            WindowSource,
            ModelWindow,
            StorySend,
            StoryEvent,
            DirtyFile,
            JobStartResult,
            JobStatus,
            JobSpec,
            RecapKind,
            RecapInput,
            OutsideToolChoice,
            AttributionSource,
            AttributionOp,
            AttributionReason,
            AttributionPolicy,
            AttributionPolicyPatch,
            AttributionSpan,
            AttributionSpanMap,
            AttributionEvent,
            AttributionChange,
            AttributionFileCounts,
            AttributionSourceCount,
            AttributionInspect,
            AttributionWordCount,
            AttributionReportFile,
            AttributionReport,
            S3BackupPrefs,
            S3BackupStatus,
            S3SnapshotInfo,
            DriveStatus,
            RemoteUniverse,
        );
        out
    }

    /// WM1, WM2 (docs/writing-methods.md): plan text is `job: "plan"` and
    /// the session kind is `planning`; records and sessions written before
    /// 2026-12-04 still load.
    #[test]
    fn plan_job_and_planning_kind_read_their_old_names() {
        assert_eq!(
            serde_json::from_str::<JobName>(r#""snowflake""#).unwrap(),
            JobName::Plan
        );
        assert_eq!(
            serde_json::from_str::<JobName>(r#""plan""#).unwrap(),
            JobName::Plan
        );
        assert_eq!(serde_json::to_string(&JobName::Plan).unwrap(), r#""plan""#);
        use crate::StorySessionKind;
        assert_eq!(
            serde_json::from_str::<StorySessionKind>(r#""snowflake""#).unwrap(),
            StorySessionKind::Planning
        );
        assert_eq!(
            serde_json::to_string(&StorySessionKind::Planning).unwrap(),
            r#""planning""#
        );
    }

    #[test]
    fn ipc_typescript_is_fresh() {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/lib/ipc.gen.ts");
        let next = ipc_typescript();
        let prev = fs::read_to_string(&path).unwrap_or_default();
        if prev != next {
            fs::write(&path, &next).unwrap();
            panic!("updated {} — review the diff and re-run", path.display());
        }
    }

    #[test]
    fn extract_cannot_carry_check_input() {
        let bad = r#"{
            "job": "extract",
            "model": {"provider": "xai", "id": "grok-4"},
            "input": {"type": "check", "scenePath": null}
        }"#;
        assert!(serde_json::from_str::<JobSpec>(bad).is_err());
    }

    #[test]
    fn extract_and_check_refuse_external_tools() {
        let ok = r#"{
            "job": "extract",
            "model": {"provider": "xai", "id": "grok-4"},
            "input": {"type": "extract", "scenePath": null}
        }"#;
        assert!(
            serde_json::from_str::<JobSpec>(ok).is_ok(),
            "a valid extract spec must still parse"
        );
        for job in ["extract", "check"] {
            let bad = format!(
                r#"{{
                    "job": "{job}",
                    "model": {{"provider": "xai", "id": "grok-4"}},
                    "externalTools": ["mcs_1/echo"],
                    "input": {{"type": "{job}", "scenePath": null}}
                }}"#
            );
            assert!(
                serde_json::from_str::<JobSpec>(&bad).is_err(),
                "{job} accepted externalTools"
            );
        }
        let workshop = r#"{
            "job": "workshop",
            "model": {"provider": "xai", "id": "grok-4"},
            "externalTools": ["mcs_1/echo"],
            "input": {"type": "workshop", "userMessage": "compute"}
        }"#;
        match serde_json::from_str::<JobSpec>(workshop).unwrap() {
            JobSpec::Workshop { external_tools, .. } => {
                assert_eq!(external_tools, vec!["mcs_1/echo".to_string()]);
            }
            other => panic!("workshop parsed as {other:?}"),
        }
        let command = r#"{
            "job": "workshop",
            "model": {"provider": "xai", "id": "grok-4"},
            "command": "/bin/sh",
            "input": {"type": "workshop", "userMessage": "compute"}
        }"#;
        assert!(serde_json::from_str::<JobSpec>(command).is_err());
    }
}
