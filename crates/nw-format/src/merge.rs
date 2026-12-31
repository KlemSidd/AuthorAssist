//! Structured 3-way merge of `nwProject.nwx`.
//!
//! Items are matched by handle. The result is patched into `ours` so settings,
//! comments, and word counts stay byte-stable unless that side actually changed.
//! A scene file is never deleted here; dropped file handles are returned so the
//! caller can leave the `.nwd` on disk.

use std::collections::{HashMap, HashSet};

use crate::error::{Error, Result};
use crate::nwx::{ItemClass, ItemLayout, ItemType, NwxItem, NwxTree};
use crate::xml_store::{self, xml_escape};

/// The merge cannot choose without dropping or reshuffling a scene.
#[derive(Debug, PartialEq, Eq)]
pub enum OutlineStop {
    Conflict,
    Xml(String),
}

#[derive(Debug)]
pub struct OutlineMerge {
    pub xml: String,
    /// FILE handles removed from the tree by a one-sided delete.
    /// The `.nwd` must stay on disk until the writer restores or deletes it.
    pub dropped_files: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Ours,
    Theirs,
}

struct Kept {
    parent: Option<String>,
    root: String,
    name: String,
    item_type: ItemType,
    class: ItemClass,
    layout: Option<ItemLayout>,
    status: Option<String>,
    importance: Option<String>,
    active: Option<bool>,
    heading: Option<String>,
    expanded: Option<bool>,
    /// XML to insert. `None` when the item is already in `ours`.
    insert: Option<String>,
}

/// Merge `base`, `ours`, and `theirs`. `Err(OutlineStop::Conflict)` means the
/// caller should leave the git conflict for the writer.
pub fn merge_outline(
    base: &str,
    ours: &str,
    theirs: &str,
) -> std::result::Result<OutlineMerge, OutlineStop> {
    let base_tree = parse(base)?;
    let ours_tree = parse(ours)?;
    let theirs_tree = parse(theirs)?;

    let mut raw = merge_settings(base, ours, theirs)?;
    raw = merge_project_text(&base_tree, &ours_tree, &theirs_tree, &raw)?;

    let (kept, dropped_files) = decide_items(&base_tree, &ours_tree, &theirs_tree)?;
    let order = sibling_order(&base_tree, &ours_tree, &theirs_tree, &kept)?;

    let mut remove_handles: Vec<String> = base_tree
        .items
        .iter()
        .chain(ours_tree.items.iter())
        .chain(theirs_tree.items.iter())
        .map(|i| i.handle.clone())
        .filter(|h| !kept.contains_key(h) && xml_store::item_span(&raw, h).is_some())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    remove_handles.sort();
    for handle in remove_handles {
        raw = xml_store::remove_item(&raw, &handle).map_err(stop_xml)?;
    }

    let mut inserts: Vec<(String, String, Option<String>)> = kept
        .iter()
        .filter_map(|(handle, item)| {
            item.insert.as_ref().map(|xml| {
                let after = item.parent.clone().filter(|p| kept.contains_key(p));
                (handle.clone(), xml.clone(), after)
            })
        })
        .collect();
    // Insert parents before children.
    inserts.sort_by_key(|(handle, _, _)| depth(&kept, handle));
    for (_, xml, after) in inserts {
        raw =
            xml_store::insert_item_xml(&raw, xml.trim_end(), after.as_deref()).map_err(stop_xml)?;
    }

    for (handle, item) in &kept {
        raw = patch_item(&raw, handle, item).map_err(stop_xml)?;
    }
    for (_, handles) in &order {
        for (i, handle) in handles.iter().enumerate() {
            let current = parse(&raw)?;
            if current.item(handle).map(|it| it.order) == Some(i as i32) {
                continue;
            }
            let want = i.to_string();
            raw = xml_store::set_item_attrs(&raw, handle, &[("order", &want)]).map_err(stop_xml)?;
        }
    }

    let parsed = parse(&raw)?;
    if parsed
        .items
        .iter()
        .any(|item| !tree_reaches_root(&parsed, &item.handle))
    {
        return Err(OutlineStop::Conflict);
    }
    let totals = parsed.recompute_content_totals();
    let ours_handles: HashSet<String> = ours_tree.items.iter().map(|i| i.handle.clone()).collect();
    let now_handles: HashSet<String> = parsed.items.iter().map(|i| i.handle.clone()).collect();
    if ours_handles != now_handles && parsed.content != totals {
        raw = xml_store::set_content_totals(
            &raw,
            totals.items.unwrap_or(parsed.items.len() as u32),
            totals.novel_words.unwrap_or(0),
            totals.notes_words.unwrap_or(0),
            totals.novel_chars.unwrap_or(0),
            totals.notes_chars.unwrap_or(0),
        )
        .map_err(stop_xml)?;
    }

    let mut dropped_files = dropped_files;
    dropped_files.sort();
    Ok(OutlineMerge {
        xml: raw,
        dropped_files,
    })
}

fn parse(raw: &str) -> std::result::Result<NwxTree, OutlineStop> {
    NwxTree::parse(raw).map_err(stop_xml)
}

fn stop_xml(err: Error) -> OutlineStop {
    OutlineStop::Xml(err.to_string())
}

fn pick<T: PartialEq + Clone>(
    base: &T,
    ours: &T,
    theirs: &T,
) -> std::result::Result<T, OutlineStop> {
    if ours == theirs {
        return Ok(ours.clone());
    }
    if ours == base {
        return Ok(theirs.clone());
    }
    if theirs == base {
        return Ok(ours.clone());
    }
    Err(OutlineStop::Conflict)
}

fn merge_settings(
    base: &str,
    ours: &str,
    theirs: &str,
) -> std::result::Result<String, OutlineStop> {
    let b = xml_store::extract_balanced(base, "settings", None).unwrap_or("");
    let o = xml_store::extract_balanced(ours, "settings", None).unwrap_or("");
    let t = xml_store::extract_balanced(theirs, "settings", None).unwrap_or("");
    let chosen = pick(&b.to_string(), &o.to_string(), &t.to_string())?;
    if chosen == o {
        return Ok(ours.to_string());
    }
    if let Some(span) = xml_store::extract_balanced_span(ours, "settings", None) {
        let mut raw = String::new();
        raw.push_str(&ours[..span.start]);
        raw.push_str(&chosen);
        raw.push_str(&ours[span.end..]);
        return Ok(raw);
    }
    if chosen.is_empty() {
        return Ok(ours.to_string());
    }
    let at = ours
        .find("<content")
        .ok_or_else(|| OutlineStop::Xml("content element missing".into()))?;
    let mut raw = String::new();
    raw.push_str(&ours[..at]);
    raw.push_str(&chosen);
    raw.push('\n');
    raw.push_str(&ours[at..]);
    Ok(raw)
}

fn merge_project_text(
    base: &NwxTree,
    ours: &NwxTree,
    theirs: &NwxTree,
    raw: &str,
) -> std::result::Result<String, OutlineStop> {
    let name = pick(&base.project.name, &ours.project.name, &theirs.project.name)?;
    let authors = pick(
        &base.project.authors,
        &ours.project.authors,
        &theirs.project.authors,
    )?;
    let mut raw = raw.to_string();
    if name != ours.project.name {
        if let Some(n) = name {
            raw = set_project_child_text(&raw, "name", &n)?;
        }
    }
    if authors != ours.project.authors {
        raw = set_project_authors(&raw, &authors)?;
    }
    Ok(raw)
}

fn project_span(raw: &str) -> std::result::Result<std::ops::Range<usize>, OutlineStop> {
    xml_store::extract_balanced_span(raw, "project", None)
        .ok_or_else(|| OutlineStop::Xml("project element missing".into()))
}

fn set_project_child_text(
    raw: &str,
    tag: &str,
    text: &str,
) -> std::result::Result<String, OutlineStop> {
    let span = project_span(raw)?;
    let slice = &raw[span.clone()];
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let Some(rel) = slice.find(&open) else {
        return Err(OutlineStop::Xml(format!("project <{tag}> missing")));
    };
    let start = span.start + rel + open.len();
    let Some(end_rel) = raw[start..span.end].find(&close) else {
        return Err(OutlineStop::Xml(format!("project </{tag}> missing")));
    };
    let end = start + end_rel;
    let mut out = String::new();
    out.push_str(&raw[..start]);
    out.push_str(&xml_escape(text));
    out.push_str(&raw[end..]);
    Ok(out)
}

fn set_project_authors(raw: &str, authors: &[String]) -> std::result::Result<String, OutlineStop> {
    let span = project_span(raw)?;
    let slice = &raw[span.clone()];
    let first = slice.find("<author>");
    let last = slice.rfind("</author>");
    let block = if authors.is_empty() {
        String::new()
    } else {
        authors
            .iter()
            .map(|a| format!("<author>{}</author>", xml_escape(a)))
            .collect::<Vec<_>>()
            .join("")
    };
    let (start, end) = match (first, last) {
        (Some(f), Some(l)) => (span.start + f, span.start + l + "</author>".len()),
        _ if authors.is_empty() => return Ok(raw.to_string()),
        _ => {
            // After </name> when the project has no author yet.
            if let Some(n) = slice.find("</name>") {
                let at = span.start + n + "</name>".len();
                let mut out = String::new();
                out.push_str(&raw[..at]);
                out.push_str(&block);
                out.push_str(&raw[at..]);
                return Ok(out);
            }
            return Err(OutlineStop::Xml("project name missing".into()));
        }
    };
    let mut out = String::new();
    out.push_str(&raw[..start]);
    out.push_str(&block);
    out.push_str(&raw[end..]);
    Ok(out)
}

fn decide_items(
    base: &NwxTree,
    ours: &NwxTree,
    theirs: &NwxTree,
) -> std::result::Result<(HashMap<String, Kept>, Vec<String>), OutlineStop> {
    let mut handles: HashSet<String> = HashSet::new();
    for tree in [base, ours, theirs] {
        for item in &tree.items {
            handles.insert(item.handle.clone());
        }
    }
    let mut kept = HashMap::new();
    let mut dropped_files = Vec::new();
    for handle in handles {
        let b = base.item(&handle);
        let o = ours.item(&handle);
        let t = theirs.item(&handle);
        match (b, o, t) {
            (_, Some(o), Some(t)) => {
                kept.insert(handle, merge_both(b, o, t)?);
            }
            (_, Some(o), None) => {
                if let Some(b) = b {
                    if structural_eq(b, o) {
                        if o.item_type == ItemType::File {
                            dropped_files.push(o.handle.clone());
                        }
                    } else {
                        return Err(OutlineStop::Conflict);
                    }
                } else {
                    kept.insert(handle, from_item(o, None));
                }
            }
            (_, None, Some(t)) => {
                if let Some(b) = b {
                    if structural_eq(b, t) {
                        if t.item_type == ItemType::File {
                            dropped_files.push(t.handle.clone());
                        }
                    } else {
                        return Err(OutlineStop::Conflict);
                    }
                } else {
                    let xml = xml_store::extract_item(theirs.raw.as_str(), &t.handle)
                        .ok_or_else(|| OutlineStop::Xml(format!("item {} missing", t.handle)))?
                        .to_string();
                    kept.insert(handle, from_item(t, Some(xml)));
                }
            }
            (Some(_), None, None) => {}
            (None, None, None) => {}
        }
    }
    for item in kept.values() {
        if let Some(p) = &item.parent {
            if !kept.contains_key(p) {
                return Err(OutlineStop::Conflict);
            }
        }
    }
    for handle in kept.keys() {
        if !reaches_root(&kept, handle) {
            return Err(OutlineStop::Conflict);
        }
    }
    let handles: Vec<String> = kept.keys().cloned().collect();
    for handle in handles {
        let root = root_of(&kept, &handle);
        if let Some(item) = kept.get_mut(&handle) {
            item.root = root;
        }
    }
    Ok((kept, dropped_files))
}

fn merge_both(
    base: Option<&NwxItem>,
    ours: &NwxItem,
    theirs: &NwxItem,
) -> std::result::Result<Kept, OutlineStop> {
    let b = base.unwrap_or(ours);
    Ok(Kept {
        parent: pick(&b.parent, &ours.parent, &theirs.parent)?,
        root: String::new(),
        name: pick(&b.name, &ours.name, &theirs.name)?,
        item_type: pick(&b.item_type, &ours.item_type, &theirs.item_type)?,
        class: pick(&b.class, &ours.class, &theirs.class)?,
        layout: pick(&b.layout, &ours.layout, &theirs.layout)?,
        status: pick(&b.status, &ours.status, &theirs.status)?,
        importance: pick(&b.importance, &ours.importance, &theirs.importance)?,
        active: pick(&b.active, &ours.active, &theirs.active)?,
        heading: pick(&b.meta.heading, &ours.meta.heading, &theirs.meta.heading)?,
        expanded: pick(&b.meta.expanded, &ours.meta.expanded, &theirs.meta.expanded)?,
        insert: None,
    })
}

fn from_item(item: &NwxItem, insert: Option<String>) -> Kept {
    Kept {
        parent: item.parent.clone(),
        root: item.root.clone().unwrap_or_else(|| item.handle.clone()),
        name: item.name.clone(),
        item_type: item.item_type,
        class: item.class,
        layout: item.layout,
        status: item.status.clone(),
        importance: item.importance.clone(),
        active: item.active,
        heading: item.meta.heading.clone(),
        expanded: item.meta.expanded,
        insert,
    }
}

fn structural_eq(a: &NwxItem, b: &NwxItem) -> bool {
    a.parent == b.parent
        && a.name == b.name
        && a.item_type == b.item_type
        && a.class == b.class
        && a.layout == b.layout
        && a.status == b.status
        && a.importance == b.importance
        && a.active == b.active
        && a.meta.heading == b.meta.heading
        && a.meta.expanded == b.meta.expanded
}

fn reaches_root(kept: &HashMap<String, Kept>, handle: &str) -> bool {
    let mut seen = HashSet::new();
    let mut cur = handle.to_string();
    loop {
        if !seen.insert(cur.clone()) {
            return false;
        }
        let Some(item) = kept.get(&cur) else {
            return false;
        };
        match &item.parent {
            None => return true,
            Some(parent) => cur = parent.clone(),
        }
    }
}

/// Folders that cannot reach a root are shown under that root so the writer
/// can move them. Scenes stay under their folder.
pub fn attach_unreachable_items(items: &[NwxItem]) -> Vec<NwxItem> {
    let tree = NwxTree {
        raw: String::new(),
        app_version: None,
        hex_version: None,
        file_version: String::new(),
        file_revision: None,
        time_stamp: None,
        project: Default::default(),
        content: Default::default(),
        items: items.to_vec(),
    };
    items
        .iter()
        .map(|item| {
            let mut item = item.clone();
            if item.item_type == ItemType::Root || tree_reaches_root(&tree, &item.handle) {
                return item;
            }
            let parent_reaches = item
                .parent
                .as_deref()
                .is_some_and(|parent| tree_reaches_root(&tree, parent));
            if !parent_reaches && item.item_type != ItemType::File {
                item.parent = item.root.clone().or_else(|| {
                    items
                        .iter()
                        .find(|root| root.item_type == ItemType::Root)
                        .map(|root| root.handle.clone())
                });
            }
            item
        })
        .collect()
}

/// True when following parents from `handle` reaches an item with no parent.
pub fn tree_reaches_root(tree: &NwxTree, handle: &str) -> bool {
    let mut seen = HashSet::new();
    let mut cur = handle.to_string();
    loop {
        if !seen.insert(cur.clone()) {
            return false;
        }
        let Some(item) = tree.item(&cur) else {
            return false;
        };
        match &item.parent {
            None => return true,
            Some(parent) => cur = parent.clone(),
        }
    }
}

fn root_of(kept: &HashMap<String, Kept>, handle: &str) -> String {
    let mut cur = handle.to_string();
    for _ in 0..64 {
        let Some(item) = kept.get(&cur) else {
            return cur;
        };
        match &item.parent {
            None => return cur,
            Some(p) => cur = p.clone(),
        }
    }
    handle.to_string()
}

fn depth(kept: &HashMap<String, Kept>, handle: &str) -> usize {
    let mut n = 0;
    let mut cur = handle.to_string();
    for _ in 0..64 {
        let Some(item) = kept.get(&cur) else {
            break;
        };
        match &item.parent {
            None => break,
            Some(p) => {
                n += 1;
                cur = p.clone();
            }
        }
    }
    n
}

fn children(tree: &NwxTree, parent: Option<&str>) -> Vec<String> {
    let mut v: Vec<&NwxItem> = tree
        .items
        .iter()
        .filter(|i| i.parent.as_deref() == parent)
        .collect();
    v.sort_by(|a, b| a.order.cmp(&b.order).then(a.handle.cmp(&b.handle)));
    v.into_iter().map(|i| i.handle.clone()).collect()
}

type SiblingOrders = Vec<(Option<String>, Vec<String>)>;

fn sibling_order(
    base: &NwxTree,
    ours: &NwxTree,
    theirs: &NwxTree,
    kept: &HashMap<String, Kept>,
) -> std::result::Result<SiblingOrders, OutlineStop> {
    let mut parents: Vec<Option<String>> = kept.values().map(|i| i.parent.clone()).collect();
    parents.sort();
    parents.dedup();
    let mut out = Vec::new();
    for parent in parents {
        let merged: HashSet<String> = kept
            .iter()
            .filter(|(_, i)| i.parent == parent)
            .map(|(h, _)| h.clone())
            .collect();
        let ours_set: HashSet<String> = children(ours, parent.as_deref())
            .into_iter()
            .filter(|h| kept.contains_key(h) && kept[h].parent == parent)
            .collect();
        let theirs_set: HashSet<String> = children(theirs, parent.as_deref())
            .into_iter()
            .filter(|h| kept.contains_key(h) && kept[h].parent == parent)
            .collect();
        let seq = if ours_set == theirs_set && ours_set == merged {
            let ours_seq = filter_seq(&children(ours, parent.as_deref()), &merged);
            let theirs_seq = filter_seq(&children(theirs, parent.as_deref()), &merged);
            let base_seq = filter_seq(&children(base, parent.as_deref()), &merged);
            if ours_seq == theirs_seq {
                ours_seq
            } else if ours_seq == base_seq {
                theirs_seq
            } else if theirs_seq == base_seq {
                ours_seq
            } else {
                return Err(OutlineStop::Conflict);
            }
        } else {
            insert_without_reorder(base, ours, theirs, parent.as_deref(), &merged)
        };
        out.push((parent, seq));
    }
    Ok(out)
}

fn filter_seq(seq: &[String], keep: &HashSet<String>) -> Vec<String> {
    seq.iter().filter(|h| keep.contains(*h)).cloned().collect()
}

fn insert_without_reorder(
    base: &NwxTree,
    ours: &NwxTree,
    theirs: &NwxTree,
    parent: Option<&str>,
    merged: &HashSet<String>,
) -> Vec<String> {
    let mut result = filter_seq(&children(base, parent), merged);
    let mut missing: Vec<String> = merged
        .iter()
        .filter(|h| !result.iter().any(|r| r == *h))
        .cloned()
        .collect();
    missing.sort();
    let mut queue: Vec<(String, Side)> = Vec::new();
    for h in children(ours, parent) {
        if missing.iter().any(|m| m == &h) {
            queue.push((h, Side::Ours));
        }
    }
    for h in children(theirs, parent) {
        if missing.iter().any(|m| m == &h) && !queue.iter().any(|(q, _)| q == &h) {
            queue.push((h, Side::Theirs));
        }
    }
    for h in &missing {
        if !queue.iter().any(|(q, _)| q == h) {
            queue.push((h.clone(), Side::Ours));
        }
    }
    for (handle, side) in queue {
        let seq = match side {
            Side::Ours => children(ours, parent),
            Side::Theirs => children(theirs, parent),
        };
        anchor_insert(&mut result, &seq, &handle);
    }
    result
}

fn anchor_insert(result: &mut Vec<String>, side_seq: &[String], handle: &str) {
    if result.iter().any(|h| h == handle) {
        return;
    }
    let Some(pos) = side_seq.iter().position(|h| h == handle) else {
        result.push(handle.to_string());
        return;
    };
    if let Some(pred) = side_seq
        .get(..pos)
        .unwrap_or(&[])
        .iter()
        .rev()
        .find(|h| result.iter().any(|r| r == *h))
    {
        let Some(i) = result.iter().position(|h| h == pred) else {
            result.push(handle.to_string());
            return;
        };
        result.insert(i + 1, handle.to_string());
        return;
    }
    if let Some(succ) = side_seq
        .get(pos + 1..)
        .unwrap_or(&[])
        .iter()
        .find(|h| result.iter().any(|r| r == *h))
    {
        let Some(i) = result.iter().position(|h| h == succ) else {
            result.push(handle.to_string());
            return;
        };
        result.insert(i, handle.to_string());
        return;
    }
    result.push(handle.to_string());
}

fn patch_item(raw: &str, handle: &str, item: &Kept) -> Result<String> {
    let mut raw = raw.to_string();
    let current = NwxTree::parse(&raw)?;
    let Some(cur) = current.item(handle) else {
        return Err(Error::ItemNotFound(handle.to_string()));
    };
    let parent = item.parent.as_deref().unwrap_or("None");
    if cur.parent.as_deref() != item.parent.as_deref()
        || cur.root.as_deref() != Some(item.root.as_str())
        || cur.item_type != item.item_type
        || cur.class != item.class
        || cur.layout != item.layout
    {
        let mut updates: Vec<(&str, &str)> = vec![
            ("parent", parent),
            ("root", &item.root),
            ("type", item.item_type.as_str()),
            ("class", item.class.as_str()),
        ];
        if let Some(layout) = item.layout {
            updates.push(("layout", layout.as_str()));
        }
        raw = xml_store::set_item_attrs(&raw, handle, &updates)?;
    }
    if cur.name != item.name {
        raw = xml_store::set_item_name(&raw, handle, &item.name)?;
    }
    let mut name_updates: Vec<(&str, String)> = Vec::new();
    let mut name_remove: Vec<&str> = Vec::new();
    if cur.status != item.status {
        if let Some(s) = &item.status {
            name_updates.push(("status", s.clone()));
        } else {
            name_remove.push("status");
        }
    }
    if cur.importance != item.importance {
        if let Some(s) = &item.importance {
            name_updates.push(("import", s.clone()));
        } else {
            name_remove.push("import");
        }
    }
    if cur.active != item.active {
        if let Some(on) = item.active {
            name_updates.push(("active", if on { "yes" } else { "no" }.into()));
        } else {
            name_remove.push("active");
        }
    }
    if !name_updates.is_empty() || !name_remove.is_empty() {
        let borrowed: Vec<(&str, &str)> =
            name_updates.iter().map(|(k, v)| (*k, v.as_str())).collect();
        raw = xml_store::set_item_name_attrs(&raw, handle, &borrowed, &name_remove)?;
    }
    let mut meta: Vec<(&str, String)> = Vec::new();
    if cur.meta.heading != item.heading {
        if let Some(h) = &item.heading {
            meta.push(("heading", h.clone()));
        }
    }
    if cur.meta.expanded != item.expanded {
        if let Some(on) = item.expanded {
            meta.push(("expanded", if on { "yes" } else { "no" }.into()));
        }
    }
    if !meta.is_empty() {
        let borrowed: Vec<(&str, &str)> = meta.iter().map(|(k, v)| (*k, v.as_str())).collect();
        raw = xml_store::set_item_meta_attrs(&raw, handle, &borrowed)?;
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "1111111111111";
    const A: &str = "aaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbb";
    const C: &str = "ccccccccccccc";

    fn folder(handle: &str, parent: &str, root: &str, order: i32, name: &str) -> String {
        format!(
            r#"    <item handle="{handle}" parent="{parent}" root="{root}" order="{order}" type="FOLDER" class="NOVEL">
      <meta expanded="yes"/>
      <name status="s000001" import="i000001">{name}</name>
    </item>"#
        )
    }

    fn file(handle: &str, parent: &str, root: &str, order: i32, name: &str, words: &str) -> String {
        format!(
            r#"    <item handle="{handle}" parent="{parent}" root="{root}" order="{order}" type="FILE" class="NOVEL" layout="DOCUMENT">
      <meta expanded="no" heading="H3" charCount="1" wordCount="{words}" paraCount="1" cursorPos="0"/>
      <name status="s000001" import="i000001" active="yes">{name}</name>
    </item>"#
        )
    }

    fn root_item(order: i32) -> String {
        format!(
            r#"    <item handle="{ROOT}" parent="None" root="{ROOT}" order="{order}" type="ROOT" class="NOVEL">
      <meta expanded="yes"/>
      <name status="s000001" import="i000001">Novel</name>
    </item>"#
        )
    }

    fn doc(items: &str, stamp: &str, words: &str, settings: &str) -> String {
        format!(
            r#"<?xml version='1.0' encoding='utf-8'?>
<novelWriterXML appVersion="Fixture 1.0" hexVersion="0x0" fileVersion="1.5" fileRevision="6" timeStamp="{stamp}">
  <project id="b7e3c1a0-4d2f-4e91-9c8a-1f2e3d4c5b6a" saveCount="3" autoCount="0" editTime="0">
    <name>Harbor</name>
    <author>Ada</author>
  </project>
  <settings>{settings}</settings>
  <content items="2" novelWords="{words}" notesWords="0" novelChars="1" notesChars="0">
{items}
  </content>
</novelWriterXML>
"#
        )
    }

    fn tree(items: &[&str]) -> String {
        let body = items.join("\n");
        doc(
            &format!("{}\n{body}", root_item(0)),
            "2026-09-02 12:00:00",
            "10",
            "<doBackup>no</doBackup>",
        )
    }

    fn names(xml: &str) -> Vec<(String, i32, Option<String>)> {
        let t = NwxTree::parse(xml).unwrap();
        let mut items: Vec<_> = t
            .items
            .iter()
            .filter(|i| i.item_type == ItemType::File)
            .collect();
        items.sort_by(|a, b| a.order.cmp(&b.order).then(a.handle.cmp(&b.handle)));
        items
            .into_iter()
            .map(|i| (i.name.clone(), i.order, i.parent.clone()))
            .collect()
    }

    #[test]
    fn counts_and_timestamp_keep_ours_bytes() {
        let base = tree(&[
            &file(A, ROOT, ROOT, 0, "Quay", "4"),
            &file(B, ROOT, ROOT, 1, "Tide", "6"),
        ]);
        let mut ours = base.clone();
        ours = ours.replace("2026-09-02 12:00:00", "2026-09-03 08:00:00");
        ours = ours.replace("wordCount=\"4\"", "wordCount=\"9\"");
        ours = ours.replace("novelWords=\"10\"", "novelWords=\"15\"");
        let theirs = base.replace("wordCount=\"6\"", "wordCount=\"8\"");
        let merged = merge_outline(&base, &ours, &theirs).unwrap();
        assert_eq!(merged.xml, ours);
        assert!(merged.dropped_files.is_empty());
    }

    #[test]
    fn reorder_applies_when_handle_sets_agree() {
        let base = tree(&[
            &file(A, ROOT, ROOT, 0, "Quay", "4"),
            &file(B, ROOT, ROOT, 1, "Tide", "6"),
        ]);
        let ours = base.clone();
        let theirs = tree(&[
            &file(B, ROOT, ROOT, 0, "Tide", "6"),
            &file(A, ROOT, ROOT, 1, "Quay", "4"),
        ]);
        let merged = merge_outline(&base, &ours, &theirs).unwrap();
        assert_eq!(
            names(&merged.xml),
            vec![
                ("Tide".into(), 0, Some(ROOT.into())),
                ("Quay".into(), 1, Some(ROOT.into())),
            ]
        );
    }

    #[test]
    fn both_reorders_stop() {
        let base = tree(&[
            &file(A, ROOT, ROOT, 0, "Quay", "1"),
            &file(B, ROOT, ROOT, 1, "Tide", "1"),
            &file(C, ROOT, ROOT, 2, "Lamp", "1"),
        ]);
        let ours = tree(&[
            &file(C, ROOT, ROOT, 0, "Lamp", "1"),
            &file(B, ROOT, ROOT, 1, "Tide", "1"),
            &file(A, ROOT, ROOT, 2, "Quay", "1"),
        ]);
        let theirs = tree(&[
            &file(B, ROOT, ROOT, 0, "Tide", "1"),
            &file(C, ROOT, ROOT, 1, "Lamp", "1"),
            &file(A, ROOT, ROOT, 2, "Quay", "1"),
        ]);
        assert_eq!(
            merge_outline(&base, &ours, &theirs).unwrap_err(),
            OutlineStop::Conflict
        );
    }

    #[test]
    fn add_plus_reorder_keeps_base_order_and_both_scenes() {
        let base = tree(&[
            &file(A, ROOT, ROOT, 0, "Quay", "1"),
            &file(B, ROOT, ROOT, 1, "Tide", "1"),
        ]);
        let ours = tree(&[
            &file(B, ROOT, ROOT, 0, "Tide", "1"),
            &file(A, ROOT, ROOT, 1, "Quay", "1"),
        ]);
        let theirs = tree(&[
            &file(A, ROOT, ROOT, 0, "Quay", "1"),
            &file(B, ROOT, ROOT, 1, "Tide", "1"),
            &file(C, ROOT, ROOT, 2, "Lamp", "3"),
        ]);
        let merged = merge_outline(&base, &ours, &theirs).unwrap();
        assert_eq!(
            names(&merged.xml),
            vec![
                ("Quay".into(), 0, Some(ROOT.into())),
                ("Tide".into(), 1, Some(ROOT.into())),
                ("Lamp".into(), 2, Some(ROOT.into())),
            ]
        );
        assert!(merged.xml.contains("wordCount=\"3\""));
        assert!(merged.dropped_files.is_empty());
    }

    #[test]
    fn both_sides_added_scenes_are_kept() {
        let base = tree(&[&file(A, ROOT, ROOT, 0, "Quay", "1")]);
        let ours = tree(&[
            &file(A, ROOT, ROOT, 0, "Quay", "1"),
            &file(B, ROOT, ROOT, 1, "Tide", "2"),
        ]);
        let theirs = tree(&[
            &file(A, ROOT, ROOT, 0, "Quay", "1"),
            &file(C, ROOT, ROOT, 1, "Lamp", "3"),
        ]);
        let merged = merge_outline(&base, &ours, &theirs).unwrap();
        let got = names(&merged.xml);
        assert_eq!(got[0].0, "Quay");
        let rest: HashSet<_> = got.iter().skip(1).map(|(n, _, _)| n.as_str()).collect();
        assert_eq!(rest, HashSet::from(["Tide", "Lamp"]));
    }

    #[test]
    fn one_sided_delete_records_the_file_and_drops_the_item() {
        let base = tree(&[
            &file(A, ROOT, ROOT, 0, "Quay", "1"),
            &file(B, ROOT, ROOT, 1, "Tide", "1"),
        ]);
        let ours = base.clone();
        let theirs = tree(&[&file(A, ROOT, ROOT, 0, "Quay", "1")]);
        let merged = merge_outline(&base, &ours, &theirs).unwrap();
        assert_eq!(names(&merged.xml).len(), 1);
        assert_eq!(names(&merged.xml)[0].0, "Quay");
        assert_eq!(merged.dropped_files, vec![B.to_string()]);
    }

    #[test]
    fn rename_against_delete_stops() {
        let base = tree(&[
            &file(A, ROOT, ROOT, 0, "Quay", "1"),
            &file(B, ROOT, ROOT, 1, "Tide", "1"),
        ]);
        let ours = tree(&[
            &file(A, ROOT, ROOT, 0, "Quay", "1"),
            &file(B, ROOT, ROOT, 1, "Low Tide", "1"),
        ]);
        let theirs = tree(&[&file(A, ROOT, ROOT, 0, "Quay", "1")]);
        assert_eq!(
            merge_outline(&base, &ours, &theirs).unwrap_err(),
            OutlineStop::Conflict
        );
    }

    #[test]
    fn one_sided_rename_lands() {
        let base = tree(&[&file(A, ROOT, ROOT, 0, "Quay", "1")]);
        let ours = base.clone();
        let theirs = tree(&[&file(A, ROOT, ROOT, 0, "The Quay", "1")]);
        let merged = merge_outline(&base, &ours, &theirs).unwrap();
        assert_eq!(names(&merged.xml)[0].0, "The Quay");
        assert!(merged.xml.contains("timeStamp=\"2026-09-02 12:00:00\""));
    }

    #[test]
    fn settings_follow_the_side_that_changed() {
        let base = tree(&[&file(A, ROOT, ROOT, 0, "Quay", "1")]);
        let ours = base.clone();
        let theirs = doc(
            &format!("{}\n{}", root_item(0), file(A, ROOT, ROOT, 0, "Quay", "1")),
            "2026-09-02 12:00:00",
            "10",
            "<doBackup>yes</doBackup>",
        );
        let merged = merge_outline(&base, &ours, &theirs).unwrap();
        assert!(merged.xml.contains("<doBackup>yes</doBackup>"));
        assert!(merged.xml.contains("saveCount=\"3\""));
    }

    #[test]
    fn crossed_folder_moves_are_a_conflict() {
        let base = tree(&[
            &folder(A, ROOT, ROOT, 0, "Act A"),
            &folder(B, ROOT, ROOT, 1, "Act B"),
            &file(C, A, ROOT, 0, "Scene", "1"),
        ]);
        let ours = tree(&[
            &folder(A, B, ROOT, 0, "Act A"),
            &folder(B, ROOT, ROOT, 1, "Act B"),
            &file(C, A, ROOT, 0, "Scene", "1"),
        ]);
        let theirs = tree(&[
            &folder(A, ROOT, ROOT, 0, "Act A"),
            &folder(B, A, ROOT, 1, "Act B"),
            &file(C, A, ROOT, 0, "Scene", "1"),
        ]);
        assert_eq!(
            merge_outline(&base, &ours, &theirs).unwrap_err(),
            OutlineStop::Conflict
        );
    }

    #[test]
    fn a_longer_folder_loop_is_a_conflict() {
        const D: &str = "ddddddddddddd";
        let base = tree(&[
            &folder(A, ROOT, ROOT, 0, "One"),
            &folder(B, ROOT, ROOT, 1, "Two"),
            &folder(D, ROOT, ROOT, 2, "Three"),
        ]);
        let ours = tree(&[
            &folder(A, B, ROOT, 0, "One"),
            &folder(B, ROOT, ROOT, 1, "Two"),
            &folder(D, ROOT, ROOT, 2, "Three"),
        ]);
        let theirs = tree(&[
            &folder(A, ROOT, ROOT, 0, "One"),
            &folder(B, D, ROOT, 1, "Two"),
            &folder(D, A, ROOT, 2, "Three"),
        ]);
        assert_eq!(
            merge_outline(&base, &ours, &theirs).unwrap_err(),
            OutlineStop::Conflict
        );
    }

    #[test]
    fn settings_changed_on_both_sides_stop() {
        let base = tree(&[&file(A, ROOT, ROOT, 0, "Quay", "1")]);
        let ours = base.replace("<doBackup>no</doBackup>", "<doBackup>ours</doBackup>");
        let theirs = base.replace("<doBackup>no</doBackup>", "<doBackup>theirs</doBackup>");
        assert_eq!(
            merge_outline(&base, &ours, &theirs).unwrap_err(),
            OutlineStop::Conflict
        );
    }
}
