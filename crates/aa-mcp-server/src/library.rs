//! Library, structure, and spelling calls for the MCP server.
//!
//! Reads return JSON. Structure tools only enqueue. Spell dictionary changes
//! write `universe.json` and do not enqueue.

use aa_agent::JobHost;
use aa_ipc::{
    PatchAuthor, PatchKind, PatchRecord, PatchStatus, SpellDialect, SpellHit, StructureOp,
};
use serde::Serialize;
use universe::OpenUniverse;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BookTreeView {
    book_id: String,
    form: String,
    tree: serde_json::Value,
}

/// `book_tree`'s JSON around a tree already read: `{ bookId, form, tree }`. The window's
/// command returns the tree alone, so the host runs it and this adds what only MCP reports,
/// the canonical book id and the form from `work.json` (no file is a novel).
pub fn book_tree_view(
    open: &OpenUniverse,
    book_id: &str,
    tree: serde_json::Value,
) -> Result<String, String> {
    let form = universe::work_form(open, book_id).map_err(|err| err.to_string())?;
    serde_json::to_string(&BookTreeView {
        book_id: canonical_book_id(open, book_id),
        form,
        tree,
    })
    .map_err(|err| err.to_string())
}

pub fn read_json(
    open: &OpenUniverse,
    tool: &str,
    book_id: &str,
    handle: &str,
) -> Result<String, String> {
    let value = match tool {
        "universe_current" => serde_json::to_value(open.dto()).map_err(|err| err.to_string())?,
        "book_tree" => {
            let tree = universe::book_tree(open, book_id).map_err(|err| err.to_string())?;
            let tree = serde_json::to_value(tree).map_err(|err| err.to_string())?;
            return book_tree_view(open, book_id, tree);
        }
        "story_sources" => {
            let attachment = if let Some(id) = handle.strip_prefix("compendium:") {
                aa_ipc::StoryAttachment {
                    kind: aa_ipc::StoryAttachmentKind::Compendium,
                    book_id: Some(book_id.to_string()),
                    handle: None,
                    compendium_id: Some(id.to_string()),
                    pinned: false,
                }
            } else {
                aa_ipc::StoryAttachment {
                    kind: if handle.is_empty() {
                        aa_ipc::StoryAttachmentKind::Book
                    } else {
                        aa_ipc::StoryAttachmentKind::Item
                    },
                    book_id: Some(book_id.to_string()),
                    handle: (!handle.is_empty()).then(|| handle.to_string()),
                    compendium_id: None,
                    pinned: false,
                }
            };
            // Hidden entries stay hidden from outside agents (DD4).
            serde_json::to_value(
                universe::story_sources(open, &attachment, true).map_err(|err| err.to_string())?,
            )
            .map_err(|err| err.to_string())?
        }
        "book_board" => serde_json::to_value(
            universe::book_board(open, book_id).map_err(|err| err.to_string())?,
        )
        .map_err(|err| err.to_string())?,
        "book_list_tags" => {
            serde_json::to_value(universe::list_tags(open, book_id).map_err(|err| err.to_string())?)
                .map_err(|err| err.to_string())?
        }
        "holdings_tree" => {
            serde_json::to_value(universe::holdings_tree(open).map_err(|err| err.to_string())?)
                .map_err(|err| err.to_string())?
        }
        "holdings_departure" => serde_json::to_value(
            universe::holdings_departure(open, book_id, handle).map_err(|err| err.to_string())?,
        )
        .map_err(|err| err.to_string())?,
        "orphans_list" => {
            serde_json::to_value(universe::list_orphans(open).map_err(|err| err.to_string())?)
                .map_err(|err| err.to_string())?
        }
        _ => return Err(format!("{tool} is not available")),
    };
    serde_json::to_string(&value).map_err(|err| err.to_string())
}

pub fn spell_lint(open: &OpenUniverse, text: &str, extra: &[String]) -> Result<String, String> {
    let settings = universe::effective_settings(&open.universe);
    if !settings.spell_enabled.unwrap_or(true) {
        return Ok("[]".into());
    }
    let mut words = settings.spell_words.clone().unwrap_or_default();
    words.extend(universe::spell_lexicon(open));
    words.extend(extra.iter().cloned());
    let hits = aa_spell::lint_nwd(
        text,
        &words,
        map_dialect(settings.spell_dialect.unwrap_or_default()),
    );
    let out: Vec<SpellHit> = hits
        .into_iter()
        .map(|hit| SpellHit {
            from: hit.from,
            to: hit.to,
            word: hit.word,
            suggestions: hit.suggestions,
        })
        .collect();
    serde_json::to_string(&out).map_err(|err| err.to_string())
}

pub fn spell_add(open: &mut OpenUniverse, word: &str) -> Result<String, String> {
    let settings = universe::add_spell_word(open, word).map_err(|err| err.to_string())?;
    serde_json::to_string(&settings).map_err(|err| err.to_string())
}

pub fn spell_remove(open: &mut OpenUniverse, word: &str) -> Result<String, String> {
    let settings = universe::remove_spell_word(open, word).map_err(|err| err.to_string())?;
    serde_json::to_string(&settings).map_err(|err| err.to_string())
}

pub fn enqueue(host: &JobHost, summary: &str, op: StructureOp) -> String {
    let summary = summary.trim();
    if summary.is_empty() {
        return "enqueue failed: summary is required".into();
    }
    let rec = PatchRecord {
        schema_version: 1,
        id: String::new(),
        created_at: String::new(),
        job: host.job,
        status: PatchStatus::Pending,
        kind: PatchKind::Structure,
        files: Vec::new(),
        session_id: Some(host.session_id.clone()),
        group_id: None,
        summary: Some(summary.to_string()),
        findings: Vec::new(),
        author: Some(PatchAuthor::Agent),
        origin: None,
        structure: Some(op),
    };
    match (host.enqueue)(rec) {
        Ok(queued) => queued.reply(),
        Err(err) => format!("enqueue failed: {err}"),
    }
}

fn canonical_book_id(open: &OpenUniverse, book_id: &str) -> String {
    open.universe
        .books
        .iter()
        .find(|book| book.id == book_id || book.slug == book_id)
        .map(|book| book.id.clone())
        .unwrap_or_else(|| book_id.to_string())
}

fn map_dialect(dialect: SpellDialect) -> aa_spell::Dialect {
    match dialect {
        SpellDialect::American => aa_spell::Dialect::American,
        SpellDialect::British => aa_spell::Dialect::British,
        SpellDialect::Canadian => aa_spell::Dialect::Canadian,
        SpellDialect::Australian => aa_spell::Dialect::Australian,
        SpellDialect::Indian => aa_spell::Dialect::Indian,
    }
}
