//! Undo for agent Planning actions applied at Act (docs/snowflake-design.md
//! § Agent permissions). The desktop takes a snapshot of the work before and
//! after an action; Undo puts back only what that action changed, and only
//! while nothing has changed it since. Otherwise it refuses and says why, so
//! the writer's later work is never overwritten.

use std::collections::{BTreeMap, BTreeSet};

use aa_ipc::{ItemDto, NodeRole};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::nwd::content_hash;
use crate::open::OpenUniverse;
use crate::work::{self, find_book};

/// One work's undo-relevant state.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanSnapshot {
    pub book_id: String,
    /// Raw `work.json`, `None` when absent.
    pub work: Option<String>,
    /// Live outline items (not in Trash): handle to (rel, hash). Folders
    /// have no rel and an empty hash.
    pub items: BTreeMap<String, (Option<String>, String)>,
    /// Parent and order of each live item, so Undo can put a trashed item back.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub places: BTreeMap<String, (Option<String>, i32)>,
    /// Plan-role note bodies by rel.
    pub notes: BTreeMap<String, String>,
    /// Live document bodies by rel, so Undo can restore manuscript text.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub docs: BTreeMap<String, String>,
    /// Book ids in the universe.
    pub books: BTreeSet<String>,
    /// Works that did not exist before: book id to doc rel and hash. Filled
    /// by [`snapshot_after`].
    pub new_books: BTreeMap<String, BTreeMap<String, String>>,
}

/// A note Undo rewrote, for attribution: `(rel, text it had, text now)`.
pub type Restored = (String, String, String);

pub(crate) fn trashed(items: &[ItemDto]) -> BTreeSet<String> {
    let by: BTreeMap<&str, &ItemDto> = items.iter().map(|i| (i.handle.as_str(), i)).collect();
    let mut out = BTreeSet::new();
    for item in items {
        let mut cur = Some(item);
        while let Some(i) = cur {
            if i.class == "TRASH" {
                out.insert(item.handle.clone());
                break;
            }
            cur = i.parent.as_deref().and_then(|p| by.get(p).copied());
        }
    }
    out
}

fn text_of(open: &OpenUniverse, rel: &str) -> Option<String> {
    crate::nwd::read_nwd(open, rel).ok().map(|d| d.text)
}

fn doc_hashes(open: &OpenUniverse, book_id: &str) -> BTreeMap<String, String> {
    crate::nwd::list_docs(open, book_id)
        .unwrap_or_default()
        .into_iter()
        .map(|d| {
            let hash = text_of(open, &d.rel)
                .map(|t| content_hash(&t))
                .unwrap_or_default();
            (d.rel, hash)
        })
        .collect()
}

/// The work's state now.
pub fn snapshot(open: &OpenUniverse, book_id: &str) -> Result<PlanSnapshot> {
    let book = find_book(&open.universe, book_id)?.clone();
    let root = open.jail.resolve(&book.path)?;
    let tree = crate::items::tree(open, &book.id)?;
    let gone = trashed(&tree);
    let live: Vec<_> = tree.iter().filter(|i| !gone.contains(&i.handle)).collect();
    let items = live
        .iter()
        .map(|i| {
            let hash = i
                .rel
                .as_deref()
                .and_then(|r| text_of(open, r))
                .map(|t| content_hash(&t))
                .unwrap_or_default();
            (i.handle.clone(), (i.rel.clone(), hash))
        })
        .collect();
    let places = live
        .iter()
        .map(|i| (i.handle.clone(), (i.parent.clone(), i.order)))
        .collect();
    // Every scope's notes: a season's plan notes are in the same work.
    let stored = work::load_raw(open, &book.id)?;
    let notes = stored
        .iter()
        .flat_map(|w| w.nodes.iter())
        .filter(|(_, n)| n.role == Some(NodeRole::Plan))
        .filter_map(|(h, _)| {
            let rel = format!("{}/content/{h}.nwd", book.path.trim_end_matches('/'));
            text_of(open, &rel).map(|t| (rel, t))
        })
        .collect();
    let docs = live
        .iter()
        .filter_map(|i| {
            i.rel
                .as_deref()
                .and_then(|rel| text_of(open, rel).map(|t| (rel.to_string(), t)))
        })
        .collect();
    Ok(PlanSnapshot {
        book_id: book.id.clone(),
        work: work::raw_at(&root)?,
        items,
        places,
        notes,
        docs,
        books: open.universe.books.iter().map(|b| b.id.clone()).collect(),
        new_books: BTreeMap::new(),
    })
}

/// The work's state after an action, with the docs of any work it created.
pub fn snapshot_after(open: &OpenUniverse, before: &PlanSnapshot) -> Result<PlanSnapshot> {
    let mut after = snapshot(open, &before.book_id)?;
    for id in after.books.difference(&before.books) {
        after.new_books.insert(id.clone(), doc_hashes(open, id));
    }
    Ok(after)
}

/// Whether an action changed anything Undo would put back.
pub fn changed(before: &PlanSnapshot, after: &PlanSnapshot) -> bool {
    before.work != after.work
        || before.notes != after.notes
        || before.docs != after.docs
        || before.items != after.items
        || !after.new_books.is_empty()
}

fn conflict(what: String) -> Error {
    Error::UndoConflict(format!(
        "Undo would overwrite a later change: {what}. Undo the later change first, or edit it by hand."
    ))
}

/// Put back what one action changed. Refuses, changing nothing, when any
/// of it was changed since.
pub fn undo(
    open: &mut OpenUniverse,
    before: &PlanSnapshot,
    after: &PlanSnapshot,
) -> Result<Vec<Restored>> {
    let book = find_book(&open.universe, &before.book_id)?.clone();
    let root = open.jail.resolve(&book.path)?;
    let now = snapshot(open, &book.id)?;

    // Every check first, so a refusal changes nothing.
    for (id, docs) in &after.new_books {
        if open.universe.books.iter().any(|b| &b.id == id) && &doc_hashes(open, id) != docs {
            return Err(conflict(format!("the new work {id} has been written in")));
        }
    }
    let created: Vec<&String> = after
        .items
        .keys()
        .filter(|h| !before.items.contains_key(*h))
        .collect();
    let trashed_handles: Vec<&String> = before
        .items
        .keys()
        .filter(|h| !after.items.contains_key(*h))
        .collect();
    let tree_now = crate::items::tree(open, &book.id)?;
    let gone_now = trashed(&tree_now);
    for h in &trashed_handles {
        if !before.places.contains_key(*h) {
            return Err(conflict(format!(
                "{h} was moved to Trash and its place was not recorded"
            )));
        }
        let Some(item) = tree_now.iter().find(|i| i.handle == **h) else {
            return Err(conflict(format!("{h} is gone")));
        };
        if !gone_now.contains(*h) {
            continue;
        }
        if let (Some((_, then)), Some(rel)) = (before.items.get(*h), item.rel.as_deref()) {
            let now_hash = text_of(open, rel)
                .map(|t| content_hash(&t))
                .unwrap_or_default();
            if then != &now_hash {
                return Err(conflict(format!("{rel} was edited")));
            }
        }
    }
    for h in &created {
        if let (Some(then), Some(cur)) = (after.items.get(*h), now.items.get(*h)) {
            if then.1 != cur.1 {
                return Err(conflict(format!(
                    "{} was edited",
                    then.0.clone().unwrap_or_else(|| (*h).clone())
                )));
            }
        }
        if let (Some(then), Some(cur)) = (after.places.get(*h), now.places.get(*h)) {
            if then != cur {
                return Err(conflict(format!("{h} was moved")));
            }
        }
    }
    let created_now: BTreeSet<&str> = created.iter().map(|h| h.as_str()).collect();
    for item in &tree_now {
        if gone_now.contains(&item.handle) {
            continue;
        }
        let Some(parent) = item.parent.as_deref() else {
            continue;
        };
        if created_now.contains(parent) && !created_now.contains(item.handle.as_str()) {
            return Err(conflict(format!("{} holds {}", parent, item.name)));
        }
    }
    let mut restore = Vec::new();
    for (rel, text) in &after.notes {
        let Some(old) = before.notes.get(rel) else {
            continue;
        };
        if old == text {
            continue;
        }
        match now.notes.get(rel) {
            Some(cur) if cur == text => restore.push((rel.clone(), old.clone(), text.clone())),
            Some(_) => return Err(conflict(format!("{rel} was edited"))),
            None => {}
        }
    }
    for (rel, text) in &after.docs {
        let Some(old) = before.docs.get(rel) else {
            continue;
        };
        if old == text {
            continue;
        }
        match now.docs.get(rel) {
            Some(cur) if cur == text => {
                if !restore.iter().any(|(seen, _, _)| seen == rel) {
                    restore.push((rel.clone(), old.clone(), text.clone()));
                }
            }
            Some(_) => return Err(conflict(format!("{rel} was edited"))),
            None => {}
        }
    }
    if before.docs.is_empty() && after.docs.is_empty() {
        for (h, (rel, after_hash)) in &after.items {
            let Some((_, before_hash)) = before.items.get(h) else {
                continue;
            };
            if before_hash != after_hash {
                return Err(conflict(format!(
                    "{} changed and its earlier text was not recorded",
                    rel.clone().unwrap_or_else(|| h.clone())
                )));
            }
        }
    }
    let parse = |t: &Option<String>| -> Result<Option<aa_ipc::WorkMeta>> {
        t.as_deref().map(work::parse).transpose()
    };
    let (w_before, w_after, w_now) = (parse(&before.work)?, parse(&after.work)?, parse(&now.work)?);
    // The work's own plan and every group plan.
    let plan_of = |w: &Option<aa_ipc::WorkMeta>| {
        w.as_ref()
            .map(|w| (w.plan.clone(), w.extra.get("plans").cloned()))
    };
    if now.work != after.work && plan_of(&w_now) != plan_of(&w_after) {
        return Err(conflict("the plan changed".into()));
    }

    // Apply.
    for h in &trashed_handles {
        if !gone_now.contains(*h) {
            continue;
        }
        let Some((parent, order)) = before.places.get(*h) else {
            return Err(conflict(format!("{h} has no recorded place")));
        };
        let parent = parent.as_deref().unwrap_or("");
        crate::items::move_item(open, &book.id, h, parent, *order, false)?;
    }
    for id in after.new_books.keys() {
        if open.universe.books.iter().any(|b| &b.id == id) {
            crate::book::delete_book(open, id)?;
        }
    }
    let created_set: BTreeSet<&String> = created.iter().copied().collect();
    let tree = crate::items::tree(open, &book.id)?;
    let parents: BTreeMap<&str, Option<&str>> = tree
        .iter()
        .map(|i| (i.handle.as_str(), i.parent.as_deref()))
        .collect();
    for h in &created {
        let top = parents
            .get(h.as_str())
            .copied()
            .flatten()
            .is_none_or(|p| !created_set.contains(&p.to_string()));
        if top && now.items.contains_key(*h) {
            crate::items::delete_item(open, &book.id, h, false)?;
        }
    }
    for (rel, old, _) in &restore {
        let hash = crate::nwd::read_nwd(open, rel)?.hash;
        crate::nwd::write_nwd(open, rel, old, &hash, false)?;
    }
    if now.work == after.work {
        work::restore_at(&root, before.work.as_deref())?;
    } else if let Some(mut cur) = w_now {
        let (plan, groups) = plan_of(&w_before).unwrap_or_default();
        cur.plan = plan;
        match groups {
            Some(g) => {
                cur.extra.insert("plans".into(), g);
            }
            None => {
                cur.extra.remove("plans");
            }
        }
        let empty = BTreeMap::new();
        let nodes_after = w_after.as_ref().map_or(&empty, |w| &w.nodes);
        let nodes_before = w_before.as_ref().map_or(&empty, |w| &w.nodes);
        let keys: BTreeSet<String> = nodes_after
            .keys()
            .chain(nodes_before.keys())
            .cloned()
            .collect();
        for k in keys {
            if cur.nodes.get(&k) == nodes_after.get(&k) {
                match nodes_before.get(&k) {
                    Some(n) => {
                        cur.nodes.insert(k, n.clone());
                    }
                    None => {
                        cur.nodes.remove(&k);
                    }
                }
            }
        }
        work::write_unchecked(open, &book, &cur)?;
    }
    let _ = crate::index::rebuild_book_index(open, &book.id);
    Ok(restore)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use super::*;
    use crate::book::create_book;
    use crate::open::{close, create};
    use aa_ipc::{PlanSceneRow, PlanStart, PlanStateChange, PlanStepState};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-undo-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn planned() -> (OpenUniverse, String, PathBuf) {
        let dir = tmp();
        let mut open = create(&dir, "Undo test").unwrap();
        let book = create_book(&mut open, "Wake", "wake").unwrap();
        crate::plan::start(
            &mut open,
            &PlanStart {
                book_id: book.id.clone(),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        (open, book.id, dir)
    }

    fn note(open: &OpenUniverse, book: &str, step: &str) -> String {
        crate::plan::status(open, book)
            .unwrap()
            .steps
            .into_iter()
            .find(|s| s.id == step)
            .and_then(|s| s.note_rel)
            .unwrap()
    }

    fn write(open: &mut OpenUniverse, rel: &str, text: &str) {
        let hash = crate::nwd::read_nwd(open, rel).unwrap().hash;
        crate::nwd::write_nwd(open, rel, text, &hash, false).unwrap();
    }

    #[test]
    fn a_state_change_undoes_to_the_same_work_json() {
        let (mut open, book, dir) = planned();
        let before = snapshot(&open, &book).unwrap();
        crate::plan_apply::state_change(
            &mut open,
            &book,
            &PlanStateChange::SetStep {
                step: "paragraph".into(),
                state: PlanStepState::Skipped,
            },
        )
        .unwrap();
        let after = snapshot_after(&open, &before).unwrap();
        assert!(changed(&before, &after));
        undo(&mut open, &before, &after).unwrap();
        assert_eq!(snapshot(&open, &book).unwrap().work, before.work);
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_plan_patch_undoes_unless_the_note_changed_since() {
        let (mut open, book, dir) = planned();
        let rel = note(&open, &book, "sentence");
        let original = crate::nwd::read_nwd(&open, &rel).unwrap().text;
        let before = snapshot(&open, &book).unwrap();
        write(
            &mut open,
            &rel,
            &format!("{original}A pilot finds a drowned city.\n"),
        );
        let after = snapshot_after(&open, &before).unwrap();

        // The writer edits the note after the agent did: Undo refuses and
        // changes nothing.
        let edited = format!("{original}A pilot finds a drowned city. Mine now.\n");
        write(&mut open, &rel, &edited);
        assert!(undo(&mut open, &before, &after).is_err());
        assert_eq!(crate::nwd::read_nwd(&open, &rel).unwrap().text, edited);

        // Back to what the agent wrote: Undo restores the original.
        write(
            &mut open,
            &rel,
            &format!("{original}A pilot finds a drowned city.\n"),
        );
        let restored = undo(&mut open, &before, &after).unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(crate::nwd::read_nwd(&open, &rel).unwrap().text, original);
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn build_outline_undoes_by_trashing_what_it_added() {
        let (mut open, book, dir) = planned();
        let row = |t: &str| PlanSceneRow {
            row_id: None,
            chapter: Some("One".into()),
            title: t.into(),
            pov: None,
            synopsis: Some("Something happens.".into()),
            plan: BTreeMap::new(),
            notes: Vec::new(),
        };
        crate::plan::set_scene_rows(&mut open, &book, &[row("Dawn"), row("Noon")]).unwrap();
        let before = snapshot(&open, &book).unwrap();
        crate::plan_build::build(&mut open, &book, None, false).unwrap();
        let after = snapshot_after(&open, &before).unwrap();
        let added: Vec<&String> = after
            .items
            .keys()
            .filter(|h| !before.items.contains_key(*h))
            .collect();
        assert!(!added.is_empty());
        undo(&mut open, &before, &after).unwrap();
        let now = snapshot(&open, &book).unwrap();
        assert_eq!(
            now.items.keys().collect::<Vec<_>>(),
            before.items.keys().collect::<Vec<_>>()
        );
        assert_eq!(now.work, before.work);
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_new_version_undoes_by_removing_the_untouched_work() {
        let (mut open, book, dir) = planned();
        let before = snapshot(&open, &book).unwrap();
        let result = crate::plan_version::new_version(
            &mut open,
            &aa_ipc::PlanNewVersion {
                source_book_id: book.clone(),
                title: "Wake, again".into(),
                ..aa_ipc::PlanNewVersion::default()
            },
        )
        .unwrap();
        let after = snapshot_after(&open, &before).unwrap();
        assert!(after.new_books.contains_key(&result.book.id));
        undo(&mut open, &before, &after).unwrap();
        assert!(!open.universe.books.iter().any(|b| b.id == result.book.id));
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
