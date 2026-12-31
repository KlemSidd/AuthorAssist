//! Build outline (`docs/snowflake-design.md` § Scene list grid and Build
//! outline, SD4). A user command with no model call: turn scene-list rows
//! into chapters and scenes with a heading, `@pov:`, and `%Synopsis:`. It
//! writes no prose, never moves, renames, or deletes an existing item
//! (except taking over the untouched seed chapter of a new work), and skips
//! rows already built.

use std::collections::{BTreeMap, HashSet};

use aa_ipc::{
    BookRef, NodeMeta, NodeRole, PlanBuildItem, PlanBuildPreview, PlanBuildResult, PlanBuildSkip,
    PlanBuiltScene, PlanSceneRow, WorkMeta,
};
use nw_format::{ItemClass, ItemLayout, ItemSpec, ItemType, NwProject, NwxTree};

use crate::error::{Error, Result};
use crate::nwd::honor_book_lock;
use crate::open::OpenUniverse;
use crate::work::{self, find_scope};

fn form_word(form: aa_ipc::WorkForm) -> &'static str {
    match form {
        aa_ipc::WorkForm::Novel => "novel",
        aa_ipc::WorkForm::Novella => "novella",
        aa_ipc::WorkForm::Novelette => "novelette",
        aa_ipc::WorkForm::ShortStory => "short story",
        aa_ipc::WorkForm::Flash => "flash piece",
        aa_ipc::WorkForm::Serial => "serial",
        aa_ipc::WorkForm::Collection => "collection",
        aa_ipc::WorkForm::Custom => "work",
    }
}

/// Words per page for `%Plan.pages` → target words.
pub const WORDS_PER_PAGE: u64 = 250;

fn plan_note(work: &WorkMeta, step: &str) -> Option<String> {
    work.nodes
        .iter()
        .find(|(_, n)| n.role == Some(NodeRole::Plan) && n.plan_step.as_deref() == Some(step))
        .map(|(h, _)| h.clone())
}

fn in_trash(tree: &NwxTree, handle: &str) -> bool {
    let mut cur = tree.item(handle);
    while let Some(item) = cur {
        if item.class == ItemClass::Trash {
            return true;
        }
        cur = item.parent.as_deref().and_then(|p| tree.item(p));
    }
    false
}

/// Row ids already linked to a live item in the outline.
fn built_rows(work: &WorkMeta, tree: &NwxTree) -> HashSet<String> {
    work.nodes
        .iter()
        .filter(|(h, _)| tree.item(h).is_some() && !in_trash(tree, h))
        .filter_map(|(_, n)| n.plan_row.clone())
        .collect()
}

/// Where a scope's chapters go: a group plan's season or story folder, or
/// the Novel root for the work's own plan.
fn scope_root(tree: &NwxTree, scope_id: &str) -> Option<String> {
    match work::split_scope(scope_id).1 {
        Some(group) => tree.item(group).map(|i| i.handle.clone()),
        None => novel_root(tree),
    }
}

fn novel_root(tree: &NwxTree) -> Option<String> {
    tree.items
        .iter()
        .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Novel)
        .map(|i| i.handle.clone())
}

fn children<'a>(tree: &'a NwxTree, parent: &str) -> Vec<&'a nw_format::NwxItem> {
    let mut kids: Vec<_> = tree
        .items
        .iter()
        .filter(|i| i.parent.as_deref() == Some(parent))
        .collect();
    kids.sort_by_key(|i| i.order);
    kids
}

/// Position of `handle` among its siblings, in order.
fn sibling_index(tree: &NwxTree, handle: &str) -> i32 {
    let parent = tree.item(handle).and_then(|i| i.parent.clone());
    children(tree, parent.as_deref().unwrap_or(""))
        .iter()
        .position(|i| i.handle == handle)
        .map(|i| i as i32)
        .unwrap_or(0)
}

fn is_chapter(item: &nw_format::NwxItem) -> bool {
    item.item_type == ItemType::File && item.meta.heading.as_deref() == Some("H2")
}

fn only_headings(project: &NwProject, handle: &str) -> bool {
    let Ok(doc) = nw_format::NwdDocument::read_file(
        project
            .root
            .join(nw_format::CONTENT_DIR)
            .join(format!("{handle}.nwd")),
    ) else {
        return false;
    };
    doc.body
        .lines()
        .all(|l| l.trim().is_empty() || l.trim_start().starts_with('#'))
}

/// The new work's seed, if still untouched: the only chapter under the Novel
/// root with nothing below its heading, and at most one child, an empty
/// scene. Returns the chapter and that scene.
fn seed_chapter(project: &NwProject) -> Option<(String, Option<String>)> {
    let root = novel_root(&project.tree)?;
    let chapters: Vec<_> = children(&project.tree, &root)
        .into_iter()
        .filter(|i| is_chapter(i))
        .collect();
    let [only] = chapters.as_slice() else {
        return None;
    };
    if !only_headings(project, &only.handle) {
        return None;
    }
    let kids = children(&project.tree, &only.handle);
    match kids.as_slice() {
        [] => Some((only.handle.clone(), None)),
        [scene]
            if scene.item_type == ItemType::File
                && children(&project.tree, &scene.handle).is_empty()
                && only_headings(project, &scene.handle) =>
        {
            Some((only.handle.clone(), Some(scene.handle.clone())))
        }
        _ => None,
    }
}

fn scene_body(row: &PlanSceneRow) -> (String, String) {
    let head = format!("### {}\n\n", row.title.trim());
    let mut copied = String::new();
    if let Some(pov) = &row.pov {
        copied.push_str(&format!("@pov: {pov}\n"));
    }
    if let Some(syn) = &row.synopsis {
        copied.push_str(&format!("%Synopsis: {syn}\n"));
    }
    (head, copied)
}

struct Plan {
    book: BookRef,
    work: WorkMeta,
    rows: Vec<PlanSceneRow>,
    note_handle: String,
}

fn load(open: &OpenUniverse, book_id: &str) -> Result<Plan> {
    let book = find_scope(&open.universe, book_id)?;
    let work = work::load(open, &book.id)?;
    if work.plan.is_none() {
        return Err(Error::InvalidWork("this work has no plan".into()));
    }
    let note_handle = plan_note(&work, "scenes")
        .ok_or_else(|| Error::InvalidWork("this plan has no scene list".into()))?;
    let rel = format!(
        "{}/content/{note_handle}.nwd",
        book.path.trim_end_matches('/')
    );
    let text = crate::nwd::read_nwd(open, &rel)?.text;
    Ok(Plan {
        rows: crate::plan_text::scene_rows(&text),
        book,
        work,
        note_handle,
    })
}

/// What Build outline would do for `row_ids` (all rows when `None`).
pub fn preview(
    open: &OpenUniverse,
    book_id: &str,
    row_ids: Option<&[String]>,
) -> Result<PlanBuildPreview> {
    let plan = load(open, book_id)?;
    let root = open.jail.resolve(&plan.book.path)?;
    let project = NwProject::open_outline(&root)?;
    let built = built_rows(&plan.work, &project.tree);
    let use_unit = plan.work.levels.unit.use_;
    // A new work's untouched seed chapter is reused only by the work's own plan.
    let seed = if work::split_scope(&plan.book.id).1.is_none() {
        seed_chapter(&project)
    } else {
        None
    };
    let novel = scope_root(&project.tree, &plan.book.id);
    let existing: BTreeMap<String, String> = novel
        .as_deref()
        .map(|r| {
            children(&project.tree, r)
                .into_iter()
                .filter(|i| is_chapter(i))
                .map(|i| (i.name.clone(), i.handle.clone()))
                .collect()
        })
        .unwrap_or_default();
    let names = crate::plan::character_names(open);
    let known: HashSet<String> = names.iter().map(|n| n.to_lowercase()).collect();

    let mut items = Vec::new();
    let mut skipped = Vec::new();
    let mut warnings = Vec::new();
    let mut chapters_seen: Vec<String> = Vec::new();
    let mut seed_used = false;
    for row in &plan.rows {
        if let Some(filter) = row_ids {
            if !row.row_id.as_ref().is_some_and(|id| filter.contains(id)) {
                continue;
            }
        }
        if row.row_id.as_ref().is_some_and(|id| built.contains(id)) {
            skipped.push(PlanBuildSkip {
                row_id: row.row_id.clone(),
                title: row.title.clone(),
                reason: "already in the outline".into(),
            });
            continue;
        }
        if use_unit {
            if let Some(ch) = &row.chapter {
                if !chapters_seen.contains(ch) {
                    chapters_seen.push(ch.clone());
                    let reuse = existing.contains_key(ch) || (seed.is_some() && !seed_used);
                    if !existing.contains_key(ch) && seed.is_some() && !seed_used {
                        seed_used = true;
                    }
                    items.push(PlanBuildItem {
                        kind: "chapter".into(),
                        title: ch.clone(),
                        chapter: Some(ch.clone()),
                        row_id: None,
                        reuse,
                        body: None,
                    });
                }
            }
        }
        let (head, copied) = scene_body(row);
        items.push(PlanBuildItem {
            kind: "scene".into(),
            title: row.title.clone(),
            chapter: if use_unit { row.chapter.clone() } else { None },
            row_id: row.row_id.clone(),
            reuse: false,
            body: Some(format!("{head}{copied}")),
        });
        if row
            .plan
            .get("conflict")
            .is_some_and(|c| c.trim().is_empty())
        {
            warnings.push(format!("\"{}\" has an empty conflict.", row.title));
        }
        if let Some(pov) = &row.pov {
            if !known.is_empty() && !known.contains(&pov.to_lowercase()) {
                warnings.push(format!(
                    "\"{}\": {pov} is not in the Compendium.",
                    row.title
                ));
            }
        }
    }
    if !use_unit && plan.rows.iter().any(|r| r.chapter.is_some()) {
        warnings.push(format!(
            "This {} does not use chapters, so scenes go straight under the title.",
            form_word(plan.work.form)
        ));
    }
    let chapters = items
        .iter()
        .filter(|i| i.kind == "chapter" && !i.reuse)
        .count() as u32;
    let scenes = items.iter().filter(|i| i.kind == "scene").count() as u32;
    Ok(PlanBuildPreview {
        book_id: plan.book.id,
        items,
        skipped,
        warnings,
        chapters,
        scenes,
    })
}

/// Build the outline. The caller holds `write_mu`.
pub fn build(
    open: &mut OpenUniverse,
    book_id: &str,
    row_ids: Option<&[String]>,
    force: bool,
) -> Result<PlanBuildResult> {
    let mut plan = load(open, book_id)?;
    let root = open.jail.resolve(&plan.book.path)?;
    honor_book_lock(open, &plan.book.slug, &root, force)?;
    let mut project = NwProject::open_outline(&root)?;

    // Every row needs an id so the built item can be linked to it.
    let mut scene_list_rel = None;
    if plan.rows.iter().any(|r| r.row_id.is_none()) {
        let mut taken: Vec<String> = plan.rows.iter().filter_map(|r| r.row_id.clone()).collect();
        for row in &mut plan.rows {
            if row.row_id.is_none() {
                let base = crate::id::new_ulid()?.to_lowercase();
                let mut id = format!("r{}", base.chars().rev().take(8).collect::<String>());
                if taken.contains(&id) {
                    id = format!("r{base}");
                }
                taken.push(id.clone());
                row.row_id = Some(id);
            }
        }
        let rel = format!(
            "{}/content/{}.nwd",
            plan.book.path.trim_end_matches('/'),
            plan.note_handle
        );
        let text = crate::nwd::read_nwd(open, &rel)?.text;
        project.write_nwd(
            &plan.note_handle,
            &crate::plan_text::stamp_row_ids(&text, &plan.rows),
        )?;
        scene_list_rel = Some(rel);
    }

    let built = built_rows(&plan.work, &project.tree);
    let use_unit = plan.work.levels.unit.use_;
    let novel = match scope_root(&project.tree, &plan.book.id) {
        Some(h) => h,
        None => return Err(Error::InvalidWork("this work has no Novel root".into())),
    };
    let mut chapter_of: BTreeMap<String, String> = children(&project.tree, &novel)
        .into_iter()
        .filter(|i| is_chapter(i))
        .map(|i| (i.name.clone(), i.handle.clone()))
        .collect();
    let mut seed = if work::split_scope(&plan.book.id).1.is_none() {
        seed_chapter(&project)
    } else {
        None
    };
    let mut seed_scene_slot: Option<String> = None;
    let mut created = Vec::new();
    let mut scenes = Vec::new();
    // Rows already linked to a live scene place the new ones (scenario D):
    // a new row goes right after the scene of the nearest linked row above.
    let live: BTreeMap<String, String> = plan
        .work
        .nodes
        .iter()
        .filter(|(h, _)| project.tree.item(h).is_some() && !in_trash(&project.tree, h))
        .filter_map(|(h, n)| n.plan_row.clone().map(|r| (r, h.clone())))
        .collect();
    let has_draft = !live.is_empty();
    let mut anchor: Option<String> = None;
    for row in plan.rows.clone() {
        let Some(row_id) = row.row_id.clone() else {
            continue;
        };
        if let Some(h) = live.get(&row_id) {
            anchor = Some(h.clone());
            continue;
        }
        if row_ids.is_some_and(|f| !f.contains(&row_id)) || built.contains(&row_id) {
            continue;
        }
        let anchor_parent = anchor
            .as_deref()
            .and_then(|a| project.tree.item(a))
            .and_then(|i| i.parent.clone());
        let anchor_chapter_name = anchor_parent
            .as_deref()
            .and_then(|p| project.tree.item(p))
            .filter(|p| is_chapter(p))
            .map(|p| p.name.clone());
        let mut new_chapter: Option<String> = None;
        let parent = match (&row.chapter, use_unit) {
            (_, false) | (None, true) if anchor_parent.is_some() => {
                anchor_parent.clone().unwrap_or_default()
            }
            (Some(ch), true) if anchor_chapter_name.as_deref() == Some(ch.as_str()) => {
                anchor_parent.clone().unwrap_or_default()
            }
            (Some(ch), true) => match chapter_of.get(ch) {
                Some(h) => h.clone(),
                None => {
                    let handle = match seed.take() {
                        Some((seed_handle, seed_scene)) => {
                            seed_scene_slot = seed_scene;
                            let old = project
                                .tree
                                .item(&seed_handle)
                                .map(|i| i.name.clone())
                                .unwrap_or_default();
                            chapter_of.remove(&old);
                            project.rename_item(&seed_handle, ch)?;
                            project.write_nwd(&seed_handle, &format!("## {ch}\n\n"))?;
                            seed_handle
                        }
                        None => {
                            let item = project.create_item(ItemSpec {
                                parent: Some(novel.clone()),
                                item_type: ItemType::File,
                                class: ItemClass::Novel,
                                layout: Some(ItemLayout::Document),
                                name: ch.clone(),
                                heading: Some("H2".into()),
                            })?;
                            created.push(item.handle.clone());
                            mark_built(&mut plan.work, &item.handle);
                            new_chapter = Some(item.handle.clone());
                            item.handle
                        }
                    };
                    chapter_of.insert(ch.clone(), handle.clone());
                    handle
                }
            },
            _ => novel.clone(),
        };
        let reused = seed_scene_slot.take().filter(|s| {
            project
                .tree
                .item(s)
                .and_then(|i| i.parent.clone())
                .as_deref()
                == Some(parent.as_str())
        });
        let item = match reused {
            Some(handle) => {
                project.rename_item(&handle, row.title.trim())?;
                // The seed scene held only a heading; Undo build may trash it.
                created.push(handle.clone());
                project
                    .tree
                    .item(&handle)
                    .cloned()
                    .ok_or_else(|| Error::InvalidWork("seed scene vanished".into()))?
            }
            None => {
                let item = project.create_item(ItemSpec {
                    parent: Some(parent),
                    item_type: ItemType::File,
                    class: ItemClass::Novel,
                    layout: Some(ItemLayout::Document),
                    name: row.title.trim().to_string(),
                    heading: Some("H3".into()),
                })?;
                created.push(item.handle.clone());
                item
            }
        };
        // Placement on a book with a draft. Existing items never move.
        if has_draft {
            if let Some(a) = anchor.as_deref() {
                let a_parent = project.tree.item(a).and_then(|i| i.parent.clone());
                if item.parent == a_parent {
                    let at = sibling_index(&project.tree, a) + 1;
                    project.move_item(&item.handle, a_parent.as_deref(), at)?;
                } else if let (Some(ch), Some(ap)) = (&new_chapter, a_parent.as_deref()) {
                    if project.tree.item(ap).is_some_and(is_chapter) {
                        let at = sibling_index(&project.tree, ap) + 1;
                        project.move_item(ch, Some(novel.as_str()), at)?;
                    }
                }
            } else {
                // No linked row above: the start of its chapter, or of the
                // first chapter; a new chapter goes before the first one.
                if let Some(ch) = &new_chapter {
                    project.move_item(ch, Some(novel.as_str()), 0)?;
                } else {
                    let first = children(&project.tree, &novel)
                        .into_iter()
                        .find(|i| is_chapter(i))
                        .map(|i| i.handle.clone());
                    let target = match (&row.chapter, use_unit) {
                        (Some(_), true) => item.parent.clone(),
                        _ => first.or_else(|| item.parent.clone()),
                    };
                    project.move_item(&item.handle, target.as_deref(), 0)?;
                }
            }
        }
        anchor = Some(item.handle.clone());
        let (head, copied) = scene_body(&row);
        let carry = (row.plan.get("carry").map(String::as_str) == Some("text"))
            .then(|| row.plan.get("source"))
            .flatten()
            .and_then(|src| crate::plan_version::carried_text(open, src));
        let carried = carry
            .as_ref()
            .map(|(_, t)| format!("{t}\n"))
            .unwrap_or_default();
        let sep = if carried.is_empty() { "" } else { "\n" };
        project.write_nwd(&item.handle, &format!("{head}{copied}{sep}{carried}"))?;
        let target_words = row
            .plan
            .get("pages")
            .and_then(|p| p.trim().parse::<u64>().ok())
            .map(|p| p * WORDS_PER_PAGE);
        let mut extra = serde_json::Map::new();
        extra.insert("planBuilt".into(), serde_json::Value::Bool(true));
        plan.work.nodes.insert(
            item.handle.clone(),
            NodeMeta {
                plan_row: Some(row_id.clone()),
                target_words,
                extra,
                ..NodeMeta::default()
            },
        );
        scenes.push(PlanBuiltScene {
            rel: format!(
                "{}/content/{}.nwd",
                plan.book.path.trim_end_matches('/'),
                item.handle
            ),
            handle: item.handle.clone(),
            row_id,
            head,
            copied: format!("{copied}{sep}"),
            carried_from: carry.map(|(rel, _)| rel),
            carried,
        });
    }
    let _ = crate::index::rebuild_book_index(open, &plan.book.id);
    work::save(open, &plan.book.id, plan.work)?;
    Ok(PlanBuildResult {
        status: crate::plan::status(open, &plan.book.id)?,
        created,
        scenes,
        scene_list_rel,
    })
}

fn mark_built(work: &mut WorkMeta, handle: &str) {
    work.nodes
        .entry(handle.to_string())
        .or_default()
        .extra
        .insert("planBuilt".into(), serde_json::Value::Bool(true));
}

fn built_by_plan(work: &WorkMeta, handle: &str) -> bool {
    work.nodes.get(handle).is_some_and(|n| {
        n.extra
            .get("planBuilt")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    })
}

fn scene_has_prose(open: &OpenUniverse, book: &BookRef, handle: &str) -> bool {
    let rel = format!("{}/content/{handle}.nwd", book.path.trim_end_matches('/'));
    crate::nwd::read_nwd(open, &rel)
        .ok()
        .map(|doc| crate::plan_text::word_count(&crate::plan_text::prose_of(&doc.text)) > 0)
        .unwrap_or(true)
}

/// Undo a build: move the items it created to Trash (scenes first). Only
/// items the build created, and only while they hold no prose. A scene the
/// writer already had, or one written since, stays. Nothing is deleted.
/// The caller holds `write_mu`.
pub fn unbuild(
    open: &mut OpenUniverse,
    book_id: &str,
    handles: &[String],
    force: bool,
) -> Result<aa_ipc::PlanStatus> {
    let book = find_scope(&open.universe, book_id)?;
    let work = work::load(open, &book.id)?;
    let root = open.jail.resolve(&book.path)?;
    honor_book_lock(open, &book.slug, &root, force)?;
    let mut project = NwProject::open_outline(&root)?;
    let mut kept = Vec::new();
    let mut scenes: Vec<&String> = handles
        .iter()
        .filter(|h| {
            built_by_plan(&work, h) && work.nodes.get(*h).is_some_and(|n| n.plan_row.is_some())
        })
        .collect();
    scenes.dedup();
    for h in &scenes {
        if project.tree.item(h).is_none() || in_trash(&project.tree, h) {
            continue;
        }
        if scene_has_prose(open, &book, h) {
            if let Some(item) = project.tree.item(h) {
                kept.push(item.name.clone());
            }
            continue;
        }
        project.delete_item(h)?;
    }
    for h in handles {
        if !built_by_plan(&work, h) {
            continue;
        }
        let Some(item) = project.tree.item(h) else {
            continue;
        };
        if is_chapter(item) && !in_trash(&project.tree, h) && children(&project.tree, h).is_empty()
        {
            project.delete_item(h)?;
        }
    }
    let _ = crate::index::rebuild_book_index(open, &book.id);
    let mut status = crate::plan::status(open, &book.id)?;
    status.kept = kept;
    Ok(status)
}

/// Flash: copy the step 1 sentence into the single piece's `%Synopsis:`
/// line. Returns the piece's rel and the copied line.
pub fn flash_synopsis(
    open: &mut OpenUniverse,
    book_id: &str,
    force: bool,
) -> Result<(String, String)> {
    let book = find_scope(&open.universe, book_id)?;
    let work = work::load(open, &book.id)?;
    let note = plan_note(&work, "sentence")
        .ok_or_else(|| Error::InvalidWork("this plan has no one-sentence note".into()))?;
    let base = book.path.trim_end_matches('/').to_string();
    let sentence = crate::plan_text::prose_of(
        &crate::nwd::read_nwd(open, &format!("{base}/content/{note}.nwd"))?.text,
    )
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");
    if sentence.is_empty() {
        return Err(Error::InvalidWork("the one-sentence step is empty".into()));
    }
    let root = open.jail.resolve(&book.path)?;
    honor_book_lock(open, &book.slug, &root, force)?;
    let mut project = NwProject::open_outline(&root)?;
    let novel =
        novel_root(&project.tree).ok_or_else(|| Error::InvalidWork("no Novel root".into()))?;
    let piece = project
        .tree
        .items
        .iter()
        .filter(|i| {
            i.item_type == ItemType::File
                && i.class == ItemClass::Novel
                && !in_trash(&project.tree, &i.handle)
        })
        .filter(|i| i.meta.heading.as_deref() == Some("H3"))
        .find(|i| {
            let mut cur = i.parent.as_deref();
            while let Some(p) = cur {
                if p == novel {
                    return true;
                }
                cur = project.tree.item(p).and_then(|x| x.parent.as_deref());
            }
            false
        })
        .map(|i| i.handle.clone())
        .ok_or_else(|| Error::InvalidWork("this work has no piece to write into".into()))?;
    let rel = format!("{base}/content/{piece}.nwd");
    let text = crate::nwd::read_nwd(open, &rel)?.text;
    let line = format!("%Synopsis: {sentence}");
    let mut out: Vec<String> = Vec::new();
    let mut placed = false;
    for l in text.lines() {
        if !placed && l.trim_start().to_lowercase().starts_with("%synopsis:") {
            out.push(line.clone());
            placed = true;
        } else {
            out.push(l.to_string());
        }
    }
    if !placed {
        let at = out
            .iter()
            .position(|l| l.trim_start().starts_with('#'))
            .map(|i| i + 1)
            .unwrap_or(0);
        out.insert(at, String::new());
        out.insert(at + 1, line.clone());
    }
    project.write_nwd(&piece, &(out.join("\n").trim_end().to_string() + "\n"))?;
    let _ = crate::index::rebuild_book_index(open, &book.id);
    Ok((rel, line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::open::{close, create};

    fn setup(rows: &str) -> (OpenUniverse, String, std::path::PathBuf) {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-build-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Build test").unwrap();
        let book = create_book(&mut open, "Tide", "tide").unwrap();
        let (status, _) = crate::plan::start(
            &mut open,
            &aa_ipc::PlanStart {
                book_id: book.id.clone(),
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        let rel = status
            .steps
            .iter()
            .find(|s| s.id == "scenes")
            .unwrap()
            .note_rel
            .clone()
            .unwrap();
        let hash = crate::nwd::read_nwd(&open, &rel).unwrap().hash;
        crate::nwd::write_nwd(
            &mut open,
            &rel,
            &format!("# Scene list\n\n{rows}"),
            &hash,
            false,
        )
        .unwrap();
        (open, book.id, dir)
    }

    const ROWS: &str = "## Harbor\n\n### The seizure\n@pov: Mara\n%Synopsis: The guild impounds the boat.\n%Plan.pages: 8\n\n### Report\n%Synopsis: Voss reads.\n\n## Graves\n\n### Into the Graves\n@pov: Mara\n%Synopsis: She hears the wrecks.\n";

    fn novel(open: &OpenUniverse, book: &str) -> Vec<(String, Option<String>, Option<String>)> {
        crate::items::tree(open, book)
            .unwrap()
            .into_iter()
            .filter(|i| i.class == "NOVEL" && i.item_type == "FILE")
            .map(|i| (i.name, i.heading, i.parent))
            .collect()
    }

    #[test]
    fn build_reuses_the_seed_chapter_links_rows_and_is_idempotent() {
        let (mut open, book, dir) = setup(ROWS);
        let p = preview(&open, &book, None).unwrap();
        assert_eq!((p.chapters, p.scenes), (1, 3));
        assert!(p.items.iter().find(|i| i.title == "Harbor").unwrap().reuse);

        let r = build(&mut open, &book, None, false).unwrap();
        assert_eq!(r.scenes.len(), 3);
        assert!(r.scene_list_rel.is_some(), "row ids were written");
        let names: Vec<String> = novel(&open, &book).into_iter().map(|(n, _, _)| n).collect();
        assert!(names.contains(&"Harbor".to_string()));
        assert!(!names.iter().any(|n| n == "Chapter 1"), "{names:?}");
        assert!(names.contains(&"Graves".to_string()));
        let seizure = &r.scenes[0];
        let text = crate::nwd::read_nwd(&open, &seizure.rel).unwrap().text;
        assert_eq!(
            text,
            "### The seizure\n\n@pov: Mara\n%Synopsis: The guild impounds the boat.\n"
        );
        let work = work::load(&open, &book).unwrap();
        assert_eq!(work.nodes[&seizure.handle].target_words, Some(2_000));

        // A second build creates nothing.
        let again = build(&mut open, &book, None, false).unwrap();
        assert!(again.created.is_empty());
        assert_eq!(preview(&open, &book, None).unwrap().skipped.len(), 3);

        // Undo build moves what it made to Trash; the rows can be built again.
        unbuild(&mut open, &book, &r.created, false).unwrap();
        let tree = crate::items::tree(&open, &book).unwrap();
        let graves = tree.iter().find(|i| i.name == "Into the Graves").unwrap();
        let mut cur = graves.parent.clone();
        let mut trashed = false;
        while let Some(p) = cur {
            let item = tree.iter().find(|i| i.handle == p).unwrap();
            trashed |= item.class == "TRASH";
            cur = item.parent.clone();
        }
        assert!(trashed, "Undo build moves the scene to Trash");
        assert_eq!(preview(&open, &book, None).unwrap().scenes, 3);
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn new_rows_go_after_the_scene_of_the_nearest_linked_row() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-build-place-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Place").unwrap();
        let book = create_book(&mut open, "Tide", "tide").unwrap();
        let tree = crate::items::tree(&open, &book.id).unwrap();
        let scene = tree
            .iter()
            .find(|i| i.class == "NOVEL" && i.heading.as_deref() == Some("H3"))
            .unwrap()
            .clone();
        let rel = scene.rel.clone().unwrap();
        let hash = crate::nwd::read_nwd(&open, &rel).unwrap().hash;
        crate::nwd::write_nwd(
            &mut open,
            &rel,
            "### Dawn\n\nThe tide was out.\n",
            &hash,
            false,
        )
        .unwrap();
        crate::plan::start(
            &mut open,
            &aa_ipc::PlanStart {
                book_id: book.id.clone(),
                from_outline: true,
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        let before_text = crate::nwd::read_nwd(&open, &rel).unwrap().text;
        // Add a row before the linked one and one after it.
        let mut rows = crate::plan::scene_list(&open, &book.id).unwrap();
        let chapter = rows[0].chapter.clone();
        let mk = |t: &str| aa_ipc::PlanSceneRow {
            row_id: None,
            chapter: chapter.clone(),
            title: t.into(),
            pov: None,
            synopsis: None,
            plan: BTreeMap::new(),
            notes: Vec::new(),
        };
        rows.insert(0, mk("Before dawn"));
        rows.push(mk("Noon"));
        crate::plan::set_scene_rows(&mut open, &book.id, &rows).unwrap();
        build(&mut open, &book.id, None, false).unwrap();
        let tree = crate::items::tree(&open, &book.id).unwrap();
        let mut kids: Vec<_> = tree.iter().filter(|i| i.parent == scene.parent).collect();
        kids.sort_by_key(|i| i.order);
        let names: Vec<&str> = kids.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Before dawn", scene.name.as_str(), "Noon"]);
        assert_eq!(
            crate::nwd::read_nwd(&open, &rel).unwrap().text,
            before_text,
            "the draft scene is unchanged"
        );
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_short_story_puts_scenes_at_the_root() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-build-short-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Short").unwrap();
        let book =
            crate::book::create_work(&mut open, "Story", "story", aa_ipc::WorkPreset::ShortStory)
                .unwrap();
        let (status, _) = crate::plan::start(
            &mut open,
            &aa_ipc::PlanStart {
                book_id: book.id.clone(),
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        let rel = status
            .steps
            .iter()
            .find(|s| s.id == "scenes")
            .unwrap()
            .note_rel
            .clone()
            .unwrap();
        let hash = crate::nwd::read_nwd(&open, &rel).unwrap().hash;
        crate::nwd::write_nwd(
            &mut open,
            &rel,
            "# Scene list\n\n## Ignored\n\n### Dawn\n%Synopsis: x\n",
            &hash,
            false,
        )
        .unwrap();
        let p = preview(&open, &book.id, None).unwrap();
        assert_eq!(p.chapters, 0);
        assert!(p
            .warnings
            .iter()
            .any(|w| w.contains("does not use chapters")));
        let r = build(&mut open, &book.id, None, false).unwrap();
        let tree = crate::items::tree(&open, &book.id).unwrap();
        let dawn = tree
            .iter()
            .find(|i| i.handle == r.scenes[0].handle)
            .unwrap();
        let root = tree
            .iter()
            .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
            .unwrap();
        assert_eq!(dawn.parent.as_deref(), Some(root.handle.as_str()));
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
