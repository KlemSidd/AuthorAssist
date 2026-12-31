//! Compendium overlay + companion `.nwd` CRUD. Slug-named files under `compendium/`.
//!
//! Not a book project: no hex handles. Same 1.5 dialect so the editor works.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use aa_ipc::{
    CompendiumEntry, CompendiumFact, CompendiumImage, CompendiumMeta, CompendiumRead,
    CompendiumResolved, Progression, StorySlice, StoryTime, Universe, WriteAck,
};
use nw_format::{atomic_write_str, unix_newlines};
use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::id::slugify;
use crate::index::{cmp_story_time_with, get_book_index, scene_order_for, SlotMap, StoryClock};
use crate::json::compendium_to_canonical_json;
use crate::nwd::content_hash;
use crate::open::{rfc3339_now, OpenUniverse};

const BUILTIN_FOLDERS: &[(&str, &str)] = &[
    ("character", "characters"),
    ("location", "locations"),
    ("object", "objects"),
    ("lore", "lore"),
];

pub fn folder_for_type(universe: &Universe, type_: &str) -> Result<String> {
    let type_ = type_.trim();
    if type_.is_empty() {
        return Err(Error::InvalidName);
    }
    if let Some(folders) = &universe.compendium_folders {
        if let Some(dir) = folders.get(type_).and_then(|v| v.as_str()) {
            let dir = dir.trim().trim_matches('/');
            if dir.is_empty() {
                return Err(Error::InvalidName);
            }
            return Ok(format!("compendium/{dir}"));
        }
    }
    for (t, dir) in BUILTIN_FOLDERS {
        if *t == type_ {
            return Ok(format!("compendium/{dir}"));
        }
    }
    let slug = slugify(type_)?;
    Ok(format!("compendium/custom/{slug}"))
}

pub fn list(open: &OpenUniverse) -> Result<Vec<CompendiumMeta>> {
    let mut out: Vec<CompendiumMeta> = walk_entries(open)?
        .into_iter()
        .map(|(entry, _)| CompendiumMeta {
            id: entry.id,
            type_: entry.type_,
            name: entry.name,
            slug: entry.slug,
            include_in_ai: entry.include_in_ai.unwrap_or(true),
            nwd: entry.nwd,
        })
        .collect();
    out.sort_by(|a, b| a.type_.cmp(&b.type_).then(a.name.cmp(&b.name)));
    Ok(out)
}

/// One walk of `compendium/`: every entry parsed once, with the path of its JSON.
/// Files that are not entries (overlays, strays) are skipped.
fn walk_entries(open: &OpenUniverse) -> Result<Vec<(CompendiumEntry, PathBuf)>> {
    #[cfg(test)]
    WALKS.with(|c| c.set(c.get() + 1));
    walk_entries_at(open.root())
}

fn walk_entries_at(universe_root: &Path) -> Result<Vec<(CompendiumEntry, PathBuf)>> {
    let mut out = Vec::new();
    let root = universe_root.join("compendium");
    if !root.is_dir() {
        return Ok(out);
    }
    let mut jsons = Vec::new();
    collect_jsons(&root, &mut jsons)?;
    for path in jsons {
        let rel = match path.strip_prefix(universe_root) {
            Ok(r) => r.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(entry) = serde_json::from_str::<CompendiumEntry>(&text) else {
            continue;
        };
        if !rel.ends_with(&format!("{}.json", entry.slug)) {
            continue;
        }
        out.push((entry, path));
    }
    Ok(out)
}

#[cfg(test)]
thread_local! {
    static WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Names, aliases, and tags the spelling checker should already know.
/// Field prose is left out so a typo in a note does not become a dictionary word.
pub fn spell_lexicon(open: &OpenUniverse) -> Vec<String> {
    let mut out = Vec::new();
    let root = open.root().join("compendium");
    if !root.is_dir() {
        return out;
    }
    let mut jsons = Vec::new();
    if collect_jsons(&root, &mut jsons).is_err() {
        return out;
    }
    for path in jsons {
        let rel = match path.strip_prefix(open.root()) {
            Ok(r) => r.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(entry) = serde_json::from_str::<CompendiumEntry>(&text) else {
            continue;
        };
        if !rel.ends_with(&format!("{}.json", entry.slug)) {
            continue;
        }
        out.push(entry.name);
        out.extend(entry.aliases);
        out.extend(entry.tags);
    }
    out
}

pub fn read(open: &OpenUniverse, id: &str) -> Result<CompendiumRead> {
    let (_, json_path) = load_entry(open, id)?;
    // Parse and hash the same text, so the hash always describes `entry`.
    let json = unix_newlines(&fs::read_to_string(&json_path)?);
    let entry: CompendiumEntry =
        serde_json::from_str(&json).map_err(|e| Error::Json(e.to_string()))?;
    let nwd = page_text(open, &entry)?;
    Ok(CompendiumRead {
        hash: content_hash(&nwd),
        entry_hash: content_hash(&json),
        nwd,
        entry,
    })
}

/// The companion `.nwd`, or nothing when it is missing.
fn page_text(open: &OpenUniverse, entry: &CompendiumEntry) -> Result<String> {
    let path = open.jail.resolve(&entry.nwd)?;
    if path.is_file() {
        Ok(unix_newlines(&fs::read_to_string(&path)?))
    } else {
        Ok(String::new())
    }
}

/// Copy a portrait beside the sheet and point the entry at it. With
/// `expected_entry_hash`, refused when the entry is no longer that version.
pub fn set_image(
    open: &OpenUniverse,
    id: &str,
    source: &Path,
    expected_entry_hash: Option<&str>,
) -> Result<CompendiumRead> {
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
        return Err(Error::NotImage(source.display().to_string()));
    }
    let current = read(open, id)?;
    if expected_entry_hash.is_some_and(|expected| expected != current.entry_hash) {
        return Err(Error::Stale(json_rel_for(&current.entry)));
    }
    let mut entry = current.entry;
    let stem = entry
        .nwd
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(entry.nwd.as_str());
    let dest_rel = format!("{stem}.{ext}");
    let dest = open.jail.resolve(&dest_rel)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    // Regular files only, size-capped: never a FIFO, device, or huge file.
    let bytes = crate::image_source::read_image_source(source)?;
    nw_format::atomic_write(&dest, &bytes)?;
    let description = entry.image.as_ref().and_then(|i| i.description.clone());
    entry.image = Some(CompendiumImage {
        rel: Some(dest_rel),
        description,
    });
    write_entry(open, &entry)?;
    read(open, id)
}

pub fn image_abs(open: &OpenUniverse, id: &str) -> Result<Option<PathBuf>> {
    let (entry, _) = load_entry(open, id)?;
    let Some(rel) = entry.image.as_ref().and_then(|i| i.rel.as_ref()) else {
        return Ok(None);
    };
    Ok(Some(open.jail.resolve(rel)?))
}

pub fn create(open: &mut OpenUniverse, type_: &str, name: &str) -> Result<CompendiumRead> {
    Ok(create_with_stubs(open, type_, name)?.0)
}

pub fn create_with_stubs(
    open: &mut OpenUniverse,
    type_: &str,
    name: &str,
) -> Result<(CompendiumRead, Vec<String>)> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::InvalidName);
    }
    let type_ = type_.trim();
    if type_.is_empty() {
        return Err(Error::InvalidName);
    }
    let type_slug = if BUILTIN_FOLDERS.iter().any(|(t, _)| *t == type_) {
        type_.to_string()
    } else {
        slugify(type_)?
    };
    let slug = slugify(name)?;
    let folder = folder_for_type(&open.universe, &type_slug)?;
    let nwd_rel = format!("{folder}/{slug}.nwd");
    let json_rel = format!("{folder}/{slug}.json");
    let nwd_path = open.jail.resolve(&nwd_rel)?;
    let json_path = open.jail.resolve(&json_rel)?;
    if json_path.exists() || nwd_path.exists() {
        return Err(Error::AlreadyExists(json_path));
    }
    if list(open)?.iter().any(|m| m.id == slug || m.slug == slug) {
        return Err(Error::AlreadyExists(json_path));
    }

    let tag = default_tag(name);
    let now = rfc3339_now();
    let fields = default_fields(&type_slug);
    let entry = CompendiumEntry {
        schema_version: 1,
        id: slug.clone(),
        type_: type_slug,
        name: name.to_string(),
        slug: slug.clone(),
        nwd: nwd_rel,
        aliases: vec![],
        tags: vec![tag.clone()],
        include_in_ai: Some(true),
        image: None,
        fields: Some(fields),
        relations: vec![],
        progressions: vec![],
        created_at: Some(now.clone()),
        updated_at: Some(now),
        extra: Default::default(),
    };
    let nwd = default_nwd(name, &tag);
    write_files(open, &entry, &nwd)?;
    let stub_rels = maybe_upsert_stubs(open, &entry);
    Ok((read(open, &entry.id)?, stub_rels))
}

/// Save the fields (the entry `.json`) and never the page text. Refused with
/// `Stale` unless the `.json` on disk is still the version
/// `expected_entry_hash` names. Returns the new entry hash.
pub fn write_fields(
    open: &mut OpenUniverse,
    entry: CompendiumEntry,
    expected_entry_hash: &str,
) -> Result<WriteAck> {
    Ok(write_fields_with_stubs(open, entry, expected_entry_hash)?.0)
}

pub fn write_fields_with_stubs(
    open: &mut OpenUniverse,
    mut entry: CompendiumEntry,
    expected_entry_hash: &str,
) -> Result<(WriteAck, Vec<String>)> {
    if entry.schema_version != 1 {
        return Err(Error::UnsupportedSchema(entry.schema_version));
    }
    let current = read(open, &entry.id)?;
    let prev = current.entry;
    if current.entry_hash != expected_entry_hash {
        return Err(Error::Stale(json_rel_for(&prev)));
    }
    if entry.slug != prev.slug || entry.type_ != prev.type_ || entry.id != prev.id {
        return Err(Error::InvalidName);
    }
    if entry.nwd != prev.nwd {
        return Err(Error::NotCompendium(entry.nwd));
    }
    entry.created_at = prev.created_at.or(entry.created_at);
    entry.updated_at = Some(rfc3339_now());
    let hash = write_entry(open, &entry)?;
    let stub_rels = maybe_upsert_stubs(open, &entry);
    Ok((WriteAck { hash }, stub_rels))
}

/// Save the page text (the companion `.nwd`) and never the fields. Refused
/// with `Stale` unless the `.nwd` on disk is still the version
/// `expected_hash` names. Returns the new text hash.
pub fn write_text(
    open: &mut OpenUniverse,
    id: &str,
    nwd: &str,
    expected_hash: &str,
) -> Result<WriteAck> {
    Ok(write_text_with_stubs(open, id, nwd, expected_hash)?.0)
}

pub fn write_text_with_stubs(
    open: &mut OpenUniverse,
    id: &str,
    nwd: &str,
    expected_hash: &str,
) -> Result<(WriteAck, Vec<String>)> {
    let current = read(open, id)?;
    if current.hash != expected_hash {
        return Err(Error::Stale(current.entry.nwd));
    }
    let hash = write_page(open, &current.entry, &unix_newlines(nwd))?;
    let stub_rels = maybe_upsert_stubs(open, &current.entry);
    Ok((WriteAck { hash }, stub_rels))
}

/// Bring back a deleted page from the copy the writer still has open. Refused
/// with `AlreadyExists` when an entry with that id or path is there again. A
/// companion `.nwd` still on disk is kept, not replaced by `nwd`.
pub fn restore_with_stubs(
    open: &mut OpenUniverse,
    mut entry: CompendiumEntry,
    nwd: &str,
) -> Result<(CompendiumRead, Vec<String>)> {
    if entry.schema_version != 1 {
        return Err(Error::UnsupportedSchema(entry.schema_version));
    }
    validate_nwd_path(&entry)?;
    let json_path = open.jail.resolve(json_rel_for(&entry))?;
    let taken = list(open)?
        .iter()
        .any(|m| m.id == entry.id || m.slug == entry.slug);
    if taken || json_path.exists() {
        return Err(Error::AlreadyExists(json_path));
    }
    entry.updated_at = Some(rfc3339_now());
    if !open.jail.resolve(&entry.nwd)?.exists() {
        write_page(open, &entry, &unix_newlines(nwd))?;
    }
    write_entry(open, &entry)?;
    let stub_rels = maybe_upsert_stubs(open, &entry);
    Ok((read(open, &entry.id)?, stub_rels))
}

pub fn delete(open: &OpenUniverse, id: &str) -> Result<()> {
    let (entry, json_path) = load_entry(open, id)?;
    let nwd_path = open.jail.resolve(&entry.nwd)?;
    remove_if_exists(&json_path)?;
    remove_if_exists(&nwd_path)?;
    Ok(())
}

pub fn story_slice(
    open: &OpenUniverse,
    book_id: &str,
    scene_handle: Option<&str>,
) -> Result<StorySlice> {
    story_slice_as_of(open, book_id, scene_handle, None)
}

/// Story slice, optionally "as published": resolve at the requested
/// story-time using only progressions whose `appliesFrom` is in `published`.
pub fn story_slice_as_of(
    open: &OpenUniverse,
    book_id: &str,
    scene_handle: Option<&str>,
    published: Option<crate::index::PublishedSet>,
) -> Result<StorySlice> {
    let book = open
        .universe
        .books
        .iter()
        .find(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))?
        .clone();
    let order = get_book_index(open, &book.id)
        .ok()
        .and_then(|index| scene_handle.and_then(|h| scene_order_for(&index, h)));
    let known = order.is_some();
    let t = StoryTime {
        book_id: book.id.clone(),
        book_order: Some(book.order),
        scene_handle: scene_handle.map(str::to_string),
        scene_order: order,
        heading_path: None,
    };
    let clock = StoryClock {
        slots: SlotMap::from_open(open),
        published,
    };
    Ok(StorySlice {
        book_title: book.title,
        scene_order: if known { order } else { None },
        known,
        facts: facts_for_clock(open, &clock, &t)?,
    })
}

pub fn facts_for(open: &OpenUniverse, t: &StoryTime) -> Result<Vec<CompendiumFact>> {
    let clock = StoryClock {
        slots: SlotMap::from_open(open),
        published: None,
    };
    facts_for_clock(open, &clock, t)
}

pub fn facts_for_clock(
    open: &OpenUniverse,
    clock: &StoryClock,
    t: &StoryTime,
) -> Result<Vec<CompendiumFact>> {
    let mut facts = Vec::new();
    // Same order as `list`: type, then name. The walk itself is directory order.
    let mut entries = walk_entries(open)?;
    entries.sort_by(|a, b| a.0.type_.cmp(&b.0.type_).then(a.0.name.cmp(&b.0.name)));
    for (entry, _) in entries {
        if entry.include_in_ai == Some(false) {
            continue;
        }
        facts.push(CompendiumFact {
            id: entry.id.clone(),
            type_: entry.type_.clone(),
            name: entry.name.clone(),
            line: fact_line(&entry, &open.universe, clock, t),
        });
    }
    Ok(facts)
}

fn fact_line(
    entry: &CompendiumEntry,
    universe: &Universe,
    clock: &StoryClock,
    t: &StoryTime,
) -> String {
    let mut fields: Vec<&str> = entry
        .progressions
        .iter()
        .map(|p| p.field.as_str())
        .collect();
    fields.sort_unstable();
    fields.dedup();
    let mut parts = Vec::new();
    for field in fields {
        let mut covering: Vec<&Progression> = entry
            .progressions
            .iter()
            .filter(|p| p.field == field && covers(p, universe, clock, t))
            .collect();
        covering.sort_by(|a, b| cmp_progressions(universe, &clock.slots, a, b));
        if let Some(best) = covering.last() {
            let mut line = format!("{field}: {}", value_text(&best.value));
            if let Some(note) = best.note.as_deref().filter(|n| !n.is_empty()) {
                line.push_str(" (");
                line.push_str(note);
                line.push(')');
            }
            parts.push(line);
        }
    }
    if parts.is_empty() {
        if let Some(fields) = &entry.fields {
            for (k, v) in fields {
                parts.push(format!("{k}: {}", value_text(v)));
            }
        }
    }
    parts.join(" · ")
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        other => other.to_string(),
    }
}

pub fn resolve(open: &OpenUniverse, id: &str, book_id: &str) -> Result<CompendiumResolved> {
    let (entry, _) = load_entry(open, id)?;
    let t = StoryTime {
        book_id: book_id.to_string(),
        book_order: None,
        scene_handle: None,
        scene_order: None,
        heading_path: None,
    };
    Ok(CompendiumResolved {
        id: entry.id.clone(),
        book_id: book_id.to_string(),
        fields: resolve_fields(
            &entry,
            &open.universe,
            &StoryClock {
                slots: SlotMap::from_open(open),
                published: None,
            },
            &t,
        ),
    })
}

pub fn resolve_fields(
    entry: &CompendiumEntry,
    universe: &Universe,
    clock: &StoryClock,
    t: &StoryTime,
) -> Map<String, Value> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    if let Some(fields) = &entry.fields {
        names.extend(fields.keys().cloned());
    }
    for p in &entry.progressions {
        names.insert(p.field.clone());
    }
    let mut out = Map::new();
    for name in names {
        if let Some(v) = resolve_field(entry, universe, clock, t, &name) {
            out.insert(name, v);
        }
    }
    out
}

fn resolve_field(
    entry: &CompendiumEntry,
    universe: &Universe,
    clock: &StoryClock,
    t: &StoryTime,
    field: &str,
) -> Option<Value> {
    let mut covering: Vec<&Progression> = entry
        .progressions
        .iter()
        .filter(|p| p.field == field && covers(p, universe, clock, t))
        .collect();
    covering.sort_by(|a, b| cmp_progressions(universe, &clock.slots, a, b));
    if let Some(best) = covering.last() {
        return Some(best.value.clone());
    }
    entry.fields.as_ref().and_then(|f| f.get(field)).cloned()
}

fn covers(p: &Progression, universe: &Universe, clock: &StoryClock, t: &StoryTime) -> bool {
    if crate::index::sibling_drafts(universe, &p.applies_from.book_id, &t.book_id) {
        return false;
    }
    if let Some(set) = &clock.published {
        if !set.contains(universe, &p.applies_from) {
            return false;
        }
    }
    match cmp_story_time_with(universe, &clock.slots, &p.applies_from, t) {
        Some(Ordering::Greater) | None => return false,
        Some(Ordering::Less | Ordering::Equal) => {}
    }
    match &p.applies_until {
        None => true,
        Some(until) => matches!(
            cmp_story_time_with(universe, &clock.slots, until, t),
            Some(Ordering::Greater)
        ),
    }
}

fn cmp_progressions(
    universe: &Universe,
    slots: &SlotMap,
    a: &Progression,
    b: &Progression,
) -> Ordering {
    match cmp_story_time_with(universe, slots, &a.applies_from, &b.applies_from) {
        Some(ord) if ord != Ordering::Equal => ord,
        _ => {
            let ua = a.updated_at.as_deref().unwrap_or("");
            let ub = b.updated_at.as_deref().unwrap_or("");
            ua.cmp(ub).then_with(|| a.id.cmp(&b.id))
        }
    }
}

fn write_files(open: &OpenUniverse, entry: &CompendiumEntry, nwd: &str) -> Result<()> {
    write_page(open, entry, nwd)?;
    write_entry(open, entry)?;
    Ok(())
}

/// Write the companion `.nwd` and return its hash.
fn write_page(open: &OpenUniverse, entry: &CompendiumEntry, nwd: &str) -> Result<String> {
    validate_nwd_path(entry)?;
    write_replica(open, &entry.nwd, nwd)
}

/// Write the entry `.json` and return its hash.
fn write_entry(open: &OpenUniverse, entry: &CompendiumEntry) -> Result<String> {
    validate_nwd_path(entry)?;
    let text = compendium_to_canonical_json(entry)?;
    write_replica(open, &json_rel_for(entry), &text)
}

fn write_replica(open: &OpenUniverse, rel: &str, text: &str) -> Result<String> {
    let path = open.jail.resolve(rel)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    atomic_write_str(&path, text)?;
    Ok(content_hash(&unix_newlines(text)))
}

fn json_rel_for(entry: &CompendiumEntry) -> String {
    entry
        .nwd
        .rsplit_once('.')
        .map(|(stem, _)| format!("{stem}.json"))
        .unwrap_or_else(|| format!("{}.json", entry.nwd))
}

fn is_slug(stem: &str) -> bool {
    !stem.is_empty()
        && stem
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && stem
            .as_bytes()
            .first()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
}

fn overlay_help(path: &str, why: &str) -> String {
    format!(
        "{path}: {why}. A new character is compendium/characters/<slug>.json plus the sibling .nwd. \
         Required keys: schemaVersion 1, id (same as slug), type (character, location, object, or lore), name, slug, nwd. \
         Facts go in fields (description, appearance, role). \
         Folders: character is compendium/characters/, location is compendium/locations/, object is compendium/objects/, lore is compendium/lore/, and any other type is compendium/custom/<type-slug>/."
    )
}

fn normalize_rel(rel: &str) -> Result<String> {
    let rel = rel.replace('\\', "/");
    if rel.contains("..") || rel.contains('\0') || rel.starts_with('/') {
        return Err(Error::PathEscape(rel));
    }
    Ok(rel)
}

fn parent_rel(rel: &str) -> &str {
    rel.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("")
}

fn file_stem(rel: &str) -> &str {
    let name = rel.rsplit_once('/').map(|(_, name)| name).unwrap_or(rel);
    name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name)
}

fn type_folder(universe: &Universe, dir: &str) -> bool {
    for (t, _) in BUILTIN_FOLDERS {
        if folder_for_type(universe, t).ok().as_deref() == Some(dir) {
            return true;
        }
    }
    if let Some(folders) = &universe.compendium_folders {
        for key in folders.keys() {
            if folder_for_type(universe, key).ok().as_deref() == Some(dir) {
                return true;
            }
        }
    }
    if let Some(rest) = dir.strip_prefix("compendium/custom/") {
        return !rest.is_empty() && !rest.contains('/') && is_slug(rest);
    }
    false
}

fn mistyped_builtin(type_: &str) -> Option<String> {
    for (builtin, _) in BUILTIN_FOLDERS {
        if builtin.eq_ignore_ascii_case(type_) && *builtin != type_ {
            return Some(format!("type must be {builtin}"));
        }
    }
    None
}

/// A Compendium patch the outline can list.
///
/// A delete is allowed so a bad file can be removed. A `.json` body must be a
/// schemaVersion 1 entry, and its path must be the `.json` sibling of `nwd`.
/// A `.nwd` path must sit in that type's folder. Other files (images) stay put.
pub fn require_patch_file(open: &OpenUniverse, rel: &str, body: &str, delete: bool) -> Result<()> {
    require_patch_file_at(open.root(), &open.universe, rel, body, delete)
}

pub fn require_patch_file_at(
    root: &Path,
    universe: &Universe,
    rel: &str,
    body: &str,
    delete: bool,
) -> Result<()> {
    if delete {
        return Ok(());
    }
    let rel = normalize_rel(rel)?;
    if rel.ends_with(".json") {
        require_overlay(universe, &rel, body)?;
        return require_unique_id(root, &rel, body);
    }
    if rel.ends_with(".nwd") {
        return require_companion_path(universe, &rel);
    }
    Ok(())
}

fn require_unique_id(root: &Path, rel: &str, body: &str) -> Result<()> {
    let entry: CompendiumEntry = serde_json::from_str(body).map_err(|e| {
        Error::InvalidPatch(overlay_help(rel, &format!("not a Compendium entry ({e})")))
    })?;
    for (other, path) in walk_entries_at(root)? {
        let other_rel = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if other_rel == rel {
            continue;
        }
        if other.id == entry.id
            || other.slug == entry.slug
            || other.id == entry.slug
            || other.slug == entry.id
        {
            return Err(Error::InvalidPatch(format!(
                "id {} is already used by {}",
                entry.id, other_rel
            )));
        }
    }
    Ok(())
}

pub fn require_overlay(universe: &Universe, rel: &str, body: &str) -> Result<()> {
    let rel = normalize_rel(rel)?;
    let entry: CompendiumEntry = match serde_json::from_str(body) {
        Ok(entry) => entry,
        Err(e) => {
            return Err(Error::InvalidPatch(overlay_help(
                &rel,
                &format!("not a Compendium entry ({e})"),
            )));
        }
    };
    if entry.schema_version != 1 {
        return Err(Error::InvalidPatch(overlay_help(
            &rel,
            &format!("schemaVersion must be 1, got {}", entry.schema_version),
        )));
    }
    if entry.name.trim().is_empty() {
        return Err(Error::InvalidPatch(overlay_help(&rel, "name is required")));
    }
    if entry.id != entry.slug {
        return Err(Error::InvalidPatch(overlay_help(
            &rel,
            "id must equal slug",
        )));
    }
    if let Some(why) = mistyped_builtin(&entry.type_) {
        return Err(Error::InvalidPatch(overlay_help(&rel, &why)));
    }
    validate_nwd_path(&entry)
        .map_err(|e| Error::InvalidPatch(overlay_help(&rel, &e.to_string())))?;
    let expected = json_rel_for(&entry);
    if rel != expected {
        return Err(Error::InvalidPatch(overlay_help(
            &rel,
            &format!("json path must be {expected}"),
        )));
    }
    let folder = folder_for_type(universe, &entry.type_)
        .map_err(|e| Error::InvalidPatch(overlay_help(&rel, &e.to_string())))?;
    if parent_rel(&entry.nwd) != folder {
        return Err(Error::InvalidPatch(overlay_help(
            &rel,
            &format!("type {} belongs in {folder}/", entry.type_),
        )));
    }
    Ok(())
}

fn require_companion_path(universe: &Universe, rel: &str) -> Result<()> {
    let rel = normalize_rel(rel)?;
    if !type_folder(universe, parent_rel(&rel)) || !is_slug(file_stem(&rel)) {
        return Err(Error::InvalidPatch(overlay_help(
            &rel,
            "companion .nwd must sit in the type folder",
        )));
    }
    Ok(())
}

fn validate_nwd_path(entry: &CompendiumEntry) -> Result<()> {
    let rel = entry.nwd.replace('\\', "/");
    if rel != entry.nwd {
        return Err(Error::NotCompendium(entry.nwd.clone()));
    }
    if !rel.starts_with("compendium/") || !rel.ends_with(&format!("{}.nwd", entry.slug)) {
        return Err(Error::NotCompendium(rel));
    }
    if rel.contains("..") || rel.contains('\0') {
        return Err(Error::PathEscape(rel));
    }
    let rest = rel.strip_prefix("compendium/").unwrap_or("");
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 {
        return Err(Error::NotCompendium(rel));
    }
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let stem = if last {
            part.strip_suffix(".nwd").unwrap_or(part)
        } else {
            part
        };
        if !is_slug(stem) {
            return Err(Error::NotCompendium(rel));
        }
    }
    Ok(())
}

fn load_entry(open: &OpenUniverse, id: &str) -> Result<(CompendiumEntry, PathBuf)> {
    let mut found = Vec::new();
    for (entry, path) in walk_entries(open)? {
        if entry.id == id || entry.slug == id {
            found.push((entry, path));
        }
    }
    if found.len() > 1 {
        let names: Vec<String> = found
            .iter()
            .map(|(entry, path)| {
                let rel = path
                    .strip_prefix(open.root())
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| path.display().to_string());
                format!("{} ({rel})", entry.name)
            })
            .collect();
        return Err(Error::InvalidPatch(format!(
            "two pages use id {id}: {}",
            names.join(", ")
        )));
    }
    let Some((entry, path)) = found.into_iter().next() else {
        return Err(Error::UnknownCompendium(id.to_string()));
    };
    let rel = path
        .strip_prefix(open.root())
        .map_err(|_| Error::UnknownCompendium(id.to_string()))?
        .to_string_lossy()
        .replace('\\', "/");
    let json_path = open.jail.resolve(&rel)?;
    Ok((entry, json_path))
}

fn collect_jsons(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    for ent in entries {
        let ent = ent?;
        let path = ent.path();
        let ty = ent.file_type()?;
        if ty.is_dir() {
            collect_jsons(&path, out)?;
        } else if ty.is_file() && path.extension().and_then(|e| e.to_str()) == Some("json") {
            out.push(path);
        }
    }
    Ok(())
}

fn default_tag(name: &str) -> String {
    name.split_whitespace().next().unwrap_or(name).to_string()
}

fn default_fields(type_: &str) -> Map<String, Value> {
    let mut fields = Map::new();
    match type_ {
        "character" => {
            fields.insert("description".into(), Value::String(String::new()));
            fields.insert("appearance".into(), Value::String(String::new()));
            fields.insert("role".into(), Value::String(String::new()));
        }
        "location" => {
            fields.insert("description".into(), Value::String(String::new()));
        }
        "object" => {
            fields.insert("description".into(), Value::String(String::new()));
        }
        "lore" => {
            fields.insert("summary".into(), Value::String(String::new()));
        }
        _ => {
            fields.insert("description".into(), Value::String(String::new()));
        }
    }
    fields
}

fn default_nwd(name: &str, tag: &str) -> String {
    format!("# {name}\n\n@tag: {tag} | {name}\n\n%Short: \n\n")
}

fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn stub_class(type_: &str) -> &'static str {
    match type_ {
        "character" => "CHARACTER",
        "location" => "WORLD",
        "object" => "OBJECT",
        _ => "CUSTOM",
    }
}

fn stub_body(name: &str, tag: &str) -> String {
    format!("# {name}\n\n@tag: {tag} | {name}\n\n%Short: \n")
}

/// One note per tagged entity under the matching class root (Open Question 4).
/// Failures are swallowed so a stub miss does not roll back the Compendium write.
pub(crate) fn maybe_upsert_stubs(open: &mut OpenUniverse, entry: &CompendiumEntry) -> Vec<String> {
    let on = open
        .universe
        .settings
        .as_ref()
        .and_then(|s| s.generate_stub_notes)
        .unwrap_or(false);
    if !on || entry.tags.is_empty() {
        return Vec::new();
    }
    let class = stub_class(&entry.type_);
    let tag = entry
        .tags
        .first()
        .cloned()
        .unwrap_or_else(|| default_tag(&entry.name));
    let books: Vec<String> = open.universe.books.iter().map(|b| b.id.clone()).collect();
    let mut rels = Vec::new();
    for book_id in books {
        if let Ok(Some(rel)) = upsert_stub_in_book(open, &book_id, class, entry, &tag) {
            rels.push(rel);
        }
    }
    rels
}

fn upsert_stub_in_book(
    open: &mut OpenUniverse,
    book_id: &str,
    class: &str,
    entry: &CompendiumEntry,
    tag: &str,
) -> Result<Option<String>> {
    let items = crate::items::tree(open, book_id)?;
    let root = items
        .iter()
        .find(|i| i.item_type == "ROOT" && i.class == class);
    let Some(root) = root else {
        return Ok(None);
    };
    if items.iter().any(|i| {
        i.item_type == "FILE"
            && i.layout.as_deref() == Some("NOTE")
            && (i.parent.as_deref() == Some(root.handle.as_str()))
            && i.name == entry.name
    }) {
        return Ok(None);
    }
    let item = crate::items::create_item(
        open,
        book_id,
        aa_ipc::ItemCreate {
            parent: Some(root.handle.clone()),
            item_type: "FILE".into(),
            class: class.to_string(),
            layout: Some("NOTE".into()),
            name: entry.name.clone(),
            heading: Some("H1".into()),
        },
        false,
    )?;
    let Some(rel) = item.rel else {
        return Ok(None);
    };
    let read = crate::nwd::read_nwd(open, &rel)?;
    let _ = crate::nwd::write_nwd(open, &rel, &stub_body(&entry.name, tag), &read.hash, false);
    Ok(Some(rel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::open::{close, create as create_universe};
    use aa_ipc::{BookRef, Progression, StoryTime};
    use serde_json::json;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-compendium-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn create_writes_json_and_nwd() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let sheet = create(&mut uni, "character", "Mara Sen").unwrap();
        assert_eq!(sheet.entry.id, "mara-sen");
        assert_eq!(sheet.entry.slug, "mara-sen");
        assert_eq!(sheet.entry.type_, "character");
        assert_eq!(sheet.entry.nwd, "compendium/characters/mara-sen.nwd");
        assert_eq!(sheet.entry.include_in_ai, Some(true));
        assert_eq!(sheet.entry.tags, vec!["Mara"]);
        assert!(sheet.nwd.starts_with("# Mara Sen\n"));
        assert!(sheet.nwd.contains("@tag: Mara | Mara Sen"));
        assert!(!sheet.nwd.contains('\r'));
        let fields = sheet.entry.fields.expect("character fields");
        assert!(fields.contains_key("description"));
        assert!(fields.contains_key("appearance"));
        assert!(fields.contains_key("role"));
        let json_path = uni.root().join("compendium/characters/mara-sen.json");
        let nwd_path = uni.root().join("compendium/characters/mara-sen.nwd");
        assert!(json_path.is_file());
        assert!(nwd_path.is_file());
        let text = fs::read_to_string(&json_path).unwrap();
        assert!(text.ends_with('\n'));
        assert!(text.find("\"schemaVersion\"").unwrap() < text.find("\"id\"").unwrap());
        assert!(text.contains("\"includeInAi\": true"));
        let listed = list(&uni).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Mara Sen");
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn set_image_copies_png_beside_nwd() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        create(&mut uni, "character", "Mara Sen").unwrap();
        let src = parent.join("face.png");
        // 1×1 transparent PNG.
        fs::write(
            &src,
            [
                0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
                0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
                0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78,
                0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
                0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
            ],
        )
        .unwrap();
        let sheet = set_image(&uni, "mara-sen", &src, None).unwrap();
        assert_eq!(
            sheet.entry.image.as_ref().and_then(|i| i.rel.as_deref()),
            Some("compendium/characters/mara-sen.png")
        );
        assert!(uni
            .root()
            .join("compendium/characters/mara-sen.png")
            .is_file());
        let abs = image_abs(&uni, "mara-sen").unwrap().unwrap();
        assert!(abs.ends_with("mara-sen.png"));
        let txt = parent.join("face.txt");
        fs::write(&txt, b"nope").unwrap();
        let err = set_image(&uni, "mara-sen", &txt, None).unwrap_err();
        assert!(matches!(err, Error::NotImage(_)));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn custom_type_goes_under_custom() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let sheet = create(&mut uni, "magic-system", "The Weave").unwrap();
        assert_eq!(sheet.entry.type_, "magic-system");
        assert_eq!(
            sheet.entry.nwd,
            "compendium/custom/magic-system/the-weave.nwd"
        );
        assert!(uni
            .root()
            .join("compendium/custom/magic-system/the-weave.json")
            .is_file());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn each_side_saves_its_own_half() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let sheet = create(&mut uni, "location", "Harbor").unwrap();
        let mut entry = sheet.entry.clone();
        entry.aliases = vec!["the docks".into()];
        entry.include_in_ai = Some(false);

        let fields = write_fields(&mut uni, entry.clone(), &sheet.entry_hash).unwrap();
        let again = read(&uni, "harbor").unwrap();
        assert_eq!(again.entry.aliases, vec!["the docks"]);
        assert_eq!(again.entry.include_in_ai, Some(false));
        assert_eq!(
            again.entry_hash, fields.hash,
            "the ack names what is on disk"
        );
        assert_eq!(again.hash, sheet.hash, "a field save leaves the text alone");

        let nwd = format!("{}Harbor prose.\r\n", sheet.nwd);
        let text = write_text(&mut uni, "harbor", &nwd, &sheet.hash).unwrap();
        let again = read(&uni, "harbor").unwrap();
        assert!(again.nwd.ends_with("Harbor prose.\n"));
        assert_eq!(again.hash, text.hash);
        assert_eq!(
            again.entry_hash, fields.hash,
            "a text save leaves the entry alone"
        );

        // Nothing else changed the entry, so the next save goes through.
        entry.aliases.push("the quay".into());
        write_fields(&mut uni, entry, &fields.hash).unwrap();
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    /// Change the entry on disk the way Accept does: the `.json`, with no hash check.
    fn accept_alias(uni: &OpenUniverse, id: &str, alias: &str) {
        let mut entry = read(uni, id).unwrap().entry;
        entry.aliases.push(alias.into());
        write_entry(uni, &entry).unwrap();
    }

    fn accept_text(uni: &OpenUniverse, id: &str, text: &str) {
        let entry = read(uni, id).unwrap().entry;
        write_page(uni, &entry, text).unwrap();
    }

    #[test]
    fn a_save_from_an_old_copy_is_refused() {
        // (entry changed, text changed) since the copy was loaded.
        for (entry_changed, text_changed) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let parent = tmp();
            let mut uni = create_universe(&parent, "Ember Sea").unwrap();
            let old = create(&mut uni, "character", "Mara").unwrap();
            if entry_changed {
                accept_alias(&uni, "mara", "the navigator");
            }
            if text_changed {
                accept_text(&uni, "mara", "# Mara\n\nNewer text.\n");
            }
            let disk = read(&uni, "mara").unwrap();
            let case = format!("entry changed: {entry_changed}, text changed: {text_changed}");

            let mut mine = old.entry.clone();
            mine.tags.push("mine".into());
            let fields = write_fields(&mut uni, mine, &old.entry_hash);
            let after = read(&uni, "mara").unwrap();
            assert_eq!(after.nwd, disk.nwd, "{case}");
            if entry_changed {
                assert!(matches!(fields, Err(Error::Stale(_))), "{case}: {fields:?}");
                assert_eq!(after, disk, "{case}");
            } else {
                assert_eq!(after.entry_hash, fields.unwrap().hash, "{case}");
                assert!(after.entry.tags.contains(&"mine".to_string()), "{case}");
            }

            let before_text = read(&uni, "mara").unwrap();
            let text = write_text(&mut uni, "mara", "# Mara\n\nMine.\n", &old.hash);
            let after = read(&uni, "mara").unwrap();
            assert_eq!(after.entry_hash, before_text.entry_hash, "{case}");
            if text_changed {
                assert!(matches!(text, Err(Error::Stale(_))), "{case}: {text:?}");
                assert_eq!(after.nwd, disk.nwd, "{case}");
            } else {
                text.unwrap();
                assert_eq!(after.nwd, "# Mara\n\nMine.\n", "{case}");
            }
            close(&uni).unwrap();
            let _ = fs::remove_dir_all(&parent);
        }
    }

    #[test]
    fn set_image_from_an_old_copy_is_refused() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let old = create(&mut uni, "character", "Mara").unwrap();
        let src = parent.join("face.png");
        fs::write(&src, b"\x89PNG\r\n\x1a\n").unwrap();
        accept_alias(&uni, "mara", "the navigator");
        let err = set_image(&uni, "mara", &src, Some(&old.entry_hash)).unwrap_err();
        assert!(matches!(err, Error::Stale(_)));
        assert!(!uni.root().join("compendium/characters/mara.png").exists());
        let now = read(&uni, "mara").unwrap();
        let set = set_image(&uni, "mara", &src, Some(&now.entry_hash)).unwrap();
        assert_eq!(set.entry.aliases, vec!["the navigator"]);
        assert!(set.entry.image.is_some());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_deleted_page_refuses_saves_and_can_be_restored() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let old = create(&mut uni, "character", "Mara").unwrap();
        let mut mine = old.entry.clone();
        mine.aliases = vec!["the navigator".into()];

        let err = restore_with_stubs(&mut uni, mine.clone(), "x\n").unwrap_err();
        assert!(matches!(err, Error::AlreadyExists(_)), "{err:?}");
        assert_eq!(read(&uni, "mara").unwrap(), old);

        delete(&uni, "mara").unwrap();
        let err = write_fields(&mut uni, mine.clone(), &old.entry_hash).unwrap_err();
        assert!(matches!(err, Error::UnknownCompendium(_)), "{err:?}");
        let err = write_text(&mut uni, "mara", "x\n", &old.hash).unwrap_err();
        assert!(matches!(err, Error::UnknownCompendium(_)), "{err:?}");
        assert!(list(&uni).unwrap().is_empty());

        let (back, _) = restore_with_stubs(&mut uni, mine.clone(), &old.nwd).unwrap();
        assert_eq!(back.entry.aliases, vec!["the navigator"]);
        assert_eq!(back.nwd, old.nwd);
        assert_eq!(back.entry.created_at, old.entry.created_at);

        // Only the entry was deleted: the text on disk may be newer, so it stays.
        accept_text(&uni, "mara", "# Mara\n\nNewer text.\n");
        fs::remove_file(uni.root().join("compendium/characters/mara.json")).unwrap();
        let (back, _) = restore_with_stubs(&mut uni, mine.clone(), &old.nwd).unwrap();
        assert_eq!(back.nwd, "# Mara\n\nNewer text.\n");

        delete(&uni, "mara").unwrap();
        mine.nwd = "books/tiny/content/aaaaaaaaaaaaa.nwd".into();
        assert!(restore_with_stubs(&mut uni, mine, "x\n").is_err());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn refuses_path_escape_and_slug_change() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let sheet = create(&mut uni, "object", "Compass").unwrap();
        let mut entry = sheet.entry.clone();
        entry.nwd = "books/tiny/content/aaaaaaaaaaaaa.nwd".into();
        let err = write_fields(&mut uni, entry, &sheet.entry_hash).unwrap_err();
        assert!(matches!(err, Error::InvalidName | Error::NotCompendium(_)));
        let mut entry = sheet.entry.clone();
        entry.slug = "other".into();
        let err = write_fields(&mut uni, entry, &sheet.entry_hash).unwrap_err();
        assert!(matches!(err, Error::InvalidName));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn delete_removes_both_files() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        create(&mut uni, "lore", "Day Length").unwrap();
        assert_eq!(list(&uni).unwrap().len(), 1);
        delete(&uni, "day-length").unwrap();
        assert!(list(&uni).unwrap().is_empty());
        assert!(!uni.root().join("compendium/lore/day-length.json").exists());
        assert!(!uni.root().join("compendium/lore/day-length.nwd").exists());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn default_stubs_setting_does_not_touch_books() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        create_book(&mut uni, "The Wake", "").unwrap();
        create(&mut uni, "character", "Mara").unwrap();
        let book_dir = uni.root().join("books/the-wake");
        let before = fs::read_to_string(book_dir.join("nwProject.nwx")).unwrap();
        assert!(!before.to_lowercase().contains("mara"));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn generate_stub_notes_writes_note_under_class_root() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        uni.universe.settings.as_mut().unwrap().generate_stub_notes = Some(true);
        crate::open::save_doc(uni.root(), &uni.universe).unwrap();
        create_book(&mut uni, "The Wake", "").unwrap();
        crate::items::create_item(
            &mut uni,
            "the-wake",
            aa_ipc::ItemCreate {
                parent: None,
                item_type: "ROOT".into(),
                class: "CHARACTER".into(),
                layout: None,
                name: "Characters".into(),
                heading: None,
            },
            false,
        )
        .unwrap();
        let sheet = create(&mut uni, "character", "Mara Sen").unwrap();
        let tree = crate::items::tree(&uni, "the-wake").unwrap();
        let stub = tree
            .iter()
            .find(|i| i.name == "Mara Sen" && i.layout.as_deref() == Some("NOTE"))
            .expect("stub note");
        let rel = stub.rel.as_ref().unwrap();
        let nwd = crate::nwd::read_nwd(&uni, rel).unwrap();
        assert!(nwd.text.contains("@tag: Mara | Mara Sen"));
        assert!(nwd.text.contains("%Short:"));
        maybe_upsert_stubs(&mut uni, &sheet.entry);
        let notes = crate::items::tree(&uni, "the-wake")
            .unwrap()
            .into_iter()
            .filter(|i| i.name == "Mara Sen" && i.layout.as_deref() == Some("NOTE"))
            .count();
        assert_eq!(notes, 1);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn stubs_skip_book_without_matching_class_root() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        uni.universe.settings.as_mut().unwrap().generate_stub_notes = Some(true);
        crate::open::save_doc(uni.root(), &uni.universe).unwrap();
        create_book(&mut uni, "The Wake", "").unwrap();
        create(&mut uni, "character", "Mara Sen").unwrap();
        let nwx = fs::read_to_string(uni.root().join("books/the-wake/nwProject.nwx")).unwrap();
        assert!(
            !nwx.contains("Mara Sen"),
            "missing CHARACTER root is a skip, not a novel-tree insert"
        );
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn progressions_resolve_at_book() {
        let parent = tmp();
        let uni = create_universe(&parent, "Ember Sea").unwrap();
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
        let mut fields = Map::new();
        fields.insert("title".into(), json!("Navigator"));
        fields.insert("alive".into(), json!(true));
        let entry = CompendiumEntry {
            schema_version: 1,
            id: "mara".into(),
            type_: "character".into(),
            name: "Mara Sen".into(),
            slug: "mara".into(),
            nwd: "compendium/characters/mara.nwd".into(),
            aliases: vec![],
            tags: vec!["Mara".into()],
            include_in_ai: Some(true),
            image: None,
            fields: Some(fields),
            relations: vec![],
            progressions: vec![Progression {
                id: "prg_01".into(),
                field: "title".into(),
                value: json!("Captain"),
                applies_from: StoryTime {
                    book_id: "02-the-tide".into(),
                    book_order: Some(99),
                    scene_handle: None,
                    scene_order: None,
                    heading_path: None,
                },
                applies_until: None,
                note: Some("Commissioned".into()),
                updated_at: Some("2026-09-02T12:00:00Z".into()),
            }],
            created_at: None,
            updated_at: None,
            extra: Default::default(),
        };
        let at_b1 = StoryTime {
            book_id: "01-the-wake".into(),
            book_order: None,
            scene_handle: None,
            scene_order: None,
            heading_path: None,
        };
        let at_b2 = StoryTime {
            book_id: "02-the-tide".into(),
            book_order: None,
            scene_handle: None,
            scene_order: None,
            heading_path: None,
        };
        let r1 = resolve_fields(&entry, &universe, &StoryClock::default(), &at_b1);
        let r2 = resolve_fields(&entry, &universe, &StoryClock::default(), &at_b2);
        assert_eq!(r1.get("title").unwrap(), "Navigator");
        assert_eq!(r2.get("title").unwrap(), "Captain");
        assert_eq!(r1.get("alive").unwrap(), true);
        assert_eq!(r2.get("alive").unwrap(), true);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn facts_skip_hidden_and_use_the_covering_progression() {
        let parent = tmp();
        let mut open = create_universe(&parent, "Ember").unwrap();
        open.universe.books = vec![BookRef {
            id: "wake".into(),
            slug: "wake".into(),
            title: "The Wake".into(),
            order: 1,
            path: "books/wake".into(),
            extra: Default::default(),
        }];
        let sheet = create(&mut open, "character", "Mara").unwrap();
        let mut entry = sheet.entry;
        let mut fields = Map::new();
        fields.insert("home".into(), json!("pier"));
        entry.fields = Some(fields);
        entry.progressions = vec![Progression {
            id: "p1".into(),
            field: "home".into(),
            value: json!("harbor"),
            applies_from: StoryTime {
                book_id: "wake".into(),
                book_order: None,
                scene_handle: Some("late".into()),
                scene_order: Some(2),
                heading_path: None,
            },
            applies_until: None,
            note: Some("moved".into()),
            updated_at: None,
        }];
        write_fields(&mut open, entry, &sheet.entry_hash).unwrap();
        let ghost = create(&mut open, "character", "Ghost").unwrap();
        let mut hidden = ghost.entry;
        hidden.include_in_ai = Some(false);
        write_fields(&mut open, hidden, &ghost.entry_hash).unwrap();

        let early = StoryTime {
            book_id: "wake".into(),
            book_order: Some(1),
            scene_handle: Some("early".into()),
            scene_order: Some(0),
            heading_path: None,
        };
        let facts = facts_for(&open, &early).unwrap();
        assert!(facts.iter().all(|f| f.name != "Ghost"), "{facts:?}");
        let mara = facts.iter().find(|f| f.name == "Mara").unwrap();
        assert!(mara.line.contains("pier"), "{}", mara.line);
        assert!(!mara.line.contains("harbor"), "{}", mara.line);

        let late = StoryTime {
            book_id: "wake".into(),
            book_order: Some(1),
            scene_handle: Some("late".into()),
            scene_order: Some(2),
            heading_path: None,
        };
        let facts = facts_for(&open, &late).unwrap();
        let mara = facts.iter().find(|f| f.name == "Mara").unwrap();
        assert!(mara.line.contains("home: harbor"), "{}", mara.line);
        assert!(mara.line.contains("moved"), "{}", mara.line);
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn duplicate_slug_is_refused() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        create(&mut uni, "character", "Mara").unwrap();
        let err = create(&mut uni, "character", "Mara").unwrap_err();
        assert!(matches!(err, Error::AlreadyExists(_)));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn list_ignores_overlay_json_that_is_not_an_entry() {
        let parent = tmp();
        let uni = create_universe(&parent, "Ember Sea").unwrap();
        fs::write(
            uni.root().join("compendium/sherlock-holmes.json"),
            r#"{"name":"Sherlock Holmes","entityType":"CHARACTER"}"#,
        )
        .unwrap();
        assert!(list(&uni).unwrap().is_empty());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn load_entry_and_facts_walk_the_tree_once() {
        let parent = tmp();
        let mut open = create_universe(&parent, "Ember Sea").unwrap();
        let mara = create(&mut open, "character", "Mara").unwrap();
        let harbor = create(&mut open, "location", "Harbor").unwrap();
        let ghost = create(&mut open, "character", "Ghost").unwrap();
        let mut hidden = ghost.entry.clone();
        hidden.include_in_ai = Some(false);
        write_fields(&mut open, hidden, &ghost.entry_hash).unwrap();

        let walks = || WALKS.with(|c| c.get());

        // By id and by slug; the path is the entry's JSON file.
        let before = walks();
        let (by_id, path) = load_entry(&open, &mara.entry.id).unwrap();
        assert_eq!(by_id.name, "Mara");
        assert!(path.ends_with("mara.json"), "{path:?}");
        let (by_slug, _) = load_entry(&open, "harbor").unwrap();
        assert_eq!(by_slug.id, harbor.entry.id);
        assert_eq!(walks() - before, 2, "one walk per load_entry");
        assert!(matches!(
            load_entry(&open, "no-such-sheet"),
            Err(Error::UnknownCompendium(id)) if id == "no-such-sheet"
        ));

        // One fact per included sheet; the hidden one is skipped; one walk total.
        let t = StoryTime {
            book_id: "wake".into(),
            book_order: Some(1),
            scene_handle: None,
            scene_order: None,
            heading_path: None,
        };
        let before = walks();
        let facts = facts_for(&open, &t).unwrap();
        assert_eq!(
            walks() - before,
            1,
            "facts_for_clock must not walk per sheet"
        );
        let names: Vec<&str> = facts.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Mara", "Harbor"], "{facts:?}");

        // list still reports all three, sorted by type then name.
        let metas = list(&open).unwrap();
        let listed: Vec<(&str, &str, bool)> = metas
            .iter()
            .map(|m| (m.type_.as_str(), m.name.as_str(), m.include_in_ai))
            .collect();
        assert_eq!(
            listed,
            [
                ("character", "Ghost", false),
                ("character", "Mara", true),
                ("location", "Harbor", true)
            ]
        );
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn require_overlay_rejects_an_invented_schema() {
        let parent = tmp();
        let uni = create_universe(&parent, "Ember Sea").unwrap();
        let err = require_overlay(
            &uni.universe,
            "compendium/sherlock-holmes.json",
            r#"{"name":"Sherlock Holmes","entityType":"CHARACTER","traits":[]}"#,
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("schemaVersion"), "{msg}");
        assert!(msg.contains("characters/"), "{msg}");
        require_overlay(
            &uni.universe,
            "compendium/characters/sherlock-holmes.json",
            r#"{"schemaVersion":1,"id":"sherlock-holmes","type":"character","name":"Sherlock Holmes","slug":"sherlock-holmes","nwd":"compendium/characters/sherlock-holmes.nwd","fields":{"appearance":"Tall, spare figure.","description":"A consulting detective.","role":"Consulting detective"}}"#,
        )
        .unwrap();
        let loose = require_patch_file(
            &uni,
            "compendium/sherlock-holmes.nwd",
            "# Sherlock\n",
            false,
        )
        .unwrap_err();
        assert!(loose.to_string().contains("characters/"), "{loose}");
        require_patch_file(&uni, "compendium/lore/orbits.nwd", "# Orbits\n", false).unwrap();
        require_patch_file(
            &uni,
            "compendium/custom/magic-system/the-weave.nwd",
            "# Weave\n",
            false,
        )
        .unwrap();
        require_patch_file(&uni, "compendium/characters/mara-sen.png", "", false).unwrap();
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }
}
