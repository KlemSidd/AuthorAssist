//! Story chat (design § Story chat): resolve an attachment to sized sources,
//! load the prose the model may see, and keep the session log under
//! `chats/story/`.
//!
//! "Prose the model may see" is the body of a document item under the Novel
//! root that is active and not a NOTE: `%` comments, `%~` ignored text, and
//! `@` keyword lines are removed, and `%Synopsis:` lines become `Synopsis:`.
//! Trash and other roots never appear. `nwProject.nwx` and `work.json` are
//! never a source. A Compendium entry with `includeInAi: false` is a source
//! only when it is itself the attachment.
//!
//! Nothing here takes a Tauri type, so the MCP server can call it.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Write;

use aa_ipc::{
    ReleaseState, ReserveSize, StoryAnchor, StoryAttachment, StoryAttachmentKind, StoryCatalog,
    StoryModel, StoryPlan, StorySession, StorySessionKind, StorySessionMeta, StorySource,
    StorySourceKind, StoryTurn, WorkLevelKind, WorkMeta, STORY_CHAT_JOB,
    STORY_SESSION_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::open::OpenUniverse;
use crate::work::{find_book, OutlineNode};

/// Story chat sessions. Hidden from the jailed read tools (design § Story chat).
pub const STORY_DIR: &str = "chats/story";

/// The text the model may see for one document body.
pub fn visible_prose(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('@') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('%') {
            let lower = rest.trim_start().to_ascii_lowercase();
            if let Some(cut) = ["synopsis:", "short:"]
                .iter()
                .find(|p| lower.starts_with(*p))
            {
                let start = rest.len() - rest.trim_start().len() + cut.len();
                out.push_str("Synopsis: ");
                out.push_str(rest.get(start..).unwrap_or("").trim());
                out.push('\n');
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// Words of prose: a token with at least one letter or digit (heading `#`
/// marks and lone punctuation do not count).
fn words(text: &str) -> u64 {
    text.split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .count() as u64
}

struct BookView {
    id: String,
    path: String,
    work: WorkMeta,
    nodes: Vec<OutlineNode>,
    numbers: BTreeMap<String, u32>,
    tracks_release: bool,
}

fn book_view(open: &OpenUniverse, book_id: &str) -> Result<BookView> {
    let book = find_book(&open.universe, book_id)?.clone();
    let work = crate::work::load_stored(open, &book.id)?.unwrap_or_else(crate::work::default_novel);
    let nodes = crate::work::book_outline(open, &book.id)?;
    let numbers = crate::work::release_numbers(&work, &nodes);
    let tracks_release = nodes.iter().any(|n| work.release(&n.handle).is_some());
    Ok(BookView {
        id: book.id,
        path: book.path,
        work,
        nodes,
        numbers,
        tracks_release,
    })
}

impl BookView {
    fn node(&self, handle: &str) -> Option<&OutlineNode> {
        self.nodes.iter().find(|n| n.handle == handle)
    }

    fn label(&self, kind: WorkLevelKind) -> String {
        self.work.levels.get(kind).label.clone()
    }

    /// The unit (chapter, episode) that holds `handle`, walking up.
    fn unit_of(&self, handle: &str) -> Option<&OutlineNode> {
        let mut cur = self.node(handle);
        for _ in 0..64 {
            let node = cur?;
            if node.level == Some(WorkLevelKind::Unit) {
                return Some(node);
            }
            cur = node.parent.as_deref().and_then(|p| self.node(p));
        }
        None
    }

    fn released(&self, handle: &str) -> bool {
        if !self.tracks_release {
            return true;
        }
        let Some(unit) = self.unit_of(handle) else {
            return true;
        };
        self.work
            .release(&unit.handle)
            .is_some_and(|r| r.state == ReleaseState::Published)
    }

    fn content_rel(&self, handle: &str) -> String {
        format!("{}/content/{handle}.nwd", self.path.trim_end_matches('/'))
    }

    /// Handles under `root` (inclusive) in pre-order.
    fn subtree(&self, root: &str) -> Vec<&OutlineNode> {
        let mut out = Vec::new();
        let mut inside: HashSet<&str> = HashSet::new();
        for node in &self.nodes {
            let under =
                node.handle == root || node.parent.as_deref().is_some_and(|p| inside.contains(p));
            if under {
                inside.insert(node.handle.as_str());
                out.push(node);
            }
        }
        out
    }
}

/// True when this outline node is prose the model may see.
fn is_prose(node: &OutlineNode) -> bool {
    node.is_file && node.active && !node.note
}

fn document_source(
    open: &OpenUniverse,
    view: &BookView,
    node: &OutlineNode,
    index: u32,
) -> Result<(StorySource, String)> {
    let rel = view.content_rel(&node.handle);
    let body = match open.jail.resolve(&rel) {
        Ok(abs) if abs.is_file() => fs::read_to_string(abs)?,
        _ => String::new(),
    };
    let text = visible_prose(&body);
    let unit = view.unit_of(&node.handle).map(|u| u.handle.clone());
    let source = StorySource {
        path: rel,
        kind: StorySourceKind::Document,
        name: node.name.clone(),
        book_id: Some(view.id.clone()),
        handle: Some(node.handle.clone()),
        level: node.level,
        level_label: node.level.map(|k| view.label(k)),
        story_index: index,
        release_number: unit.and_then(|u| view.numbers.get(&u).copied()),
        released: view.released(&node.handle),
        words: words(&text),
        bytes: text.len() as u64,
    };
    Ok((source, text))
}

/// Compendium facts as of `handle`, as one source. Hidden entries never appear here.
fn facts_source(
    open: &OpenUniverse,
    view: &BookView,
    handle: &str,
    anchor: Option<&StoryAnchor>,
    index: u32,
) -> Result<Option<(StorySource, String)>> {
    let published = match anchor {
        Some(a) if a.published => Some(crate::release::published_set(open, None)?),
        _ => None,
    };
    let slice = crate::compendium::story_slice_as_of(open, &view.id, Some(handle), published)?;
    if slice.facts.is_empty() {
        return Ok(None);
    }
    let mut text = String::from("Compendium facts as of this passage:\n");
    for fact in &slice.facts {
        text.push_str(&format!(
            "- {} ({}): {}\n",
            fact.name, fact.type_, fact.line
        ));
    }
    let text = text.trim_end().to_string();
    Ok(Some((
        StorySource {
            path: format!("facts:{}/{handle}", view.id),
            kind: StorySourceKind::Facts,
            name: "Compendium facts".into(),
            book_id: Some(view.id.clone()),
            handle: Some(handle.to_string()),
            level: None,
            level_label: None,
            story_index: index,
            release_number: None,
            released: true,
            words: words(&text),
            bytes: text.len() as u64,
        },
        text,
    )))
}

fn compendium_source(open: &OpenUniverse, id: &str) -> Result<(StorySource, String, String)> {
    let read = crate::compendium::read(open, id)?;
    let entry = &read.entry;
    let mut text = format!("{} ({})\n", entry.name, entry.type_);
    if !entry.aliases.is_empty() {
        text.push_str(&format!("Aliases: {}\n", entry.aliases.join(", ")));
    }
    if !entry.tags.is_empty() {
        text.push_str(&format!("Tags: {}\n", entry.tags.join(", ")));
    }
    if let Some(fields) = &entry.fields {
        for (key, value) in fields {
            let shown = match value {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Null => continue,
                other => other.to_string(),
            };
            if shown.trim().is_empty() {
                continue;
            }
            text.push_str(&format!("{key}: {shown}\n"));
        }
    }
    let body = visible_prose(&read.nwd);
    if !body.is_empty() {
        text.push('\n');
        text.push_str(&body);
    }
    let text = text.trim_end().to_string();
    let source = StorySource {
        path: entry.nwd.clone(),
        kind: StorySourceKind::Compendium,
        name: entry.name.clone(),
        book_id: None,
        handle: None,
        level: None,
        level_label: Some(capitalize(&entry.type_)),
        story_index: 0,
        release_number: None,
        released: true,
        words: words(&text),
        bytes: text.len() as u64,
    };
    Ok((source, text, entry.name.clone()))
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Books an attachment of `book_id` covers: a compiled collection follows its members.
fn covered_books(open: &OpenUniverse, book_id: &str) -> Result<Vec<String>> {
    let book = find_book(&open.universe, book_id)?;
    let stored = crate::work::load_stored(open, &book.id)?;
    let Some(work) = stored.filter(WorkMeta::is_compiled) else {
        return Ok(vec![book.id.clone()]);
    };
    let mut out = Vec::new();
    for member in &work.members {
        if let Ok(m) = find_book(&open.universe, &member.book_id) {
            if m.id != book.id && !out.contains(&m.id) {
                out.push(m.id.clone());
            }
        }
    }
    Ok(out)
}

/// A resolved attachment: the catalog plus each source's model-visible text.
pub struct Resolved {
    pub catalog: StoryCatalog,
    pub texts: Vec<String>,
}

/// Resolve one attachment to its sources and their text. `anchor` limits
/// story-time facts to the session's anchor (published mode).
pub fn resolve_attachment(
    open: &OpenUniverse,
    attachment: &StoryAttachment,
    anchor: Option<&StoryAnchor>,
) -> Result<Resolved> {
    let mut sources = Vec::new();
    let mut texts = Vec::new();
    let (label, level_label) = match attachment.kind {
        StoryAttachmentKind::Book => {
            let id = attachment.book_id.as_deref().ok_or(Error::InvalidName)?;
            let book = find_book(&open.universe, id)?.clone();
            let form = crate::work::load_stored(open, &book.id)?
                .map(|w| w.form)
                .unwrap_or_default();
            for member in covered_books(open, &book.id)? {
                let view = book_view(open, &member)?;
                for (i, node) in view.nodes.iter().enumerate() {
                    if is_prose(node) {
                        let (s, t) = document_source(open, &view, node, i as u32)?;
                        sources.push(s);
                        texts.push(t);
                    }
                }
            }
            let level = match form {
                aa_ipc::WorkForm::Serial => "Serial",
                aa_ipc::WorkForm::Collection => "Collection",
                aa_ipc::WorkForm::ShortStory | aa_ipc::WorkForm::Flash => "Story",
                _ => "Book",
            };
            (book.title, level.to_string())
        }
        StoryAttachmentKind::Item => {
            let id = attachment.book_id.as_deref().ok_or(Error::InvalidName)?;
            let handle = attachment.handle.as_deref().ok_or(Error::InvalidName)?;
            let view = book_view(open, id)?;
            let root = view
                .node(handle)
                .ok_or_else(|| Error::NotNwd(handle.to_string()))?
                .clone();
            let positions: BTreeMap<&str, u32> = view
                .nodes
                .iter()
                .enumerate()
                .map(|(i, n)| (n.handle.as_str(), i as u32))
                .collect();
            let first_doc = view
                .subtree(handle)
                .into_iter()
                .find(|n| is_prose(n))
                .map(|n| n.handle.clone());
            if let Some(first) = first_doc.as_deref() {
                let index = positions.get(first).copied().unwrap_or(0);
                if let Some((s, t)) = facts_source(open, &view, first, anchor, index)? {
                    sources.push(s);
                    texts.push(t);
                }
            }
            for node in view.subtree(handle) {
                if is_prose(node) {
                    let index = positions.get(node.handle.as_str()).copied().unwrap_or(0);
                    let (s, t) = document_source(open, &view, node, index)?;
                    sources.push(s);
                    texts.push(t);
                }
            }
            let level = root
                .level
                .map(|k| view.label(k))
                .unwrap_or_else(|| "Document".into());
            (root.name, level)
        }
        StoryAttachmentKind::Compendium => {
            let id = attachment
                .compendium_id
                .as_deref()
                .ok_or(Error::InvalidName)?;
            let (s, t, name) = compendium_source(open, id)?;
            let level = s.level_label.clone().unwrap_or_else(|| "Entry".into());
            sources.push(s);
            texts.push(t);
            (name, level)
        }
    };
    let words = sources.iter().map(|s| s.words).sum();
    let bytes = sources.iter().map(|s| s.bytes).sum();
    Ok(Resolved {
        catalog: StoryCatalog {
            key: attachment.key(),
            label,
            level_label,
            sources,
            words,
            bytes,
        },
        texts,
    })
}

/// Catalog only (no prose), for the pane and MCP `story_sources`. A
/// Compendium entry with `includeInAi: false` is omitted when `hide_hidden`.
pub fn story_sources(
    open: &OpenUniverse,
    attachment: &StoryAttachment,
    hide_hidden: bool,
) -> Result<StoryCatalog> {
    if hide_hidden && attachment.kind == StoryAttachmentKind::Compendium {
        let id = attachment.compendium_id.as_deref().unwrap_or("");
        let read = crate::compendium::read(open, id)?;
        if read.entry.include_in_ai == Some(false) {
            return Err(Error::InvalidPatch(
                "that Compendium entry is hidden from AI (includeInAi: false)".into(),
            ));
        }
    }
    Ok(resolve_attachment(open, attachment, None)?.catalog)
}

/// The default anchor: the earliest attachment in story order.
pub fn default_anchor(open: &OpenUniverse, attachments: &[StoryAttachment]) -> StoryAnchor {
    let mut best: Option<(usize, u32, String, String)> = None;
    for att in attachments {
        let Some(book_id) = att.book_id.as_deref() else {
            continue;
        };
        let Ok(view) = book_view(open, book_id) else {
            continue;
        };
        let book_pos = open
            .universe
            .books
            .iter()
            .position(|b| b.id == view.id)
            .unwrap_or(usize::MAX);
        let first = match att.kind {
            StoryAttachmentKind::Book => view.nodes.iter().position(is_prose),
            StoryAttachmentKind::Item => att.handle.as_deref().and_then(|h| {
                let sub: Vec<String> = view
                    .subtree(h)
                    .into_iter()
                    .filter(|n| is_prose(n))
                    .map(|n| n.handle.clone())
                    .collect();
                sub.first()
                    .and_then(|first| view.nodes.iter().position(|n| &n.handle == first))
            }),
            StoryAttachmentKind::Compendium => None,
        };
        let Some(pos) = first else { continue };
        let handle = view
            .nodes
            .get(pos)
            .map(|n| n.handle.clone())
            .unwrap_or_default();
        let key = (book_pos, pos as u32);
        if best.as_ref().is_none_or(|b| (b.0, b.1) > key) {
            best = Some((key.0, key.1, view.id.clone(), handle));
        }
    }
    match best {
        Some((_, _, book_id, handle)) => StoryAnchor {
            book_id: Some(book_id),
            handle: Some(handle),
            published: false,
            chosen: false,
        },
        None => StoryAnchor::default(),
    }
}

/// Position of the anchor in story order, for leaving out later documents.
pub fn anchor_position(open: &OpenUniverse, anchor: &StoryAnchor) -> Option<(usize, u32)> {
    let book_id = anchor.book_id.as_deref()?;
    let handle = anchor.handle.as_deref()?;
    let view = book_view(open, book_id).ok()?;
    let book_pos = open.universe.books.iter().position(|b| b.id == view.id)?;
    let pos = view.nodes.iter().position(|n| n.handle == handle)?;
    Some((book_pos, pos as u32))
}

/// Story-order key of a source: (book position, outline position).
pub fn source_position(open: &OpenUniverse, source: &StorySource) -> Option<(usize, u32)> {
    let book_id = source.book_id.as_deref()?;
    let book_pos = open
        .universe
        .books
        .iter()
        .position(|b| b.id == book_id || b.slug == book_id)?;
    Some((book_pos, source.story_index))
}

// ---- Session log -----------------------------------------------------------

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
enum Record {
    #[serde(rename = "session")]
    Session {
        schema_version: u32,
        id: String,
        title: String,
        created_at: String,
        #[serde(default, skip_serializing_if = "is_chat")]
        kind: StorySessionKind,
    },
    /// The session's provider and model and its answer reserve
    /// (design § In-panel configuration). Never a key.
    #[serde(rename = "model")]
    Model {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<StoryModel>,
        #[serde(default)]
        reserve: ReserveSize,
    },
    #[serde(rename = "context")]
    Context {
        at: String,
        attachments: Vec<StoryAttachment>,
        anchor: StoryAnchor,
        #[serde(default)]
        outside_tools: Vec<String>,
    },
    #[serde(rename = "title")]
    Title { at: String, title: String },
    /// The plan step a Snowflake session follows.
    #[serde(rename = "plan")]
    Plan {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plan: Option<StoryPlan>,
    },
    #[serde(rename = "turn")]
    Turn { turn: Box<StoryTurn> },
}

fn is_chat(kind: &StorySessionKind) -> bool {
    *kind == StorySessionKind::Chat
}

fn session_rel(id: &str) -> Result<String> {
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(Error::InvalidName);
    }
    Ok(format!("{STORY_DIR}/{id}.jsonl"))
}

fn append(open: &OpenUniverse, id: &str, record: &Record) -> Result<()> {
    let rel = session_rel(id)?;
    let path = open.jail.resolve(&rel)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let line = serde_json::to_string(record).map_err(|e| Error::Json(e.to_string()))?;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    writeln!(file, "{line}")?;
    file.flush()?;
    Ok(())
}

/// Create a chat session. The caller holds `write_mu`.
pub fn create_session(
    open: &OpenUniverse,
    title: &str,
    attachments: Vec<StoryAttachment>,
) -> Result<StorySession> {
    create_session_kind(open, title, attachments, StorySessionKind::Chat)
}

/// Create a session of `kind` (a chat or a Workshop session). The caller
/// holds `write_mu`.
pub fn create_session_kind(
    open: &OpenUniverse,
    title: &str,
    attachments: Vec<StoryAttachment>,
    kind: StorySessionKind,
) -> Result<StorySession> {
    let id = format!("story_{}", crate::id::new_ulid()?);
    let now = crate::open::now_rfc3339();
    let title = if title.trim().is_empty() {
        match kind {
            StorySessionKind::Chat => "Story chat".to_string(),
            StorySessionKind::Workshop => "Workshop".to_string(),
            StorySessionKind::Planning => "Snowflake coach".to_string(),
        }
    } else {
        title.trim().chars().take(120).collect()
    };
    append(
        open,
        &id,
        &Record::Session {
            schema_version: STORY_SESSION_SCHEMA_VERSION,
            id: id.clone(),
            title: title.clone(),
            created_at: now.clone(),
            kind,
        },
    )?;
    let anchor = default_anchor(open, &attachments);
    append(
        open,
        &id,
        &Record::Context {
            at: now,
            attachments,
            anchor,
            outside_tools: Vec::new(),
        },
    )?;
    crate::chats::record_session(open, &session_rel(&id)?, STORY_CHAT_JOB, "research")?;
    load_session(open, &id)
}

/// Replace the attachments, anchor, and outside tools. An anchor the writer did
/// not choose follows the earliest attachment.
pub fn set_context(
    open: &OpenUniverse,
    id: &str,
    attachments: Vec<StoryAttachment>,
    anchor: Option<StoryAnchor>,
    outside_tools: Vec<String>,
) -> Result<StorySession> {
    load_session(open, id)?;
    let anchor = match anchor {
        Some(a) if a.chosen => a,
        Some(a) => StoryAnchor {
            published: a.published,
            ..default_anchor(open, &attachments)
        },
        None => default_anchor(open, &attachments),
    };
    append(
        open,
        id,
        &Record::Context {
            at: crate::open::now_rfc3339(),
            attachments,
            anchor,
            outside_tools,
        },
    )?;
    load_session(open, id)
}

/// Set the session's provider and model (`None` follows the default saved
/// provider) and its answer reserve. The caller checks the provider is saved.
pub fn set_model(
    open: &OpenUniverse,
    id: &str,
    model: Option<StoryModel>,
    reserve: ReserveSize,
) -> Result<StorySession> {
    load_session(open, id)?;
    let model = model.and_then(|m| {
        let provider = m.provider.trim().to_string();
        let model_id = m.model_id.trim().chars().take(200).collect::<String>();
        (!provider.is_empty() && !model_id.is_empty()).then_some(StoryModel { provider, model_id })
    });
    append(
        open,
        id,
        &Record::Model {
            at: crate::open::now_rfc3339(),
            model,
            reserve,
        },
    )?;
    load_session(open, id)
}

/// Set the plan step a Snowflake session follows. `None` clears it.
pub fn set_plan(open: &OpenUniverse, id: &str, plan: Option<StoryPlan>) -> Result<StorySession> {
    load_session(open, id)?;
    if let Some(p) = &plan {
        let book_ok = open
            .universe
            .books
            .iter()
            .any(|b| b.id == p.book_id || b.slug == p.book_id);
        if !book_ok
            || p.step.is_empty()
            || p.step.len() > 80
            || p.step.chars().any(char::is_control)
        {
            return Err(Error::InvalidWork(
                "unknown plan step for this session".into(),
            ));
        }
    }
    append(
        open,
        id,
        &Record::Plan {
            at: crate::open::now_rfc3339(),
            plan,
        },
    )?;
    load_session(open, id)
}

pub fn rename_session(open: &OpenUniverse, id: &str, title: &str) -> Result<StorySession> {
    load_session(open, id)?;
    append(
        open,
        id,
        &Record::Title {
            at: crate::open::now_rfc3339(),
            title: title.trim().chars().take(120).collect(),
        },
    )?;
    load_session(open, id)
}

/// Append one turn. The writer's text is stored as typed; secret-shaped
/// strings are not rewritten. No API key ever reaches this function.
pub fn append_turn(open: &OpenUniverse, id: &str, turn: StoryTurn) -> Result<()> {
    load_session(open, id)?;
    append(
        open,
        id,
        &Record::Turn {
            turn: Box::new(turn),
        },
    )
}

pub fn load_session(open: &OpenUniverse, id: &str) -> Result<StorySession> {
    let rel = session_rel(id)?;
    let path = open.jail.resolve(&rel)?;
    let text = fs::read_to_string(&path)?;
    let mut session: Option<StorySession> = None;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let Ok(record) = serde_json::from_str::<Record>(line) else {
            continue;
        };
        match record {
            Record::Session {
                schema_version,
                id,
                title,
                created_at,
                kind,
            } => {
                if schema_version != STORY_SESSION_SCHEMA_VERSION {
                    return Err(Error::UnsupportedSchema(schema_version));
                }
                session = Some(StorySession {
                    schema_version,
                    id,
                    title,
                    updated_at: created_at.clone(),
                    created_at,
                    attachments: Vec::new(),
                    anchor: StoryAnchor::default(),
                    outside_tools: Vec::new(),
                    kind,
                    model: None,
                    reserve: ReserveSize::Auto,
                    plan: None,
                    turns: Vec::new(),
                });
            }
            Record::Context {
                at,
                attachments,
                anchor,
                outside_tools,
            } => {
                if let Some(s) = session.as_mut() {
                    s.attachments = attachments;
                    s.anchor = anchor;
                    s.outside_tools = outside_tools;
                    s.updated_at = at;
                }
            }
            Record::Model { at, model, reserve } => {
                if let Some(s) = session.as_mut() {
                    s.model = model;
                    s.reserve = reserve;
                    s.updated_at = at;
                }
            }
            Record::Plan { at, plan } => {
                if let Some(s) = session.as_mut() {
                    s.plan = plan;
                    s.updated_at = at;
                }
            }
            Record::Title { at, title } => {
                if let Some(s) = session.as_mut() {
                    s.title = title;
                    s.updated_at = at;
                }
            }
            Record::Turn { turn } => {
                if let Some(s) = session.as_mut() {
                    s.updated_at = turn.at.clone();
                    s.turns.push(*turn);
                }
            }
        }
    }
    session.ok_or_else(|| Error::Json(format!("{rel} has no session record")))
}

/// Sessions, newest first.
pub fn list_sessions(open: &OpenUniverse) -> Result<Vec<StorySessionMeta>> {
    let dir = open.root().join(STORY_DIR);
    let mut out = Vec::new();
    if !dir.is_dir() {
        return Ok(out);
    }
    for entry in fs::read_dir(&dir)?.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(id) = name.strip_suffix(".jsonl") else {
            continue;
        };
        if let Ok(s) = load_session(open, id) {
            out.push(StorySessionMeta {
                id: s.id,
                title: s.title,
                updated_at: s.updated_at,
                turns: s.turns.len() as u32,
                kind: s.kind,
            });
        }
    }
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
    Ok(out)
}

/// Delete a session file and its index row.
pub fn delete_session(open: &OpenUniverse, id: &str) -> Result<()> {
    let rel = session_rel(id)?;
    let path = open.jail.resolve(&rel)?;
    if path.is_file() {
        fs::remove_file(path)?;
    }
    crate::chats::forget_session(open, &rel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{close, create};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-story-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn visible_prose_drops_comments_and_keywords() {
        let body = "# Chapter\n@pov: Mara\n%~ ignored\n% a note to self\n%Synopsis: Mara wakes.\nHe rose.\n";
        let text = visible_prose(body);
        assert_eq!(text, "# Chapter\nSynopsis: Mara wakes.\nHe rose.");
        assert!(!text.contains("note to self"));
        assert!(!text.contains("@pov"));
    }

    fn novel(open: &mut OpenUniverse) -> (String, Vec<OutlineNode>) {
        let book = crate::book::create_book(open, "Harbor", "harbor").unwrap();
        let nodes = crate::work::book_outline(open, &book.id).unwrap();
        (book.id, nodes)
    }

    #[test]
    fn a_novel_resolves_to_documents_without_work_json() {
        let parent = tmp();
        let mut open = create(&parent, "Story").unwrap();
        let (book_id, nodes) = novel(&mut open);
        let book = find_book(&open.universe, &book_id).unwrap().clone();
        assert!(!open
            .jail
            .resolve(crate::work::work_rel(&book))
            .unwrap()
            .exists());
        let att = StoryAttachment {
            kind: StoryAttachmentKind::Book,
            book_id: Some(book_id.clone()),
            handle: None,
            compendium_id: None,
            pinned: false,
        };
        let resolved = resolve_attachment(&open, &att, None).unwrap();
        let docs = nodes.iter().filter(|n| is_prose(n)).count();
        assert_eq!(resolved.catalog.sources.len(), docs);
        assert_eq!(resolved.catalog.level_label, "Book");
        for s in &resolved.catalog.sources {
            assert!(s.path.ends_with(".nwd"), "{}", s.path);
            assert!(!s.path.ends_with("work.json") && !s.path.ends_with(".nwx"));
            assert_eq!(
                s.bytes,
                resolved.texts[resolved
                    .catalog
                    .sources
                    .iter()
                    .position(|x| x == s)
                    .unwrap()]
                .len() as u64
            );
        }
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn hidden_compendium_entry_needs_its_own_attachment() {
        let parent = tmp();
        let mut open = create(&parent, "Story").unwrap();
        let (book_id, _) = novel(&mut open);
        let read = crate::compendium::create(&mut open, "character", "Mara Sen").unwrap();
        let mut entry = read.entry.clone();
        entry.include_in_ai = Some(false);
        crate::compendium::write_fields(&mut open, entry.clone(), &read.entry_hash).unwrap();
        crate::compendium::write_text(&mut open, &entry.id, "Secret twin.\n", &read.hash).unwrap();

        let book = StoryAttachment {
            kind: StoryAttachmentKind::Book,
            book_id: Some(book_id),
            handle: None,
            compendium_id: None,
            pinned: false,
        };
        let resolved = resolve_attachment(&open, &book, None).unwrap();
        assert!(resolved.texts.iter().all(|t| !t.contains("Secret twin")));

        let own = StoryAttachment {
            kind: StoryAttachmentKind::Compendium,
            book_id: None,
            handle: None,
            compendium_id: Some(entry.id.clone()),
            pinned: false,
        };
        let resolved = resolve_attachment(&open, &own, None).unwrap();
        assert!(resolved.texts[0].contains("Secret twin"));
        assert!(story_sources(&open, &own, true).is_err(), "MCP hides it");
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn sessions_round_trip_and_keep_the_writers_text() {
        let parent = tmp();
        let mut open = create(&parent, "Story").unwrap();
        let (book_id, _) = novel(&mut open);
        let att = StoryAttachment {
            kind: StoryAttachmentKind::Book,
            book_id: Some(book_id),
            handle: None,
            compendium_id: None,
            pinned: true,
        };
        let s = create_session(&open, "Pacing", vec![att]).unwrap();
        assert!(
            s.anchor.handle.is_some(),
            "anchor follows the earliest scene"
        );
        let secret = "my key is xai-ABCDEF0123456789";
        append_turn(
            &open,
            &s.id,
            StoryTurn {
                id: "t1".into(),
                role: aa_ipc::StoryRole::Writer,
                text: secret.into(),
                at: crate::open::now_rfc3339(),
                report: None,
                proposals: vec![],
                applied: vec![],
                error: None,
            },
        )
        .unwrap();
        let root = open.root().to_path_buf();
        close(&open).unwrap();
        let open = crate::open::open(&root, false).unwrap();
        let back = load_session(&open, &s.id).unwrap();
        assert_eq!(back.turns.len(), 1);
        assert_eq!(back.turns[0].text, secret, "stored as the writer typed it");
        assert_eq!(list_sessions(&open).unwrap()[0].title, "Pacing");
        let idx = fs::read_to_string(root.join("chats/index.json")).unwrap();
        assert!(idx.contains("chats/story/") && idx.contains("story-chat"));
        let raw = fs::read_to_string(root.join(format!("chats/story/{}.jsonl", s.id))).unwrap();
        assert!(!raw.contains("Mara"), "no prose copied into the log");
        delete_session(&open, &s.id).unwrap();
        assert!(list_sessions(&open).unwrap().is_empty());
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_workshop_session_keeps_its_kind_model_and_reserve() {
        let parent = tmp();
        let open = create(&parent, "Story").unwrap();
        let s = create_session_kind(&open, "", vec![], StorySessionKind::Workshop).unwrap();
        assert_eq!(s.kind, StorySessionKind::Workshop);
        assert_eq!(s.title, "Workshop");
        assert!(s.model.is_none());
        let s = set_model(
            &open,
            &s.id,
            Some(StoryModel {
                provider: "anthropic".into(),
                model_id: " claude-opus-5-5 ".into(),
            }),
            ReserveSize::Long,
        )
        .unwrap();
        assert_eq!(s.model.as_ref().unwrap().model_id, "claude-opus-5-5");
        assert_eq!(s.reserve, ReserveSize::Long);
        // An empty model id follows the default provider again.
        let s = set_model(
            &open,
            &s.id,
            Some(StoryModel {
                provider: "anthropic".into(),
                model_id: "  ".into(),
            }),
            ReserveSize::Auto,
        )
        .unwrap();
        assert!(s.model.is_none());
        let raw =
            fs::read_to_string(open.root().join(format!("chats/story/{}.jsonl", s.id))).unwrap();
        assert!(
            !raw.to_ascii_lowercase().contains("key"),
            "no key field in the log: {raw}"
        );
        assert_eq!(
            list_sessions(&open).unwrap()[0].kind,
            StorySessionKind::Workshop
        );
        // A chat session's header has no kind field, so older builds read it.
        let chat = create_session(&open, "c", vec![]).unwrap();
        let raw =
            fs::read_to_string(open.root().join(format!("chats/story/{}.jsonl", chat.id))).unwrap();
        assert!(!raw.lines().next().unwrap().contains("kind"));
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn session_ids_cannot_escape() {
        assert!(session_rel("../x").is_err());
        assert!(session_rel("a/b").is_err());
        assert!(session_rel("story_01").is_ok());
    }
}
