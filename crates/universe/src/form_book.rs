//! Form rules for the finished book (#162): the reading-copy EPUB, the
//! retail ebook, and the print interior that Typesetting publishes.
//!
//! A book with no `work.json` gets no plan, so its output is unchanged. With
//! a plan, the existing walk runs over a reshaped copy of the project:
//! recap and author-note documents are inactive there, and a serial's
//! episodes are ordered (and so numbered) by release order. Nothing here
//! writes the replica.

use std::collections::{BTreeMap, HashSet};

use aa_ipc::{NodeRole, OmnibusOrder, WorkForm, WorkLevelKind};
use nw_format::{ItemType, NwProject};

use crate::error::Result;
use crate::open::OpenUniverse;

#[derive(Debug, Clone, Default)]
pub struct FormPlan {
    /// Recap and author-note documents, left out of the finished book.
    pub skip: HashSet<String>,
    /// Story folders of a collection written as one: contents entries.
    pub stories: HashSet<String>,
    /// A short single work: no Contents page, minimal navigation, no recto
    /// chapter breaks.
    pub short: bool,
    /// Serial units → release position (0-based), when ordered by release.
    pub release: Option<BTreeMap<String, usize>>,
}

/// Forms that print as one short piece.
fn short_form(form: WorkForm) -> bool {
    matches!(
        form,
        WorkForm::ShortStory | WorkForm::Flash | WorkForm::Novelette
    )
}

/// The plan for a book, or `None` when it has no `work.json`. A serial
/// omnibus follows the work's `omnibusOrder` (release order by default).
pub fn plan_for(open: &OpenUniverse, book_id: &str) -> Result<Option<FormPlan>> {
    let Some(work) = crate::work::load_stored(open, book_id)? else {
        return Ok(None);
    };
    let nodes = crate::work::book_outline(open, book_id)?;
    let skip = work
        .nodes
        .iter()
        .filter(|(_, n)| matches!(n.role, Some(NodeRole::Recap | NodeRole::AuthorNote)))
        .map(|(h, _)| h.clone())
        .collect();
    let stories = work
        .nodes
        .iter()
        .filter(|(_, n)| n.role == Some(NodeRole::Story))
        .map(|(h, _)| h.clone())
        .collect();
    let counted = crate::work::counted_words(&work, &nodes);
    let short = !work.is_compiled() && short_form(work.form)
        || (!matches!(work.form, WorkForm::Serial | WorkForm::Collection)
            && counted < 7_500
            && !nodes.iter().any(|n| n.level == Some(WorkLevelKind::Unit)));
    let order = work.omnibus_order.unwrap_or_default();
    let release = (work.form == WorkForm::Serial && order == OmnibusOrder::Release).then(|| {
        crate::work::release_order_units(&work, &nodes)
            .into_iter()
            .enumerate()
            .map(|(i, h)| (h, i))
            .collect()
    });
    Ok(Some(FormPlan {
        skip,
        stories,
        short,
        release,
    }))
}

impl FormPlan {
    /// A copy of `project` that the existing walk can run over unchanged.
    pub fn shape(&self, project: &NwProject) -> NwProject {
        let mut shaped = project.clone();
        let items = &mut shaped.tree.items;
        for item in items.iter_mut() {
            if self.skip.contains(&item.handle) {
                item.active = Some(false);
            }
        }
        let Some(release) = &self.release else {
            return shaped;
        };
        // Reorder units inside each parent by release position, and order
        // each group (season) by its earliest release.
        let key_of = |handle: &str, items: &[nw_format::NwxItem]| -> Option<usize> {
            if let Some(p) = release.get(handle) {
                return Some(*p);
            }
            items
                .iter()
                .filter(|i| i.parent.as_deref() == Some(handle))
                .filter_map(|i| release.get(&i.handle).copied())
                .min()
        };
        let parents: Vec<Option<String>> = {
            let mut seen = Vec::new();
            for item in items.iter() {
                if !seen.contains(&item.parent) {
                    seen.push(item.parent.clone());
                }
            }
            seen
        };
        for parent in parents {
            let mut kids: Vec<(i32, Option<usize>, String, ItemType)> = items
                .iter()
                .filter(|i| i.parent == parent)
                .map(|i| {
                    (
                        i.order,
                        key_of(&i.handle, items),
                        i.handle.clone(),
                        i.item_type,
                    )
                })
                .collect();
            if kids.iter().all(|k| k.1.is_none()) {
                continue;
            }
            kids.sort_by_key(|k| k.0);
            // Items without a release key keep their slot before the keyed
            // ones that follow them in the outline.
            let mut keyed: Vec<(usize, usize)> = Vec::new();
            for (pos, kid) in kids.iter().enumerate() {
                if let Some(k) = kid.1 {
                    keyed.push((pos, k));
                }
            }
            let mut slots: Vec<usize> = keyed.iter().map(|(p, _)| *p).collect();
            slots.sort_unstable();
            let mut by_release = keyed.clone();
            by_release.sort_by_key(|(_, k)| *k);
            let mut new_pos: Vec<usize> = (0..kids.len()).collect();
            for (slot, (from, _)) in slots.iter().zip(by_release.iter()) {
                if let Some(np) = new_pos.get_mut(*from) {
                    *np = *slot;
                }
            }
            for (pos, kid) in kids.iter().enumerate() {
                let order = new_pos.get(pos).copied().unwrap_or(pos) as i32;
                if let Some(item) = items.iter_mut().find(|i| i.handle == kid.2) {
                    item.order = order;
                }
            }
        }
        shaped
    }
}

// ---------------------------------------------------------------------------
// Compiled collections (#165)

/// The project the finished book is built from: the plan's reshaped copy,
/// and for a compiled collection, its front matter, then each member work
/// under the member's title, then its back matter. Members are read in
/// place; nothing is copied into the replica. A missing member is a
/// warning. Returns the project and any warnings.
pub fn shape_for(
    open: &OpenUniverse,
    book_id: &str,
    plan: &mut FormPlan,
    project: &NwProject,
) -> Result<(NwProject, Vec<String>)> {
    let Some(work) = crate::work::load_stored(open, book_id)? else {
        return Ok((plan.shape(project), Vec::new()));
    };
    if !work.is_compiled() {
        return Ok((plan.shape(project), Vec::new()));
    }
    let mut warnings = Vec::new();
    let mut composed = project.clone();
    let Some(root) = crate::work::novel_root_of(&composed.tree.items).map(|r| r.handle.clone())
    else {
        return Ok((plan.shape(project), warnings));
    };
    let self_book = crate::work::find_book(&open.universe, book_id)?.id.clone();
    let mut used: HashSet<String> = composed
        .tree
        .items
        .iter()
        .map(|i| i.handle.clone())
        .collect();
    // Front matter keeps its place; back matter goes after the members.
    let mut top: Vec<(i32, String)> = composed
        .tree
        .items
        .iter()
        .filter(|i| i.parent.as_deref() == Some(root.as_str()))
        .map(|i| (i.order, i.handle.clone()))
        .collect();
    top.sort();
    let (back, front): (Vec<_>, Vec<_>) = top
        .into_iter()
        .partition(|(_, h)| work.role(h) == Some(NodeRole::BackMatter));
    let mut order = 0i32;
    for (_, h) in &front {
        if let Some(item) = composed.tree.items.iter_mut().find(|i| &i.handle == h) {
            item.order = order;
        }
        order += 1;
    }
    for member in &work.members {
        let Some(book) = open
            .universe
            .books
            .iter()
            .find(|b| b.id == member.book_id || b.slug == member.book_id)
            .cloned()
        else {
            warnings.push(format!(
                "Collection member {} is not in this universe and was left out.",
                member.book_id
            ));
            continue;
        };
        if book.id == self_book {
            warnings.push("A collection cannot include itself.".into());
            continue;
        }
        if crate::work::load_stored(open, &book.id)?.is_some_and(|w| w.is_compiled()) {
            warnings.push(format!(
                "{} is a compiled collection; a collection does not nest another.",
                book.title
            ));
            continue;
        }
        let member_root = open.jail.resolve(&book.path)?;
        let Ok(outline) = NwProject::open_outline(&member_root) else {
            warnings.push(format!(
                "{} could not be read and was left out.",
                book.title
            ));
            continue;
        };
        let Some(mroot) = crate::work::novel_root_of(&outline.tree.items).map(|r| r.handle.clone())
        else {
            continue;
        };
        // Everything under the member's Novel root, minus its title page.
        let nodes = crate::work::outline_nodes(&outline.tree);
        let title_page = nodes
            .iter()
            .find(|n| n.depth == 0 && n.is_file && n.level == Some(WorkLevelKind::Title))
            .map(|n| n.handle.clone());
        let wanted: Vec<&nw_format::NwxItem> = outline
            .tree
            .items
            .iter()
            .filter(|i| nodes.iter().any(|n| n.handle == i.handle))
            .filter(|i| Some(&i.handle) != title_page.as_ref())
            .collect();
        if wanted.iter().any(|i| used.contains(&i.handle)) {
            warnings.push(format!(
                "{} shares item handles with this collection and was left out.",
                book.title
            ));
            continue;
        }
        let folder = nw_format::generate_handle(&used)?;
        used.insert(folder.clone());
        let title = member
            .title_override
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| book.title.clone());
        let mut item = nw_format::NwxItem {
            handle: folder.clone(),
            parent: Some(root.clone()),
            root: Some(root.clone()),
            order,
            item_type: ItemType::Folder,
            class: nw_format::ItemClass::Novel,
            layout: None,
            name: title,
            status: None,
            importance: None,
            active: Some(true),
            meta: nw_format::ItemMeta::default(),
        };
        item.meta.expanded = Some(true);
        composed.tree.items.push(item);
        order += 1;
        plan.stories.insert(folder.clone());
        let member_work = crate::work::load_stored(open, &book.id)?;
        for source in wanted {
            let mut copy = source.clone();
            used.insert(copy.handle.clone());
            copy.root = Some(root.clone());
            if copy.parent.as_deref() == Some(mroot.as_str()) {
                copy.parent = Some(folder.clone());
            }
            if member_work.as_ref().is_some_and(|w| {
                matches!(
                    w.role(&copy.handle),
                    Some(NodeRole::Recap | NodeRole::AuthorNote)
                )
            }) {
                plan.skip.insert(copy.handle.clone());
            }
            if copy.item_type == ItemType::File {
                let path = member_root
                    .join(nw_format::CONTENT_DIR)
                    .join(format!("{}.nwd", copy.handle));
                match nw_format::NwdDocument::read_file(&path) {
                    Ok(doc) => composed.documents.push(doc),
                    Err(_) => {
                        warnings.push(format!("A document in {} could not be read.", book.title))
                    }
                }
            }
            composed.tree.items.push(copy);
        }
    }
    for (_, h) in &back {
        if let Some(item) = composed.tree.items.iter_mut().find(|i| &i.handle == h) {
            item.order = order;
        }
        order += 1;
    }
    Ok((plan.shape(&composed), warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(handle: &str, parent: &str, order: i32) -> nw_format::NwxItem {
        nw_format::NwxItem {
            handle: handle.into(),
            parent: Some(parent.into()),
            root: Some("root".into()),
            order,
            item_type: ItemType::File,
            class: nw_format::ItemClass::Novel,
            layout: Some(nw_format::ItemLayout::Document),
            name: handle.into(),
            status: None,
            importance: None,
            active: Some(true),
            meta: nw_format::ItemMeta::default(),
        }
    }

    #[test]
    fn release_order_reorders_units_and_skips_recaps() {
        let tree_items = vec![
            item("t", "root", 0),
            item("e1", "s", 0),
            item("fb", "s", 1),
            item("e2", "s", 2),
            item("e3", "s", 3),
            item("recap", "e3", 0),
        ];
        let mut release = BTreeMap::new();
        for (i, h) in ["e1", "e2", "fb", "e3"].iter().enumerate() {
            release.insert((*h).to_string(), i);
        }
        let plan = FormPlan {
            skip: ["recap".to_string()].into_iter().collect(),
            release: Some(release),
            ..FormPlan::default()
        };
        let orders = |items: &[nw_format::NwxItem]| {
            let mut v: Vec<(i32, String)> = items
                .iter()
                .filter(|i| i.parent.as_deref() == Some("s"))
                .map(|i| (i.order, i.handle.clone()))
                .collect();
            v.sort();
            v.into_iter().map(|(_, h)| h).collect::<Vec<_>>()
        };
        let mut items = tree_items.clone();
        // Reuse shape's logic through a minimal project.
        let project = NwProject {
            root: std::path::PathBuf::new(),
            tree: nw_format::NwxTree::parse(
                "<?xml version='1.0' encoding='utf-8'?>\n<novelWriterXML appVersion=\"x\" hexVersion=\"0x0\" fileVersion=\"1.5\" fileRevision=\"6\" timeStamp=\"x\"><project id=\"x\"><name>x</name></project><content items=\"0\"></content></novelWriterXML>\n",
            )
            .unwrap(),
            documents: Vec::new(),
            lock: None,
            toc: Vec::new(),
        };
        let mut project = project;
        project.tree.items = std::mem::take(&mut items);
        let shaped = plan.shape(&project);
        assert_eq!(orders(&shaped.tree.items), ["e1", "e2", "fb", "e3"]);
        let recap = shaped
            .tree
            .items
            .iter()
            .find(|i| i.handle == "recap")
            .unwrap();
        assert_eq!(recap.active, Some(false));
        // The live project is untouched.
        assert_eq!(orders(&project.tree.items), ["e1", "fb", "e2", "e3"]);
        // Story order keeps the outline.
        let story = FormPlan {
            release: None,
            ..plan.clone()
        };
        assert_eq!(
            orders(&story.shape(&project).tree.items),
            ["e1", "fb", "e2", "e3"]
        );
    }
}
