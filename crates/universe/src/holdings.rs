//! Universe Holdings: a FileFormatSpec 1.5 project at `holdings/`, not a book.
//!
//! Collections are folders under the Novel root. Set aside and Move to book
//! allocate new handles. The destination project is saved before the source
//! items are removed. A failed destination save leaves the source in place.
//! Making a book from a collection uses that same move, then drops the seeded
//! chapter and scene and the empty collection folder. The seeded title-page
//! path is returned so callers mark only that H1 as boilerplate.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use aa_ipc::{
    BookRef, CompendiumEntry, FactRetarget, HoldingsItem, HoldingsTree, SceneSlot, StoryTime,
};
use nw_format::{
    atomic_write, ItemClass, ItemLayout, ItemSpec, ItemType, NwProject, NwdDocument, NwxItem,
    PROJECT_FILE, TOC_FILE,
};

use crate::board::description_line;
use crate::error::{Error, Result};
use crate::index::{rebuild_book_index, scene_slots};
use crate::nwd::honor_book_lock;
use crate::open::OpenUniverse;

pub const HOLDINGS_REL: &str = "holdings";
pub const HOLDINGS_ID: &str = "holdings";

struct Snap {
    nwx: Vec<u8>,
    toc: Option<Vec<u8>>,
    content_names: Vec<String>,
    /// `work.json` bytes, so a failed move leaves the record unchanged.
    work: Option<String>,
}

pub fn tree(open: &OpenUniverse) -> Result<HoldingsTree> {
    let root = open.jail.resolve(HOLDINGS_REL)?;
    if !root.join(PROJECT_FILE).is_file() {
        return Ok(HoldingsTree {
            present: false,
            items: Vec::new(),
        });
    }
    let project = NwProject::open(&root)?;
    let mut items = Vec::new();
    for item in &project.tree.items {
        let description = if item.item_type == ItemType::File {
            project
                .documents
                .iter()
                .find(|doc| doc.handle.as_deref() == Some(item.handle.as_str()))
                .map(|doc| description_line(&doc.body))
                .unwrap_or_default()
        } else {
            String::new()
        };
        items.push(holdings_item(item, &description));
    }
    Ok(HoldingsTree {
        present: true,
        items,
    })
}

pub fn create_collection(open: &mut OpenUniverse, name: &str) -> Result<HoldingsItem> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::InvalidName);
    }
    let (root, _) = ensure_holdings(open)?;
    let mut project = NwProject::open(&root)?;
    let novel = novel_root(&project)?;
    let item = project.create_item(ItemSpec {
        parent: Some(novel),
        item_type: ItemType::Folder,
        class: ItemClass::Novel,
        layout: None,
        name: name.to_string(),
        heading: None,
    })?;
    Ok(holdings_item(&item, ""))
}

pub fn create_snippet(open: &mut OpenUniverse, parent: &str, name: &str) -> Result<HoldingsItem> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::InvalidName);
    }
    let (root, created) = ensure_holdings(open)?;
    let made = (|| {
        let mut project = NwProject::open(&root)?;
        collection_ok(&project, parent)?;
        let item = project.create_item(ItemSpec {
            parent: Some(parent.to_string()),
            item_type: ItemType::File,
            class: ItemClass::Novel,
            layout: Some(ItemLayout::Document),
            name: name.to_string(),
            heading: Some("H3".into()),
        })?;
        Ok(holdings_item(&item, ""))
    })();
    if made.is_err() && created {
        discard_holdings(open, &root);
    }
    made
}

/// What leaving this document would do to progression clocks. Writes nothing.
pub fn departure(open: &OpenUniverse, book_id: &str, handle: &str) -> Result<Vec<FactRetarget>> {
    let book = find_book(open, book_id)?.clone();
    let root = open.jail.resolve(&book.path)?;
    let project = NwProject::open(&root)?;
    let removed = removed_handles(&document_subtree(&project, handle)?);
    let slots = scene_slots(open, &book.id)?;
    let mut rows = Vec::new();
    for meta in crate::compendium::list(open)? {
        let read = crate::compendium::read(open, &meta.id)?;
        let mut entry = read.entry;
        rows.extend(retarget_progressions(&mut entry, &book, &removed, &slots));
    }
    Ok(rows)
}

pub fn set_aside(
    open: &mut OpenUniverse,
    book_id: &str,
    handle: &str,
    collection: &str,
) -> Result<()> {
    if book_id == HOLDINGS_ID {
        return Err(xml("Set aside moves a document out of a book"));
    }
    let book = find_book(open, book_id)?.clone();
    let source_root = open.jail.resolve(&book.path)?;
    honor_book_lock(open, &book.slug, &source_root, false)?;
    {
        let project = NwProject::open(&source_root)?;
        document_subtree(&project, handle)?;
    }
    let (dest_root, created) = ensure_holdings(open)?;
    if let Err(e) = (|| {
        let dest = NwProject::open(&dest_root)?;
        collection_ok(&dest, collection)
    })() {
        if created {
            discard_holdings(open, &dest_root);
        }
        return Err(e);
    }
    transfer(
        open,
        &source_root,
        Some(book),
        handle,
        &dest_root,
        collection,
        created,
    )
}

pub fn move_to_book(
    open: &mut OpenUniverse,
    source_book_id: &str,
    handle: &str,
    dest_book_id: &str,
    parent: &str,
) -> Result<()> {
    if dest_book_id == HOLDINGS_ID {
        return Err(xml("Move to book files a document into a book"));
    }
    let dest_book = find_book(open, dest_book_id)?.clone();
    if source_book_id != HOLDINGS_ID {
        let source_book = find_book(open, source_book_id)?.clone();
        if source_book.id == dest_book.id {
            return reorder_within(open, &source_book, handle, parent);
        }
        let source_root = open.jail.resolve(&source_book.path)?;
        honor_book_lock(open, &source_book.slug, &source_root, false)?;
        let dest_root = open.jail.resolve(&dest_book.path)?;
        honor_book_lock(open, &dest_book.slug, &dest_root, false)?;
        {
            let dest = NwProject::open(&dest_root)?;
            book_parent_ok(&dest, parent, crate::work::unit_unused_at(&dest_root))?;
        }
        transfer(
            open,
            &source_root,
            Some(source_book),
            handle,
            &dest_root,
            parent,
            false,
        )?;
        let _ = rebuild_book_index(open, &dest_book.id);
        return Ok(());
    }

    let source_root = require_holdings(open)?;
    let dest_root = open.jail.resolve(&dest_book.path)?;
    honor_book_lock(open, &dest_book.slug, &dest_root, false)?;
    {
        let dest = NwProject::open(&dest_root)?;
        book_parent_ok(&dest, parent, crate::work::unit_unused_at(&dest_root))?;
    }
    transfer(open, &source_root, None, handle, &dest_root, parent, false)?;
    let _ = rebuild_book_index(open, &dest_book.id);
    Ok(())
}

/// Turn a Holdings collection into a book. Children move under the new Novel
/// root in sibling order. The title page from `book_create` stays. The seeded
/// chapter and scene do not. A failed create, or a failed first move, leaves
/// Holdings and `books[]` as they were.
///
/// Returns the book and the seeded title-page `.nwd` path. Callers that mark
/// boilerplate attribution must use only that path — moved H1 documents keep
/// whatever attribution they already had.
pub fn book_from_collection(
    open: &mut OpenUniverse,
    collection: &str,
    title: &str,
    preset: aa_ipc::WorkPreset,
) -> Result<(BookRef, String)> {
    let title = title.trim();
    if title.is_empty() {
        return Err(Error::InvalidName);
    }
    let holdings_root = require_holdings(open)?;
    let children = direct_documents(&holdings_root, collection)?;
    let book = create_book_for_collection(open, title, preset)?;
    let dest = match open.jail.resolve(&book.path) {
        Ok(path) => path,
        Err(e) => {
            let _ = crate::book::delete_book(open, &book.id);
            return Err(e);
        }
    };
    let (title_page_rel, moved) = match place_children(&holdings_root, &dest, &book.path, &children)
    {
        Ok(placed) => placed,
        Err(e) => {
            let _ = crate::book::delete_book(open, &book.id);
            return Err(e);
        }
    };
    let snap = match snapshot_bytes(&holdings_root) {
        Ok(snap) => snap,
        Err(e) => {
            let _ = crate::book::delete_book(open, &book.id);
            return Err(e);
        }
    };
    if let Err(e) = purge_with_restore(&holdings_root, collection) {
        // The new book holds copies of every moved document. Drop it only once
        // Holdings has its originals back; otherwise it may be the only copy.
        if let Err(restore) = restore_bytes(&holdings_root, &snap) {
            let _ = rebuild_book_index(open, &book.id);
            return Err(Error::RollbackFailed {
                cause: e.to_string(),
                rollback: format!(
                    "Holdings was not restored ({restore}); the moved documents were kept in {}",
                    book.path
                ),
            });
        }
        if let Err(delete) = crate::book::delete_book(open, &book.id) {
            return Err(Error::RollbackFailed {
                cause: e.to_string(),
                rollback: format!(
                    "Holdings was restored but {} was not removed ({delete})",
                    book.path
                ),
            });
        }
        return Err(e);
    }
    let _ = crate::work::drop_nodes(&holdings_root, &moved);
    let _ = rebuild_book_index(open, &book.id);
    Ok((book, title_page_rel))
}

/// The new work takes the chosen form. The stack's documents replace the
/// seeded outline below the title page; seeded node roles for removed items
/// are dropped on the next read.
fn create_book_for_collection(
    open: &mut OpenUniverse,
    title: &str,
    preset: aa_ipc::WorkPreset,
) -> Result<BookRef> {
    crate::book::create_work(open, title, "", preset)
}

fn direct_documents(root: &Path, collection: &str) -> Result<Vec<String>> {
    let project = NwProject::open(root)?;
    collection_ok(&project, collection)?;
    let mut kids: Vec<&NwxItem> = project
        .tree
        .items
        .iter()
        .filter(|item| item.parent.as_deref() == Some(collection))
        .collect();
    kids.sort_by(|a, b| a.order.cmp(&b.order).then(a.handle.cmp(&b.handle)));
    let mut handles = Vec::new();
    for kid in kids {
        if kid.item_type != ItemType::File {
            return Err(xml("only a document can move"));
        }
        document_subtree(&project, &kid.handle)?;
        handles.push(kid.handle.clone());
    }
    Ok(handles)
}

/// Returns the seeded title-page path and the Holdings handles that moved.
fn place_children(
    source: &Path,
    dest: &Path,
    book_path: &str,
    children: &[String],
) -> Result<(String, Vec<String>)> {
    let project = NwProject::open(dest)?;
    let novel = novel_root(&project)?;
    let title_page = project
        .tree
        .items
        .iter()
        .find(|item| {
            item.parent.as_deref() == Some(novel.as_str())
                && item.item_type == ItemType::File
                && item.meta.heading.as_deref() == Some("H1")
        })
        .ok_or_else(|| xml("seeded title page missing"))?;
    let title_page_rel = format!("{book_path}/content/{}.nwd", title_page.handle);
    let seeds: Vec<String> = project
        .tree
        .items
        .iter()
        .filter(|item| {
            item.parent.as_deref() == Some(novel.as_str())
                && item.meta.heading.as_deref() != Some("H1")
        })
        .map(|item| item.handle.clone())
        .collect();
    drop(project);
    for handle in seeds {
        purge_with_restore(dest, &handle)?;
    }
    let mut moved = HashMap::new();
    for handle in children {
        moved.extend(copy_documents(source, dest, handle, &novel)?);
    }
    // Node metadata from holdings/work.json follows the stack into the new
    // work. A failure here drops the whole new book, as any other step does.
    crate::work::carry_nodes(source, dest, &moved)?;
    Ok((title_page_rel, moved.into_keys().collect()))
}

struct BytesSnap {
    nwx: Vec<u8>,
    toc: Option<Vec<u8>>,
    files: Vec<(String, Vec<u8>)>,
    work: Option<String>,
}

fn snapshot_bytes(root: &Path) -> Result<BytesSnap> {
    let nwx = fs::read(root.join(PROJECT_FILE))?;
    let toc_path = root.join(TOC_FILE);
    let toc = if toc_path.is_file() {
        Some(fs::read(&toc_path)?)
    } else {
        None
    };
    let mut files = Vec::new();
    let content = root.join("content");
    if content.is_dir() {
        for entry in fs::read_dir(content)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                let name = entry.file_name().to_string_lossy().into_owned();
                files.push((name, fs::read(entry.path())?));
            }
        }
    }
    let work = crate::work::raw_at(root)?;
    Ok(BytesSnap {
        nwx,
        toc,
        files,
        work,
    })
}

fn restore_bytes(root: &Path, snap: &BytesSnap) -> Result<()> {
    failpoint("restore")?;
    atomic_write(root.join(PROJECT_FILE), &snap.nwx)?;
    let toc_path = root.join(TOC_FILE);
    match &snap.toc {
        Some(bytes) => atomic_write(&toc_path, bytes)?,
        None => remove_if_present(&toc_path)?,
    }
    let content = root.join("content");
    fs::create_dir_all(&content)?;
    let keep: HashSet<&str> = snap.files.iter().map(|(name, _)| name.as_str()).collect();
    for entry in fs::read_dir(&content)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if keep.contains(name.as_str()) {
            continue;
        }
        let path = entry.path();
        if path.is_file() {
            fs::remove_file(path)?;
        }
    }
    for (name, bytes) in &snap.files {
        atomic_write(content.join(name), bytes)?;
    }
    crate::work::restore_at(root, snap.work.as_deref())?;
    Ok(())
}

pub fn delete_item(open: &mut OpenUniverse, handle: &str) -> Result<()> {
    let root = require_holdings(open)?;
    let mut project = NwProject::open(&root)?;
    project.delete_item(handle)?;
    Ok(())
}

pub fn empty_trash(open: &mut OpenUniverse) -> Result<()> {
    let root = require_holdings(open)?;
    let mut project = NwProject::open(&root)?;
    project.empty_trash()?;
    Ok(())
}

fn transfer(
    open: &mut OpenUniverse,
    source_root: &Path,
    source_book: Option<BookRef>,
    handle: &str,
    dest_root: &Path,
    parent: &str,
    created_holdings: bool,
) -> Result<()> {
    let source = NwProject::open(source_root)?;
    let nodes = document_subtree(&source, handle)?;
    let removed = removed_handles(&nodes);
    drop(source);
    let slots = match &source_book {
        Some(book) => scene_slots(open, &book.id)?,
        None => Vec::new(),
    };
    let snap = snapshot(dest_root)?;
    let map = match copy_documents(source_root, dest_root, handle, parent) {
        Ok(map) => map,
        Err(e) => return fail(open, dest_root, &snap, created_holdings, e),
    };
    // Roles and release data travel with the moved items, in this transaction.
    if let Err(e) = crate::work::carry_nodes(source_root, dest_root, &map) {
        return fail(open, dest_root, &snap, created_holdings, e);
    }
    let backups = if let Some(book) = &source_book {
        match apply_retarget(open, book, &removed, &slots) {
            Ok(backups) => backups,
            Err(e) => return fail(open, dest_root, &snap, created_holdings, e),
        }
    } else {
        Vec::new()
    };
    if let Err(e) = purge_with_restore(source_root, handle) {
        if matches!(e, Error::RollbackFailed { .. }) {
            // The source was not put back. The destination copy may be the
            // only one left, so leave it and its retargeted entries in place.
            return Err(e);
        }
        undo_entries(open, backups);
        return fail(open, dest_root, &snap, created_holdings, e);
    }
    let gone: Vec<String> = map.keys().cloned().collect();
    let _ = crate::work::drop_nodes(source_root, &gone);
    if let Some(book) = &source_book {
        let _ = rebuild_book_index(open, &book.id);
    }
    Ok(())
}

fn fail(
    open: &mut OpenUniverse,
    dest_root: &Path,
    snap: &Snap,
    created_holdings: bool,
    err: Error,
) -> Result<()> {
    if created_holdings {
        discard_holdings(open, dest_root);
    } else {
        restore(dest_root, snap)?;
    }
    Err(err)
}

fn reorder_within(
    open: &mut OpenUniverse,
    book: &BookRef,
    handle: &str,
    parent: &str,
) -> Result<()> {
    let root = open.jail.resolve(&book.path)?;
    honor_book_lock(open, &book.slug, &root, false)?;
    let project = NwProject::open(&root)?;
    document_subtree(&project, handle)?;
    book_parent_ok(&project, parent, crate::work::unit_unused_at(&root))?;
    let order = project
        .tree
        .items
        .iter()
        .filter(|item| item.parent.as_deref() == Some(parent) && item.handle != handle)
        .count() as i32;
    drop(project);
    crate::items::move_item(open, &book.id, handle, parent, order, false)
}

/// Copy a document subtree into another project. Returns the old→new handle map.
fn copy_documents(
    source_root: &Path,
    dest_root: &Path,
    handle: &str,
    parent: &str,
) -> Result<HashMap<String, String>> {
    let source = NwProject::open(source_root)?;
    let nodes = document_subtree(&source, handle)?;
    let mut bodies = HashMap::new();
    for node in &nodes {
        if node.item_type != ItemType::File {
            continue;
        }
        let path = source_root
            .join("content")
            .join(format!("{}.nwd", node.handle));
        let doc = NwdDocument::read_file(&path)?;
        bodies.insert(node.handle.clone(), doc.body);
    }
    drop(source);
    let mut dest = NwProject::open(dest_root)?;
    let mut map: HashMap<String, String> = HashMap::new();
    for node in &nodes {
        let new_parent = if node.handle == handle {
            parent.to_string()
        } else {
            let old_parent = node
                .parent
                .as_deref()
                .ok_or_else(|| xml("moved document has no parent"))?;
            map.get(old_parent)
                .cloned()
                .ok_or_else(|| xml("moved document lost its parent"))?
        };
        let created = dest.create_item(ItemSpec {
            parent: Some(new_parent),
            item_type: node.item_type,
            class: node.class,
            layout: node.layout,
            name: node.name.clone(),
            heading: node.meta.heading.clone(),
        })?;
        map.insert(node.handle.clone(), created.handle.clone());
        if node.item_type == ItemType::File {
            let body = bodies.get(&node.handle).map(String::as_str).unwrap_or("\n");
            dest.write_nwd(&created.handle, body)?;
        }
    }
    Ok(map)
}

fn purge_with_restore(root: &Path, handle: &str) -> Result<()> {
    let project = NwProject::open(root)?;
    let doomed: Vec<String> = project
        .tree
        .items
        .iter()
        .filter(|item| is_under(&project.tree.items, &item.handle, handle))
        .map(|item| item.handle.clone())
        .collect();
    drop(project);
    let mut files = HashMap::new();
    for h in &doomed {
        let path = root.join("content").join(format!("{h}.nwd"));
        if path.is_file() {
            files.insert(h.clone(), fs::read(&path)?);
        }
    }
    let nwx_path = root.join(PROJECT_FILE);
    let nwx = fs::read(&nwx_path)?;
    let toc_path = root.join(TOC_FILE);
    let toc = if toc_path.is_file() {
        Some(fs::read(&toc_path)?)
    } else {
        None
    };
    let mut project = NwProject::open(root)?;
    let purged = project
        .purge_subtree(handle)
        .map_err(Error::from)
        .and_then(|()| failpoint(&format!("purge:{handle}")));
    drop(project);
    if let Err(e) = purged {
        // Try every restore step, then report the first one that failed so
        // callers never treat a half-restored source as safe to drop copies.
        let mut first: Option<Error> = None;
        let mut note = |r: Result<()>| {
            if let Err(err) = r {
                first.get_or_insert(err);
            }
        };
        note(failpoint("restore"));
        note(atomic_write(&nwx_path, &nwx).map_err(Error::from));
        note(match &toc {
            Some(bytes) => atomic_write(&toc_path, bytes).map_err(Error::from),
            None => remove_if_present(&toc_path),
        });
        for (h, bytes) in &files {
            let path = root.join("content").join(format!("{h}.nwd"));
            note(atomic_write(&path, bytes).map_err(Error::from));
        }
        return Err(match first {
            Some(restore) => Error::RollbackFailed {
                cause: e.to_string(),
                rollback: restore.to_string(),
            },
            None => e,
        });
    }
    Ok(())
}

fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
thread_local! {
    /// Test-only fault injection: names of steps that should fail.
    static FAILPOINTS: std::cell::RefCell<HashSet<String>> =
        std::cell::RefCell::new(HashSet::new());
}

#[cfg(test)]
fn failpoint(name: &str) -> Result<()> {
    if FAILPOINTS.with(|f| f.borrow().contains(name)) {
        return Err(Error::Io(std::io::Error::other(format!(
            "injected {name} failure"
        ))));
    }
    Ok(())
}

#[cfg(not(test))]
#[inline(always)]
fn failpoint(_name: &str) -> Result<()> {
    Ok(())
}

fn apply_retarget(
    open: &mut OpenUniverse,
    book: &BookRef,
    removed: &HashSet<String>,
    slots: &[SceneSlot],
) -> Result<Vec<CompendiumEntry>> {
    let mut backups = Vec::new();
    let metas = crate::compendium::list(open)?;
    for meta in metas {
        let read = crate::compendium::read(open, &meta.id)?;
        let mut entry = read.entry.clone();
        let rows = retarget_progressions(&mut entry, book, removed, slots);
        if rows.is_empty() {
            continue;
        }
        match crate::compendium::write_fields(open, entry, &read.entry_hash) {
            Ok(_) => backups.push(read.entry),
            Err(e) => {
                undo_entries(open, backups);
                return Err(e);
            }
        }
    }
    Ok(backups)
}

fn undo_entries(open: &mut OpenUniverse, backups: Vec<CompendiumEntry>) {
    for entry in backups.into_iter().rev() {
        let Ok(current) = crate::compendium::read(open, &entry.id) else {
            continue;
        };
        let _ = crate::compendium::write_fields(open, entry, &current.entry_hash);
    }
}

fn retarget_progressions(
    entry: &mut CompendiumEntry,
    book: &BookRef,
    removed: &HashSet<String>,
    slots: &[SceneSlot],
) -> Vec<FactRetarget> {
    let mut rows = Vec::new();
    for progression in &mut entry.progressions {
        if let Some(scene_name) = adjust_clock(&mut progression.applies_from, book, removed, slots)
        {
            rows.push(FactRetarget {
                entry_name: entry.name.clone(),
                fact: progression.field.clone(),
                scene_name,
            });
        }
        if let Some(until) = progression.applies_until.as_mut() {
            if let Some(scene_name) = adjust_clock(until, book, removed, slots) {
                rows.push(FactRetarget {
                    entry_name: entry.name.clone(),
                    fact: progression.field.clone(),
                    scene_name,
                });
            }
        }
    }
    rows
}

/// `Some(scene name)` when the clock moved. `Some(None)` when the scene was cleared.
fn adjust_clock(
    clock: &mut StoryTime,
    book: &BookRef,
    removed: &HashSet<String>,
    slots: &[SceneSlot],
) -> Option<Option<String>> {
    if clock.book_id != book.id && clock.book_id != book.slug {
        return None;
    }
    let handle = clock.scene_handle.clone()?;
    if !removed.contains(&handle) {
        return None;
    }
    let old_index = slots
        .iter()
        .position(|slot| {
            slot.scene_handle == handle
                && clock
                    .scene_order
                    .map(|order| order == slot.scene_order)
                    .unwrap_or(true)
        })
        .or_else(|| slots.iter().position(|slot| slot.scene_handle == handle));
    let positions: Vec<usize> = slots
        .iter()
        .enumerate()
        .filter(|(_, slot)| !removed.contains(&slot.scene_handle))
        .map(|(index, _)| index)
        .collect();
    let chosen = old_index.and_then(|idx| {
        positions
            .iter()
            .copied()
            .find(|pos| *pos > idx)
            .or_else(|| positions.iter().copied().rev().find(|pos| *pos < idx))
    });
    match chosen {
        Some(pos) => {
            let Some(slot) = slots.get(pos) else {
                clock.scene_handle = None;
                clock.scene_order = None;
                clock.heading_path = None;
                return Some(None);
            };
            let order = positions.iter().position(|p| *p == pos).unwrap_or(0) as u32;
            let name = slot
                .heading
                .clone()
                .filter(|text| !text.is_empty())
                .or_else(|| slot.heading_path.last().cloned())
                .unwrap_or_else(|| "Scene".into());
            clock.scene_handle = Some(slot.scene_handle.clone());
            clock.scene_order = Some(order);
            clock.heading_path = Some(slot.heading_path.clone());
            Some(Some(name))
        }
        None => {
            clock.scene_handle = None;
            clock.scene_order = None;
            clock.heading_path = None;
            Some(None)
        }
    }
}

fn ensure_holdings(open: &mut OpenUniverse) -> Result<(PathBuf, bool)> {
    let root = open.jail.resolve(HOLDINGS_REL)?;
    let created = !root.join(PROJECT_FILE).is_file();
    if created {
        NwProject::create_holdings(&root)?;
    }
    honor_book_lock(open, HOLDINGS_ID, &root, false)?;
    Ok((root, created))
}

fn require_holdings(open: &mut OpenUniverse) -> Result<PathBuf> {
    let root = open.jail.resolve(HOLDINGS_REL)?;
    if !root.join(PROJECT_FILE).is_file() {
        return Err(xml("Holdings does not exist yet"));
    }
    honor_book_lock(open, HOLDINGS_ID, &root, false)?;
    Ok(root)
}

fn discard_holdings(open: &mut OpenUniverse, root: &Path) {
    let _ = fs::remove_dir_all(root);
    open.book_locks.remove(HOLDINGS_ID);
}

fn snapshot(root: &Path) -> Result<Snap> {
    let nwx = fs::read(root.join(PROJECT_FILE))?;
    let toc_path = root.join(TOC_FILE);
    let toc = if toc_path.is_file() {
        Some(fs::read(toc_path)?)
    } else {
        None
    };
    let mut content_names = Vec::new();
    let content = root.join("content");
    if content.is_dir() {
        for entry in fs::read_dir(content)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                if let Some(name) = entry.file_name().to_str() {
                    content_names.push(name.to_string());
                }
            }
        }
    }
    Ok(Snap {
        nwx,
        toc,
        content_names,
        work: crate::work::raw_at(root)?,
    })
}

fn restore(root: &Path, snap: &Snap) -> Result<()> {
    atomic_write(root.join(PROJECT_FILE), &snap.nwx)?;
    let toc_path = root.join(TOC_FILE);
    match &snap.toc {
        Some(bytes) => atomic_write(&toc_path, bytes)?,
        None => {
            let _ = fs::remove_file(&toc_path);
        }
    }
    let content = root.join("content");
    if content.is_dir() {
        for entry in fs::read_dir(&content)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if snap.content_names.iter().any(|kept| kept == &name) {
                continue;
            }
            let path = entry.path();
            if path.is_file() {
                fs::remove_file(path)?;
            }
        }
    }
    crate::work::restore_at(root, snap.work.as_deref())?;
    Ok(())
}

fn document_subtree(project: &NwProject, handle: &str) -> Result<Vec<NwxItem>> {
    let item = project
        .tree
        .item(handle)
        .ok_or_else(|| Error::Format(nw_format::Error::ItemNotFound(handle.to_string())))?
        .clone();
    if item.item_type == ItemType::Root {
        return Err(xml("cannot move a root"));
    }
    if item.item_type != ItemType::File {
        return Err(xml("only a document can move"));
    }
    if under_trash(&project.tree.items, handle) {
        return Err(xml("Cannot move an item out of Trash"));
    }
    let mut out = vec![item];
    append_children(&project.tree.items, handle, &mut out);
    Ok(out)
}

fn append_children(items: &[NwxItem], parent: &str, out: &mut Vec<NwxItem>) {
    let mut kids: Vec<&NwxItem> = items
        .iter()
        .filter(|item| item.parent.as_deref() == Some(parent))
        .collect();
    kids.sort_by(|a, b| a.order.cmp(&b.order).then(a.handle.cmp(&b.handle)));
    for kid in kids {
        out.push(kid.clone());
        append_children(items, &kid.handle, out);
    }
}

fn removed_handles(nodes: &[NwxItem]) -> HashSet<String> {
    nodes.iter().map(|item| item.handle.clone()).collect()
}

fn collection_ok(project: &NwProject, handle: &str) -> Result<()> {
    let novel = novel_root(project)?;
    let item = project
        .tree
        .item(handle)
        .ok_or_else(|| Error::Format(nw_format::Error::ItemNotFound(handle.to_string())))?;
    if item.item_type == ItemType::Folder
        && item.class == ItemClass::Novel
        && item.parent.as_deref() == Some(novel.as_str())
    {
        Ok(())
    } else {
        Err(xml("Choose a collection in Holdings"))
    }
}

/// `title_ok` lets an H1 title page hold the document. That is true when the
/// destination work does not use the unit level (a short story or flash),
/// so a scene can sit under its title page.
fn book_parent_ok(project: &NwProject, parent: &str, title_ok: bool) -> Result<()> {
    let novel = novel_root(project)?;
    let item = project
        .tree
        .item(parent)
        .ok_or_else(|| Error::Format(nw_format::Error::ItemNotFound(parent.to_string())))?;
    if under_trash(&project.tree.items, parent) || !is_under(&project.tree.items, parent, &novel) {
        return Err(xml("That parent cannot hold the document"));
    }
    let ok = match item.item_type {
        ItemType::Root => item.class == ItemClass::Novel && parent == novel,
        ItemType::Folder => item.class == ItemClass::Novel,
        ItemType::File => {
            item.class == ItemClass::Novel
                && (item.meta.heading.as_deref() == Some("H2")
                    || (title_ok && item.meta.heading.as_deref() == Some("H1")))
        }
    };
    if ok {
        Ok(())
    } else {
        Err(xml("That parent cannot hold the document"))
    }
}

fn novel_root(project: &NwProject) -> Result<String> {
    project
        .tree
        .items
        .iter()
        .find(|item| item.item_type == ItemType::Root && item.class == ItemClass::Novel)
        .map(|item| item.handle.clone())
        .ok_or_else(|| xml("the project has no Novel root"))
}

fn under_trash(items: &[NwxItem], handle: &str) -> bool {
    let mut cur = Some(handle);
    for _ in 0..64 {
        let Some(h) = cur else {
            return false;
        };
        let Some(item) = items.iter().find(|item| item.handle == h) else {
            return false;
        };
        if item.class == ItemClass::Trash && item.item_type == ItemType::Root {
            return true;
        }
        cur = item.parent.as_deref();
    }
    false
}

fn is_under(items: &[NwxItem], handle: &str, ancestor: &str) -> bool {
    if handle == ancestor {
        return true;
    }
    let mut cur = handle;
    for _ in 0..64 {
        let Some(item) = items.iter().find(|item| item.handle == cur) else {
            return false;
        };
        match item.parent.as_deref() {
            Some(parent) if parent == ancestor => return true,
            Some(parent) => cur = parent,
            None => return false,
        }
    }
    false
}

fn find_book<'a>(open: &'a OpenUniverse, book_id: &str) -> Result<&'a BookRef> {
    open.universe
        .books
        .iter()
        .find(|book| book.id == book_id || book.slug == book_id)
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))
}

fn holdings_item(item: &NwxItem, description: &str) -> HoldingsItem {
    let rel = if item.item_type == ItemType::File {
        Some(format!("{HOLDINGS_REL}/content/{}.nwd", item.handle))
    } else {
        None
    };
    HoldingsItem {
        handle: item.handle.clone(),
        parent: item.parent.clone(),
        order: item.order,
        item_type: item.item_type.as_str().to_string(),
        class: item.class.as_str().to_string(),
        layout: item.layout.map(|layout| layout.as_str().to_string()),
        name: item.name.clone(),
        rel,
        word_count: item.meta.word_count,
        heading: item.meta.heading.clone(),
        description: description.to_string(),
    }
}

fn xml(message: &str) -> Error {
    Error::Format(nw_format::Error::Xml(message.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::compendium::{self, create as create_entry};
    use crate::gitignore::GITIGNORE;
    use crate::items::{create_item, tree as book_tree};
    use crate::nwd::{read_nwd, write_nwd};
    use crate::open::{close, create as create_universe};
    use aa_ipc::{ItemCreate, Progression, StoryTime};
    use nw_format::{ItemClass, ItemLayout, ItemSpec, ItemType};
    use std::io::Read;
    use std::time::{SystemTime, UNIX_EPOCH};

    const QUILL: &str = "The quill stayed in the drawer.";

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-holdings-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file_named<'a>(
        rows: &'a [aa_ipc::ItemDto],
        heading: &str,
        name: &str,
    ) -> &'a aa_ipc::ItemDto {
        rows.iter()
            .find(|item| item.heading.as_deref() == Some(heading) && item.name == name)
            .unwrap()
    }

    fn write_body(open: &mut OpenUniverse, rel: &str, body: &str) {
        let read = read_nwd(open, rel).unwrap();
        write_nwd(open, rel, body, &read.hash, false).unwrap();
    }

    #[test]
    fn chapter_moves_to_holdings_then_another_book() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let source = create_book(&mut uni, "Source", "").unwrap();
        let other = create_book(&mut uni, "Other", "").unwrap();
        let rows = book_tree(&uni, &source.id).unwrap();
        let root = rows
            .iter()
            .find(|item| item.item_type == "ROOT" && item.class == "NOVEL")
            .unwrap()
            .clone();
        let chapter = file_named(&rows, "H2", "Chapter").clone();
        let scene = file_named(&rows, "H3", "Scene").clone();
        let staying_chapter = create_item(
            &mut uni,
            &source.id,
            ItemCreate {
                parent: Some(root.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Kept".into(),
                heading: Some("H2".into()),
            },
            false,
        )
        .unwrap();
        let staying = create_item(
            &mut uni,
            &source.id,
            ItemCreate {
                parent: Some(staying_chapter.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Staying".into(),
                heading: Some("H3".into()),
            },
            false,
        )
        .unwrap();
        let following = create_item(
            &mut uni,
            &source.id,
            ItemCreate {
                parent: Some(chapter.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Following".into(),
                heading: Some("H3".into()),
            },
            false,
        )
        .unwrap();
        let scene_body =
            format!("### Scene\n\n{QUILL}\n\n%Synopsis: A scene waiting\n\n@tag: Shared\n");
        let follow_body = "### Following\n\nAfter the quill.\n";
        let stay_body = "### Staying\n\nThe lamp stayed lit.\n";
        write_body(&mut uni, scene.rel.as_deref().unwrap(), &scene_body);
        write_body(&mut uni, following.rel.as_deref().unwrap(), follow_body);
        write_body(&mut uni, staying.rel.as_deref().unwrap(), stay_body);

        let other_rows = book_tree(&uni, &other.id).unwrap();
        let other_scene = file_named(&other_rows, "H3", "Scene").clone();
        write_body(
            &mut uni,
            other_scene.rel.as_deref().unwrap(),
            "### Scene\n\n@tag: Shared\n",
        );
        let other_root = other_rows
            .iter()
            .find(|item| item.item_type == "ROOT" && item.class == "NOVEL")
            .unwrap()
            .handle
            .clone();

        let sheet = create_entry(&mut uni, "character", "Mara").unwrap();
        let mut entry = sheet.entry;
        entry.progressions.push(Progression {
            id: "where".into(),
            field: "Where".into(),
            value: serde_json::json!("harbor"),
            applies_from: StoryTime {
                book_id: source.id.clone(),
                book_order: Some(source.order),
                scene_handle: Some(scene.handle.clone()),
                scene_order: Some(0),
                heading_path: Some(vec!["Chapter".into(), "Scene".into()]),
            },
            applies_until: Some(StoryTime {
                book_id: source.id.clone(),
                book_order: Some(source.order),
                scene_handle: Some(scene.handle.clone()),
                scene_order: Some(0),
                heading_path: Some(vec!["Chapter".into(), "Scene".into()]),
            }),
            note: None,
            updated_at: None,
        });
        compendium::write_fields(&mut uni, entry, &sheet.entry_hash).unwrap();

        let words_before = NwProject::open(uni.root().join(&source.path))
            .unwrap()
            .tree
            .content
            .novel_words
            .unwrap();
        let nwx_before = fs::read(uni.root().join(&source.path).join("nwProject.nwx")).unwrap();
        let preview = departure(&uni, &source.id, &chapter.handle).unwrap();
        let nwx_after_preview =
            fs::read(uni.root().join(&source.path).join("nwProject.nwx")).unwrap();
        assert_eq!(nwx_before, nwx_after_preview);
        assert_eq!(preview.len(), 2);
        assert!(preview
            .iter()
            .all(|row| row.entry_name == "Mara" && row.fact == "Where"));
        assert!(preview
            .iter()
            .all(|row| row.scene_name.as_deref() == Some("Staying")));

        assert!(!uni.root().join(HOLDINGS_REL).exists());
        let collection = create_collection(&mut uni, "Cuts").unwrap();
        set_aside(&mut uni, &source.id, &chapter.handle, &collection.handle).unwrap();

        assert!(!uni
            .universe
            .books
            .iter()
            .any(|book| book.path == HOLDINGS_REL));
        assert!(!GITIGNORE.contains("holdings"));
        let held = NwProject::open(uni.root().join(HOLDINGS_REL)).unwrap();
        let novel = held
            .tree
            .items
            .iter()
            .find(|item| item.item_type == ItemType::Root && item.class == ItemClass::Novel)
            .unwrap();
        assert_eq!(novel.name, "Holdings");
        assert!(held
            .tree
            .items
            .iter()
            .all(|item| item.meta.heading.as_deref() != Some("H1")));
        let outline = tree(&uni).unwrap();
        assert!(outline.present);
        let held_scene = outline
            .items
            .iter()
            .find(|item| item.name == "Scene")
            .unwrap();
        assert_eq!(held_scene.description, "A scene waiting");
        let held_follow = outline
            .items
            .iter()
            .find(|item| item.name == "Following")
            .unwrap();
        assert_eq!(held_scene.parent, held_follow.parent);
        assert!(held_scene.order < held_follow.order);
        assert_ne!(held_scene.handle, scene.handle);
        let scene_file = uni.root().join(held_scene.rel.as_deref().unwrap());
        let doc = NwdDocument::read_file(&scene_file).unwrap();
        assert_eq!(doc.body, scene_body);
        assert_eq!(doc.recovery.name.as_deref(), Some("Scene"));
        assert_eq!(
            doc.recovery.path.as_deref(),
            Some(format!(
                "{}/{}",
                held_scene.parent.as_deref().unwrap(),
                held_scene.handle
            ))
            .as_deref()
        );
        assert!(doc.raw.contains("%%~kind: NOVEL/DOCUMENT\n"));
        assert!(!uni
            .root()
            .join(&source.path)
            .join("content")
            .join(format!("{}.nwd", scene.handle))
            .exists());
        let source_index = crate::index::get_book_index(&uni, &source.id).unwrap();
        assert!(source_index
            .scenes
            .iter()
            .all(|slot| slot.scene_handle != scene.handle));
        assert!(source_index
            .scenes
            .iter()
            .any(|slot| slot.scene_handle == staying.handle));
        let words_after = NwProject::open(uni.root().join(&source.path))
            .unwrap()
            .tree
            .content
            .novel_words
            .unwrap();
        assert!(words_after < words_before);
        let mara = compendium::read(&uni, "mara").unwrap();
        let clock = &mara.entry.progressions[0];
        assert_eq!(clock.applies_from.book_id, source.id);
        assert_eq!(
            clock.applies_from.scene_handle.as_deref(),
            Some(staying.handle.as_str())
        );
        assert_eq!(
            clock
                .applies_until
                .as_ref()
                .unwrap()
                .scene_handle
                .as_deref(),
            Some(staying.handle.as_str())
        );
        assert_ne!(
            clock.applies_from.scene_handle.as_deref(),
            Some(held_scene.handle.as_str())
        );

        move_to_book(
            &mut uni,
            HOLDINGS_ID,
            &outline
                .items
                .iter()
                .find(|item| item.name == "Chapter")
                .unwrap()
                .handle,
            &other.id,
            &other_root,
        )
        .unwrap();
        let other_rows = book_tree(&uni, &other.id).unwrap();
        let moved = other_rows
            .iter()
            .find(|item| item.name == "Scene" && item.handle != other_scene.handle)
            .unwrap();
        let moved_doc =
            NwdDocument::read_file(uni.root().join(moved.rel.as_deref().unwrap())).unwrap();
        assert_eq!(moved_doc.body, scene_body);
        assert_ne!(moved.handle, scene.handle);
        assert_ne!(moved.handle, held_scene.handle);
        let other_index = crate::index::get_book_index(&uni, &other.id).unwrap();
        assert!(other_index
            .scenes
            .iter()
            .any(|slot| slot.scene_handle == moved.handle));
        assert!(other_index
            .diagnostics
            .iter()
            .any(|diag| diag.code == "duplicate-tag"));
        let mara = compendium::read(&uni, "mara").unwrap();
        assert_eq!(mara.entry.progressions[0].applies_from.book_id, source.id);
        assert_eq!(
            mara.entry.progressions[0]
                .applies_from
                .scene_handle
                .as_deref(),
            Some(staying.handle.as_str())
        );
        assert!(mara.entry.progressions.iter().all(|prg| {
            prg.applies_from.scene_handle.as_deref() != Some(moved.handle.as_str())
                && prg
                    .applies_until
                    .as_ref()
                    .and_then(|until| until.scene_handle.as_deref())
                    != Some(moved.handle.as_str())
        }));
        assert!(tree(&uni)
            .unwrap()
            .items
            .iter()
            .all(|item| item.name != "Scene"));

        let exported = crate::export::export_universe(&uni, parent.join("out")).unwrap();
        assert!(exported.join("holdings/nwProject.nwx").is_file());
        crate::export::export_universe(&uni, parent.join("out")).unwrap();
        let epub_dir = parent.join("epub");
        fs::create_dir_all(&epub_dir).unwrap();
        let written = crate::epub::export_epub(&mut uni, &source.id, &epub_dir, None).unwrap();
        let file = fs::File::open(&written.epub).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut text = String::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            text.push_str(&String::from_utf8_lossy(&bytes));
        }
        assert!(!text.contains(QUILL));

        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn failed_destination_save_leaves_the_source() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let source = create_book(&mut uni, "Source", "").unwrap();
        let other = create_book(&mut uni, "Other", "").unwrap();
        let rows = book_tree(&uni, &source.id).unwrap();
        let chapter = file_named(&rows, "H2", "Chapter").clone();
        let scene = file_named(&rows, "H3", "Scene").clone();
        let body = format!("### Scene\n\n{QUILL}\n");
        write_body(&mut uni, scene.rel.as_deref().unwrap(), &body);
        let other_root = uni.root().join(&other.path);
        let nwx = fs::read(other_root.join("nwProject.nwx")).unwrap();
        let content = other_root.join("content");
        fs::remove_dir_all(&content).unwrap();
        fs::write(&content, b"not a directory").unwrap();
        let other_rows = book_tree(&uni, &other.id).unwrap();
        let parent_handle = other_rows
            .iter()
            .find(|item| item.item_type == "ROOT" && item.class == "NOVEL")
            .unwrap()
            .handle
            .clone();
        let err = move_to_book(
            &mut uni,
            &source.id,
            &chapter.handle,
            &other.id,
            &parent_handle,
        )
        .unwrap_err();
        assert!(!err.to_string().is_empty());
        assert_eq!(fs::read(other_root.join("nwProject.nwx")).unwrap(), nwx);
        assert!(uni
            .root()
            .join(&source.path)
            .join("content")
            .join(format!("{}.nwd", scene.handle))
            .is_file());
        let still = NwdDocument::read_file(
            uni.root()
                .join(&source.path)
                .join("content")
                .join(format!("{}.nwd", scene.handle)),
        )
        .unwrap();
        assert_eq!(still.body, body);
        assert!(book_tree(&uni, &source.id)
            .unwrap()
            .iter()
            .any(|item| item.handle == chapter.handle));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn last_scene_clears_the_clock_and_a_missing_collection_removes_new_holdings() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let source = create_book(&mut uni, "Source", "").unwrap();
        let rows = book_tree(&uni, &source.id).unwrap();
        let scene = file_named(&rows, "H3", "Scene").clone();
        let sheet = create_entry(&mut uni, "character", "Mara").unwrap();
        let mut entry = sheet.entry;
        entry.progressions.push(Progression {
            id: "where".into(),
            field: "Where".into(),
            value: serde_json::json!("harbor"),
            applies_from: StoryTime {
                book_id: source.id.clone(),
                book_order: None,
                scene_handle: Some(scene.handle.clone()),
                scene_order: Some(0),
                heading_path: None,
            },
            applies_until: None,
            note: None,
            updated_at: None,
        });
        compendium::write_fields(&mut uni, entry, &sheet.entry_hash).unwrap();
        let err = set_aside(&mut uni, &source.id, &scene.handle, "missing-collection").unwrap_err();
        assert!(err.to_string().contains("collection"));
        assert!(!uni.root().join(HOLDINGS_REL).exists());
        assert!(uni.root().join(scene.rel.as_deref().unwrap()).is_file());
        let collection = create_collection(&mut uni, "Cuts").unwrap();
        set_aside(&mut uni, &source.id, &scene.handle, &collection.handle).unwrap();
        let mara = compendium::read(&uni, "mara").unwrap();
        let clock = &mara.entry.progressions[0].applies_from;
        assert_eq!(clock.book_id, source.id);
        assert!(clock.scene_handle.is_none());
        assert!(clock.scene_order.is_none());
        assert!(clock.heading_path.is_none());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn snippet_edits_trash_and_lock_stay_inside_holdings() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let source = create_book(&mut uni, "Source", "").unwrap();
        let book_scene = book_tree(&uni, &source.id)
            .unwrap()
            .into_iter()
            .find(|item| item.heading.as_deref() == Some("H3"))
            .unwrap();
        let collection = create_collection(&mut uni, "Cuts").unwrap();
        let snippet = create_snippet(&mut uni, &collection.handle, "Loose").unwrap();
        let rel = snippet.rel.unwrap();
        let read = read_nwd(&uni, &rel).unwrap();
        assert_eq!(read.text, "### Loose\n\n");
        assert!(!read.text.contains("%%~"));
        let ack = write_nwd(&mut uni, &rel, "### Loose\n\nA line.\n", &read.hash, false).unwrap();
        let again = read_nwd(&uni, &rel).unwrap();
        assert_eq!(again.hash, ack.hash);
        assert!(again.text.contains("A line."));
        assert!(!uni
            .root()
            .join(".authorassist/index/holdings.json")
            .exists());
        let index = crate::index::get_book_index(&uni, &source.id).unwrap();
        assert!(index
            .scenes
            .iter()
            .any(|slot| slot.scene_handle == book_scene.handle));
        delete_item(&mut uni, &snippet.handle).unwrap();
        assert!(uni.root().join(&rel).is_file());
        empty_trash(&mut uni).unwrap();
        assert!(!uni.root().join(&rel).exists());
        assert!(uni.root().join(book_scene.rel.unwrap()).is_file());
        let lock = uni.root().join(HOLDINGS_REL).join("nwProject.lock");
        assert!(lock.is_file());
        close(&uni).unwrap();
        assert!(!lock.exists());
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn move_inside_one_book_keeps_the_handle() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let source = create_book(&mut uni, "Source", "").unwrap();
        let rows = book_tree(&uni, &source.id).unwrap();
        let root = rows
            .iter()
            .find(|item| item.item_type == "ROOT" && item.class == "NOVEL")
            .unwrap()
            .clone();
        let scene = file_named(&rows, "H3", "Scene").clone();
        let kept = create_item(
            &mut uni,
            &source.id,
            ItemCreate {
                parent: Some(root.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Kept".into(),
                heading: Some("H2".into()),
            },
            false,
        )
        .unwrap();
        let sheet = create_entry(&mut uni, "character", "Mara").unwrap();
        let mut entry = sheet.entry;
        entry.progressions.push(Progression {
            id: "where".into(),
            field: "Where".into(),
            value: serde_json::json!("harbor"),
            applies_from: StoryTime {
                book_id: source.id.clone(),
                book_order: None,
                scene_handle: Some(scene.handle.clone()),
                scene_order: Some(0),
                heading_path: None,
            },
            applies_until: None,
            note: None,
            updated_at: None,
        });
        compendium::write_fields(&mut uni, entry, &sheet.entry_hash).unwrap();
        move_to_book(
            &mut uni,
            &source.id,
            &scene.handle,
            &source.id,
            &kept.handle,
        )
        .unwrap();
        let rows = book_tree(&uni, &source.id).unwrap();
        let moved = rows
            .iter()
            .find(|item| item.handle == scene.handle)
            .unwrap();
        assert_eq!(moved.parent.as_deref(), Some(kept.handle.as_str()));
        let mara = compendium::read(&uni, "mara").unwrap();
        assert_eq!(
            mara.entry.progressions[0]
                .applies_from
                .scene_handle
                .as_deref(),
            Some(scene.handle.as_str())
        );
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    fn nest_under(open: &mut OpenUniverse, parent: &str, name: &str, body: &str) -> String {
        let root = open.root().join(HOLDINGS_REL);
        let mut project = NwProject::open(&root).unwrap();
        let item = project
            .create_item(ItemSpec {
                parent: Some(parent.to_string()),
                item_type: ItemType::File,
                class: ItemClass::Novel,
                layout: Some(ItemLayout::Document),
                name: name.to_string(),
                heading: Some("H3".into()),
            })
            .unwrap();
        project.write_nwd(&item.handle, body).unwrap();
        item.handle
    }

    #[test]
    fn collection_of_snippets_becomes_a_book() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let anchor = create_book(&mut uni, "Anchor", "").unwrap();
        let anchor_rows = book_tree(&uni, &anchor.id).unwrap();
        let anchor_scene = file_named(&anchor_rows, "H3", "Scene").clone();
        let sheet = create_entry(&mut uni, "character", "Mara").unwrap();
        let mut entry = sheet.entry;
        entry.progressions.push(Progression {
            id: "where".into(),
            field: "Where".into(),
            value: serde_json::json!("harbor"),
            applies_from: StoryTime {
                book_id: anchor.id.clone(),
                book_order: Some(anchor.order),
                scene_handle: Some(anchor_scene.handle.clone()),
                scene_order: Some(0),
                heading_path: Some(vec!["Scene".into()]),
            },
            applies_until: None,
            note: None,
            updated_at: None,
        });
        compendium::write_fields(&mut uni, entry, &sheet.entry_hash).unwrap();

        let collection = create_collection(&mut uni, "Shorts").unwrap();
        let kept = create_collection(&mut uni, "Kept").unwrap();
        let one = create_snippet(&mut uni, &collection.handle, "One").unwrap();
        let two = create_snippet(&mut uni, &collection.handle, "Two").unwrap();
        let three = create_snippet(&mut uni, &collection.handle, "Three").unwrap();
        let one_body = "### One\n\nThe first quill.\n";
        let two_body = "### Two\n\nThe second quill.\n";
        let three_body = "### Three\n\nThe third quill.\n";
        let nest_body = "### Nest\n\nA scene under the second snippet.\n";
        write_body(&mut uni, one.rel.as_deref().unwrap(), one_body);
        write_body(&mut uni, two.rel.as_deref().unwrap(), two_body);
        write_body(&mut uni, three.rel.as_deref().unwrap(), three_body);
        let nest = nest_under(&mut uni, &two.handle, "Nest", nest_body);
        let old_handles = [
            one.handle.clone(),
            two.handle.clone(),
            three.handle.clone(),
            nest.clone(),
        ];

        let (book, title_page_rel) = book_from_collection(
            &mut uni,
            &collection.handle,
            "Short stories",
            aa_ipc::WorkPreset::Novel,
        )
        .unwrap();
        assert!(title_page_rel.ends_with(".nwd"));
        assert!(title_page_rel.starts_with(&format!("{}/content/", book.path)));
        assert_eq!(book.title, "Short stories");
        assert!(uni.universe.books.iter().any(|row| row.id == book.id));
        assert!(!uni
            .universe
            .books
            .iter()
            .any(|row| row.path == HOLDINGS_REL));

        let rows = book_tree(&uni, &book.id).unwrap();
        assert!(rows
            .iter()
            .all(|item| item.name != "Chapter" && item.name != "Scene"));
        assert!(rows
            .iter()
            .all(|item| item.heading.as_deref() != Some("H2")));
        let root = rows
            .iter()
            .find(|item| item.item_type == "ROOT" && item.class == "NOVEL")
            .unwrap();
        let mut top: Vec<_> = rows
            .iter()
            .filter(|item| item.parent.as_deref() == Some(root.handle.as_str()))
            .collect();
        top.sort_by_key(|item| item.order);
        let names: Vec<_> = top.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["Short stories", "One", "Two", "Three"]);
        assert_eq!(top[0].heading.as_deref(), Some("H1"));
        let two_item = rows.iter().find(|item| item.name == "Two").unwrap();
        let nest_item = rows.iter().find(|item| item.name == "Nest").unwrap();
        assert_eq!(nest_item.parent.as_deref(), Some(two_item.handle.as_str()));
        assert!(old_handles
            .iter()
            .all(|handle| rows.iter().all(|item| item.handle != *handle)));
        for (name, body) in [
            ("One", one_body),
            ("Two", two_body),
            ("Three", three_body),
            ("Nest", nest_body),
        ] {
            let item = rows.iter().find(|item| item.name == name).unwrap();
            assert_eq!(item.heading.as_deref(), Some("H3"));
            let doc =
                NwdDocument::read_file(uni.root().join(item.rel.as_deref().unwrap())).unwrap();
            assert_eq!(doc.body, body);
        }

        let index = crate::index::get_book_index(&uni, &book.id).unwrap();
        let headings: Vec<_> = index
            .scenes
            .iter()
            .filter_map(|slot| slot.heading.clone())
            .collect();
        for name in ["One", "Two", "Three", "Nest"] {
            assert!(
                headings.iter().any(|heading| heading == name),
                "{headings:?}"
            );
        }
        assert!(!headings
            .iter()
            .any(|heading| heading == "Chapter" || heading == "Scene"));

        let read = compendium::read(&uni, "mara").unwrap();
        let clock = &read.entry.progressions[0].applies_from;
        assert_eq!(clock.book_id, anchor.id);
        assert_eq!(
            clock.scene_handle.as_deref(),
            Some(anchor_scene.handle.as_str())
        );
        let new_handles: HashSet<_> = rows.iter().map(|item| item.handle.as_str()).collect();
        assert!(!new_handles.contains(clock.scene_handle.as_deref().unwrap()));

        let export_dir = tmp();
        let exported = crate::interchange_export_text(
            &uni,
            crate::InterchangeFormat::Md,
            export_dir.join("shorts.md"),
            &[format!("book:{}", book.id)],
        )
        .unwrap();
        let exported_text = fs::read_to_string(exported).unwrap();
        assert!(exported_text.contains("The first quill."));
        assert!(exported_text.contains("The second quill."));
        assert!(exported_text.contains("The third quill."));
        assert!(exported_text.contains("A scene under the second snippet."));
        assert!(!exported_text.contains("## Chapter"));

        let held = tree(&uni).unwrap();
        assert!(held.present);
        assert!(held.items.iter().all(|item| item.name != "Shorts"));
        assert!(held
            .items
            .iter()
            .all(|item| item.handle != collection.handle));
        for name in ["One", "Two", "Three", "Nest"] {
            assert!(held.items.iter().all(|item| item.name != name));
        }
        let novel = held
            .items
            .iter()
            .find(|item| item.item_type == "ROOT" && item.class == "NOVEL")
            .unwrap();
        let under_novel: Vec<_> = held
            .items
            .iter()
            .filter(|item| item.parent.as_deref() == Some(novel.handle.as_str()))
            .collect();
        assert_eq!(under_novel.len(), 1);
        assert_eq!(under_novel[0].handle, kept.handle);
        for handle in &old_handles {
            assert!(!uni
                .root()
                .join(HOLDINGS_REL)
                .join("content")
                .join(format!("{handle}.nwd"))
                .exists());
        }
        let _ = fs::remove_dir_all(&export_dir);
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn collection_h1_is_not_the_title_page_after_book_from_collection() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let collection = create_collection(&mut uni, "Shorts").unwrap();
        let part = create_snippet(&mut uni, &collection.handle, "Part One").unwrap();
        let scene = create_snippet(&mut uni, &collection.handle, "Harbor").unwrap();
        let part_body = "# Part One\n\nA whole part, already H1.\n";
        let scene_body = "### Harbor\n\nTide against the pilings.\n";
        write_body(&mut uni, part.rel.as_deref().unwrap(), part_body);
        write_body(&mut uni, scene.rel.as_deref().unwrap(), scene_body);
        let held = tree(&uni).unwrap();
        let part_held = held
            .items
            .iter()
            .find(|item| item.handle == part.handle)
            .unwrap();
        assert_eq!(part_held.heading.as_deref(), Some("H1"));

        let (book, title_page_rel) = book_from_collection(
            &mut uni,
            &collection.handle,
            "Short stories",
            aa_ipc::WorkPreset::Novel,
        )
        .unwrap();
        let rows = book_tree(&uni, &book.id).unwrap();
        let title = rows
            .iter()
            .find(|item| item.rel.as_deref() == Some(title_page_rel.as_str()))
            .unwrap();
        assert_eq!(title.heading.as_deref(), Some("H1"));
        assert_eq!(title.name, "Short stories");
        let moved_h1 = rows.iter().find(|item| item.name == "Part One").unwrap();
        assert_eq!(moved_h1.heading.as_deref(), Some("H1"));
        assert_ne!(moved_h1.rel.as_deref(), Some(title_page_rel.as_str()));
        let moved_scene = rows.iter().find(|item| item.name == "Harbor").unwrap();
        assert_eq!(moved_scene.heading.as_deref(), Some("H3"));
        let nest_parent = rows
            .iter()
            .find(|item| item.item_type == "ROOT" && item.class == "NOVEL")
            .unwrap();
        assert_eq!(
            moved_h1.parent.as_deref(),
            Some(nest_parent.handle.as_str())
        );
        assert_eq!(
            moved_scene.parent.as_deref(),
            Some(nest_parent.handle.as_str())
        );
        let doc =
            NwdDocument::read_file(uni.root().join(moved_h1.rel.as_deref().unwrap())).unwrap();
        assert_eq!(doc.body, part_body);
        assert!(rows
            .iter()
            .all(|item| item.name != "Chapter" && item.name != "Scene"));
        let held = tree(&uni).unwrap();
        assert!(held.items.iter().all(|item| item.name != "Shorts"));
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn book_from_collection_rolls_back_create_and_first_move() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let existing = create_book(&mut uni, "Pile", "").unwrap();
        let collection = create_collection(&mut uni, "Shorts").unwrap();
        let one = create_snippet(&mut uni, &collection.handle, "One").unwrap();
        let two = create_snippet(&mut uni, &collection.handle, "Two").unwrap();
        write_body(
            &mut uni,
            one.rel.as_deref().unwrap(),
            "### One\n\nKept prose.\n",
        );
        write_body(
            &mut uni,
            two.rel.as_deref().unwrap(),
            "### Two\n\nAlso kept.\n",
        );
        let before_ids: Vec<_> = uni
            .universe
            .books
            .iter()
            .map(|book| book.id.clone())
            .collect();
        let nwx_before = fs::read(uni.root().join(HOLDINGS_REL).join(PROJECT_FILE)).unwrap();

        let err = book_from_collection(
            &mut uni,
            &collection.handle,
            "Pile",
            aa_ipc::WorkPreset::Novel,
        )
        .unwrap_err();
        assert!(!err.to_string().is_empty());
        let ids: Vec<_> = uni
            .universe
            .books
            .iter()
            .map(|book| book.id.clone())
            .collect();
        assert_eq!(ids, before_ids);
        assert_eq!(
            fs::read(uni.root().join(HOLDINGS_REL).join(PROJECT_FILE)).unwrap(),
            nwx_before
        );
        assert!(uni.root().join(one.rel.as_deref().unwrap()).is_file());

        let one_path = uni.root().join(one.rel.as_deref().unwrap());
        fs::remove_file(&one_path).unwrap();
        fs::create_dir(&one_path).unwrap();
        let err = book_from_collection(
            &mut uni,
            &collection.handle,
            "Fresh pile",
            aa_ipc::WorkPreset::Novel,
        )
        .unwrap_err();
        assert!(!err.to_string().is_empty());
        let ids: Vec<_> = uni
            .universe
            .books
            .iter()
            .map(|book| book.id.clone())
            .collect();
        assert_eq!(ids, vec![existing.id.clone()]);
        assert!(!uni.root().join("books/fresh-pile").exists());
        let held = NwProject::open(uni.root().join(HOLDINGS_REL)).unwrap();
        assert!(held.tree.item(&collection.handle).is_some());
        assert!(held.tree.item(&one.handle).is_some());
        assert!(held.tree.item(&two.handle).is_some());
        assert_eq!(
            fs::read(uni.root().join(HOLDINGS_REL).join(PROJECT_FILE)).unwrap(),
            nwx_before
        );
        let _ = fs::remove_dir_all(&parent);
    }

    fn set_failpoints(names: &[String]) {
        FAILPOINTS.with(|f| {
            let mut f = f.borrow_mut();
            f.clear();
            f.extend(names.iter().cloned());
        });
    }

    fn body_anywhere(root: &Path, needle: &str) -> Vec<PathBuf> {
        let mut hits = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "nwd")
                    && fs::read_to_string(&path).is_ok_and(|t| t.contains(needle))
                {
                    hits.push(path);
                }
            }
        }
        hits
    }

    #[test]
    fn book_from_collection_keeps_new_book_when_holdings_restore_fails() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let collection = create_collection(&mut uni, "Shorts").unwrap();
        let one = create_snippet(&mut uni, &collection.handle, "One").unwrap();
        write_body(
            &mut uni,
            one.rel.as_deref().unwrap(),
            "### One\n\nOnly copy prose.\n",
        );

        set_failpoints(&[format!("purge:{}", collection.handle), "restore".into()]);
        let err = book_from_collection(
            &mut uni,
            &collection.handle,
            "Kept",
            aa_ipc::WorkPreset::Novel,
        )
        .unwrap_err();
        set_failpoints(&[]);

        assert!(matches!(err, Error::RollbackFailed { .. }), "{err}");
        assert!(
            !body_anywhere(uni.root(), "Only copy prose.").is_empty(),
            "prose deleted from both Holdings and the new book: {err}"
        );
        assert!(uni.universe.books.iter().any(|b| b.title == "Kept"));
        let book_dir = uni.root().join("books/kept");
        assert!(!body_anywhere(&book_dir, "Only copy prose.").is_empty());
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn book_from_collection_purge_failure_restores_holdings_then_drops_book() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let collection = create_collection(&mut uni, "Shorts").unwrap();
        let one = create_snippet(&mut uni, &collection.handle, "One").unwrap();
        write_body(
            &mut uni,
            one.rel.as_deref().unwrap(),
            "### One\n\nRestored prose.\n",
        );
        let nwx_before = fs::read(uni.root().join(HOLDINGS_REL).join(PROJECT_FILE)).unwrap();

        set_failpoints(&[format!("purge:{}", collection.handle)]);
        let err = book_from_collection(
            &mut uni,
            &collection.handle,
            "Gone",
            aa_ipc::WorkPreset::Novel,
        )
        .unwrap_err();
        set_failpoints(&[]);

        assert!(err.to_string().contains("injected"), "{err}");
        assert!(!uni.universe.books.iter().any(|b| b.title == "Gone"));
        assert!(!uni.root().join("books/gone").exists());
        assert_eq!(
            fs::read(uni.root().join(HOLDINGS_REL).join(PROJECT_FILE)).unwrap(),
            nwx_before
        );
        let held = uni.root().join(one.rel.as_deref().unwrap());
        assert!(fs::read_to_string(held)
            .unwrap()
            .contains("Restored prose."));
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn move_to_book_keeps_destination_copy_when_source_restore_fails() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let source = create_book(&mut uni, "Source", "").unwrap();
        let other = create_book(&mut uni, "Other", "").unwrap();
        let rows = book_tree(&uni, &source.id).unwrap();
        let chapter = file_named(&rows, "H2", "Chapter").clone();
        let scene = file_named(&rows, "H3", "Scene").clone();
        write_body(
            &mut uni,
            scene.rel.as_deref().unwrap(),
            "### Scene\n\nMoved only copy.\n",
        );
        let parent_handle = book_tree(&uni, &other.id)
            .unwrap()
            .iter()
            .find(|item| item.item_type == "ROOT" && item.class == "NOVEL")
            .unwrap()
            .handle
            .clone();

        set_failpoints(&[format!("purge:{}", chapter.handle), "restore".into()]);
        let err = move_to_book(
            &mut uni,
            &source.id,
            &chapter.handle,
            &other.id,
            &parent_handle,
        )
        .unwrap_err();
        set_failpoints(&[]);

        assert!(matches!(err, Error::RollbackFailed { .. }), "{err}");
        let other_root = uni.root().join(&other.path);
        assert!(
            !body_anywhere(&other_root, "Moved only copy.").is_empty(),
            "destination copy dropped after the source was purged: {err}"
        );
        let _ = fs::remove_dir_all(&parent);
    }

    fn released(index: u32) -> aa_ipc::NodeMeta {
        aa_ipc::NodeMeta {
            release: Some(aa_ipc::Release {
                index: Some(index),
                state: aa_ipc::ReleaseState::Published,
                published_at: Some("2026-11-01T14:00:00Z".into()),
                ..aa_ipc::Release::default()
            }),
            ..aa_ipc::NodeMeta::default()
        }
    }

    fn work_at(uni: &OpenUniverse, rel: &str) -> Option<aa_ipc::WorkMeta> {
        let text = fs::read_to_string(uni.root().join(rel).join(crate::work::WORK_FILE)).ok()?;
        Some(crate::work::parse(&text).unwrap())
    }

    #[test]
    fn scene_moves_into_a_short_story_under_its_title_page() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let story =
            crate::book::create_work(&mut uni, "Salt", "", aa_ipc::WorkPreset::ShortStory).unwrap();
        let novel = create_book(&mut uni, "Novel", "").unwrap();
        let title = file_named(&book_tree(&uni, &story.id).unwrap(), "H1", "Salt").clone();
        let scene = file_named(&book_tree(&uni, &novel.id).unwrap(), "H3", "Scene").clone();
        move_to_book(&mut uni, &novel.id, &scene.handle, &story.id, &title.handle).unwrap();
        let rows = book_tree(&uni, &story.id).unwrap();
        assert!(rows
            .iter()
            .any(|r| r.name == "Scene" && r.parent.as_deref() == Some(title.handle.as_str())));
        // A novel keeps today's rule: a title page cannot hold a scene.
        let back = file_named(&book_tree(&uni, &story.id).unwrap(), "H3", "Scene").clone();
        let novel_title = file_named(&book_tree(&uni, &novel.id).unwrap(), "H1", "Novel").clone();
        let err = move_to_book(
            &mut uni,
            &story.id,
            &back.handle,
            &novel.id,
            &novel_title.handle,
        )
        .unwrap_err();
        assert!(err.to_string().contains("cannot hold"), "{err}");
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn release_metadata_follows_a_moved_episode() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let serial =
            crate::book::create_work(&mut uni, "Tide", "", aa_ipc::WorkPreset::Serial).unwrap();
        let other =
            crate::book::create_work(&mut uni, "Watch", "", aa_ipc::WorkPreset::Serial).unwrap();
        let rows = book_tree(&uni, &serial.id).unwrap();
        let episode = file_named(&rows, "H2", "Episode").clone();
        let mut work = crate::work::load(&uni, &serial.id).unwrap();
        work.nodes.insert(episode.handle.clone(), released(4));
        crate::work::save(&mut uni, &serial.id, work).unwrap();

        // Set aside: the record waits in holdings/work.json under the new handle.
        let collection = create_collection(&mut uni, "Waiting").unwrap();
        set_aside(&mut uni, &serial.id, &episode.handle, &collection.handle).unwrap();
        let held = work_at(&uni, HOLDINGS_REL).unwrap();
        let (held_handle, held_node) = held.nodes.iter().next().unwrap();
        assert_eq!(held_node.release.as_ref().unwrap().index, Some(4));
        assert!(!work_at(&uni, &serial.path)
            .unwrap()
            .nodes
            .contains_key(&episode.handle));

        // Move to another book: the record follows again.
        let season = book_tree(&uni, &other.id)
            .unwrap()
            .into_iter()
            .find(|r| r.item_type == "FOLDER")
            .unwrap();
        move_to_book(
            &mut uni,
            HOLDINGS_ID,
            held_handle,
            &other.id,
            &season.handle,
        )
        .unwrap();
        let dest = work_at(&uni, &other.path).unwrap();
        let moved = book_tree(&uni, &other.id)
            .unwrap()
            .into_iter()
            .filter(|r| r.heading.as_deref() == Some("H2") && r.name == "Episode")
            .find(|r| dest.nodes.contains_key(&r.handle))
            .unwrap();
        assert_eq!(
            dest.nodes[&moved.handle].release.as_ref().unwrap().index,
            Some(4)
        );
        assert!(work_at(&uni, HOLDINGS_REL).unwrap().nodes.is_empty());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn failed_move_leaves_both_work_files_unchanged() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let serial =
            crate::book::create_work(&mut uni, "Tide", "", aa_ipc::WorkPreset::Serial).unwrap();
        let other =
            crate::book::create_work(&mut uni, "Watch", "", aa_ipc::WorkPreset::Serial).unwrap();
        let episode = file_named(&book_tree(&uni, &serial.id).unwrap(), "H2", "Episode").clone();
        let mut work = crate::work::load(&uni, &serial.id).unwrap();
        work.nodes.insert(episode.handle.clone(), released(2));
        crate::work::save(&mut uni, &serial.id, work).unwrap();
        let src_file = uni.root().join(&serial.path).join(crate::work::WORK_FILE);
        let dst_file = uni.root().join(&other.path).join(crate::work::WORK_FILE);
        let src_before = fs::read(&src_file).unwrap();
        let dst_before = fs::read(&dst_file).unwrap();
        let season = book_tree(&uni, &other.id)
            .unwrap()
            .into_iter()
            .find(|r| r.item_type == "FOLDER")
            .unwrap();

        set_failpoints(&[format!("purge:{}", episode.handle)]);
        let err = move_to_book(
            &mut uni,
            &serial.id,
            &episode.handle,
            &other.id,
            &season.handle,
        )
        .unwrap_err();
        set_failpoints(&[]);
        assert!(err.to_string().contains("injected"), "{err}");
        assert_eq!(fs::read(&src_file).unwrap(), src_before);
        assert_eq!(fs::read(&dst_file).unwrap(), dst_before);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }
}
