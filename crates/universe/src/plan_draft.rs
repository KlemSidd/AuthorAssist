//! Scenario D: plan a work in progress in place (`docs/snowflake-design.md`
//! § Scenario D). Import the outline into the scene list, each row linked to
//! its scene; report how rows relate to the draft. Existing chapters and
//! scenes are never changed.

use std::collections::{BTreeMap, HashMap, HashSet};

use aa_ipc::{NodeMeta, NodeRole, PlanRowLink, PlanRowState, PlanSceneRow};
use nw_format::{ItemClass, ItemType, NwProject, NwxTree};

use crate::error::{Error, Result};
use crate::open::OpenUniverse;
use crate::work::{self, find_scope};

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

/// Items in outline (depth-first) order under the Novel root, or under a
/// group plan's season or story folder.
pub(crate) fn outline_order(tree: &NwxTree, scope_id: &str) -> Vec<String> {
    let mut out = Vec::new();
    let root = match work::split_scope(scope_id).1 {
        Some(group) => tree.item(group),
        None => tree
            .items
            .iter()
            .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Novel),
    };
    let Some(root) = root else {
        return out;
    };
    let mut stack = vec![root.handle.clone()];
    while let Some(h) = stack.pop() {
        out.push(h.clone());
        let mut kids: Vec<_> = tree
            .items
            .iter()
            .filter(|i| i.parent.as_deref() == Some(h.as_str()))
            .collect();
        kids.sort_by_key(|i| std::cmp::Reverse(i.order));
        stack.extend(kids.into_iter().map(|i| i.handle.clone()));
    }
    out
}

fn note_rel_of(open: &OpenUniverse, book_id: &str, step: &str) -> Result<(String, String)> {
    let book = find_scope(&open.universe, book_id)?;
    let work = work::load(open, &book.id)?;
    let handle = work
        .nodes
        .iter()
        .find(|(_, n)| n.role == Some(NodeRole::Plan) && n.plan_step.as_deref() == Some(step))
        .map(|(h, _)| h.clone())
        .ok_or_else(|| Error::InvalidWork("this plan has no scene list".into()))?;
    Ok((
        book.id.clone(),
        format!("{}/content/{handle}.nwd", book.path.trim_end_matches('/')),
    ))
}

fn new_row_id(taken: &mut Vec<String>) -> Result<String> {
    let base = crate::id::new_ulid()?.to_lowercase();
    let mut id = format!("r{}", base.chars().rev().take(8).collect::<String>());
    if taken.contains(&id) {
        id = format!("r{base}");
    }
    taken.push(id.clone());
    Ok(id)
}

/// Add a row for every scene in the outline that has no linked row, in
/// outline order, linked to its scene. Rows already in the list keep their
/// place and text. Scenes in Trash are skipped. Returns how many rows were
/// added. The caller holds `write_mu`.
pub fn import_outline(open: &mut OpenUniverse, book_id: &str) -> Result<usize> {
    let (book_id, rel) = note_rel_of(open, book_id, "scenes")?;
    let book = find_scope(&open.universe, &book_id)?;
    let mut work = work::load(open, &book.id)?;
    let root = open.jail.resolve(&book.path)?;
    let project = NwProject::open_outline(&root)?;
    let tree = &project.tree;
    let linked: HashSet<String> = work
        .nodes
        .iter()
        .filter(|(h, n)| n.plan_row.is_some() && tree.item(h).is_some())
        .map(|(h, _)| h.clone())
        .collect();
    let current = crate::nwd::read_nwd(open, &rel)?;
    let pre = crate::plan_text::scene_list_preamble(&current.text);
    let mut rows = crate::plan_text::scene_rows(&current.text);
    let mut taken: Vec<String> = rows.iter().filter_map(|r| r.row_id.clone()).collect();
    for row in &mut rows {
        if row.row_id.is_none() {
            row.row_id = Some(new_row_id(&mut taken)?);
        }
    }
    let mut added = 0;
    for handle in outline_order(tree, &book.id) {
        let Some(item) = tree.item(&handle) else {
            continue;
        };
        if item.item_type != ItemType::File
            || item.meta.heading.as_deref() != Some("H3")
            || linked.contains(&handle)
            || in_trash(tree, &handle)
        {
            continue;
        }
        let chapter = item
            .parent
            .as_deref()
            .and_then(|p| tree.item(p))
            .filter(|p| p.item_type == ItemType::File && p.meta.heading.as_deref() == Some("H2"))
            .map(|p| p.name.clone());
        let text = crate::nwd::read_nwd(
            open,
            &format!("{}/content/{handle}.nwd", book.path.trim_end_matches('/')),
        )
        .map(|d| d.text)
        .unwrap_or_default();
        let mut pov = None;
        let mut synopsis = None;
        for line in text.lines() {
            let t = line.trim();
            if pov.is_none() && t.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("@pov:")) {
                pov = t
                    .get(5..)
                    .and_then(|v| v.split(['|', ',']).next())
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty());
            }
            if synopsis.is_none() {
                if let Some(body) = t.strip_prefix('%') {
                    let body = body.trim_start();
                    if body.to_lowercase().starts_with("synopsis:") {
                        synopsis = body
                            .get("synopsis:".len()..)
                            .map(|v| v.trim().to_string())
                            .filter(|v| !v.is_empty());
                    }
                }
            }
        }
        let id = new_row_id(&mut taken)?;
        rows.push(PlanSceneRow {
            row_id: Some(id.clone()),
            chapter,
            title: item.name.clone(),
            pov,
            synopsis,
            plan: BTreeMap::new(),
            notes: Vec::new(),
        });
        let node = work
            .nodes
            .entry(handle.clone())
            .or_insert_with(NodeMeta::default);
        node.plan_row = Some(id);
        added += 1;
    }
    let text = crate::plan_text::render_scene_list(&current.text, &pre, &rows);
    if text != current.text {
        crate::nwd::write_nwd(open, &rel, &text, &current.hash, false)?;
    }
    work::save(open, &book.id, work)?;
    Ok(added)
}

/// What the work's draft already has. `None` when it has no scenes.
pub fn draft_summary(
    open: &OpenUniverse,
    book_id: &str,
) -> Result<Option<aa_ipc::PlanDraftSummary>> {
    let book = find_scope(&open.universe, book_id)?;
    let root = open.jail.resolve(&book.path)?;
    let project = NwProject::open_outline(&root)?;
    let tree = &project.tree;
    let mut sum = aa_ipc::PlanDraftSummary {
        scenes: 0,
        chapters: 0,
        words: 0,
        with_synopsis: 0,
        with_pov: 0,
    };
    for handle in outline_order(tree, &book.id) {
        let Some(item) = tree.item(&handle) else {
            continue;
        };
        if item.item_type != ItemType::File || in_trash(tree, &handle) {
            continue;
        }
        sum.words += item.meta.word_count.unwrap_or(0);
        match item.meta.heading.as_deref() {
            Some("H2") => sum.chapters += 1,
            Some("H3") => {
                sum.scenes += 1;
                let text = crate::nwd::read_nwd(
                    open,
                    &format!("{}/content/{handle}.nwd", book.path.trim_end_matches('/')),
                )
                .map(|d| d.text)
                .unwrap_or_default();
                let lower = text.to_lowercase();
                if lower.lines().any(|l| {
                    l.trim_start().starts_with("%synopsis:")
                        || l.trim_start().starts_with("% synopsis:")
                }) {
                    sum.with_synopsis += 1;
                }
                if lower.lines().any(|l| l.trim_start().starts_with("@pov:")) {
                    sum.with_pov += 1;
                }
            }
            _ => {}
        }
    }
    Ok((sum.scenes > 0 && sum.words > 0).then_some(sum))
}

/// The draft's scenes in outline order, with their POV and synopsis lines
/// and no prose (what a coach reads first when summarizing).
pub fn draft_outline(open: &OpenUniverse, book_id: &str) -> Result<Vec<aa_ipc::PlanDraftScene>> {
    let book = find_scope(&open.universe, book_id)?;
    let work = work::load(open, &book.id)?;
    let root = open.jail.resolve(&book.path)?;
    let project = NwProject::open_outline(&root)?;
    let tree = &project.tree;
    let base = book.path.trim_end_matches('/').to_string();
    let mut out = Vec::new();
    for handle in outline_order(tree, &book.id) {
        let Some(item) = tree.item(&handle) else {
            continue;
        };
        if item.item_type != ItemType::File
            || item.meta.heading.as_deref() != Some("H3")
            || in_trash(tree, &handle)
        {
            continue;
        }
        let rel = format!("{base}/content/{handle}.nwd");
        let text = crate::nwd::read_nwd(open, &rel)
            .map(|d| d.text)
            .unwrap_or_default();
        let mut pov = None;
        let mut synopsis = None;
        for line in text.lines() {
            let t = line.trim();
            if pov.is_none() && t.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("@pov:")) {
                pov = t
                    .get(5..)
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty());
            }
            if synopsis.is_none() {
                if let Some(body) = t.strip_prefix('%') {
                    let body = body.trim_start();
                    if body.to_lowercase().starts_with("synopsis:") {
                        synopsis = body
                            .get("synopsis:".len()..)
                            .map(|v| v.trim().to_string())
                            .filter(|v| !v.is_empty());
                    }
                }
            }
        }
        out.push(aa_ipc::PlanDraftScene {
            chapter: item
                .parent
                .as_deref()
                .and_then(|p| tree.item(p))
                .filter(|p| p.meta.heading.as_deref() == Some("H2"))
                .map(|p| p.name.clone()),
            title: item.name.clone(),
            words: item.meta.word_count.unwrap_or(0),
            row_id: work.nodes.get(&handle).and_then(|n| n.plan_row.clone()),
            rel,
            pov,
            synopsis,
        });
    }
    Ok(out)
}

/// Opening of one scene, in characters, when that scene has no synopsis.
const EXCERPT_PER_SCENE: usize = 600;
/// All excerpts together. A long draft is sampled, not walked scene by scene.
const EXCERPT_TOTAL: usize = 48_000;

/// The draft a Summarize turn hands the model in one block.
#[derive(Debug, Clone, PartialEq)]
pub struct SummarizeContext {
    /// Outline, earlier notes, and excerpts. Data, not instructions.
    pub text: String,
    pub scenes: u32,
    pub with_synopsis: u32,
    pub excerpted: u32,
    /// The step note `propose_plan_patch` writes.
    pub note_rel: Option<String>,
    /// `step.words.max` when the step has one.
    pub word_cap: Option<u64>,
}

fn take_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i >= max_chars {
            break;
        }
        out.push(ch);
    }
    out.trim_end().to_string()
}

/// The draft for one Summarize turn: outline order, synopsis and POV lines,
/// earlier plan notes, then a short opening only for a scene with no synopsis.
/// Scene prose is not included when the scene already has a synopsis.
pub fn summarize_context(
    open: &OpenUniverse,
    book_id: &str,
    step: &str,
) -> Result<SummarizeContext> {
    let outline = draft_outline(open, book_id)?;
    let status = crate::plan::status(open, book_id)?;
    let scenes = outline.len() as u32;
    let with_synopsis = outline.iter().filter(|s| s.synopsis.is_some()).count() as u32;
    let missing = (scenes - with_synopsis) as usize;
    let per = EXCERPT_TOTAL
        .checked_div(missing)
        .map_or(0, |n| n.clamp(1, EXCERPT_PER_SCENE));
    let mut excerpted = 0u32;
    let mut text = String::new();
    text.push_str(&format!(
        "Draft for step {step}. {scenes} scenes, {with_synopsis} with a synopsis, "
    ));
    text.push_str("excerpts follow for scenes with no synopsis.\n\nOutline:\n");
    for scene in &outline {
        let chapter = scene.chapter.as_deref().unwrap_or("—");
        let pov = scene
            .pov
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("(none)");
        let synopsis = scene
            .synopsis
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("(no synopsis)");
        text.push_str(&format!(
            "- {chapter} / {} ({} words) POV: {pov} — {synopsis}",
            scene.title, scene.words
        ));
        if let Some(id) = &scene.row_id {
            text.push_str(&format!(" [row {id}]"));
        }
        text.push('\n');
        if scene.synopsis.is_none() && per > 0 {
            let body = crate::nwd::read_nwd(open, &scene.rel)
                .map(|d| d.text)
                .unwrap_or_default();
            let prose = crate::story::visible_prose(&body);
            let excerpt = take_chars(&prose, per);
            excerpted += 1;
            if excerpt.is_empty() {
                text.push_str("  Excerpt: (no prose)\n");
            } else {
                text.push_str("  Excerpt: ");
                text.push_str(&excerpt.replace('\n', " "));
                text.push('\n');
            }
        }
    }
    let step_at = status.steps.iter().position(|s| s.id == step);
    if let Some(at) = step_at {
        let mut any = false;
        let earlier_steps = status.steps.get(..at).unwrap_or(&[]);
        for earlier in earlier_steps {
            let Some(rel) = &earlier.note_rel else {
                continue;
            };
            let body = crate::nwd::read_nwd(open, rel)
                .map(|d| d.text)
                .unwrap_or_default();
            let prose = crate::plan_text::prose_of(&body);
            if prose.is_empty() {
                continue;
            }
            if !any {
                text.push_str("\nEarlier plan notes:\n");
                any = true;
            }
            text.push_str(&format!("## {} ({})\n", earlier.label, earlier.id));
            text.push_str(&take_chars(&prose, 2_000));
            text.push_str("\n\n");
        }
    }
    // The count line promised "excerpts follow"; rewrite the first line now
    // that the number is known. The rest of the block stays in order.
    let header = format!(
        "Draft for step {step}. {scenes} scenes, {with_synopsis} with a synopsis, {excerpted} excerpted.\n"
    );
    if let Some(rest) = text.split_once("\n\nOutline:\n") {
        text = format!("{header}\nOutline:\n{}", rest.1);
    }
    let note_rel = status
        .steps
        .iter()
        .find(|s| s.id == step)
        .and_then(|s| s.note_rel.clone());
    let word_cap = status.targets.get(&format!("{step}.words.max")).copied();
    Ok(SummarizeContext {
        text,
        scenes,
        with_synopsis,
        excerpted,
        note_rel,
        word_cap,
    })
}

/// How each scene-list row relates to the draft.
pub fn row_links(open: &OpenUniverse, book_id: &str) -> Result<Vec<PlanRowLink>> {
    let (book_id, rel) = note_rel_of(open, book_id, "scenes")?;
    let book = find_scope(&open.universe, &book_id)?;
    let work = work::load(open, &book.id)?;
    let root = open.jail.resolve(&book.path)?;
    let project = NwProject::open_outline(&root)?;
    let tree = &project.tree;
    let rows = crate::plan_text::scene_rows(&crate::nwd::read_nwd(open, &rel)?.text);
    let by_row: HashMap<String, String> = work
        .nodes
        .iter()
        .filter(|(h, _)| tree.item(h).is_some())
        .filter_map(|(h, n)| n.plan_row.clone().map(|r| (r, h.clone())))
        .collect();
    let position: HashMap<String, usize> = outline_order(tree, &book.id)
        .into_iter()
        .enumerate()
        .map(|(i, h)| (h, i))
        .collect();
    let mut out = Vec::new();
    let mut last_pos: Option<usize> = None;
    for row in rows {
        let Some(row_id) = row.row_id else {
            continue;
        };
        let Some(handle) = by_row.get(&row_id).cloned() else {
            out.push(PlanRowLink {
                row_id,
                state: PlanRowState::New,
                handle: None,
                name: None,
                words: None,
            });
            continue;
        };
        let item = tree.item(&handle);
        let state = if in_trash(tree, &handle) {
            PlanRowState::InTrash
        } else {
            let pos = position.get(&handle).copied();
            let differs = matches!((pos, last_pos), (Some(p), Some(l)) if p < l);
            if let Some(p) = pos {
                last_pos = Some(last_pos.map_or(p, |l| l.max(p)));
            }
            if differs {
                PlanRowState::OrderDiffers
            } else {
                PlanRowState::Linked
            }
        };
        out.push(PlanRowLink {
            row_id,
            state,
            name: item.map(|i| i.name.clone()),
            words: item.and_then(|i| i.meta.word_count),
            handle: Some(handle),
        });
    }
    Ok(out)
}

/// Link a row to an existing scene, or unlink it (`None`). A scene carries
/// at most one row. The caller holds `write_mu`.
pub fn link_row(
    open: &mut OpenUniverse,
    book_id: &str,
    row_id: &str,
    handle: Option<&str>,
) -> Result<()> {
    let book = find_scope(&open.universe, book_id)?;
    let mut work = work::load(open, &book.id)?;
    if work.plan.is_none() {
        return Err(Error::InvalidWork("this work has no plan".into()));
    }
    for node in work.nodes.values_mut() {
        if node.plan_row.as_deref() == Some(row_id) {
            node.plan_row = None;
        }
    }
    if let Some(h) = handle {
        let root = open.jail.resolve(&book.path)?;
        let project = NwProject::open_outline(&root)?;
        let item = project
            .tree
            .item(h)
            .ok_or_else(|| Error::InvalidWork(format!("no item {h} in this work")))?;
        if item.class != ItemClass::Novel || item.item_type != ItemType::File {
            return Err(Error::InvalidWork(
                "a row links to a scene in the manuscript".into(),
            ));
        }
        work.nodes.entry(h.to_string()).or_default().plan_row = Some(row_id.to_string());
    }
    work::save(open, &book.id, work)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{close, create};

    #[test]
    fn import_links_rows_reports_states_and_never_changes_scenes() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-draft-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Draft").unwrap();
        let book = crate::book::create_book(&mut open, "Tide", "tide").unwrap();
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
            "### Dawn\n\n@pov: Mara\n%Synopsis: She wakes.\n\nThe tide was out.\n",
            &hash,
            false,
        )
        .unwrap();
        let before = crate::nwd::read_nwd(&open, &rel).unwrap().text;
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
        let rows = crate::plan::scene_list(&open, &book.id).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].pov.as_deref(), Some("Mara"));
        assert_eq!(rows[0].synopsis.as_deref(), Some("She wakes."));
        assert_eq!(crate::nwd::read_nwd(&open, &rel).unwrap().text, before);
        let links = row_links(&open, &book.id).unwrap();
        assert_eq!(links[0].state, PlanRowState::Linked);
        assert_eq!(links[0].handle.as_deref(), Some(scene.handle.as_str()));
        let outline = draft_outline(&open, &book.id).unwrap();
        assert_eq!(outline.len(), 1);
        assert_eq!(outline[0].pov.as_deref(), Some("Mara"));
        assert_eq!(outline[0].synopsis.as_deref(), Some("She wakes."));
        assert!(outline[0].row_id.is_some());
        // Importing again adds nothing.
        assert_eq!(import_outline(&mut open, &book.id).unwrap(), 0);
        // Unlink, then the row is new.
        link_row(&mut open, &book.id, &links[0].row_id, None).unwrap();
        assert_eq!(
            row_links(&open, &book.id).unwrap()[0].state,
            PlanRowState::New
        );
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn summarize_context_uses_a_synopsis_and_excerpts_only_a_scene_without_one() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-sum-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Draft").unwrap();
        let book = crate::book::create_book(&mut open, "Tide", "tide").unwrap();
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
            "### Dawn\n\n@pov: Mara\n%Synopsis: She wakes.\n\nThe tide was out.\n",
            &hash,
            false,
        )
        .unwrap();
        crate::plan::start(
            &mut open,
            &aa_ipc::PlanStart {
                book_id: book.id.clone(),
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        let packed = summarize_context(&open, &book.id, "sentence").unwrap();
        assert_eq!(packed.scenes, 1);
        assert_eq!(packed.with_synopsis, 1);
        assert_eq!(packed.excerpted, 0);
        assert!(packed.text.contains("She wakes."), "{packed:?}");
        assert!(
            !packed.text.contains("The tide was out"),
            "a synopsis stands in for the scene: {packed:?}"
        );
        assert_eq!(packed.word_cap, Some(15));
        let note = packed.note_rel.clone().unwrap();
        assert!(note.ends_with(".nwd"), "{note}");
        assert!(!packed.text.contains("# One sentence"));

        let hash = crate::nwd::read_nwd(&open, &rel).unwrap().hash;
        crate::nwd::write_nwd(
            &mut open,
            &rel,
            "### Dawn\n\nThe tide was out.\n",
            &hash,
            false,
        )
        .unwrap();
        let packed = summarize_context(&open, &book.id, "sentence").unwrap();
        assert_eq!(packed.with_synopsis, 0);
        assert_eq!(packed.excerpted, 1);
        assert!(packed.text.contains("The tide was out."), "{packed:?}");
        assert!(packed.text.contains("1 excerpted"), "{packed:?}");
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
