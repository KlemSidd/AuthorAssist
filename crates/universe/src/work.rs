//! `books/<slug>/work.json`: the form of a work, its level labels, node
//! roles, and release data.
//!
//! A missing file is a novel with today's labels. Opening a universe writes
//! nothing. Only a user command writes this file; no `propose_*` tool can.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::fs;

use aa_ipc::{
    BookRef, CollectionKind, LengthScheme, NodeMeta, ReleaseState, Universe, WorkForm, WorkInfo,
    WorkLevel, WorkLevelKind, WorkLevels, WorkMeta, WORK_LABEL_MAX, WORK_SCHEMA_VERSION,
};
use nw_format::{atomic_write_str, ItemClass, ItemType, NwxItem, NwxTree, PROJECT_FILE};

use crate::error::{Error, Result};
use crate::json::work_to_canonical_json;
use crate::open::OpenUniverse;

pub const WORK_FILE: &str = "work.json";

/// Separates a work from one of its groups in a plan scope:
/// `<bookId>#<groupHandle>` is the plan for one serial season or one story
/// of a written-as-one collection (docs/snowflake-design.md § Every form).
pub const SCOPE_SEP: char = '#';
/// `work.json` key for group plans, kept in `extra` so older builds keep it.
const GROUP_PLANS: &str = "plans";
/// Node key naming the group a plan note belongs to.
const PLAN_GROUP: &str = "planGroup";

/// A plan scope's work and group.
pub fn split_scope(id: &str) -> (&str, Option<&str>) {
    match id.split_once(SCOPE_SEP) {
        Some((book, group)) if !group.is_empty() => (book, Some(group)),
        Some((book, _)) => (book, None),
        None => (id, None),
    }
}

/// The work for an id or a plan scope.
pub(crate) fn find_book<'a>(universe: &'a Universe, book_id: &str) -> Result<&'a BookRef> {
    let book_id = split_scope(book_id).0;
    universe
        .books
        .iter()
        .find(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))
}

/// The work for a plan scope, carrying the scope as its id so plan code
/// passes it through to [`load_stored`] and [`save`].
pub(crate) fn find_scope(universe: &Universe, id: &str) -> Result<BookRef> {
    let mut book = find_book(universe, id)?.clone();
    if let (_, Some(group)) = split_scope(id) {
        book.id = format!("{}{SCOPE_SEP}{group}", book.id);
    }
    Ok(book)
}

/// The group a plan note belongs to, if any.
pub fn node_plan_group(node: &aa_ipc::NodeMeta) -> Option<&str> {
    node.extra.get(PLAN_GROUP).and_then(|v| v.as_str())
}

/// The work as one plan scope sees it: that scope's plan, its own plan
/// notes, and every other node. Plan notes of other scopes are hidden.
pub fn project_scope(mut work: WorkMeta, group: Option<&str>) -> WorkMeta {
    work.nodes
        .retain(|_, n| n.role != Some(aa_ipc::NodeRole::Plan) || node_plan_group(n) == group);
    if let Some(group) = group {
        work.plan = work
            .extra
            .get(GROUP_PLANS)
            .and_then(|m| m.get(group))
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        work.extra.remove(GROUP_PLANS);
    }
    work
}

/// Put one scope's view back into the stored record.
fn merge_scope(stored: WorkMeta, view: WorkMeta, group: Option<&str>) -> WorkMeta {
    let mut out = view;
    // Plan notes of other scopes come back unchanged.
    for (h, n) in &stored.nodes {
        if n.role == Some(aa_ipc::NodeRole::Plan) && node_plan_group(n) != group {
            out.nodes.entry(h.clone()).or_insert_with(|| n.clone());
        }
    }
    if let Some(group) = group {
        for n in out.nodes.values_mut() {
            if n.role == Some(aa_ipc::NodeRole::Plan) && node_plan_group(n).is_none() {
                n.extra
                    .insert(PLAN_GROUP.into(), serde_json::Value::String(group.into()));
            }
        }
        let mut plans = stored
            .extra
            .get(GROUP_PLANS)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        match out.plan.take().and_then(|p| serde_json::to_value(p).ok()) {
            Some(v) => {
                plans.insert(group.into(), v);
            }
            None => {
                plans.remove(group);
            }
        }
        out.plan = stored.plan;
        if plans.is_empty() {
            out.extra.remove(GROUP_PLANS);
        } else {
            out.extra
                .insert(GROUP_PLANS.into(), serde_json::Value::Object(plans));
        }
    } else if let Some(plans) = stored.extra.get(GROUP_PLANS) {
        out.extra
            .entry(GROUP_PLANS.to_string())
            .or_insert_with(|| plans.clone());
    }
    out
}

/// Group handles that have a plan, for the Plan view's picker.
pub fn group_plans(open: &OpenUniverse, book_id: &str) -> Result<Vec<String>> {
    Ok(load_raw(open, book_id)?
        .and_then(|w| {
            w.extra
                .get(GROUP_PLANS)
                .and_then(|v| v.as_object().cloned())
        })
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default())
}

/// The stored record with every scope's plan and notes, or `None`.
pub fn load_raw(open: &OpenUniverse, book_id: &str) -> Result<Option<WorkMeta>> {
    let book = find_book(&open.universe, book_id)?;
    let path = open.jail.resolve(work_rel(book))?;
    match fs::read_to_string(&path) {
        Ok(text) => Ok(Some(parse(&text)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn work_rel(book: &BookRef) -> String {
    format!("{}/{WORK_FILE}", book.path.trim_end_matches('/'))
}

fn levels(
    group: WorkLevel,
    title: &str,
    unit: WorkLevel,
    scene: &str,
    section: WorkLevel,
) -> WorkLevels {
    WorkLevels {
        group,
        title: WorkLevel::new(title, true),
        unit,
        scene: WorkLevel::new(scene, true),
        section,
        extra: serde_json::Map::new(),
    }
}

/// Today's novel: Act / Title page / Chapter / Scene / Section.
pub fn default_novel() -> WorkMeta {
    preset(WorkForm::Novel, None)
}

/// The record a new work of `form` starts with. Presets set labels; they
/// never lock the structure.
pub fn preset(form: WorkForm, collection: Option<CollectionKind>) -> WorkMeta {
    let off = |label: &str| WorkLevel::new(label, false);
    let on = |label: &str| WorkLevel::new(label, true);
    let levels = match form {
        WorkForm::Novel | WorkForm::Custom => levels(
            on("Act"),
            "Title page",
            on("Chapter").numbered(),
            "Scene",
            on("Section"),
        ),
        WorkForm::Novella => levels(
            on("Part"),
            "Title page",
            on("Chapter").numbered(),
            "Scene",
            on("Section"),
        ),
        WorkForm::Novelette => levels(
            on("Part"),
            "Title page",
            on("Section"),
            "Scene",
            off("Beat"),
        ),
        WorkForm::ShortStory => levels(
            off("Part"),
            "Title page",
            off("Chapter"),
            "Scene",
            off("Section"),
        ),
        WorkForm::Flash => levels(
            off("Part"),
            "Title page",
            off("Chapter"),
            "Piece",
            off("Section"),
        ),
        WorkForm::Serial => levels(
            on("Season"),
            "Title page",
            on("Episode").numbered(),
            "Scene",
            off("Beat"),
        ),
        WorkForm::Collection => match collection {
            Some(CollectionKind::Compiled) => {
                let mut l = levels(
                    off("Part"),
                    "Title page",
                    off("Story"),
                    "Scene",
                    off("Section"),
                );
                l.scene.use_ = false;
                l
            }
            _ => levels(
                on("Story"),
                "Title page",
                on("Chapter").numbered(),
                "Scene",
                on("Section"),
            ),
        },
    };
    let collection_kind = match form {
        WorkForm::Collection => Some(collection.unwrap_or(CollectionKind::WrittenAsOne)),
        _ => None,
    };
    WorkMeta {
        schema_version: WORK_SCHEMA_VERSION,
        form,
        levels,
        length_scheme: LengthScheme::Sfwa,
        target_words: None,
        publication: None,
        collection_kind,
        omnibus_order: None,
        nodes: BTreeMap::new(),
        members: Vec::new(),
        plan: None,
        extra: serde_json::Map::new(),
    }
}

/// Parse `work.json` text. A newer `schemaVersion` still reads, so labels
/// show, but [`save`] refuses to write over it.
pub fn parse(text: &str) -> Result<WorkMeta> {
    serde_json::from_str(text).map_err(|e| Error::InvalidWork(e.to_string()))
}

/// The stored record, or `None` when the book has no `work.json`.
/// For a plan scope (`<bookId>#<group>`), that scope's view
/// ([`project_scope`]); for a plain id, the work's own plan.
pub fn load_stored(open: &OpenUniverse, book_id: &str) -> Result<Option<WorkMeta>> {
    let group = split_scope(book_id).1;
    Ok(load_raw(open, book_id)?.map(|w| project_scope(w, group)))
}

/// The work record. A missing file is [`default_novel`]. Node keys whose
/// handle is no longer in the outline are dropped from the reply (the file
/// is pruned on the next user write).
pub fn load(open: &OpenUniverse, book_id: &str) -> Result<WorkMeta> {
    Ok(info(open, book_id)?.work)
}

pub fn info(open: &OpenUniverse, book_id: &str) -> Result<WorkInfo> {
    let book = find_book(&open.universe, book_id)?.clone();
    let Some(mut work) = load_stored(open, book_id)? else {
        return Ok(WorkInfo {
            book_id: book.id,
            stored: false,
            work: default_novel(),
            editable: true,
        });
    };
    if let Some(live) = live_handles(open, &book) {
        prune(&mut work, &live);
    }
    Ok(WorkInfo {
        book_id: book.id,
        stored: true,
        work,
        editable: true,
    })
}

/// Handles in the book's outline, from `nwProject.nwx` alone (no scene body).
fn live_handles(open: &OpenUniverse, book: &BookRef) -> Option<HashSet<String>> {
    let root = open.jail.resolve(&book.path).ok()?;
    let tree = NwxTree::read_file(root.join(PROJECT_FILE)).ok()?;
    Some(tree.items.into_iter().map(|i| i.handle).collect())
}

/// A manuscript document that was already in the book cannot become a recap.
/// A recap document is created first, then marked, so its `.nwd` is newer
/// than `work.json`.
fn refuse_scene_recap(
    open: &OpenUniverse,
    book: &BookRef,
    prev: Option<&WorkMeta>,
    work: &WorkMeta,
) -> Result<()> {
    let Ok(nodes) = book_outline(open, &book.id) else {
        return Ok(());
    };
    let work_path = open.jail.resolve(work_rel(book))?;
    let work_time = std::fs::metadata(&work_path)
        .and_then(|m| m.modified())
        .ok();
    for node in &nodes {
        if work.role(&node.handle) != Some(aa_ipc::NodeRole::Recap) {
            continue;
        }
        if prev.and_then(|w| w.role(&node.handle)) == Some(aa_ipc::NodeRole::Recap) {
            continue;
        }
        let nwd = open
            .jail
            .resolve(format!("{}/content/{}.nwd", book.path, node.handle))?;
        let nwd_time = std::fs::metadata(&nwd).and_then(|m| m.modified()).ok();
        let created_as_recap = match (work_time, nwd_time) {
            (Some(work_time), Some(nwd_time)) => nwd_time > work_time,
            _ => false,
        };
        if !created_as_recap {
            return Err(Error::InvalidWork(
                "a manuscript scene cannot be marked as a recap".into(),
            ));
        }
    }
    Ok(())
}

fn prune(work: &mut WorkMeta, live: &HashSet<String>) {
    work.nodes
        .retain(|handle, node| live.contains(handle) && !node.is_empty());
    for node in work.nodes.values_mut() {
        if let Some(of) = node.recap_of.as_mut() {
            of.retain(|h| live.contains(h));
        }
    }
}

/// Labels are trimmed, non-empty, and capped. Release state stays coherent.
pub fn validate(work: &WorkMeta) -> Result<()> {
    if work.schema_version != WORK_SCHEMA_VERSION {
        return Err(Error::UnsupportedSchema(work.schema_version));
    }
    for kind in [
        WorkLevelKind::Group,
        WorkLevelKind::Title,
        WorkLevelKind::Unit,
        WorkLevelKind::Scene,
        WorkLevelKind::Section,
    ] {
        let label = &work.levels.get(kind).label;
        let trimmed = label.trim();
        if trimmed.is_empty() {
            return Err(Error::InvalidWork(format!("{kind:?} label is empty")));
        }
        if trimmed.chars().count() > WORK_LABEL_MAX || trimmed.chars().any(char::is_control) {
            return Err(Error::InvalidWork(format!(
                "{kind:?} label must be at most {WORK_LABEL_MAX} characters on one line"
            )));
        }
    }
    for (handle, node) in &work.nodes {
        if !nw_format::is_handle(handle) {
            return Err(Error::InvalidWork(format!(
                "node key {handle} is not a handle"
            )));
        }
        if let Some(release) = &node.release {
            match release.state {
                ReleaseState::Draft => {}
                ReleaseState::Scheduled => {
                    if release.scheduled_at.as_deref().is_none_or(str::is_empty) {
                        return Err(Error::InvalidWork(format!(
                            "{handle} is scheduled without scheduledAt"
                        )));
                    }
                }
                ReleaseState::Published => {
                    if release.published_at.as_deref().is_none_or(str::is_empty) {
                        return Err(Error::InvalidWork(format!(
                            "{handle} is published without publishedAt"
                        )));
                    }
                }
            }
            for at in [&release.scheduled_at, &release.published_at]
                .into_iter()
                .flatten()
            {
                if chrono_like(at).is_none() {
                    return Err(Error::InvalidWork(format!(
                        "{handle}: {at} is not RFC 3339"
                    )));
                }
            }
            for link in release.links.iter().flatten() {
                let url = link.url.trim();
                if !(url.starts_with("https://") || url.starts_with("http://")) {
                    return Err(Error::InvalidWork(format!(
                        "{handle}: link {url} must be http(s)"
                    )));
                }
            }
        }
    }
    for member in &work.members {
        if member.book_id.trim().is_empty() {
            return Err(Error::InvalidWork("member without bookId".into()));
        }
    }
    Ok(())
}

/// Minimal RFC 3339 shape check (`YYYY-MM-DDTHH:MM:SS` plus a zone).
pub(crate) fn chrono_like(text: &str) -> Option<()> {
    let b = text.as_bytes();
    let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    let at = |i: usize, c: u8| b.get(i) == Some(&c);
    let shape = [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
        .into_iter()
        .all(digit)
        && at(4, b'-')
        && at(7, b'-')
        && (at(10, b'T') || at(10, b't'))
        && at(13, b':')
        && at(16, b':');
    let zone = text.get(19..)?;
    let zoned =
        zone.ends_with('Z') || zone.ends_with('z') || zone.contains('+') || zone.contains('-');
    (shape && zoned).then_some(())
}

fn normalize(work: &mut WorkMeta) {
    for kind in [
        WorkLevelKind::Group,
        WorkLevelKind::Title,
        WorkLevelKind::Unit,
        WorkLevelKind::Scene,
        WorkLevelKind::Section,
    ] {
        let level = work.levels.get_mut(kind);
        level.label = level.label.trim().to_string();
    }
    for node in work.nodes.values_mut() {
        if let Some(release) = node.release.as_mut() {
            if release.links.as_ref().is_some_and(Vec::is_empty) {
                release.links = None;
            }
        }
    }
    for member in &mut work.members {
        member.book_id = member.book_id.trim().to_string();
        if let Some(t) = member.title_override.as_mut() {
            *t = t.trim().to_string();
        }
        if member.title_override.as_deref() == Some("") {
            member.title_override = None;
        }
    }
}

/// Write `work.json` for a book. The caller holds `write_mu`. Honors the
/// book's `nwProject.lock`, prunes stale and empty nodes, and writes
/// canonical JSON atomically.
pub fn save(open: &mut OpenUniverse, book_id: &str, work: WorkMeta) -> Result<WorkInfo> {
    let book = find_book(&open.universe, book_id)?.clone();
    let group = split_scope(book_id).1;
    let prev = load_raw(open, &book.id)?;
    if let Some(prev) = &prev {
        if prev.schema_version > WORK_SCHEMA_VERSION {
            return Err(Error::UnsupportedSchema(prev.schema_version));
        }
    }
    let mut work = merge_scope(prev.clone().unwrap_or_else(default_novel), work, group);
    normalize(&mut work);
    crate::plan_sizing::resize(&mut work);
    validate(&work)?;
    let mut seen = HashSet::new();
    for member in &work.members {
        if member.book_id == book.id || member.book_id == book.slug {
            return Err(Error::InvalidWork(
                "a collection cannot include itself".into(),
            ));
        }
        if !seen.insert(member.book_id.clone()) {
            return Err(Error::InvalidWork(format!(
                "{} is listed twice in this collection",
                member.book_id
            )));
        }
    }
    let root = open.jail.resolve(&book.path)?;
    crate::nwd::honor_book_lock(open, &book.slug, &root, false)?;
    if let Some(live) = live_handles(open, &book) {
        prune(&mut work, &live);
    }
    refuse_scene_recap(open, &book, prev.as_ref(), &work)?;
    write_unchecked(open, &book, &work)?;
    Ok(WorkInfo {
        book_id: book.id,
        stored: true,
        work: project_scope(work, group),
        editable: true,
    })
}

/// Atomic canonical write with no lock or prune step. Holdings moves use it
/// inside their own transaction, after their own lock check.
pub(crate) fn write_unchecked(open: &OpenUniverse, book: &BookRef, work: &WorkMeta) -> Result<()> {
    let path = open.jail.resolve(work_rel(book))?;
    let text = work_to_canonical_json(work)?;
    atomic_write_str(path, &text)?;
    Ok(())
}

/// Raw `work.json` bytes in a project folder (a book or `holdings/`), for
/// rollback. `None` when absent.
pub(crate) fn raw_at(project_root: &std::path::Path) -> Result<Option<String>> {
    match fs::read_to_string(project_root.join(WORK_FILE)) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Put a [`raw_at`] snapshot back: rewrite the bytes, or remove a file that
/// did not exist before.
pub(crate) fn restore_at(project_root: &std::path::Path, snap: Option<&str>) -> Result<()> {
    let path = project_root.join(WORK_FILE);
    match snap {
        Some(text) => atomic_write_str(path, text)?,
        None => match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        },
    }
    Ok(())
}

/// Copy node metadata of moved items into the destination's `work.json`
/// under their new handles (Holdings moves, design § work.json). Writes the
/// destination only when something moved. A destination without a file
/// gets a novel record holding just those nodes, which reads the same as no
/// file for everything but the moved nodes.
pub(crate) fn carry_nodes(
    source_root: &std::path::Path,
    dest_root: &std::path::Path,
    map: &std::collections::HashMap<String, String>,
) -> Result<bool> {
    let Some(source_text) = raw_at(source_root)? else {
        return Ok(false);
    };
    let source = parse(&source_text)?;
    let moved: Vec<(String, NodeMeta)> = map
        .iter()
        .filter_map(|(old, new)| {
            let mut node = source.nodes.get(old)?.clone();
            if let Some(of) = node.recap_of.as_mut() {
                for h in of.iter_mut() {
                    if let Some(next) = map.get(h) {
                        *h = next.clone();
                    }
                }
            }
            Some((new.clone(), node))
        })
        .collect();
    if moved.is_empty() {
        return Ok(false);
    }
    let mut dest = match raw_at(dest_root)? {
        Some(text) => parse(&text)?,
        None => default_novel(),
    };
    if dest.schema_version > WORK_SCHEMA_VERSION {
        return Err(Error::UnsupportedSchema(dest.schema_version));
    }
    for (handle, node) in moved {
        dest.nodes.insert(handle, node);
    }
    atomic_write_str(dest_root.join(WORK_FILE), &work_to_canonical_json(&dest)?)?;
    Ok(true)
}

/// Drop node keys of items that left this project. Best effort after a
/// successful move: a stale key is ignored on read anyway.
pub(crate) fn drop_nodes(project_root: &std::path::Path, handles: &[String]) -> Result<()> {
    let Some(text) = raw_at(project_root)? else {
        return Ok(());
    };
    let mut work = parse(&text)?;
    let before = work.nodes.len();
    for h in handles {
        work.nodes.remove(h);
    }
    if work.nodes.len() != before && work.schema_version <= WORK_SCHEMA_VERSION {
        atomic_write_str(
            project_root.join(WORK_FILE),
            &work_to_canonical_json(&work)?,
        )?;
    }
    Ok(())
}

/// Whether the work in this folder leaves the `unit` level unused (a short
/// story or flash). Such a work may hold scenes under its title page.
pub(crate) fn unit_unused_at(project_root: &std::path::Path) -> bool {
    raw_at(project_root)
        .ok()
        .flatten()
        .and_then(|text| parse(&text).ok())
        .is_some_and(|work| !work.levels.unit.use_)
}

// ---------------------------------------------------------------------------
// Outline levels

/// One outline item classified into a level slot, in outline (story) order.
#[derive(Debug, Clone, PartialEq)]
pub struct OutlineNode {
    pub handle: String,
    pub parent: Option<String>,
    pub name: String,
    /// `None` for a document with no heading (`H0`).
    pub level: Option<WorkLevelKind>,
    pub is_file: bool,
    pub active: bool,
    /// A NOTE layout file (not prose).
    pub note: bool,
    pub word_count: u64,
    pub depth: usize,
}

pub(crate) fn novel_root_of(items: &[NwxItem]) -> Option<&NwxItem> {
    items
        .iter()
        .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Novel)
}

/// Level of one item under the Novel root: FOLDER is `group`, a file's
/// first heading picks `title`/`unit`/`scene`/`section`.
pub fn level_of(item: &NwxItem) -> Option<WorkLevelKind> {
    match item.item_type {
        ItemType::Folder => Some(WorkLevelKind::Group),
        ItemType::File => match item.meta.heading.as_deref() {
            Some("H1") => Some(WorkLevelKind::Title),
            Some("H2") => Some(WorkLevelKind::Unit),
            Some("H3") => Some(WorkLevelKind::Scene),
            Some("H4") => Some(WorkLevelKind::Section),
            _ => None,
        },
        _ => None,
    }
}

fn sorted_children<'a>(items: &'a [NwxItem], parent: &str) -> Vec<&'a NwxItem> {
    let mut kids: Vec<&NwxItem> = items
        .iter()
        .filter(|i| i.parent.as_deref() == Some(parent))
        .collect();
    kids.sort_by(|a, b| a.order.cmp(&b.order).then(a.handle.cmp(&b.handle)));
    kids
}

/// Pre-order walk of the Novel root. Trash and Template never appear (they
/// are other roots).
pub fn outline_nodes(tree: &NwxTree) -> Vec<OutlineNode> {
    let mut out = Vec::new();
    let Some(root) = novel_root_of(&tree.items) else {
        return out;
    };
    let mut stack: Vec<(&NwxItem, usize)> = sorted_children(&tree.items, &root.handle)
        .into_iter()
        .rev()
        .map(|i| (i, 0))
        .collect();
    let mut guard = 0usize;
    while let Some((item, depth)) = stack.pop() {
        guard += 1;
        if guard > 200_000 {
            break;
        }
        out.push(OutlineNode {
            handle: item.handle.clone(),
            parent: item.parent.clone(),
            name: item.name.clone(),
            level: level_of(item),
            is_file: item.item_type == ItemType::File,
            active: item.active != Some(false),
            note: item.layout == Some(nw_format::ItemLayout::Note),
            word_count: item.meta.word_count.unwrap_or(0),
            depth,
        });
        for kid in sorted_children(&tree.items, &item.handle).into_iter().rev() {
            stack.push((kid, depth + 1));
        }
    }
    out
}

/// Outline of a project folder from its `nwProject.nwx` only. For callers
/// that hold a path jail instead of an open universe (agent tools).
pub fn outline_at(project_root: &std::path::Path) -> Result<Vec<OutlineNode>> {
    let tree = NwxTree::read_file(project_root.join(PROJECT_FILE))?;
    Ok(outline_nodes(&tree))
}

/// Read a book's outline from `nwProject.nwx` only.
pub fn book_outline(open: &OpenUniverse, book_id: &str) -> Result<Vec<OutlineNode>> {
    let book = find_book(&open.universe, book_id)?;
    let root = open.jail.resolve(&book.path)?;
    let tree = NwxTree::read_file(root.join(PROJECT_FILE))?;
    Ok(outline_nodes(&tree))
}

/// Which level slots the outline actually uses (for toolbars and menus).
pub fn levels_in_use(work: &WorkMeta, nodes: &[OutlineNode]) -> Vec<WorkLevelKind> {
    let mut used: Vec<WorkLevelKind> = Vec::new();
    for kind in [
        WorkLevelKind::Group,
        WorkLevelKind::Title,
        WorkLevelKind::Unit,
        WorkLevelKind::Scene,
        WorkLevelKind::Section,
    ] {
        let flagged = work.levels.get(kind).use_;
        let present = nodes.iter().any(|n| n.level == Some(kind));
        if flagged || present {
            used.push(kind);
        }
    }
    used
}

// ---------------------------------------------------------------------------
// Release order (FD5). Pure functions; continuity never reads these.

/// `unit` handles in release order: `nodes[h].release.index` first, then
/// outline order among units without an index (and as the tie-break).
pub fn release_order_units(work: &WorkMeta, nodes: &[OutlineNode]) -> Vec<String> {
    let units: Vec<(usize, &OutlineNode)> = nodes
        .iter()
        .filter(|n| n.level == Some(WorkLevelKind::Unit) && !is_aside(work, &n.handle))
        .enumerate()
        .collect();
    let mut keyed: Vec<(Option<u32>, usize, String)> = units
        .iter()
        .map(|(pos, n)| {
            let idx = work.release(&n.handle).and_then(|r| r.index);
            (idx, *pos, n.handle.clone())
        })
        .collect();
    // Indexed units first by index, then unindexed units in outline order.
    // With nothing set, release order is outline order.
    keyed.sort_by_key(|(idx, pos, _)| (idx.is_none(), idx.unwrap_or(0), *pos));
    keyed.into_iter().map(|(_, _, h)| h).collect()
}

/// Recap and author-note documents are not episodes.
fn is_aside(work: &WorkMeta, handle: &str) -> bool {
    matches!(
        work.role(handle),
        Some(aa_ipc::NodeRole::Recap | aa_ipc::NodeRole::AuthorNote)
    )
}

/// 1-based release number of each unit, by [`release_order_units`].
pub fn release_numbers(work: &WorkMeta, nodes: &[OutlineNode]) -> BTreeMap<String, u32> {
    release_order_units(work, nodes)
        .into_iter()
        .enumerate()
        .map(|(i, h)| (h, i as u32 + 1))
        .collect()
}

/// The published unit with the highest release position, if any.
pub fn published_through(work: &WorkMeta, nodes: &[OutlineNode]) -> Option<String> {
    release_order_units(work, nodes).into_iter().rfind(|h| {
        work.release(h)
            .is_some_and(|r| r.state == ReleaseState::Published)
    })
}

/// Book ids in release order across works: `publication.releaseIndex`, then
/// `publication.publishedAt`, then `books[].order`.
pub fn release_order_works(universe: &Universe, works: &BTreeMap<String, WorkMeta>) -> Vec<String> {
    let mut books: Vec<&BookRef> = universe.books.iter().collect();
    books.sort_by(|a, b| {
        let pa = works.get(&a.id).and_then(|w| w.publication.as_ref());
        let pb = works.get(&b.id).and_then(|w| w.publication.as_ref());
        let ia = pa.and_then(|p| p.release_index);
        let ib = pb.and_then(|p| p.release_index);
        let by_index = match (ia, ib) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        by_index
            .then_with(|| {
                let da = pa.and_then(|p| p.published_at.as_deref());
                let db = pb.and_then(|p| p.published_at.as_deref());
                match (da, db) {
                    (Some(x), Some(y)) => x.cmp(y),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                }
            })
            .then(a.order.cmp(&b.order))
    });
    books.into_iter().map(|b| b.id.clone()).collect()
}

/// Every stored work record in the universe, keyed by book id. Books with
/// no file are absent.
pub fn load_all(open: &OpenUniverse) -> BTreeMap<String, WorkMeta> {
    let mut out = BTreeMap::new();
    for book in &open.universe.books {
        if let Ok(Some(work)) = load_stored(open, &book.id) {
            out.insert(book.id.clone(), work);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Counted words, length category, status (#158)

fn excluded_role(role: Option<aa_ipc::NodeRole>) -> bool {
    matches!(
        role,
        Some(
            aa_ipc::NodeRole::FrontMatter
                | aa_ipc::NodeRole::BackMatter
                | aa_ipc::NodeRole::Recap
                | aa_ipc::NodeRole::AuthorNote
        )
    )
}

/// Counted words: active DOCUMENT items under the Novel root, minus the
/// title page (the first H1 document at the root) and anything under a
/// front-matter, back-matter, recap, or author-note role. Trash and
/// Template are other roots, so the walk never sees them. nwx
/// `novelWords` is not touched.
pub fn counted_words(work: &WorkMeta, nodes: &[OutlineNode]) -> u64 {
    let title_page = nodes
        .iter()
        .find(|n| n.depth == 0 && n.is_file && n.level == Some(WorkLevelKind::Title))
        .map(|n| n.handle.as_str());
    let mut excluded: HashSet<&str> = HashSet::new();
    let mut inactive: HashSet<&str> = HashSet::new();
    let mut total = 0u64;
    for node in nodes {
        let parent_out = node.parent.as_deref().is_some_and(|p| excluded.contains(p));
        let parent_off = node.parent.as_deref().is_some_and(|p| inactive.contains(p));
        if parent_out || excluded_role(work.role(&node.handle)) {
            excluded.insert(node.handle.as_str());
            continue;
        }
        if parent_off || !node.active {
            inactive.insert(node.handle.as_str());
            continue;
        }
        if !node.is_file || node.note || Some(node.handle.as_str()) == title_page {
            continue;
        }
        total += node.word_count;
    }
    total
}

/// Half-open SFWA bands at 7,500, 17,500, and 40,000 words. Flash is under
/// 1,000 words (1,500 for `flash-1500`). `none` has no category.
pub fn length_category(words: u64, scheme: LengthScheme) -> Option<aa_ipc::LengthCategory> {
    use aa_ipc::LengthCategory as C;
    let flash = match scheme {
        LengthScheme::None => return None,
        LengthScheme::Flash1500 => 1_500,
        LengthScheme::Sfwa | LengthScheme::Flash1000 => 1_000,
    };
    Some(if words < flash {
        C::Flash
    } else if words < 7_500 {
        C::ShortStory
    } else if words < 17_500 {
        C::Novelette
    } else if words < 40_000 {
        C::Novella
    } else {
        C::Novel
    })
}

/// Work summary from `nwProject.nwx` and `work.json` only (no scene body).
pub fn status(open: &OpenUniverse, book_id: &str) -> Result<aa_ipc::WorkStatus> {
    let info = info(open, book_id)?;
    let stored = info.stored;
    let nodes = book_outline(open, &info.book_id)?;
    let work = info.work;
    let counted = counted_words(&work, &nodes);
    let numbers = release_numbers(&work, &nodes);
    let published_through = published_through(&work, &nodes).and_then(|handle| {
        let name = nodes.iter().find(|n| n.handle == handle)?.name.clone();
        let number = numbers.get(&handle).copied().unwrap_or(0);
        Some(aa_ipc::PublishedThrough {
            handle,
            name,
            number,
        })
    });
    let published_edits = crate::release::published_edits(open, &info.book_id, &work, &nodes)?;
    Ok(aa_ipc::WorkStatus {
        published_edits,
        book_id: info.book_id,
        stored,
        form: work.form,
        counted_words: counted,
        length_category: if work.is_compiled() {
            None
        } else {
            length_category(counted, work.length_scheme)
        },
        target_words: work.target_words,
        published_through,
        levels: work.levels,
    })
}

/// True when `rel` is a recap document: role recap, and the episode still
/// has a manuscript scene beside it. A scene marked recap in `work.json`
/// does not qualify.
pub fn is_recap_document(open: &OpenUniverse, rel: &str) -> Result<bool> {
    if doc_role(open, rel)? != Some(aa_ipc::NodeRole::Recap) {
        return Ok(false);
    }
    let (slug, handle) = crate::nwd::parse_book_nwd_rel(rel)?;
    let nodes = book_outline(open, &slug)?;
    let Some(node) = nodes.iter().find(|n| n.handle == handle) else {
        return Ok(false);
    };
    let Some(parent) = node.parent.as_deref() else {
        return Ok(false);
    };
    let work = load(open, &slug)?;
    let sibling_scene = nodes.iter().any(|n| {
        n.parent.as_deref() == Some(parent)
            && n.handle != handle
            && n.level == Some(WorkLevelKind::Scene)
            && work.role(&n.handle) != Some(aa_ipc::NodeRole::Recap)
    });
    Ok(sibling_scene)
}

/// Role of a manuscript document (`books/<slug>/content/<handle>.nwd`), or
/// of the nearest ancestor that has one. `None` for a work with no
/// `work.json` or a document with no role.
pub fn doc_role(open: &OpenUniverse, rel: &str) -> Result<Option<aa_ipc::NodeRole>> {
    let (slug, handle) = crate::nwd::parse_book_nwd_rel(rel)?;
    let Some(work) = load_stored(open, &slug)? else {
        return Ok(None);
    };
    let nodes = book_outline(open, &slug)?;
    let mut cur = Some(handle);
    for _ in 0..64 {
        let Some(h) = cur else {
            break;
        };
        if let Some(role) = work.role(&h) {
            return Ok(Some(role));
        }
        cur = nodes
            .iter()
            .find(|n| n.handle == h)
            .and_then(|n| n.parent.clone());
    }
    Ok(None)
}

/// The form named in `work.json`, as a raw token. A missing file is a novel.
/// Tolerant of a newer build's form: any lowercase token is returned as
/// written (MCP `list_books` and `outline` report it). Reads, never writes.
pub fn work_form(open: &OpenUniverse, book_id: &str) -> Result<String> {
    let book = find_book(&open.universe, book_id)?;
    let path = open.jail.resolve(work_rel(book))?;
    if !path.is_file() {
        return Ok(WorkForm::Novel.as_str().to_string());
    }
    let text = fs::read_to_string(&path)?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|err| Error::Json(err.to_string()))?;
    let form = value
        .get("form")
        .and_then(|item| item.as_str())
        .map(str::trim)
        .filter(|form| is_form_token(form))
        .unwrap_or(WorkForm::Novel.as_str());
    Ok(form.to_string())
}

fn is_form_token(form: &str) -> bool {
    let mut chars = form.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && form.len() <= 32
        && chars.all(|ch| ch.is_ascii_lowercase() || ch == '-')
}

/// The work a job runs against (#165). A compiled collection has no
/// story-time of its own, so a job started on it runs against its first
/// member that is in the universe. Any other work is itself.
pub fn job_book(open: &OpenUniverse, book_id: &str) -> Result<String> {
    let book = find_book(&open.universe, book_id)?;
    let Some(work) = load_stored(open, &book.id)?.filter(WorkMeta::is_compiled) else {
        return Ok(book.id.clone());
    };
    for member in &work.members {
        if let Some(m) = open
            .universe
            .books
            .iter()
            .find(|b| (b.id == member.book_id || b.slug == member.book_id) && b.id != book.id)
        {
            return Ok(m.id.clone());
        }
    }
    Ok(book.id.clone())
}

/// A node record with only a role set.
pub fn role_node(role: aa_ipc::NodeRole) -> NodeMeta {
    NodeMeta {
        role: Some(role),
        ..NodeMeta::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::open::{close, create};
    use aa_ipc::{NodeRole, Publication, Release};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-work-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn node(handle: &str, level: WorkLevelKind) -> OutlineNode {
        OutlineNode {
            handle: handle.into(),
            parent: None,
            name: handle.into(),
            level: Some(level),
            is_file: true,
            active: true,
            note: false,
            word_count: 0,
            depth: 0,
        }
    }

    fn released(index: u32, state: ReleaseState) -> NodeMeta {
        NodeMeta {
            release: Some(Release {
                index: Some(index),
                state,
                published_at: (state == ReleaseState::Published)
                    .then(|| "2026-11-01T14:00:00Z".to_string()),
                ..Release::default()
            }),
            ..NodeMeta::default()
        }
    }

    #[test]
    fn missing_file_is_a_novel_and_a_token_is_kept() {
        let parent = tmp();
        let mut open = create(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut open, "The Wake", "the-wake").unwrap();
        assert_eq!(work_form(&open, &book.id).unwrap(), "novel");
        let path = open.root().join(&book.path).join("work.json");
        std::fs::write(&path, "{\n  \"form\": \"serial\"\n}\n").unwrap();
        assert_eq!(work_form(&open, &book.id).unwrap(), "serial");
        std::fs::write(&path, "{\n  \"form\": \"Serial\"\n}\n").unwrap();
        assert_eq!(work_form(&open, &book.id).unwrap(), "novel");
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn missing_file_is_a_novel_and_writes_nothing() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember").unwrap();
        let book = create_book(&mut uni, "Plain", "").unwrap();
        let info = info(&uni, &book.id).unwrap();
        assert!(!info.stored);
        assert_eq!(info.work.form, WorkForm::Novel);
        assert_eq!(info.work.levels.unit.label, "Chapter");
        assert_eq!(info.work.levels.group.label, "Act");
        assert!(!uni.root().join(&book.path).join(WORK_FILE).exists());
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn round_trip_keeps_unknown_keys_and_canonical_order() {
        let text = r#"{
  "zeta": 1,
  "form": "serial",
  "schemaVersion": 1,
  "levels": {
    "group": {"label": "Season", "use": true, "color": "red"},
    "title": {"label": "Title page", "use": true},
    "unit": {"label": "Episode", "use": true, "numbered": true},
    "scene": {"label": "Scene", "use": true},
    "section": {"label": "Beat", "use": false},
    "future": {"x": 1}
  },
  "lengthScheme": "flash-1500",
  "nodes": {"aaaaaaaaaaaaa": {"role": "recap", "mystery": [1, 2]}},
  "members": []
}"#;
        let work = parse(text).unwrap();
        assert_eq!(work.form, WorkForm::Serial);
        assert_eq!(work.length_scheme, LengthScheme::Flash1500);
        assert_eq!(work.extra.get("zeta"), Some(&serde_json::json!(1)));
        let out = work_to_canonical_json(&work).unwrap();
        assert!(out.contains("\"color\": \"red\""));
        assert!(out.contains("\"mystery\""));
        assert!(out.contains("\"future\""));
        let sv = out.find("schemaVersion").unwrap();
        let form = out.find("\"form\"").unwrap();
        let zeta = out.find("zeta").unwrap();
        assert!(sv < form && form < zeta, "{out}");
        let again = parse(&out).unwrap();
        assert_eq!(again, work);
        assert_eq!(work_to_canonical_json(&again).unwrap(), out);
    }

    #[test]
    fn save_prunes_stale_nodes_and_honors_labels() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember").unwrap();
        let book = create_book(&mut uni, "Serial", "").unwrap();
        let live = book_outline(&uni, &book.id).unwrap();
        let first = live.first().unwrap().handle.clone();
        let mut work = preset(WorkForm::Serial, None);
        work.nodes
            .insert("0000000000000".into(), role_node(NodeRole::Recap));
        work.nodes.insert(
            live.get(1).unwrap().handle.clone(),
            role_node(NodeRole::FrontMatter),
        );
        let saved = save(&mut uni, &book.id, work).unwrap();
        assert_eq!(saved.work.nodes.len(), 1);
        assert!(saved.work.nodes.contains_key(&live.get(1).unwrap().handle));
        let _ = first;
        let disk = std::fs::read_to_string(uni.root().join(&book.path).join(WORK_FILE)).unwrap();
        assert!(!disk.contains("0000000000000"));

        let mut long = preset(WorkForm::Serial, None);
        long.levels.unit.label = "x".repeat(41);
        assert!(matches!(
            save(&mut uni, &book.id, long),
            Err(Error::InvalidWork(_))
        ));
        let mut newline = preset(WorkForm::Serial, None);
        newline.levels.unit.label = "Ep\nisode".into();
        assert!(matches!(
            save(&mut uni, &book.id, newline),
            Err(Error::InvalidWork(_))
        ));
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn stale_keys_are_ignored_on_read() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember").unwrap();
        let book = create_book(&mut uni, "Read", "").unwrap();
        let mut work = preset(WorkForm::ShortStory, None);
        work.nodes
            .insert("0000000000000".into(), role_node(NodeRole::Recap));
        let path = uni.root().join(&book.path).join(WORK_FILE);
        std::fs::write(&path, work_to_canonical_json(&work).unwrap()).unwrap();
        let before = std::fs::read(&path).unwrap();
        let got = info(&uni, &book.id).unwrap();
        assert!(got.stored);
        assert!(got.work.nodes.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), before, "read must not write");
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn newer_schema_reads_but_does_not_save() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember").unwrap();
        let book = create_book(&mut uni, "Future", "").unwrap();
        let mut work = preset(WorkForm::Flash, None);
        work.schema_version = 2;
        let path = uni.root().join(&book.path).join(WORK_FILE);
        std::fs::write(&path, work_to_canonical_json(&work).unwrap()).unwrap();
        assert_eq!(load(&uni, &book.id).unwrap().form, WorkForm::Flash);
        let err = save(&mut uni, &book.id, preset(WorkForm::Flash, None)).unwrap_err();
        assert!(matches!(err, Error::UnsupportedSchema(2)));
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn release_state_is_validated() {
        let mut work = preset(WorkForm::Serial, None);
        let mut bad = released(1, ReleaseState::Published);
        if let Some(r) = bad.release.as_mut() {
            r.published_at = None;
        }
        work.nodes.insert("aaaaaaaaaaaaa".into(), bad);
        assert!(validate(&work).is_err());
        let mut sched = released(1, ReleaseState::Scheduled);
        if let Some(r) = sched.release.as_mut() {
            r.scheduled_at = Some("tomorrow".into());
        }
        work.nodes.insert("aaaaaaaaaaaaa".into(), sched);
        assert!(validate(&work).is_err());
        work.nodes
            .insert("aaaaaaaaaaaaa".into(), released(1, ReleaseState::Published));
        assert!(validate(&work).is_ok());
    }

    fn doc(
        handle: &str,
        parent: Option<&str>,
        level: WorkLevelKind,
        words: u64,
        depth: usize,
    ) -> OutlineNode {
        OutlineNode {
            handle: handle.into(),
            parent: parent.map(str::to_string),
            name: handle.into(),
            level: Some(level),
            is_file: true,
            active: true,
            note: false,
            word_count: words,
            depth,
        }
    }

    #[test]
    fn counted_words_skip_title_roles_inactive_and_notes() {
        let mut folder = doc("front", None, WorkLevelKind::Group, 0, 0);
        folder.is_file = false;
        let mut off = doc("off", None, WorkLevelKind::Scene, 400, 0);
        off.active = false;
        let mut note = doc("note", None, WorkLevelKind::Scene, 300, 0);
        note.note = true;
        let nodes = vec![
            doc("title", None, WorkLevelKind::Title, 7, 0),
            folder,
            doc("ded", Some("front"), WorkLevelKind::Title, 50, 1),
            doc("e1", None, WorkLevelKind::Unit, 10, 0),
            doc("s1", Some("e1"), WorkLevelKind::Scene, 1000, 1),
            doc("recap", Some("e1"), WorkLevelKind::Scene, 120, 1),
            doc("thanks", Some("e1"), WorkLevelKind::Scene, 80, 1),
            off,
            note,
            doc("part2", None, WorkLevelKind::Title, 3, 0),
        ];
        let mut work = preset(WorkForm::Serial, None);
        work.nodes
            .insert("front".into(), role_node(NodeRole::FrontMatter));
        work.nodes
            .insert("recap".into(), role_node(NodeRole::Recap));
        work.nodes
            .insert("thanks".into(), role_node(NodeRole::AuthorNote));
        // title page excluded; a later H1 partition counts.
        assert_eq!(counted_words(&work, &nodes), 10 + 1000 + 3);
    }

    #[test]
    fn length_bands_are_half_open() {
        use aa_ipc::LengthCategory as C;
        let cases = [
            (999, C::Flash),
            (1_000, C::ShortStory),
            (7_499, C::ShortStory),
            (7_500, C::Novelette),
            (17_499, C::Novelette),
            (17_500, C::Novella),
            (39_999, C::Novella),
            (40_000, C::Novel),
        ];
        for (words, want) in cases {
            assert_eq!(
                length_category(words, LengthScheme::Sfwa),
                Some(want),
                "{words}"
            );
            assert_eq!(
                length_category(words, LengthScheme::Flash1000),
                Some(want),
                "{words}"
            );
        }
        assert_eq!(
            length_category(1_499, LengthScheme::Flash1500),
            Some(C::Flash)
        );
        assert_eq!(
            length_category(1_500, LengthScheme::Flash1500),
            Some(C::ShortStory)
        );
        assert_eq!(length_category(50, LengthScheme::None), None);
    }

    #[test]
    fn flashback_episode_orders_both_ways() {
        // Outline (story) order: e1, flash, e2, e3. The flashback released last.
        let nodes = vec![
            node("e1", WorkLevelKind::Unit),
            node("flash", WorkLevelKind::Unit),
            node("e2", WorkLevelKind::Unit),
            node("e3", WorkLevelKind::Unit),
        ];
        let mut work = preset(WorkForm::Serial, None);
        work.nodes
            .insert("e1".into(), released(1, ReleaseState::Published));
        work.nodes
            .insert("e2".into(), released(2, ReleaseState::Published));
        work.nodes
            .insert("e3".into(), released(3, ReleaseState::Draft));
        work.nodes
            .insert("flash".into(), released(4, ReleaseState::Draft));
        let story: Vec<&str> = nodes.iter().map(|n| n.handle.as_str()).collect();
        assert_eq!(story, ["e1", "flash", "e2", "e3"]);
        assert_eq!(
            release_order_units(&work, &nodes),
            ["e1", "e2", "e3", "flash"]
        );
        assert_eq!(published_through(&work, &nodes).as_deref(), Some("e2"));
        let numbers = release_numbers(&work, &nodes);
        assert_eq!(numbers.get("flash"), Some(&4));
    }

    #[test]
    fn release_order_defaults_to_outline_order() {
        let nodes = vec![
            node("a", WorkLevelKind::Unit),
            node("s", WorkLevelKind::Scene),
            node("b", WorkLevelKind::Unit),
            node("c", WorkLevelKind::Unit),
        ];
        let work = preset(WorkForm::Serial, None);
        assert_eq!(release_order_units(&work, &nodes), ["a", "b", "c"]);
        let mut recap = work.clone();
        recap.nodes.insert("b".into(), role_node(NodeRole::Recap));
        assert_eq!(release_order_units(&recap, &nodes), ["a", "c"]);
    }

    #[test]
    fn works_order_by_release_index_then_date_then_story() {
        let mut universe = Universe {
            schema_version: 1,
            id: "u".into(),
            name: "u".into(),
            created_at: None,
            updated_at: None,
            books: vec![],
            series: None,
            compendium_types: None,
            compendium_folders: None,
            settings: None,
            extra: serde_json::Map::new(),
        };
        for (i, id) in ["a", "b", "c", "d"].iter().enumerate() {
            universe.books.push(BookRef {
                id: (*id).into(),
                slug: (*id).into(),
                title: (*id).into(),
                order: i as u32,
                path: format!("books/{id}"),
                extra: serde_json::Map::new(),
            });
        }
        let mut works = BTreeMap::new();
        let mut prequel = preset(WorkForm::Novel, None);
        prequel.publication = Some(Publication {
            release_index: Some(2),
            ..Publication::default()
        });
        works.insert("a".to_string(), prequel);
        let mut first = preset(WorkForm::Novel, None);
        first.publication = Some(Publication {
            release_index: Some(1),
            ..Publication::default()
        });
        works.insert("c".to_string(), first);
        let mut dated = preset(WorkForm::Novel, None);
        dated.publication = Some(Publication {
            published_at: Some("2026-01-01T00:00:00Z".into()),
            ..Publication::default()
        });
        works.insert("d".to_string(), dated);
        assert_eq!(release_order_works(&universe, &works), ["c", "a", "d", "b"]);
    }
}
