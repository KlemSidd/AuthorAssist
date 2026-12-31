//! Start fresh copies the manuscript (#548, `docs/snowflake-design.md`
//! § Scenario C). The source's Novel root is rebuilt in the new version with
//! new handles: the same folders and documents, in the same order, with the
//! same text. The source is only read.

use std::collections::{BTreeMap, HashMap};

use aa_ipc::{BookRef, NodeMeta, PlanCopiedDoc};
use nw_format::{ItemClass, ItemLayout, ItemSpec, ItemType, NwProject, NwxItem};

use crate::error::Result;
use crate::open::OpenUniverse;

fn novel_root(project: &NwProject) -> Option<String> {
    project
        .tree
        .items
        .iter()
        .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Novel)
        .map(|i| i.handle.clone())
}

/// The items under `parent`, parents before children, siblings in order.
fn subtree(items: &[NwxItem], parent: &str, out: &mut Vec<NwxItem>) {
    let mut kids: Vec<&NwxItem> = items
        .iter()
        .filter(|i| i.parent.as_deref() == Some(parent))
        .collect();
    kids.sort_by(|a, b| a.order.cmp(&b.order).then(a.handle.cmp(&b.handle)));
    for kid in kids {
        out.push(kid.clone());
        subtree(items, &kid.handle, out);
    }
}

/// The first title heading's text replaced by `title`, keeping any `>>` /
/// `<<` alignment marks. Other lines stay.
fn retitle(body: &str, title: &str) -> String {
    let mut done = false;
    body.split_inclusive('\n')
        .map(|line| {
            if done {
                return line.to_string();
            }
            let trimmed = line.trim_start();
            let prefix = ["#! ", "# "].into_iter().find(|p| trimmed.starts_with(p));
            match prefix {
                Some(p) => {
                    done = true;
                    let nl = if line.ends_with('\n') { "\n" } else { "" };
                    let text = trimmed
                        .get(p.len()..)
                        .unwrap_or("")
                        .trim_end_matches(['\n', '\r']);
                    let lead = if text.starts_with(">> ") { ">> " } else { "" };
                    let tail = [" <<", " >>"]
                        .into_iter()
                        .find(|t| text.ends_with(t))
                        .unwrap_or("");
                    format!("{p}{lead}{title}{tail}{nl}")
                }
                None => line.to_string(),
            }
        })
        .collect()
}

pub(crate) struct CopiedManuscript {
    pub docs: Vec<PlanCopiedDoc>,
    /// Source handle → new handle.
    pub handles: HashMap<String, String>,
}

/// Copy `source`'s Novel root into `book`, a new work whose seeded Novel
/// root is replaced. A source with no novel documents copies nothing and
/// leaves the seeded book as it is. The caller holds `write_mu`.
pub(crate) fn copy_manuscript(
    open: &mut OpenUniverse,
    source: &BookRef,
    book: &BookRef,
    title: &str,
) -> Result<CopiedManuscript> {
    let empty = CopiedManuscript {
        docs: Vec::new(),
        handles: HashMap::new(),
    };
    let src_root = open.jail.resolve(&source.path)?;
    let src_base = source.path.trim_end_matches('/').to_string();
    let dst_base = book.path.trim_end_matches('/').to_string();
    let items = {
        let project = NwProject::open_outline(&src_root)?;
        let Some(root) = novel_root(&project) else {
            return Ok(empty);
        };
        let mut items = Vec::new();
        subtree(&project.tree.items, &root, &mut items);
        items
    };
    if !items.iter().any(|i| i.item_type == ItemType::File) {
        return Ok(empty);
    }
    let mut bodies = HashMap::new();
    for item in items.iter().filter(|i| i.item_type == ItemType::File) {
        let rel = format!("{src_base}/content/{}.nwd", item.handle);
        bodies.insert(item.handle.clone(), crate::nwd::read_nwd(open, &rel)?.text);
    }

    let dst_root = open.jail.resolve(&book.path)?;
    crate::nwd::honor_book_lock(open, &book.slug, &dst_root, false)?;
    let mut project = NwProject::open_outline(&dst_root)?;
    let Some(new_root) = novel_root(&project) else {
        return Ok(empty);
    };
    let seeded: Vec<String> = project
        .tree
        .items
        .iter()
        .filter(|i| i.parent.as_deref() == Some(new_root.as_str()))
        .map(|i| i.handle.clone())
        .collect();
    for handle in &seeded {
        project.purge_subtree(handle)?;
    }
    let mut handles: HashMap<String, String> = HashMap::new();
    for item in &items {
        let parent = match item.parent.as_deref() {
            Some(p) => handles.get(p).cloned().unwrap_or_else(|| new_root.clone()),
            None => new_root.clone(),
        };
        let created = project.create_item(ItemSpec {
            parent: Some(parent),
            item_type: item.item_type,
            class: item.class,
            layout: item.layout,
            name: item.name.clone(),
            heading: item.meta.heading.clone(),
        })?;
        // Excluded items stay excluded; collapsed folders stay collapsed.
        if item.active == Some(false) || item.meta.expanded == Some(false) {
            project.set_item_marks(&created.handle, item.active, item.meta.expanded)?;
        }
        if let Some(body) = bodies.get(&item.handle) {
            project.write_nwd(&created.handle, body)?;
        }
        handles.insert(item.handle.clone(), created.handle);
    }

    // The copied title page carries the title the writer typed: the first
    // novel document at the top of the Novel root with a title heading. One
    // the writer excluded keeps its text, and no other page is retitled.
    let src_root_handle = items.first().and_then(|i| i.parent.clone());
    let title_page = items
        .iter()
        .filter(|i| i.parent == src_root_handle)
        .find(|i| {
            i.item_type == ItemType::File
                && i.class == ItemClass::Novel
                && i.layout != Some(ItemLayout::Note)
                && i.meta.heading.as_deref() == Some("H1")
        })
        .filter(|i| i.active != Some(false))
        .and_then(|i| handles.get(&i.handle).cloned());
    let mut docs = Vec::new();
    for item in items.iter().filter(|i| i.item_type == ItemType::File) {
        let (Some(new), Some(copied)) = (handles.get(&item.handle), bodies.get(&item.handle))
        else {
            continue;
        };
        let rel = format!("{dst_base}/content/{new}.nwd");
        // Attribution maps the text the file holds, as written.
        let as_copied = crate::nwd::read_nwd(open, &rel)?.text;
        if title_page.as_deref() == Some(new.as_str()) {
            // Rename first, so the file's recovery header names the new title.
            project.rename_item(new, title)?;
            project.write_nwd(new, &retitle(copied, title))?;
        }
        let text = crate::nwd::read_nwd(open, &rel)?.text;
        docs.push(PlanCopiedDoc {
            source_rel: format!("{src_base}/content/{}.nwd", item.handle),
            rel,
            copied: as_copied,
            text,
        });
    }
    drop(project);

    // Node roles follow their items; release data and plan links do not.
    let source_work = crate::work::load(open, &source.id)?;
    let mut work = crate::work::load(open, &book.id)?;
    work.nodes.retain(|h, _| !seeded.contains(h));
    let mut nodes: BTreeMap<String, NodeMeta> = BTreeMap::new();
    for (old, meta) in &source_work.nodes {
        let Some(new) = handles.get(old) else {
            continue;
        };
        let node = NodeMeta {
            role: meta.role,
            target_words: meta.target_words,
            recap_of: meta
                .recap_of
                .as_ref()
                .map(|of| {
                    of.iter()
                        .filter_map(|h| handles.get(h).cloned())
                        .collect::<Vec<_>>()
                })
                .filter(|of| !of.is_empty()),
            ..NodeMeta::default()
        };
        if !node.is_empty() {
            nodes.insert(new.clone(), node);
        }
    }
    work.nodes.extend(nodes);
    crate::work::save(open, &book.id, work)?;
    let _ = crate::index::rebuild_book_index(open, &book.id);
    Ok(CopiedManuscript { docs, handles })
}

#[cfg(test)]
mod tests {
    use super::retitle;

    #[test]
    fn retitle_changes_only_the_first_title_heading() {
        assert_eq!(
            retitle("#! Old Title\n\n_by me_\n# Not this\n", "New"),
            "#! New\n\n_by me_\n# Not this\n"
        );
        assert_eq!(retitle("# Old\n", "New"), "# New\n");
        assert_eq!(retitle("#! >> Old <<\n", "New"), "#! >> New <<\n");
        assert_eq!(retitle("no heading\n", "New"), "no heading\n");
    }
}
