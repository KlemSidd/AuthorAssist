//! Story chat (design § Story chat): attachments, the sized-source catalog,
//! the pack report, and the session log under `chats/story/`.
//!
//! A session stores attachment ids and pack reports, never the prose the
//! model read. An old turn cannot be replayed exactly after a scene changes.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::WorkLevelKind;

pub const STORY_SESSION_SCHEMA_VERSION: u32 = 1;
/// The `job` name on a story chat's `chats/index.json` row and on a pasted span.
pub const STORY_CHAT_JOB: &str = "story-chat";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum StoryAttachmentKind {
    /// A whole book (or a collection, which follows its members).
    Book,
    /// One outline item in a book: a group (act), a unit (chapter), or a scene document.
    Item,
    /// One Compendium entry.
    Compendium,
}

/// One thing the writer attached to a story chat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct StoryAttachment {
    pub kind: StoryAttachmentKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub book_id: Option<String>,
    /// Outline handle for `item`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    /// Compendium id for `compendium`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compendium_id: Option<String>,
    /// A pinned attachment is never dropped to make room. If it does not fit, the send is refused.
    #[serde(default)]
    pub pinned: bool,
}

impl StoryAttachment {
    /// Stable id: `book:<id>`, `item:<book>/<handle>`, or `compendium:<id>`.
    pub fn key(&self) -> String {
        match self.kind {
            StoryAttachmentKind::Book => format!("book:{}", self.book_id.as_deref().unwrap_or("")),
            StoryAttachmentKind::Item => format!(
                "item:{}/{}",
                self.book_id.as_deref().unwrap_or(""),
                self.handle.as_deref().unwrap_or("")
            ),
            StoryAttachmentKind::Compendium => {
                format!("compendium:{}", self.compendium_id.as_deref().unwrap_or(""))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum StorySourceKind {
    /// Prose of one document item (a scene, a chapter file, a title page).
    Document,
    /// One Compendium entry: its sheet text and stored fields.
    Compendium,
    /// Compendium facts as of the attached passage (story-time).
    Facts,
}

/// One concrete source an attachment covers, with the size of what the model may see.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct StorySource {
    /// Replica-relative path. `facts:<bookId>/<handle>` for story-time facts.
    pub path: String,
    pub kind: StorySourceKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub book_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<WorkLevelKind>,
    /// The work's own label for `level` (Chapter, Episode, Part…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_label: Option<String>,
    /// Pre-order position in the book's outline (story order). 0 for Compendium.
    pub story_index: u32,
    /// Release number of the unit this document sits in, when the work numbers releases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_number: Option<u32>,
    /// False when the unit is not released yet in a work that tracks release state.
    pub released: bool,
    /// Words of model-visible prose (comments, synopsis markers, and headings markup removed).
    pub words: u64,
    /// UTF-8 bytes of model-visible prose.
    pub bytes: u64,
}

/// What one attachment resolves to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct StoryCatalog {
    pub key: String,
    /// "The Harbor Road", "Chapter 2: Arrival", "Mara".
    pub label: String,
    /// The work's label for the attached level ("Book", "Chapter", "Episode", "Character").
    pub level_label: String,
    pub sources: Vec<StorySource>,
    pub words: u64,
    pub bytes: u64,
}

/// The session's story-time anchor. Facts after it stay out of the chat.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct StoryAnchor {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub book_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    /// Limit facts and documents to what readers have seen (release order).
    #[serde(default)]
    pub published: bool,
    /// True when the writer set the anchor; false follows the earliest attachment.
    #[serde(default)]
    pub chosen: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum PackStatus {
    Included,
    Partial,
    Omitted,
}

/// One line of the pack report: an attachment, a tool result, or a proposal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PackEntry {
    /// Attachment key, `tool:<name>`, or `turns`.
    pub key: String,
    pub label: String,
    pub status: PackStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    /// Estimated tokens that went into the prompt for this entry.
    pub tokens: u64,
    /// Estimated tokens the whole entry would need.
    pub wanted: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_included: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_included: Option<String>,
    pub included_sources: u32,
    pub total_sources: u32,
}

/// What fit in one turn and what was left out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PackReport {
    pub model: String,
    /// The model's context window in tokens.
    pub window: u64,
    /// True when the window is the 131,072-token guess (issue #473).
    pub window_is_default: bool,
    /// Tokens kept back for the answer (`max_tokens`).
    pub reserve: u64,
    /// Tokens the prompt may use: window − reserve.
    pub budget: u64,
    /// Estimated tokens the prompt uses.
    pub used: u64,
    pub system_tokens: u64,
    pub history_tokens: u64,
    pub entries: Vec<PackEntry>,
    /// Older turns left out of this prompt.
    pub dropped_turns: u32,
    /// Set when the send is refused (a pinned attachment does not fit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum StoryRole {
    Writer,
    Editor,
}

/// One message in a story chat thread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct StoryTurn {
    pub id: String,
    pub role: StoryRole,
    pub text: String,
    pub at: String,
    /// Editor turns: what the prompt carried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<PackReport>,
    /// Patch ids the chat queued in this turn. They wait in the Inbox.
    /// Sent when empty too: the UI's type has no missing case.
    #[serde(default)]
    pub proposals: Vec<String>,
    /// Patch ids applied at Act in this turn. They are in Activity.
    #[serde(default)]
    pub applied: Vec<String>,
    /// Editor turn that failed or was stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What a session is for (design § Assistant panel). A Workshop session may
/// use `calculator` and queues Compendium patches as `job: "workshop"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum StorySessionKind {
    #[default]
    Chat,
    Workshop,
    /// A planning coach session (docs/writing-methods.md WM2). Its skill
    /// follows the pinned plan's method. Stored `snowflake` sessions load
    /// as this kind.
    #[serde(alias = "snowflake")]
    Planning,
}

/// The work and plan step a planning session follows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StoryPlan {
    pub book_id: String,
    pub step: String,
}

/// The provider and model a session uses (design § In-panel configuration).
/// A saved provider id and a model id, never a key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StoryModel {
    pub provider: String,
    pub model_id: String,
}

/// How much of the window a session keeps for the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum ReserveSize {
    /// Window ÷ 8, from 512 to 8,192 tokens.
    #[default]
    Auto,
    /// 1,024 tokens.
    Short,
    /// 4,096 tokens.
    Medium,
    /// 8,192 tokens.
    Long,
}

impl ReserveSize {
    /// Tokens for a fixed size; `None` for Auto.
    pub fn tokens(self) -> Option<u64> {
        match self {
            ReserveSize::Auto => None,
            ReserveSize::Short => Some(1_024),
            ReserveSize::Medium => Some(4_096),
            ReserveSize::Long => Some(8_192),
        }
    }
}

/// A story chat session as loaded from `chats/story/<id>.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct StorySession {
    pub schema_version: u32,
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub attachments: Vec<StoryAttachment>,
    pub anchor: StoryAnchor,
    /// Approved outside tools (`<serverId>/<tool>`) this chat may call.
    #[serde(default)]
    pub outside_tools: Vec<String>,
    #[serde(default)]
    pub kind: StorySessionKind,
    /// The writer's provider and model for this session. `None` uses the
    /// default saved provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<StoryModel>,
    #[serde(default)]
    pub reserve: ReserveSize,
    /// The plan step a Snowflake session follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<StoryPlan>,
    pub turns: Vec<StoryTurn>,
}

/// Row in the session list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct StorySessionMeta {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    pub turns: u32,
    #[serde(default)]
    pub kind: StorySessionKind,
}

/// Where a story-chat context window came from (issue #473).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum WindowSource {
    /// The writer set this size.
    Override,
    /// The provider's API reported this size.
    Published,
    /// A built-in row. The provider's API does not report a size.
    Known,
    /// 131,072 tokens. Nothing reported a size, and the table has no row.
    Default,
}

/// The configured model's window, for the pane before a send.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ModelWindow {
    pub provider: String,
    pub model: String,
    pub window: u64,
    pub is_default: bool,
    /// The writer's override in Settings → LLM, when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_tokens: Option<u64>,
    /// Override, a provider report, a table row, or the guess.
    pub source: WindowSource,
}

/// One preset for Selection rewrite (design § Selection rewrite). The
/// presets are prompts, not a closed list; `free` carries the writer's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum RewritePreset {
    FirstPerson,
    ThirdPerson,
    PresentTense,
    PastTense,
    DialogTags,
    Punctuation,
    Free,
}

/// A Selection rewrite request. The selection and its neighbours come from
/// the open editor buffer; nothing is read from the replica.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct RewriteRequest {
    /// Replica-relative path of the open document (for the error message
    /// and the manuscript check only).
    pub path: String,
    pub selection: String,
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
    pub preset: RewritePreset,
    /// The writer's instruction for `free`, or extra words for a preset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction: Option<String>,
}

/// The rewritten text. `lengthWarning` is set when the result is more than
/// twice or under a third of the selection's words; the writer decides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct RewriteResult {
    pub text: String,
    pub selection_words: u64,
    pub result_words: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_warning: Option<String>,
    pub provider: String,
    pub model: String,
}

/// One story chat send from the pane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct StorySend {
    pub session_id: String,
    pub text: String,
}

/// `story:event` payloads while a turn runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum StoryEvent {
    #[serde(rename = "pack")]
    Pack {
        #[serde(rename = "sessionId")]
        session_id: String,
        report: PackReport,
    },
    #[serde(rename = "delta")]
    Delta {
        #[serde(rename = "sessionId")]
        session_id: String,
        delta: String,
    },
    #[serde(rename = "tool")]
    Tool {
        #[serde(rename = "sessionId")]
        session_id: String,
        name: String,
        status: PackStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    #[serde(rename = "end")]
    End {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn: Option<StoryTurn>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_keys_are_stable() {
        let item = StoryAttachment {
            kind: StoryAttachmentKind::Item,
            book_id: Some("ark".into()),
            handle: Some("0123456789abc".into()),
            compendium_id: None,
            pinned: false,
        };
        assert_eq!(item.key(), "item:ark/0123456789abc");
        let entry = StoryAttachment {
            kind: StoryAttachmentKind::Compendium,
            book_id: None,
            handle: None,
            compendium_id: Some("cmp_1".into()),
            pinned: true,
        };
        assert_eq!(entry.key(), "compendium:cmp_1");
    }

    #[test]
    fn older_sessions_load_as_auto_chat() {
        let raw = r#"{"schemaVersion":1,"id":"story_1","title":"t","createdAt":"a","updatedAt":"a","attachments":[],"anchor":{"published":false,"chosen":false},"turns":[]}"#;
        let s: StorySession = serde_json::from_str(raw).unwrap();
        assert_eq!(s.kind, StorySessionKind::Chat);
        assert_eq!(s.reserve, ReserveSize::Auto);
        assert!(s.model.is_none());
    }

    #[test]
    fn reserve_sizes_are_fixed_tokens() {
        assert_eq!(ReserveSize::Auto.tokens(), None);
        assert_eq!(ReserveSize::Short.tokens(), Some(1_024));
        assert_eq!(ReserveSize::Medium.tokens(), Some(4_096));
        assert_eq!(ReserveSize::Long.tokens(), Some(8_192));
    }

    #[test]
    fn story_chat_job_matches_job_name() {
        let wire = serde_json::to_string(&crate::JobName::StoryChat).unwrap();
        assert_eq!(wire, format!("\"{STORY_CHAT_JOB}\""));
    }
}
