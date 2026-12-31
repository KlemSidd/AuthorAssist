//! Scenario C: start fresh from a work in progress as a new version
//! (`docs/snowflake-design.md` § Scenario C, SD8, SD9). The new version
//! starts with a copy of the source's manuscript (#548); the source is only
//! read. The new work shares the source's place in story time.

use std::collections::BTreeMap;

use aa_ipc::{
    NodeRole, PlanDraftScene, PlanNewVersion, PlanNewVersionResult, PlanSceneRow, PlanStart,
    WorkForm, WorkPreset,
};

use crate::error::{Error, Result};
use crate::open::{save_doc, OpenUniverse};
use crate::work::{self, find_book};

fn preset_for(form: WorkForm, compiled: bool) -> WorkPreset {
    match form {
        WorkForm::Novel => WorkPreset::Novel,
        WorkForm::Novella => WorkPreset::Novella,
        WorkForm::Novelette => WorkPreset::Novelette,
        WorkForm::ShortStory => WorkPreset::ShortStory,
        WorkForm::Flash => WorkPreset::Flash,
        WorkForm::Serial => WorkPreset::Serial,
        WorkForm::Collection if compiled => WorkPreset::CompiledCollection,
        WorkForm::Collection => WorkPreset::Collection,
        WorkForm::Custom => WorkPreset::Custom,
    }
}

/// A `%Plan.source:` value names a scene in another work: `<bookId>/<handle>`.
pub fn source_ref(book_id: &str, handle: &str) -> String {
    format!("{book_id}/{handle}")
}

/// Create a new version of `source`. Writes nothing in the source. The
/// caller holds `write_mu`.
pub fn new_version(open: &mut OpenUniverse, spec: &PlanNewVersion) -> Result<PlanNewVersionResult> {
    let source = find_book(&open.universe, &spec.source_book_id)?.clone();
    let source_work = work::load(open, &source.id)?;
    if source_work.is_compiled() {
        return Err(Error::InvalidWork(
            "a compiled collection has no draft to start fresh from".into(),
        ));
    }
    let preset = preset_for(source_work.form, false);
    let orders: Vec<(String, u32)> = open
        .universe
        .books
        .iter()
        .map(|b| (b.id.clone(), b.order))
        .collect();
    let series = open.universe.series.clone();
    let book = crate::book::create_work(open, &spec.title, "", preset)?;
    match fill_version(open, spec, &source, &source_work, book.clone()) {
        Ok(result) => Ok(result),
        Err(e) => {
            // No half-built version: drop it and put the other works back.
            let _ = crate::book::delete_book(open, &book.id);
            for b in &mut open.universe.books {
                if let Some((_, order)) = orders.iter().find(|(id, _)| *id == b.id) {
                    b.order = *order;
                }
            }
            open.universe.series = series;
            let _ = save_doc(open.root(), &open.universe);
            Err(e)
        }
    }
}

/// Everything after the new work exists. An error here makes `new_version`
/// remove the work again.
fn fill_version(
    open: &mut OpenUniverse,
    spec: &PlanNewVersion,
    source: &aa_ipc::BookRef,
    source_work: &aa_ipc::WorkMeta,
    book: aa_ipc::BookRef,
) -> Result<PlanNewVersionResult> {
    // Same form and labels as the source; no release data.
    let mut work = work::load(open, &book.id)?;
    work.form = source_work.form;
    work.levels = source_work.levels.clone();
    work.target_words = source_work.target_words;
    work.length_scheme = source_work.length_scheme;
    work::save(open, &book.id, work)?;

    // versionOf, and the new work right after its source on the clock and shelf.
    let source_order = source.order;
    for b in &mut open.universe.books {
        if b.id == book.id {
            b.set_version_of(Some(&source.id));
            b.order = source_order + 1;
        } else if b.order > source_order {
            b.order += 1;
        }
    }
    if let Some(series) = open.universe.series.as_mut() {
        for shelf in series.iter_mut() {
            shelf.book_ids.retain(|id| *id != book.id);
            if let Some(i) = shelf.book_ids.iter().position(|id| *id == source.id) {
                shelf.book_ids.insert(i + 1, book.id.clone());
            }
        }
    }
    open.universe.updated_at = Some(crate::open::now_rfc3339());
    save_doc(open.root(), &open.universe)?;

    // The manuscript: the source's Novel root, copied with new handles.
    let manuscript = crate::plan_copy::copy_manuscript(open, source, &book, &spec.title)?;

    // The source's character fields live under its pack's key.
    let field_key = crate::plan_pack::pack_of(source_work).field_key;
    let source_cast = source_work
        .plan
        .as_ref()
        .and_then(|p| p.steps.get("characters"))
        .map(|s| s.compendium_ids.clone())
        .unwrap_or_default();
    let (status, created) = crate::plan::start(
        open,
        &PlanStart {
            book_id: book.id.clone(),
            // A new version plans with the source's method.
            method: source_work.plan.as_ref().map(|p| p.method.clone()),
            steps: None,
            compendium_ids: if spec.cast {
                source_cast.clone()
            } else {
                Vec::new()
            },
            from_outline: false,
            ..PlanStart::default()
        },
        false,
    )?;

    // The cast's fields for the source, copied to the new work.
    if spec.cast {
        for id in &source_cast {
            let Ok(read) = crate::compendium::read(open, id) else {
                continue;
            };
            let mut entry = read.entry.clone();
            let mut fields = entry.fields.clone().unwrap_or_default();
            let Some(sf) = fields.get_mut(field_key).and_then(|v| v.as_object_mut()) else {
                continue;
            };
            let Some(block) = sf.get(&source.id).cloned() else {
                continue;
            };
            sf.insert(book.id.clone(), block);
            entry.fields = Some(fields);
            crate::compendium::write_fields(open, entry, &read.entry_hash)?;
        }
    }

    let note_of = |w: &aa_ipc::WorkMeta, step: &str| {
        w.nodes
            .iter()
            .find(|(_, n)| n.role == Some(NodeRole::Plan) && n.plan_step.as_deref() == Some(step))
            .map(|(h, _)| h.clone())
    };
    let new_work = work::load(open, &book.id)?;
    let new_base = book.path.trim_end_matches('/').to_string();
    let src_base = source.path.trim_end_matches('/').to_string();

    let mut copied_notes = Vec::new();
    if spec.plan && source_work.plan.is_some() {
        for step in status.steps.iter().filter(|s| s.note_rel.is_some()) {
            let (Some(src), Some(dst)) =
                (note_of(source_work, &step.id), note_of(&new_work, &step.id))
            else {
                continue;
            };
            let src_rel = format!("{src_base}/content/{src}.nwd");
            let text = crate::nwd::read_nwd(open, &src_rel)?.text;
            let rel = format!("{new_base}/content/{dst}.nwd");
            let hash = crate::nwd::read_nwd(open, &rel)?.hash;
            crate::nwd::write_nwd(open, &rel, &text, &hash, false)?;
            copied_notes.push((src_rel, rel));
        }
    }

    if spec.scene_list {
        if let Some(dst) = note_of(&new_work, "scenes") {
            let rows: Vec<PlanSceneRow> = crate::plan_draft::draft_outline(open, &source.id)?
                .into_iter()
                .map(|scene| {
                    let handle = scene
                        .rel
                        .rsplit('/')
                        .next()
                        .and_then(|f| f.strip_suffix(".nwd"))
                        .unwrap_or("")
                        .to_string();
                    let mut plan = BTreeMap::new();
                    plan.insert("source".to_string(), source_ref(&source.id, &handle));
                    plan.insert("carry".to_string(), "reference".to_string());
                    PlanSceneRow {
                        row_id: None,
                        chapter: scene.chapter,
                        title: scene.title,
                        pov: scene.pov,
                        synopsis: scene.synopsis,
                        plan,
                        notes: Vec::new(),
                    }
                })
                .collect();
            let _ = dst;
            crate::plan::set_scene_rows(open, &book.id, &rows)?;
            link_rows_to_copies(open, &book.id, &source.id, &manuscript.handles)?;
        }
    }

    let book = find_book(&open.universe, &book.id)?.clone();
    Ok(PlanNewVersionResult {
        status: crate::plan::status(open, &book.id)?,
        book,
        created,
        copied_notes,
        copied_docs: manuscript.docs,
    })
}

/// Each scene-list row whose source scene was copied is linked to that copy,
/// as Build outline links a row it built, so Build outline does not build it
/// again. `%Plan.source` still names the source scene.
fn link_rows_to_copies(
    open: &mut OpenUniverse,
    book_id: &str,
    source_id: &str,
    handles: &std::collections::HashMap<String, String>,
) -> Result<()> {
    if handles.is_empty() {
        return Ok(());
    }
    let rows = crate::plan::scene_list(open, book_id)?;
    let mut work = work::load(open, book_id)?;
    let prefix = format!("{source_id}/");
    for row in rows {
        let (Some(row_id), Some(src)) = (row.row_id, row.plan.get("source")) else {
            continue;
        };
        let Some(new) = src.strip_prefix(&prefix).and_then(|old| handles.get(old)) else {
            continue;
        };
        work.nodes.entry(new.clone()).or_default().plan_row = Some(row_id);
    }
    work::save(open, book_id, work)?;
    Ok(())
}

/// Put a work at a place in story order and on a shelf (scenario B). Other
/// works keep their relative order. The caller holds `write_mu`.
pub fn place_work(open: &mut OpenUniverse, book_id: &str, place: &aa_ipc::WorkPlace) -> Result<()> {
    let book = find_book(&open.universe, book_id)?.clone();
    let anchor = |id: &Option<String>| -> Result<Option<aa_ipc::BookRef>> {
        id.as_deref()
            .filter(|s| !s.is_empty())
            .map(|id| find_book(&open.universe, id).cloned())
            .transpose()
    };
    let after = anchor(&place.after)?;
    let before = anchor(&place.before)?;
    // Story order: renumber 1..n with the work at its new place.
    let mut ids: Vec<String> = {
        let mut books: Vec<&aa_ipc::BookRef> = open
            .universe
            .books
            .iter()
            .filter(|b| b.id != book.id)
            .collect();
        books.sort_by_key(|b| b.order);
        books.into_iter().map(|b| b.id.clone()).collect()
    };
    let at = match (&after, &before) {
        (Some(a), _) => ids
            .iter()
            .position(|id| *id == a.id)
            .map(|i| i + 1)
            .unwrap_or(ids.len()),
        (None, Some(b)) => ids.iter().position(|id| *id == b.id).unwrap_or(ids.len()),
        _ => ids.len(),
    };
    ids.insert(at, book.id.clone());
    for b in &mut open.universe.books {
        if let Some(i) = ids.iter().position(|id| *id == b.id) {
            b.order = i as u32 + 1;
        }
    }
    if let Some(series_id) = place.series_id.as_deref().filter(|s| !s.is_empty()) {
        let series = open.universe.series.get_or_insert_with(Vec::new);
        if !series.iter().any(|s| s.id == series_id) {
            return Err(Error::InvalidWork(format!("unknown series {series_id}")));
        }
        for shelf in series.iter_mut() {
            shelf.book_ids.retain(|id| *id != book.id);
        }
        if let Some(shelf) = series.iter_mut().find(|s| s.id == series_id) {
            let pos = match (&after, &before) {
                (Some(a), _) => shelf
                    .book_ids
                    .iter()
                    .position(|id| *id == a.id)
                    .map(|i| i + 1),
                (None, Some(b)) => shelf.book_ids.iter().position(|id| *id == b.id),
                _ => None,
            }
            .unwrap_or(shelf.book_ids.len());
            shelf.book_ids.insert(pos, book.id.clone());
        }
    }
    open.universe.updated_at = Some(crate::open::now_rfc3339());
    save_doc(open.root(), &open.universe)?;
    crate::index::rebuild_all_indexes(open);
    Ok(())
}

/// The source's scenes that no scene-list row of this version reuses.
pub fn left_behind(open: &OpenUniverse, book_id: &str) -> Result<Vec<PlanDraftScene>> {
    let book = find_book(&open.universe, book_id)?.clone();
    let Some(src) = book.version_of() else {
        return Ok(Vec::new());
    };
    let rows = crate::plan::scene_list(open, &book.id)?;
    let used: Vec<String> = rows
        .iter()
        .filter_map(|r| r.plan.get("source").cloned())
        .collect();
    let src_id = find_book(&open.universe, src)?.id.clone();
    Ok(crate::plan_draft::draft_outline(open, &src_id)?
        .into_iter()
        .filter(|s| {
            let handle = s
                .rel
                .rsplit('/')
                .next()
                .and_then(|f| f.strip_suffix(".nwd"))
                .unwrap_or("");
            !used.contains(&source_ref(&src_id, handle))
        })
        .collect())
}

/// The source scene a row reuses, as `(rel, body below its heading)`.
pub fn carried_text(open: &OpenUniverse, source: &str) -> Option<(String, String)> {
    let (book_id, handle) = source.split_once('/')?;
    let book = find_book(&open.universe, book_id).ok()?;
    let rel = format!("{}/content/{handle}.nwd", book.path.trim_end_matches('/'));
    let text = crate::nwd::read_nwd(open, &rel).ok()?.text;
    // Skip the scene's own heading and its POV / synopsis lines.
    let mut body = String::new();
    let mut past_head = false;
    for line in text.lines() {
        let t = line.trim_start();
        if !past_head {
            if t.starts_with('#') || t.starts_with('@') || t.starts_with('%') || t.is_empty() {
                continue;
            }
            past_head = true;
        }
        body.push_str(line);
        body.push('\n');
    }
    let body = body.trim_end().to_string();
    (!body.is_empty()).then_some((rel, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{close, create};

    fn snapshot(root: &std::path::Path) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .to_string();
                if rel.ends_with("nwProject.lock") || rel.contains(".authorassist") {
                    continue;
                }
                if entry.file_type().unwrap().is_dir() {
                    stack.push(path);
                } else {
                    out.insert(rel, std::fs::read(&path).unwrap());
                }
            }
        }
        out
    }

    #[test]
    fn a_new_version_reads_the_source_only_and_shares_its_place_in_story_time() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-version-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Fresh").unwrap();
        let source = crate::book::create_book(&mut open, "Tide", "tide").unwrap();
        let next = crate::book::create_book(&mut open, "Salt", "salt").unwrap();
        let scene = crate::items::tree(&open, &source.id)
            .unwrap()
            .into_iter()
            .find(|i| i.class == "NOVEL" && i.heading.as_deref() == Some("H3"))
            .unwrap();
        let rel = scene.rel.clone().unwrap();
        let hash = crate::nwd::read_nwd(&open, &rel).unwrap().hash;
        crate::nwd::write_nwd(
            &mut open,
            &rel,
            "### Dawn\n\n@pov: Mara\n\nThe tide was out.\n",
            &hash,
            false,
        )
        .unwrap();
        // A fact that becomes true in the source.
        let mara = crate::compendium::create(&mut open, "character", "Mara").unwrap();
        let mut entry = mara.entry.clone();
        entry.progressions.push(aa_ipc::Progression {
            id: "prg_1".into(),
            field: "title".into(),
            value: serde_json::json!("Captain"),
            applies_from: aa_ipc::StoryTime {
                book_id: source.id.clone(),
                book_order: None,
                scene_handle: None,
                scene_order: None,
                heading_path: None,
            },
            applies_until: None,
            note: None,
            updated_at: None,
        });
        crate::compendium::write_fields(&mut open, entry, &mara.entry_hash).unwrap();
        let source_dir = open.jail.resolve(&source.path).unwrap();
        let before = snapshot(&source_dir);

        let result = new_version(
            &mut open,
            &PlanNewVersion {
                source_book_id: source.id.clone(),
                title: "Tide (second draft)".into(),
                cast: true,
                plan: false,
                scene_list: true,
            },
        )
        .unwrap();
        let version = result.book.clone();
        assert_eq!(version.version_of(), Some(source.id.as_str()));
        assert_eq!(snapshot(&source_dir), before, "the source is only read");
        let orders: Vec<(String, u32)> = open
            .universe
            .books
            .iter()
            .map(|b| (b.id.clone(), b.order))
            .collect();
        let order = |id: &str| orders.iter().find(|(b, _)| b == id).unwrap().1;
        assert_eq!(order(&version.id), order(&source.id) + 1);
        assert!(order(&next.id) > order(&version.id));
        assert_eq!(
            result.status.version_of.as_ref().unwrap().book_id,
            source.id
        );

        // The manuscript is copied: same headings, order, and text, new handles.
        let src_tree = crate::items::tree(&open, &source.id).unwrap();
        let new_tree = crate::items::tree(&open, &version.id).unwrap();
        let novel = |tree: &[aa_ipc::ItemDto]| -> Vec<(String, Option<String>)> {
            tree.iter()
                .filter(|i| i.class == "NOVEL" && i.item_type == "FILE")
                .map(|i| (i.name.clone(), i.heading.clone()))
                .collect()
        };
        let (src_docs, new_docs) = (novel(&src_tree), novel(&new_tree));
        assert_eq!(src_docs.len(), new_docs.len());
        assert_eq!(src_docs[1..], new_docs[1..], "same order and headings");
        assert_eq!(
            new_docs[0].0, "Tide (second draft)",
            "the title page has the new title"
        );
        let copy = new_tree
            .iter()
            .find(|i| i.class == "NOVEL" && i.heading.as_deref() == Some("H3"))
            .unwrap();
        assert_ne!(copy.handle, scene.handle);
        let copied = crate::nwd::read_nwd(&open, copy.rel.as_deref().unwrap())
            .unwrap()
            .text;
        assert!(copied.contains("The tide was out."), "{copied}");
        let title = new_tree
            .iter()
            .find(|i| i.class == "NOVEL" && i.heading.as_deref() == Some("H1"))
            .unwrap();
        let title_text = crate::nwd::read_nwd(&open, title.rel.as_deref().unwrap())
            .unwrap()
            .text;
        assert!(title_text.contains("Tide (second draft)"), "{title_text}");
        assert_eq!(result.copied_docs.len(), src_docs.len());
        assert!(result
            .copied_docs
            .iter()
            .any(|d| d.source_rel == rel && d.copied == d.text));

        let rows = crate::plan::scene_list(&open, &version.id).unwrap();
        assert_eq!(rows.len(), 1);
        // The row is linked to the copied scene, as a built row is.
        let work = crate::work::load(&open, &version.id).unwrap();
        assert_eq!(
            work.nodes
                .get(&copy.handle)
                .and_then(|n| n.plan_row.clone()),
            rows[0].row_id
        );
        assert_eq!(
            rows[0].plan.get("source").unwrap(),
            &source_ref(&source.id, &scene.handle)
        );
        assert_eq!(left_behind(&open, &version.id).unwrap().len(), 0);

        // The source's progression is not visible from the version.
        let at_version = aa_ipc::StoryTime {
            book_id: version.id.clone(),
            book_order: None,
            scene_handle: None,
            scene_order: None,
            heading_path: None,
        };
        let read = crate::compendium::read(&open, &mara.entry.id).unwrap();
        let clock = crate::index::StoryClock::default();
        let fields =
            crate::compendium::resolve_fields(&read.entry, &open.universe, &clock, &at_version);
        assert!(fields.get("title").is_none(), "{fields:?}");
        let at_next = aa_ipc::StoryTime {
            book_id: next.id.clone(),
            ..at_version.clone()
        };
        let fields =
            crate::compendium::resolve_fields(&read.entry, &open.universe, &clock, &at_next);
        assert_eq!(fields.get("title"), Some(&serde_json::json!("Captain")));

        // Build outline does not build a copied row again.
        let built = crate::plan_build::build(&mut open, &version.id, None, false).unwrap();
        assert!(built.scenes.is_empty());

        // Copy text: a new row reusing the source scene copies its prose.
        let mut rows = rows;
        let mut again = rows[0].clone();
        again.row_id = None;
        again.title = "Dawn again".into();
        again.plan.insert("carry".into(), "text".into());
        rows.push(again);
        crate::plan::set_scene_rows(&mut open, &version.id, &rows).unwrap();
        let built = crate::plan_build::build(&mut open, &version.id, None, false).unwrap();
        assert_eq!(built.scenes.len(), 1);
        let text = crate::nwd::read_nwd(&open, &built.scenes[0].rel)
            .unwrap()
            .text;
        assert!(text.contains("The tide was out."), "{text}");
        assert_eq!(built.scenes[0].carried_from.as_deref(), Some(rel.as_str()));
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    fn fresh_universe(tag: &str) -> (std::path::PathBuf, OpenUniverse) {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-version-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let open = create(&dir, "Fresh").unwrap();
        (dir, open)
    }

    fn spec(source: &str, title: &str) -> PlanNewVersion {
        PlanNewVersion {
            source_book_id: source.into(),
            title: title.into(),
            cast: false,
            plan: false,
            scene_list: false,
        }
    }

    #[test]
    fn an_excluded_scene_stays_excluded_in_the_copy() {
        let (dir, mut open) = fresh_universe("inactive");
        let source = crate::book::create_book(&mut open, "Tide", "tide").unwrap();
        let scene = crate::items::tree(&open, &source.id)
            .unwrap()
            .into_iter()
            .find(|i| i.class == "NOVEL" && i.heading.as_deref() == Some("H3"))
            .unwrap();
        {
            let root = open.jail.resolve(&source.path).unwrap();
            let mut project = nw_format::NwProject::open_outline(&root).unwrap();
            project
                .set_item_marks(&scene.handle, Some(false), None)
                .unwrap();
        }
        let result = new_version(&mut open, &spec(&source.id, "Tide again")).unwrap();
        let root = open.jail.resolve(&result.book.path).unwrap();
        let project = nw_format::NwProject::open_outline(&root).unwrap();
        let copy = project
            .tree
            .items
            .iter()
            .find(|i| {
                i.meta.heading.as_deref() == Some("H3") && i.class == nw_format::ItemClass::Novel
            })
            .unwrap();
        assert_eq!(copy.active, Some(false));
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_copy_leaves_no_half_built_version() {
        let (dir, mut open) = fresh_universe("rollback");
        let source = crate::book::create_book(&mut open, "Tide", "tide").unwrap();
        let next = crate::book::create_book(&mut open, "Salt", "salt").unwrap();
        let scene = crate::items::tree(&open, &source.id)
            .unwrap()
            .into_iter()
            .find(|i| i.class == "NOVEL" && i.heading.as_deref() == Some("H3"))
            .unwrap();
        // A document the outline lists but the disk lacks: the copy fails.
        std::fs::remove_file(open.jail.resolve(scene.rel.as_deref().unwrap()).unwrap()).unwrap();
        let before: Vec<(String, u32)> = open
            .universe
            .books
            .iter()
            .map(|b| (b.id.clone(), b.order))
            .collect();
        assert!(new_version(&mut open, &spec(&source.id, "Tide again")).is_err());
        let after: Vec<(String, u32)> = open
            .universe
            .books
            .iter()
            .map(|b| (b.id.clone(), b.order))
            .collect();
        assert_eq!(after, before);
        assert!(!open.root().join("books/tide-again").exists());
        let saved = crate::open::load_doc(open.root()).unwrap();
        assert_eq!(saved.books.len(), 2);
        assert!(saved.books.iter().any(|b| b.id == next.id));
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_source_with_no_novel_documents_gets_the_seeded_book() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-version-empty-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Fresh").unwrap();
        let source = crate::book::create_book(&mut open, "Tide", "tide").unwrap();
        {
            let root = open.jail.resolve(&source.path).unwrap();
            let mut project = nw_format::NwProject::open(&root).unwrap();
            let novel: Vec<String> = project
                .tree
                .items
                .iter()
                .filter(|i| {
                    i.class == nw_format::ItemClass::Novel
                        && i.item_type != nw_format::ItemType::Root
                        && project
                            .tree
                            .item(i.parent.as_deref().unwrap_or(""))
                            .is_some_and(|p| p.item_type == nw_format::ItemType::Root)
                })
                .map(|i| i.handle.clone())
                .collect();
            for h in novel {
                project.purge_subtree(&h).unwrap();
            }
        }
        let result = new_version(
            &mut open,
            &PlanNewVersion {
                source_book_id: source.id.clone(),
                title: "Tide again".into(),
                cast: false,
                plan: false,
                scene_list: false,
            },
        )
        .unwrap();
        assert!(result.copied_docs.is_empty());
        let tree = crate::items::tree(&open, &result.book.id).unwrap();
        let headings: Vec<_> = tree
            .iter()
            .filter(|i| i.class == "NOVEL" && i.item_type == "FILE")
            .filter_map(|i| i.heading.clone())
            .collect();
        assert_eq!(
            headings,
            vec!["H1", "H2", "H3"],
            "the seeded title page, chapter, scene"
        );
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn place_work_puts_a_tie_in_between_two_books_on_their_shelf() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-place-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Series").unwrap();
        let one = crate::book::create_book(&mut open, "One", "one").unwrap();
        let two = crate::book::create_book(&mut open, "Two", "two").unwrap();
        open.universe.series = Some(vec![aa_ipc::SeriesRef {
            id: "cycle".into(),
            name: "The Cycle".into(),
            book_ids: vec![one.id.clone(), two.id.clone()],
            extra: Default::default(),
        }]);
        save_doc(open.root(), &open.universe).unwrap();
        let tie = crate::book::create_work(&mut open, "Tie-in", "tie-in", WorkPreset::ShortStory)
            .unwrap();
        place_work(
            &mut open,
            &tie.id,
            &aa_ipc::WorkPlace {
                series_id: Some("cycle".into()),
                after: Some(one.id.clone()),
                before: None,
            },
        )
        .unwrap();
        let order = |id: &str| {
            open.universe
                .books
                .iter()
                .find(|b| b.id == id)
                .unwrap()
                .order
        };
        assert!(order(&one.id) < order(&tie.id) && order(&tie.id) < order(&two.id));
        let shelf = &open.universe.series.as_ref().unwrap()[0];
        assert_eq!(
            shelf.book_ids,
            vec![one.id.clone(), tie.id.clone(), two.id.clone()]
        );
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
