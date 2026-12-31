//! Rebuildable book index: scene-order slots and tag uniqueness.
//!
//! Written to `.authorassist/index/<bookId>.json` (gitignored). Prefer this
//! over `books/<slug>/meta/` so book folders stay valid 1.5 projects.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::SystemTime;

use aa_ipc::{BookIndex, BookRef, IndexDiagnostic, IndexTag, SceneSlot, StoryTime, Universe};
use nw_format::{
    atomic_write_str, ItemClass, ItemLayout, ItemType, NwProject, NwdDocument, NwxItem,
};

use crate::error::{Error, Result};
use crate::open::OpenUniverse;

const REF_KEYWORDS: &[&str] = &[
    "pov", "focus", "char", "plot", "time", "location", "object", "entity", "custom", "mention",
    "story",
];

pub fn index_rel(book_id: &str) -> String {
    format!(".authorassist/index/{book_id}.json")
}

fn book<'a>(open: &'a OpenUniverse, book_id: &str) -> Result<&'a BookRef> {
    let book_id = crate::work::split_scope(book_id).0;
    open.universe
        .books
        .iter()
        .find(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))
}

/// Current slot of each scene handle, per book: the handle's first slot in
/// the rebuilt index. Story-time resolves by handle first (design
/// Story-time step 6), so a reorder never leaves a stored `sceneOrder` stale.
#[derive(Debug, Clone, Default)]
pub struct SlotMap {
    books: HashMap<String, HashMap<String, u32>>,
}

impl SlotMap {
    /// Slots for every book in the open universe, from the cached index
    /// (rebuilt from the outline when stale).
    pub fn from_open(open: &OpenUniverse) -> Self {
        let mut map = SlotMap::default();
        for book in &open.universe.books {
            if let Ok(index) = get_book_index(open, &book.id) {
                map.add_index(&index);
            }
        }
        map
    }

    pub fn add_index(&mut self, index: &BookIndex) {
        let slots = self.books.entry(index.book_id.clone()).or_default();
        for slot in &index.scenes {
            slots
                .entry(slot.scene_handle.clone())
                .and_modify(|o| *o = (*o).min(slot.scene_order))
                .or_insert(slot.scene_order);
        }
    }

    pub fn first_slot(&self, book_id: &str, handle: &str) -> Option<u32> {
        self.books.get(book_id)?.get(handle).copied()
    }
}

/// The slot clock plus an optional "as published" filter (design Story
/// order and release order).
#[derive(Debug, Clone, Default)]
pub struct StoryClock {
    pub slots: SlotMap,
    /// `Some` restricts progressions to those whose `appliesFrom` is in the
    /// published set. Resolution itself still uses story order.
    pub published: Option<PublishedSet>,
}

/// Slots readers have seen: every handle inside a published episode, plus
/// every slot of a published work.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublishedSet {
    /// Book ids whose whole text is published.
    pub books: std::collections::HashSet<String>,
    /// `(bookId, handle)` pairs inside published episodes.
    pub handles: std::collections::HashSet<(String, String)>,
    /// Books with at least one published episode. A progression at the
    /// start of such a book (no handle) is something readers have seen.
    pub started: std::collections::HashSet<String>,
}

impl PublishedSet {
    pub fn contains(&self, universe: &Universe, t: &StoryTime) -> bool {
        let Some(book) = universe
            .books
            .iter()
            .find(|b| b.id == t.book_id || b.slug == t.book_id)
        else {
            return false;
        };
        if self.books.contains(&book.id) {
            return true;
        }
        match t.scene_handle.as_deref() {
            Some(h) => self.handles.contains(&(book.id.clone(), h.to_string())),
            None => self.started.contains(&book.id),
        }
    }
}

/// Clock comparison: resolve `bookId` via `universe.json` `books[].order`.
/// Never trust stored `bookOrder`. Missing `sceneHandle` is -1 (start of
/// book). A stored `sceneOrder` counts only for a handle that is not in the
/// slot map. Missing `bookId` yields `None`.
pub fn cmp_story_time(universe: &Universe, a: &StoryTime, b: &StoryTime) -> Option<Ordering> {
    cmp_story_time_with(universe, &SlotMap::default(), a, b)
}

pub fn cmp_story_time_with(
    universe: &Universe,
    slots: &SlotMap,
    a: &StoryTime,
    b: &StoryTime,
) -> Option<Ordering> {
    Some(clock_key(universe, slots, a)?.cmp(&clock_key(universe, slots, b)?))
}

/// The work a book is a draft of: its `versionOf` source, or itself.
pub fn story_root<'a>(universe: &'a Universe, book_id: &'a str) -> &'a str {
    let mut cur = book_id;
    for _ in 0..16 {
        let Some(book) = universe.books.iter().find(|b| b.id == cur || b.slug == cur) else {
            return cur;
        };
        match book.version_of() {
            Some(src) if src != book.id => cur = src,
            _ => return book.id.as_str(),
        }
    }
    cur
}

/// Two different drafts of the same story (a work and its version, or two
/// versions). Their progressions never apply to each other (SD9).
pub fn sibling_drafts(universe: &Universe, a: &str, b: &str) -> bool {
    let same_book = |x: &str, y: &str| {
        universe
            .books
            .iter()
            .find(|bk| bk.id == x || bk.slug == x)
            .is_some_and(|bk| bk.id == y || bk.slug == y)
    };
    !same_book(a, b) && story_root(universe, a) == story_root(universe, b)
}

fn clock_key(universe: &Universe, slots: &SlotMap, t: &StoryTime) -> Option<(u32, i64)> {
    let found = universe
        .books
        .iter()
        .find(|b| b.id == t.book_id || b.slug == t.book_id)?;
    // A new version sits at its source's place in story time (SD9).
    let root = story_root(universe, &found.id);
    let book = universe
        .books
        .iter()
        .find(|b| b.id == root)
        .unwrap_or(found);
    let found_id = found.id.clone();
    let scene = match (&t.scene_handle, t.scene_order) {
        (Some(handle), stored) => match slots.first_slot(&found_id, handle) {
            Some(current) => i64::from(current),
            None => stored.map(i64::from).unwrap_or(-1),
        },
        (None, _) => -1,
    };
    Some((book.order, scene))
}

pub fn rebuild_all_indexes(open: &OpenUniverse) {
    for book in &open.universe.books {
        let _ = rebuild_book_index(open, &book.id);
    }
}

/// `None` when `handle` is not in the index. Never reports a missing scene as order 0.
pub fn scene_order_for(index: &BookIndex, handle: &str) -> Option<u32> {
    index
        .scenes
        .iter()
        .find(|s| s.scene_handle == handle)
        .map(|s| s.scene_order)
}

pub fn get_book_index(open: &OpenUniverse, book_id: &str) -> Result<BookIndex> {
    let book = book(open, book_id)?.clone();
    if let Some(index) = fresh_index(open, &book) {
        return Ok(index);
    }
    rebuild_book_index(open, &book.id)
}

/// The on-disk index when it is at least as new as the outline and every scene.
fn fresh_index(open: &OpenUniverse, book: &BookRef) -> Option<BookIndex> {
    let path = open.jail.resolve(index_rel(&book.id)).ok()?;
    let index_time = fs::metadata(&path).ok()?.modified().ok()?;
    let root = open.jail.resolve(&book.path).ok()?;
    let nwx_time = fs::metadata(root.join("nwProject.nwx"))
        .ok()?
        .modified()
        .ok()?;
    if nwx_time > index_time || content_newer(&root.join("content"), index_time) {
        return None;
    }
    // Roles and the form in work.json change which documents are slots.
    if let Ok(work_time) =
        fs::metadata(root.join(crate::work::WORK_FILE)).and_then(|m| m.modified())
    {
        if work_time > index_time {
            return None;
        }
    }
    let index: BookIndex = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    if index.schema_version != 1 || index.book_id != book.id || index.book_order != book.order {
        return None;
    }
    Some(index)
}

fn content_newer(dir: &Path, stamp: SystemTime) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("nwd") {
            continue;
        }
        let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) else {
            return true;
        };
        if modified > stamp {
            return true;
        }
    }
    false
}

/// Scene slots for a book without writing the index cache.
pub(crate) fn scene_slots(open: &OpenUniverse, book_id: &str) -> Result<Vec<SceneSlot>> {
    let book = book(open, book_id)?.clone();
    let root = open.jail.resolve(&book.path)?;
    let project = NwProject::open_outline(&root)?;
    let rules = slot_rules(open, &book, &project);
    Ok(build_index(&book, &project, &root, &rules).scenes)
}

pub fn rebuild_book_index(open: &OpenUniverse, book_id: &str) -> Result<BookIndex> {
    let book = book(open, book_id)?.clone();
    let root = open.jail.resolve(&book.path)?;
    let project = NwProject::open_outline(&root)?;
    let rules = slot_rules(open, &book, &project);
    let index = build_index(&book, &project, &root, &rules);
    write_index(open, &index)?;
    Ok(index)
}

fn write_index(open: &OpenUniverse, index: &BookIndex) -> Result<()> {
    let rel = index_rel(&index.book_id);
    let path = open.jail.resolve(&rel)?;
    let mut text = serde_json::to_string_pretty(index).map_err(|e| Error::Json(e.to_string()))?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    atomic_write_str(path, &text)?;
    Ok(())
}

/// Form rules for story-time slots. Empty for a work with no `work.json`,
/// so its index bytes do not change.
#[derive(Debug, Default)]
struct SlotRules {
    /// A lone H1 document that counts as one slot (flash, short story).
    lone_h1: Option<String>,
    /// Recap and author-note documents: never slots (design § Serials).
    skip: std::collections::HashSet<String>,
}

fn slot_rules(open: &OpenUniverse, book: &BookRef, project: &NwProject) -> SlotRules {
    let Ok(Some(work)) = crate::work::load_stored(open, &book.id) else {
        return SlotRules::default();
    };
    let skip = work
        .nodes
        .iter()
        .filter(|(_, n)| {
            matches!(
                n.role,
                Some(aa_ipc::NodeRole::Recap | aa_ipc::NodeRole::AuthorNote)
            )
        })
        .map(|(h, _)| h.clone())
        .collect();
    SlotRules {
        lone_h1: lone_h1_slot(work.form, project),
        skip,
    }
}

/// A flash or short-story work that holds a single H1 document and nothing
/// else: that document is one story-time slot (design § Forms, Presets).
fn lone_h1_slot(form: aa_ipc::WorkForm, project: &NwProject) -> Option<String> {
    if !matches!(form, aa_ipc::WorkForm::Flash | aa_ipc::WorkForm::ShortStory) {
        return None;
    }
    let root = crate::work::novel_root_of(&project.tree.items)?;
    let mut under: Vec<&NwxItem> = Vec::new();
    let mut stack = vec![root.handle.as_str()];
    while let Some(parent) = stack.pop() {
        for item in project
            .tree
            .items
            .iter()
            .filter(|i| i.parent.as_deref() == Some(parent))
        {
            under.push(item);
            stack.push(item.handle.as_str());
        }
    }
    match under.as_slice() {
        [only]
            if only.item_type == ItemType::File && only.meta.heading.as_deref() == Some("H1") =>
        {
            Some(only.handle.clone())
        }
        _ => None,
    }
}

fn has_prose(body: &str) -> bool {
    body.lines().any(|line| {
        let t = line.trim();
        !t.is_empty() && !t.starts_with('#') && !t.starts_with('%') && !t.starts_with('@')
    })
}

fn build_index(
    book: &BookRef,
    project: &NwProject,
    root: &std::path::Path,
    rules: &SlotRules,
) -> BookIndex {
    let items = nw_format::attach_unreachable_items(&project.tree.items);
    let mut preorder = Vec::new();
    walk_preorder(&items, None, &mut preorder);

    let mut heading = HeadingPath::default();
    let mut scenes = Vec::new();
    let mut tags = Vec::new();
    let mut at_lines: Vec<AtLine> = Vec::new();

    for item in preorder {
        if skip_subtree(item) {
            continue;
        }
        if item.item_type != ItemType::File {
            continue;
        }
        let path = root.join("content").join(format!("{}.nwd", item.handle));
        if nw_format::stay_in_project(root, &path).is_err() {
            continue;
        }
        let Ok(doc) = NwdDocument::read_file(&path) else {
            continue;
        };
        collect_at_lines(&item.handle, &doc.body, &mut tags, &mut at_lines);
        if is_scene_file(item) && !rules.skip.contains(&item.handle) {
            let nested = items_have_file_children(&project.tree.items, &item.handle);
            let lone =
                rules.lone_h1.as_deref() == Some(item.handle.as_str()) && has_prose(&doc.body);
            collect_slots(item, &doc.body, &mut heading, &mut scenes, nested, lone);
        }
    }

    let diagnostics = tag_diagnostics(&tags, &at_lines);
    BookIndex {
        schema_version: 1,
        book_id: book.id.clone(),
        book_order: book.order,
        scenes,
        tags,
        diagnostics,
    }
}

fn skip_subtree(item: &NwxItem) -> bool {
    item.item_type == ItemType::Root && matches!(item.class, ItemClass::Trash | ItemClass::Template)
}

fn is_scene_file(item: &NwxItem) -> bool {
    item.item_type == ItemType::File
        && item.class == ItemClass::Novel
        && item.layout == Some(ItemLayout::Document)
}

fn items_have_file_children(items: &[NwxItem], handle: &str) -> bool {
    items
        .iter()
        .any(|i| i.parent.as_deref() == Some(handle) && i.item_type == ItemType::File)
}

fn children<'a>(items: &'a [NwxItem], parent: Option<&str>) -> Vec<&'a NwxItem> {
    let mut kids: Vec<&'a NwxItem> = items
        .iter()
        .filter(|i| i.parent.as_deref() == parent)
        .collect();
    kids.sort_by_key(|i| i.order);
    kids
}

fn walk_preorder<'a>(items: &'a [NwxItem], parent: Option<&str>, out: &mut Vec<&'a NwxItem>) {
    for item in children(items, parent) {
        out.push(item);
        if skip_subtree(item) {
            continue;
        }
        walk_preorder(items, Some(item.handle.as_str()), out);
    }
}

#[derive(Debug, Default, Clone)]
struct HeadingPath {
    h1: Option<String>,
    h2: Option<String>,
    h3: Option<String>,
    h4: Option<String>,
}

impl HeadingPath {
    fn apply(&mut self, level: u8, title: String) {
        match level {
            1 => {
                self.h1 = Some(title);
                self.h2 = None;
                self.h3 = None;
                self.h4 = None;
            }
            2 => {
                self.h2 = Some(title);
                self.h3 = None;
                self.h4 = None;
            }
            3 => {
                self.h3 = Some(title);
                self.h4 = None;
            }
            4 => {
                self.h4 = Some(title);
            }
            _ => {}
        }
    }

    fn snapshot(&self) -> Vec<String> {
        [&self.h1, &self.h2, &self.h3, &self.h4]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect()
    }

    fn heading(&self) -> Option<String> {
        self.h3
            .clone()
            .or_else(|| self.h2.clone())
            .or_else(|| self.h1.clone())
            .or_else(|| self.h4.clone())
    }
}

fn collect_slots(
    item: &NwxItem,
    body: &str,
    heading: &mut HeadingPath,
    scenes: &mut Vec<SceneSlot>,
    has_file_children: bool,
    lone_h1_slot: bool,
) {
    let lines: Vec<&str> = body.lines().collect();
    let mut scene_starts: Vec<(u32, HeadingPath)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some((level, title)) = parse_heading(line) else {
            continue;
        };
        heading.apply(level, title);
        if level == 3 {
            scene_starts.push(((i + 1) as u32, heading.clone()));
        }
    }

    if scene_starts.is_empty() {
        // Title pages (H1) and chapters that already parent scene FILEs are
        // outline structure, not story-time slots.
        let structural = (matches!(item.meta.heading.as_deref(), Some("H1")) && !lone_h1_slot)
            || (matches!(item.meta.heading.as_deref(), Some("H2")) && has_file_children);
        if structural {
            return;
        }
        let mut path = heading.snapshot();
        if path.is_empty() {
            path.push(item.name.clone());
        }
        let order = scenes.len() as u32;
        scenes.push(SceneSlot {
            scene_handle: item.handle.clone(),
            scene_order: order,
            heading: heading.heading().or_else(|| Some(item.name.clone())),
            heading_path: path,
            from_line: Some(1),
            to_line: Some((lines.len() as u32).saturating_add(1).max(2)),
        });
        return;
    }

    for (idx, (from_line, snap)) in scene_starts.iter().enumerate() {
        let to_line = scene_starts.get(idx + 1).map(|(l, _)| *l);
        let mut path = snap.snapshot();
        if path.is_empty() {
            path.push(item.name.clone());
        }
        let order = scenes.len() as u32;
        scenes.push(SceneSlot {
            scene_handle: item.handle.clone(),
            scene_order: order,
            heading: snap.heading(),
            heading_path: path,
            from_line: Some(*from_line),
            to_line,
        });
    }
}

/// `#` / `#!` = 1, `##` / `##!` = 2, `###` / `###!` = 3, `####` = 4.
/// Marker must be followed by whitespace or end of line (not `###Title`).
fn parse_heading(line: &str) -> Option<(u8, String)> {
    let line = line.trim_end();
    const MARKERS: &[(&str, u8)] = &[
        ("####", 4),
        ("###!", 3),
        ("###", 3),
        ("##!", 2),
        ("##", 2),
        ("#!", 1),
        ("#", 1),
    ];
    let (level, rest) = MARKERS
        .iter()
        .find_map(|(prefix, level)| line.strip_prefix(prefix).map(|rest| (*level, rest)))?;
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    Some((level, rest.trim().to_string()))
}

struct AtLine {
    handle: String,
    line: u32,
    col: u32,
    end_col: u32,
    kind: AtKind,
    name: String,
}

enum AtKind {
    Def,
    Ref,
}

fn collect_at_lines(
    handle: &str,
    body: &str,
    tags: &mut Vec<IndexTag>,
    at_lines: &mut Vec<AtLine>,
) {
    for (i, line) in body.lines().enumerate() {
        let line_no = (i + 1) as u32;
        let trimmed = line.trim_start();
        if trimmed.starts_with('%') || !trimmed.starts_with('@') {
            continue;
        }
        let Some((kw, rest)) = split_at_line(trimmed) else {
            continue;
        };
        let indent = (line.len() - trimmed.len()) as u32;
        let rest_col = indent + (trimmed.len() - rest.len()) as u32 + 1;
        if kw.eq_ignore_ascii_case("tag") {
            let (name, display) = split_tag_name(rest);
            if name.is_empty() {
                continue;
            }
            let col = name_col(line, &name, rest_col);
            let end_col = col + name.chars().count() as u32;
            tags.push(IndexTag {
                name: name.clone(),
                handle: handle.to_string(),
                display,
                line: Some(line_no),
            });
            at_lines.push(AtLine {
                handle: handle.to_string(),
                line: line_no,
                col,
                end_col,
                kind: AtKind::Def,
                name,
            });
            continue;
        }
        if !is_ref_keyword(kw) {
            continue;
        }
        for (name, rel_col) in split_ref_values(rest) {
            if name.is_empty() {
                continue;
            }
            let col = rest_col + rel_col;
            let end_col = col + name.chars().count() as u32;
            at_lines.push(AtLine {
                handle: handle.to_string(),
                line: line_no,
                col,
                end_col,
                kind: AtKind::Ref,
                name,
            });
        }
    }
}

fn split_at_line(trimmed: &str) -> Option<(&str, &str)> {
    let rest = trimmed.strip_prefix('@')?;
    let (kw, values) = rest.split_once(':')?;
    Some((kw.trim(), values.trim()))
}

fn split_tag_name(rest: &str) -> (String, Option<String>) {
    let mut parts = rest.splitn(2, '|');
    let name = parts.next().unwrap_or(rest).trim().to_string();
    let display = parts
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    (name, display)
}

fn split_ref_values(rest: &str) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for raw in rest.split(',') {
        let trimmed = raw.trim();
        let name = trimmed
            .split('|')
            .next()
            .unwrap_or(trimmed)
            .trim()
            .to_string();
        if !name.is_empty() {
            let pad = raw.len() - raw.trim_start().len();
            out.push((name, (start + pad) as u32));
        }
        start += raw.len() + 1;
    }
    out
}

fn name_col(line: &str, name: &str, rest_col: u32) -> u32 {
    if let Some(idx) = line.find(name) {
        idx as u32 + 1
    } else {
        rest_col
    }
}

fn is_ref_keyword(kw: &str) -> bool {
    REF_KEYWORDS.iter().any(|k| kw.eq_ignore_ascii_case(k))
}

fn tag_diagnostics(tags: &[IndexTag], at_lines: &[AtLine]) -> Vec<IndexDiagnostic> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for tag in tags {
        *counts.entry(tag.name.as_str()).or_insert(0) += 1;
    }
    let defined: std::collections::HashSet<&str> = tags.iter().map(|t| t.name.as_str()).collect();
    let mut out = Vec::new();
    for at in at_lines {
        match at.kind {
            AtKind::Def if counts.get(at.name.as_str()).copied().unwrap_or(0) > 1 => {
                out.push(IndexDiagnostic {
                    code: "duplicate-tag".into(),
                    severity: "warning".into(),
                    message: format!("Tag \"{}\" is not unique in this book", at.name),
                    handle: at.handle.clone(),
                    line: at.line,
                    col: Some(at.col),
                    end_col: Some(at.end_col),
                });
            }
            AtKind::Ref if !defined.contains(at.name.as_str()) => {
                out.push(IndexDiagnostic {
                    code: "unknown-tag".into(),
                    severity: "warning".into(),
                    message: format!("Unknown tag \"{}\"", at.name),
                    handle: at.handle.clone(),
                    line: at.line,
                    col: Some(at.col),
                    end_col: Some(at.end_col),
                });
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::{create_book, import_nw};
    use crate::items::{create_item, delete_item};
    use crate::nwd::{read_nwd, write_nwd};
    use crate::open::{close, create};
    use aa_ipc::ItemCreate;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-index-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_scene_is_not_order_zero() {
        let index = BookIndex {
            schema_version: 1,
            book_id: "wake".into(),
            book_order: 0,
            scenes: vec![SceneSlot {
                scene_handle: "aaa".into(),
                scene_order: 0,
                heading_path: vec![],
                heading: None,
                from_line: None,
                to_line: None,
            }],
            tags: vec![],
            diagnostics: vec![],
        };
        assert_eq!(scene_order_for(&index, "aaa"), Some(0));
        assert_eq!(scene_order_for(&index, "missing"), None);
    }

    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nw-1.5")
    }

    #[test]
    fn parse_heading_levels() {
        assert_eq!(parse_heading("# Part"), Some((1, "Part".into())));
        assert_eq!(
            parse_heading("#! Hidden part"),
            Some((1, "Hidden part".into()))
        );
        assert_eq!(parse_heading("## Chapter"), Some((2, "Chapter".into())));
        assert_eq!(parse_heading("### Scene"), Some((3, "Scene".into())));
        assert_eq!(
            parse_heading("###! Unnumbered"),
            Some((3, "Unnumbered".into()))
        );
        assert_eq!(parse_heading("#### Section"), Some((4, "Section".into())));
        assert_eq!(parse_heading("###Title"), None);
        assert_eq!(parse_heading("% ### comment"), None);
        assert_eq!(parse_heading("###"), Some((3, "".into())));
    }

    #[test]
    fn tiny_book_one_scene_slot() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        import_nw(&mut uni, fixtures().join("tiny"), "").unwrap();
        let index = rebuild_book_index(&uni, "tiny-book").unwrap();
        assert_eq!(index.book_id, "tiny-book");
        assert_eq!(index.scenes.len(), 1);
        assert_eq!(index.scenes[0].scene_handle, "bbbbbbbbbbbbb");
        assert_eq!(index.scenes[0].scene_order, 0);
        assert_eq!(index.scenes[0].heading_path, vec!["Opening"]);
        assert!(uni
            .root()
            .join(".authorassist/index/tiny-book.json")
            .is_file());
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn fresh_index_is_reused_until_it_is_older_than_the_book() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        import_nw(&mut uni, fixtures().join("tiny"), "").unwrap();
        let built = rebuild_book_index(&uni, "tiny-book").unwrap();
        let path = uni.root().join(".authorassist/index/tiny-book.json");
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        let again = get_book_index(&uni, "tiny-book").unwrap();
        assert_eq!(again, built);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            before
        );

        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(UNIX_EPOCH).unwrap();
        drop(file);
        let _ = get_book_index(&uni, "tiny-book").unwrap();
        assert!(std::fs::metadata(&path).unwrap().modified().unwrap() > UNIX_EPOCH);
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn scene_slots_from_headings_and_whole_file() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let items = crate::items::tree(&uni, &book.id).unwrap();
        let scene = items
            .iter()
            .find(|i| i.item_type == "FILE" && i.heading.as_deref() == Some("H3"))
            .unwrap()
            .clone();
        let rel = scene.rel.clone().unwrap();
        let read = read_nwd(&uni, &rel).unwrap();
        let body = "# Part One\n## Chapter 1\n### Scene A\n\nProse.\n###! Scene B\n\nMore.\n#### Section\n";
        write_nwd(&mut uni, &rel, body, &read.hash, false).unwrap();
        let index = rebuild_book_index(&uni, &book.id).unwrap();
        assert_eq!(index.scenes.len(), 2);
        assert_eq!(
            index.scenes[0].heading_path,
            vec!["Part One", "Chapter 1", "Scene A"]
        );
        assert_eq!(
            index.scenes[1].heading_path,
            vec!["Part One", "Chapter 1", "Scene B"]
        );
        assert_eq!(index.scenes[0].scene_order, 0);
        assert_eq!(index.scenes[1].scene_order, 1);
        assert_eq!(index.scenes[0].from_line, Some(3));
        assert_eq!(index.scenes[1].from_line, Some(6));

        let read = read_nwd(&uni, &rel).unwrap();
        write_nwd(
            &mut uni,
            &rel,
            "## Chapter only\n\nProse under a chapter.\n",
            &read.hash,
            false,
        )
        .unwrap();
        let index = rebuild_book_index(&uni, &book.id).unwrap();
        assert_eq!(index.scenes.len(), 1);
        assert_eq!(
            index.scenes[0].heading_path,
            vec!["The Wake", "Chapter only"]
        );
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn heading_path_carries_across_files() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let items = crate::items::tree(&uni, &book.id).unwrap();
        let novel = items
            .iter()
            .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
            .unwrap();
        let first = items
            .iter()
            .find(|i| i.item_type == "FILE" && i.heading.as_deref() == Some("H3"))
            .unwrap()
            .clone();
        let second = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(novel.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Beat".into(),
                heading: None,
            },
            false,
        )
        .unwrap();
        let rel1 = first.rel.clone().unwrap();
        let rel2 = second.rel.clone().unwrap();
        let r1 = read_nwd(&uni, &rel1).unwrap();
        write_nwd(&mut uni, &rel1, "## Chapter 1\n\nIntro.\n", &r1.hash, false).unwrap();
        let r2 = read_nwd(&uni, &rel2).unwrap();
        write_nwd(
            &mut uni,
            &rel2,
            "### The Beat\n\nAction.\n",
            &r2.hash,
            false,
        )
        .unwrap();
        let index = rebuild_book_index(&uni, &book.id).unwrap();
        assert_eq!(index.scenes.len(), 2);
        assert_eq!(index.scenes[0].heading_path, vec!["The Wake", "Chapter 1"]);
        assert_eq!(
            index.scenes[1].heading_path,
            vec!["The Wake", "Chapter 1", "The Beat"]
        );
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn tag_uniqueness_and_unknown_refs() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let items = crate::items::tree(&uni, &book.id).unwrap();
        let scene = items
            .iter()
            .find(|i| i.item_type == "FILE" && i.heading.as_deref() == Some("H3"))
            .unwrap();
        let rel = scene.rel.clone().unwrap();
        let read = read_nwd(&uni, &rel).unwrap();
        let body = "### Scene\n\n@tag: Jane | Jane Smith\n@tag: Jane\n@pov: Jane\n@char: Ghost\n";
        write_nwd(&mut uni, &rel, body, &read.hash, false).unwrap();
        let index = rebuild_book_index(&uni, &book.id).unwrap();
        assert!(index.tags.iter().any(|t| t.name == "Jane"));
        assert!(index
            .diagnostics
            .iter()
            .any(|d| d.code == "duplicate-tag" && d.message.contains("Jane")));
        assert!(index
            .diagnostics
            .iter()
            .any(|d| d.code == "unknown-tag" && d.message.contains("Ghost")));
        assert!(!index
            .diagnostics
            .iter()
            .any(|d| d.code == "unknown-tag" && d.message.contains("Jane")));
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn trashed_scene_is_not_a_slot() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let items = crate::items::tree(&uni, &book.id).unwrap();
        let novel = items
            .iter()
            .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
            .unwrap();
        let extra = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(novel.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Cut".into(),
                heading: None,
            },
            false,
        )
        .unwrap();
        let before = rebuild_book_index(&uni, &book.id).unwrap();
        assert_eq!(before.scenes.len(), 2);
        delete_item(&mut uni, &book.id, &extra.handle, false).unwrap();
        let after = rebuild_book_index(&uni, &book.id).unwrap();
        assert_eq!(after.scenes.len(), 1);
        assert!(!after.scenes.iter().any(|s| s.scene_handle == extra.handle));
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn sample_has_tags_and_novel_slots() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        import_nw(&mut uni, fixtures().join("sample"), "").unwrap();
        let slug = uni.universe.books[0].id.clone();
        let index = rebuild_book_index(&uni, &slug).unwrap();
        assert!(index.tags.iter().any(|t| t.name == "Mara"));
        assert!(index.tags.iter().any(|t| t.name == "Emberport"));
        // H3 scene files; title/part H1 files are outline, not slots.
        assert!(index.scenes.len() >= 2);
        assert!(index
            .scenes
            .iter()
            .all(|s| s.scene_order < index.scenes.len() as u32));
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn cmp_uses_universe_order_not_stored_book_order() {
        let parent = tmp();
        let uni = create(&parent, "Ember Sea").unwrap();
        let mut universe = uni.universe.clone();
        universe.books = vec![
            BookRef {
                id: "01-the-wake".into(),
                slug: "01-the-wake".into(),
                title: "The Wake".into(),
                order: 1,
                path: "books/01-the-wake".into(),
                extra: Default::default(),
            },
            BookRef {
                id: "02-the-tide".into(),
                slug: "02-the-tide".into(),
                title: "The Tide".into(),
                order: 2,
                path: "books/02-the-tide".into(),
                extra: Default::default(),
            },
        ];
        let start = StoryTime {
            book_id: "02-the-tide".into(),
            book_order: Some(1),
            scene_handle: None,
            scene_order: None,
            heading_path: None,
        };
        let later = StoryTime {
            book_id: "01-the-wake".into(),
            book_order: Some(99),
            scene_handle: Some("aaaaaaaaaaaaa".into()),
            scene_order: Some(0),
            heading_path: None,
        };
        assert_eq!(
            cmp_story_time(&universe, &later, &start),
            Some(Ordering::Less)
        );
        let missing_book = StoryTime {
            book_id: "nope".into(),
            book_order: Some(1),
            scene_handle: None,
            scene_order: None,
            heading_path: None,
        };
        assert!(cmp_story_time(&universe, &missing_book, &start).is_none());
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn stale_scene_order_resolves_to_the_handle_slot() {
        let parent = tmp();
        let uni = create(&parent, "Ember Sea").unwrap();
        let mut universe = uni.universe.clone();
        universe.books = vec![BookRef {
            id: "wake".into(),
            slug: "wake".into(),
            title: "Wake".into(),
            order: 1,
            path: "books/wake".into(),
            extra: Default::default(),
        }];
        let slot = |h: &str, o: u32| SceneSlot {
            scene_handle: h.into(),
            scene_order: o,
            heading_path: vec![],
            heading: None,
            from_line: None,
            to_line: None,
        };
        // After a reorder, "bbbbbbbbbbbbb" now sits first and "aaaaaaaaaaaaa" second.
        let index = BookIndex {
            schema_version: 1,
            book_id: "wake".into(),
            book_order: 1,
            scenes: vec![slot("bbbbbbbbbbbbb", 0), slot("aaaaaaaaaaaaa", 1)],
            tags: vec![],
            diagnostics: vec![],
        };
        let mut slots = SlotMap::default();
        slots.add_index(&index);
        let at = |h: Option<&str>, o: Option<u32>| StoryTime {
            book_id: "wake".into(),
            book_order: None,
            scene_handle: h.map(str::to_string),
            scene_order: o,
            heading_path: None,
        };
        // Stored sceneOrder 0 for "aaaaaaaaaaaaa" is stale; the handle wins.
        let stale = at(Some("aaaaaaaaaaaaa"), Some(0));
        let first = at(Some("bbbbbbbbbbbbb"), None);
        assert_eq!(
            cmp_story_time_with(&universe, &slots, &stale, &first),
            Some(Ordering::Greater)
        );
        // Without the slot map the stored order is all there is.
        assert_eq!(
            cmp_story_time(&universe, &stale, &first),
            Some(Ordering::Greater),
            "handle-only resolves to -1 without slots, stored 0 is later"
        );
        // A handle missing from the index falls back to its stored order.
        let gone = at(Some("ccccccccccccc"), Some(5));
        assert_eq!(
            cmp_story_time_with(&universe, &slots, &gone, &stale),
            Some(Ordering::Greater)
        );
        // A handle with no stored order and no slot is the start of the book.
        let lost = at(Some("ccccccccccccc"), None);
        assert_eq!(
            cmp_story_time_with(&universe, &slots, &lost, &first),
            Some(Ordering::Less)
        );
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn write_nwd_rebuilds_index() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        import_nw(&mut uni, fixtures().join("tiny"), "").unwrap();
        let rel = "books/tiny-book/content/bbbbbbbbbbbbb.nwd";
        let read = read_nwd(&uni, rel).unwrap();
        write_nwd(
            &mut uni,
            rel,
            "### Opening\n\n@tag: Mara\nHello.\n",
            &read.hash,
            false,
        )
        .unwrap();
        let text =
            std::fs::read_to_string(uni.root().join(".authorassist/index/tiny-book.json")).unwrap();
        assert!(text.contains("\"Mara\""));
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }
}
