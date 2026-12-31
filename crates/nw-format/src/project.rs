use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::atomic::atomic_write_str;
use crate::count::{count_text, first_heading, heading_prefix};
use crate::create::{new_book, new_holdings, NewBook};
use crate::error::{Error, Result};
use crate::handle::generate_handle;
use crate::lock::ProjectLock;
use crate::nwd::{scan_content, unix_newlines, NwdDocument};
use crate::nwx::{format_item_xml, ItemClass, ItemLayout, ItemSpec, ItemType, NwxItem, NwxTree};
use crate::stamp::now_timestamp;
use crate::toc::{format_toc, read_toc_file, TocEntry};
use crate::xml_store;

pub const PROJECT_FILE: &str = "nwProject.nwx";
pub const LOCK_FILE: &str = "nwProject.lock";
pub const TOC_FILE: &str = "ToC.txt";
pub const CONTENT_DIR: &str = "content";

/// A FileFormatSpec 1.5 project folder.
#[derive(Debug, Clone)]
pub struct NwProject {
    pub root: PathBuf,
    pub tree: NwxTree,
    pub documents: Vec<NwdDocument>,
    pub lock: Option<ProjectLock>,
    pub toc: Vec<TocEntry>,
}

/// Refuse a path whose real location is outside `root`. A missing path is
/// checked through its parent, so a new scene cannot be written through a
/// folder symlink that leaves the project.
pub fn stay_in_project(root: &Path, path: &Path) -> Result<()> {
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let check = if fs::symlink_metadata(path).is_ok() {
        fs::canonicalize(path).map_err(|_| Error::PathEscape(path.display().to_string()))?
    } else if let Some(parent) = path.parent() {
        if fs::symlink_metadata(parent).is_ok() {
            fs::canonicalize(parent).map_err(|_| Error::PathEscape(path.display().to_string()))?
        } else {
            return Ok(());
        }
    } else {
        return Ok(());
    };
    if check.starts_with(&root) {
        Ok(())
    } else {
        Err(Error::PathEscape(path.display().to_string()))
    }
}

fn check_project_paths(root: &Path) -> Result<()> {
    stay_in_project(root, &root.join(PROJECT_FILE))?;
    let content = root.join(CONTENT_DIR);
    if fs::symlink_metadata(&content).is_ok() {
        stay_in_project(root, &content)?;
        if content.is_dir() {
            for entry in fs::read_dir(&content)? {
                let path = entry?.path();
                stay_in_project(root, &path)?;
            }
        }
    }
    Ok(())
}

fn project_root(path: &Path) -> Result<PathBuf> {
    let root = if path.is_file() {
        if path.file_name().and_then(|n| n.to_str()) != Some(PROJECT_FILE) {
            return Err(Error::MissingNwx(path.to_path_buf()));
        }
        path.parent()
            .ok_or_else(|| Error::MissingNwx(path.to_path_buf()))?
            .to_path_buf()
    } else {
        path.to_path_buf()
    };
    let nwx_path = root.join(PROJECT_FILE);
    if !nwx_path.is_file() {
        return Err(Error::MissingNwx(nwx_path));
    }
    Ok(root)
}

impl NwProject {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let root = project_root(path.as_ref())?;
        check_project_paths(&root)?;
        let nwx_path = root.join(PROJECT_FILE);
        let tree = NwxTree::read_file(&nwx_path)?;
        let content_dir = root.join(CONTENT_DIR);
        let handles = scan_content(&content_dir)?;
        let mut documents = Vec::with_capacity(handles.len());
        for handle in handles {
            let path = content_dir.join(format!("{handle}.nwd"));
            stay_in_project(&root, &path)?;
            let doc = NwdDocument::read_file(path)?;
            documents.push(doc);
        }
        let lock = match fs::read_to_string(root.join(LOCK_FILE)) {
            Ok(text) => Some(ProjectLock::parse(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let toc = match read_toc_file(root.join(TOC_FILE)) {
            Ok(entries) => entries,
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        Ok(Self {
            root,
            tree,
            documents,
            lock,
            toc,
        })
    }

    /// Outline only. Does not read `content/*.nwd`.
    ///
    /// Saving this value rewrites the project file from the outline. It does
    /// not load manuscript text, so callers that change a document use [`open`].
    pub fn open_outline(path: impl AsRef<Path>) -> Result<Self> {
        let root = project_root(path.as_ref())?;
        check_project_paths(&root)?;
        let tree = NwxTree::read_file(root.join(PROJECT_FILE))?;
        Ok(Self {
            root,
            tree,
            documents: Vec::new(),
            lock: None,
            toc: Vec::new(),
        })
    }

    pub fn create(path: impl AsRef<Path>, spec: NewBook) -> Result<Self> {
        let root = path.as_ref().to_path_buf();
        let nwx_path = root.join(PROJECT_FILE);
        if nwx_path.is_file() {
            return Err(Error::AlreadyExists(root));
        }
        fs::create_dir_all(root.join(CONTENT_DIR))?;
        let files = new_book(&spec)?;
        atomic_write_str(&nwx_path, &files.xml)?;
        for doc in &files.documents {
            let nwd_path = root.join(CONTENT_DIR).join(format!("{}.nwd", doc.handle));
            atomic_write_str(&nwd_path, &doc.nwd)?;
        }
        let mut project = Self::open(&root)?;
        project.write_toc()?;
        Ok(project)
    }

    /// Empty Holdings project: Novel root named Holdings, no documents.
    pub fn create_holdings(path: impl AsRef<Path>) -> Result<Self> {
        let root = path.as_ref().to_path_buf();
        let nwx_path = root.join(PROJECT_FILE);
        if nwx_path.is_file() {
            return Err(Error::AlreadyExists(root));
        }
        fs::create_dir_all(root.join(CONTENT_DIR))?;
        let files = new_holdings(None)?;
        atomic_write_str(&nwx_path, &files.xml)?;
        let mut project = Self::open(&root)?;
        project.write_toc()?;
        Ok(project)
    }

    /// Write nwx + ToC. Bumps `saveCount` and `timeStamp` only.
    pub fn save(&mut self) -> Result<()> {
        self.tree.touch_save(&now_timestamp())?;
        self.tree.write_file(self.root.join(PROJECT_FILE))?;
        self.write_toc()
    }

    pub fn rename_item(&mut self, handle: &str, name: &str) -> Result<()> {
        let name = crate::nwd::one_line_name(name);
        if name.is_empty() {
            return Err(Error::Xml("item name is empty".into()));
        }
        let novel_root = self.tree.items.iter().any(|item| {
            item.handle == handle
                && item.item_type == ItemType::Root
                && item.class == ItemClass::Novel
        });
        self.tree.rename_item(handle, &name)?;
        if novel_root {
            self.tree.set_project_name(&name)?;
        }
        self.save()
    }

    /// Set `<project><name>` and save. No-op when the name is already stored.
    pub fn set_project_name(&mut self, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Xml("project name is empty".into()));
        }
        if self.tree.project.name.as_deref() == Some(name) {
            return Ok(());
        }
        self.tree.set_project_name(name)?;
        self.save()
    }

    /// Write one FILE `.nwd`, restore recovery headers, recompute that item's
    /// counts and content totals, then save nwx + ToC.
    pub fn write_nwd(&mut self, handle: &str, body: &str) -> Result<()> {
        let item = self
            .tree
            .item(handle)
            .ok_or_else(|| Error::ItemNotFound(handle.to_string()))?
            .clone();
        if item.item_type != ItemType::File {
            return Err(Error::NotAFile(handle.to_string()));
        }
        let body = unix_newlines(body);
        let mut doc = NwdDocument {
            handle: Some(handle.to_string()),
            recovery: crate::nwd::RecoveryHeader::default(),
            body,
            raw: String::new(),
        };
        let rendered = doc.render(&item.name, item.parent.as_deref(), item.class, item.layout);
        doc.raw = rendered.clone();
        let path = self.root.join(CONTENT_DIR).join(format!("{handle}.nwd"));
        atomic_write_str(&path, &rendered)?;

        let counts = count_text(&doc.body);
        let heading = first_heading(&doc.body);
        self.tree
            .set_file_counts_and_totals(handle, counts, heading)?;
        self.save()?;

        if let Some(existing) = self
            .documents
            .iter_mut()
            .find(|d| d.handle.as_deref() == Some(handle))
        {
            *existing = doc;
        } else {
            self.documents.push(doc);
        }
        Ok(())
    }

    pub fn write_toc(&mut self) -> Result<()> {
        let content = self.root.join(CONTENT_DIR);
        let mut entries = Vec::new();
        for item in &self.tree.items {
            if item.item_type != ItemType::File {
                continue;
            }
            let file = format!("{}.nwd", item.handle);
            if !content.join(&file).is_file() {
                continue;
            }
            entries.push(TocEntry {
                path: format!("content/{file}"),
                class: item.class.as_str().to_string(),
                layout: item
                    .layout
                    .map(|l| l.as_str().to_string())
                    .unwrap_or_else(|| "NO_LAYOUT".into()),
                label: item.name.clone(),
            });
        }
        let text = format_toc(&entries);
        atomic_write_str(self.root.join(TOC_FILE), &text)?;
        self.toc = entries;
        Ok(())
    }

    pub fn create_item(&mut self, mut spec: ItemSpec) -> Result<NwxItem> {
        spec.name = crate::nwd::one_line_name(&spec.name);
        if spec.name.is_empty() {
            return Err(Error::Xml("item name is empty".into()));
        }
        if spec.item_type != ItemType::Root && spec.parent.is_none() {
            return Err(Error::Xml("FILE/FOLDER need a parent".into()));
        }
        if spec.item_type == ItemType::Root && spec.parent.is_some() {
            return Err(Error::Xml("ROOT parent must be None".into()));
        }
        if let Some(ref p) = spec.parent {
            if self.tree.item(p).is_none() {
                return Err(Error::ItemNotFound(p.clone()));
            }
        }
        let existing: HashSet<String> = self.tree.items.iter().map(|i| i.handle.clone()).collect();
        let handle = generate_handle(&existing)?;
        let root = match spec.item_type {
            ItemType::Root => handle.clone(),
            _ => {
                let Some(p) = spec.parent.as_deref() else {
                    return Err(Error::Xml("FILE/FOLDER need a parent".into()));
                };
                let Some(parent) = self.tree.item(p) else {
                    return Err(Error::ItemNotFound(p.to_string()));
                };
                parent.root.clone().unwrap_or_else(|| parent.handle.clone())
            }
        };
        let order = next_sibling_order(&self.tree, spec.parent.as_deref());
        let after = last_in_subtree(&self.tree, spec.parent.as_deref());
        let body = if spec.item_type == ItemType::File {
            format!(
                "{} {}\n\n",
                heading_prefix(spec.heading.as_deref()),
                spec.name
            )
        } else {
            String::new()
        };
        let counts = if spec.item_type == ItemType::File {
            let c = count_text(&body);
            let h = first_heading(&body);
            Some((c, h))
        } else {
            None
        };
        let xml = format_item_xml(&handle, &root, order, &spec, counts);
        let raw = xml_store::insert_item_xml(&self.tree.raw, &xml, after.as_deref())?;
        self.tree.apply_raw(raw)?;
        if spec.item_type == ItemType::File {
            let mut doc = NwdDocument {
                handle: Some(handle.clone()),
                recovery: crate::nwd::RecoveryHeader::default(),
                body,
                raw: String::new(),
            };
            let rendered = doc.render(
                &spec.name,
                spec.parent.as_deref(),
                spec.class,
                spec.layout.or(Some(ItemLayout::Document)),
            );
            doc.raw = rendered.clone();
            let path = self.root.join(CONTENT_DIR).join(format!("{handle}.nwd"));
            stay_in_project(&self.root, &path)?;
            atomic_write_str(path, &rendered)?;
            self.documents.push(doc);
        }
        let totals = self.tree.recompute_content_totals();
        self.tree.set_content_totals(&totals)?;
        self.save()?;
        self.tree
            .item(&handle)
            .cloned()
            .ok_or(Error::ItemNotFound(handle))
    }

    /// Put an existing `content/<handle>.nwd` back in the tree. Does not rewrite the file.
    pub fn adopt_file(
        &mut self,
        handle: &str,
        parent: Option<&str>,
        name: &str,
    ) -> Result<NwxItem> {
        if !crate::handle::is_handle(handle) {
            return Err(Error::InvalidHandle(handle.to_string()));
        }
        if self.tree.item(handle).is_some() {
            return Err(Error::Xml(format!("handle already in tree: {handle}")));
        }
        let nwd_path = self.root.join(CONTENT_DIR).join(format!("{handle}.nwd"));
        if !nwd_path.is_file() {
            return Err(Error::ItemNotFound(handle.to_string()));
        }
        let parent = match parent {
            Some(p) if !p.is_empty() && p != "None" => p.to_string(),
            _ => self
                .tree
                .items
                .iter()
                .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Novel)
                .map(|i| i.handle.clone())
                .ok_or_else(|| Error::Xml("no Novel root to restore under".into()))?,
        };
        let Some(parent_item) = self.tree.item(&parent) else {
            return Err(Error::ItemNotFound(parent));
        };
        let root = parent_item
            .root
            .clone()
            .unwrap_or_else(|| parent_item.handle.clone());
        let order = next_sibling_order(&self.tree, Some(&parent));
        let after = last_in_subtree(&self.tree, Some(&parent));
        let doc = NwdDocument::read_file(&nwd_path)?;
        let display = if name.trim().is_empty() {
            doc.recovery
                .name
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Restored scene".into())
        } else {
            name.to_string()
        };
        let counts = count_text(&doc.body);
        let heading = first_heading(&doc.body);
        let spec = ItemSpec {
            parent: Some(parent),
            item_type: ItemType::File,
            class: ItemClass::Novel,
            layout: Some(ItemLayout::Document),
            name: display,
            heading: None,
        };
        let xml = format_item_xml(handle, &root, order, &spec, Some((counts, heading)));
        let raw = xml_store::insert_item_xml(&self.tree.raw, &xml, after.as_deref())?;
        self.tree.apply_raw(raw)?;
        let totals = self.tree.recompute_content_totals();
        self.tree.set_content_totals(&totals)?;
        self.save()?;
        self.tree
            .item(handle)
            .cloned()
            .ok_or_else(|| Error::ItemNotFound(handle.to_string()))
    }

    pub fn move_item(
        &mut self,
        handle: &str,
        new_parent: Option<&str>,
        new_order: i32,
    ) -> Result<()> {
        let item = self
            .tree
            .item(handle)
            .ok_or_else(|| Error::ItemNotFound(handle.to_string()))?
            .clone();
        if item.class == ItemClass::Trash && item.item_type == ItemType::Root {
            return Err(Error::Xml("cannot move the Trash root".into()));
        }
        if item.item_type != ItemType::Root && new_parent.is_none() {
            return Err(Error::Xml("FILE/FOLDER need a parent".into()));
        }
        if let Some(p) = new_parent {
            if p == handle || is_in_subtree(&self.tree, p, handle) {
                return Err(Error::Xml("move would cycle".into()));
            }
            if self.tree.item(p).is_none() {
                return Err(Error::ItemNotFound(p.to_string()));
            }
        }
        let root = if item.item_type == ItemType::Root {
            handle.to_string()
        } else if let Some(p) = new_parent {
            let Some(parent) = self.tree.item(p) else {
                return Err(Error::ItemNotFound(p.to_string()));
            };
            parent.root.clone().unwrap_or_else(|| parent.handle.clone())
        } else {
            return Err(Error::Xml("FILE/FOLDER need a parent".into()));
        };
        let parent_val = new_parent.unwrap_or("None");
        let raw = xml_store::set_item_attrs(
            &self.tree.raw,
            handle,
            &[("parent", parent_val), ("root", &root), ("order", "0")],
        )?;
        self.tree.apply_raw(raw)?;
        resequence_siblings(&mut self.tree, new_parent, handle, new_order)?;
        self.save()
    }

    /// Set an item's `active` (`<name>`) and `expanded` (`<meta>`) flags and
    /// save. `None` leaves that flag as it is. Status and importance are not
    /// touched: their ids belong to each project's own lists.
    pub fn set_item_marks(
        &mut self,
        handle: &str,
        active: Option<bool>,
        expanded: Option<bool>,
    ) -> Result<()> {
        if self.tree.item(handle).is_none() {
            return Err(Error::ItemNotFound(handle.to_string()));
        }
        let yes_no = |v: bool| if v { "yes" } else { "no" };
        let mut raw = self.tree.raw.clone();
        if let Some(active) = active {
            raw = crate::xml_store::set_item_name_attrs(
                &raw,
                handle,
                &[("active", yes_no(active))],
                &[],
            )?;
        }
        if let Some(expanded) = expanded {
            raw = crate::xml_store::set_item_meta_attrs(
                &raw,
                handle,
                &[("expanded", yes_no(expanded))],
            )?;
        }
        if raw != self.tree.raw {
            self.tree.apply_raw(raw)?;
            self.save()?;
        }
        Ok(())
    }

    pub fn delete_item(&mut self, handle: &str) -> Result<()> {
        let item = self
            .tree
            .item(handle)
            .ok_or_else(|| Error::ItemNotFound(handle.to_string()))?
            .clone();
        if item.class == ItemClass::Trash && item.item_type == ItemType::Root {
            return Err(Error::Xml("cannot delete the Trash root".into()));
        }
        let trash = self.ensure_trash()?;
        if item.handle == trash {
            return Ok(());
        }
        let order = next_sibling_order(&self.tree, Some(&trash));
        self.move_item(handle, Some(&trash), order)
    }

    pub fn empty_trash(&mut self) -> Result<()> {
        let trash_handles: Vec<String> = self
            .tree
            .items
            .iter()
            .filter(|i| i.class == ItemClass::Trash && i.item_type == ItemType::Root)
            .map(|i| i.handle.clone())
            .collect();
        let mut doomed = Vec::new();
        for t in &trash_handles {
            for item in &self.tree.items {
                if item.handle != *t && is_in_subtree(&self.tree, &item.handle, t) {
                    doomed.push(item.handle.clone());
                }
            }
        }
        doomed.sort();
        doomed.dedup();
        for handle in &doomed {
            if let Some(item) = self.tree.item(handle) {
                if item.item_type == ItemType::File {
                    let path = self.root.join(CONTENT_DIR).join(format!("{handle}.nwd"));
                    if fs::symlink_metadata(&path).is_ok() {
                        stay_in_project(&self.root, &path)?;
                    }
                    match fs::remove_file(&path) {
                        Ok(()) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => return Err(e.into()),
                    }
                    self.documents
                        .retain(|d| d.handle.as_deref() != Some(handle));
                }
            }
        }
        let mut ordered: Vec<(usize, String)> = doomed
            .iter()
            .filter_map(|h| xml_store::item_span(&self.tree.raw, h).map(|s| (s.start, h.clone())))
            .collect();
        ordered.sort_by_key(|(s, _)| *s);
        let mut raw = self.tree.raw.clone();
        for (_, h) in ordered.into_iter().rev() {
            raw = xml_store::remove_item(&raw, &h)?;
        }
        self.tree.apply_raw(raw)?;
        let totals = self.tree.recompute_content_totals();
        self.tree.set_content_totals(&totals)?;
        self.save()
    }

    /// Remove an item and every descendant, including their `.nwd` files.
    /// This does not pass through Trash.
    pub fn purge_subtree(&mut self, handle: &str) -> Result<()> {
        let item = self
            .tree
            .item(handle)
            .ok_or_else(|| Error::ItemNotFound(handle.to_string()))?
            .clone();
        if item.item_type == ItemType::Root {
            return Err(Error::Xml("cannot remove a root".into()));
        }
        let doomed: Vec<String> = self
            .tree
            .items
            .iter()
            .filter(|i| is_in_subtree(&self.tree, &i.handle, handle))
            .map(|i| i.handle.clone())
            .collect();
        for h in &doomed {
            if let Some(item) = self.tree.item(h) {
                if item.item_type == ItemType::File {
                    let path = self.root.join(CONTENT_DIR).join(format!("{h}.nwd"));
                    match fs::remove_file(&path) {
                        Ok(()) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => return Err(e.into()),
                    }
                    self.documents
                        .retain(|d| d.handle.as_deref() != Some(h.as_str()));
                }
            }
        }
        let mut ordered: Vec<(usize, String)> = doomed
            .iter()
            .filter_map(|h| xml_store::item_span(&self.tree.raw, h).map(|s| (s.start, h.clone())))
            .collect();
        ordered.sort_by_key(|(start, _)| *start);
        let mut raw = self.tree.raw.clone();
        for (_, h) in ordered.into_iter().rev() {
            raw = xml_store::remove_item(&raw, &h)?;
        }
        self.tree.apply_raw(raw)?;
        let totals = self.tree.recompute_content_totals();
        self.tree.set_content_totals(&totals)?;
        self.save()
    }

    fn ensure_trash(&mut self) -> Result<String> {
        if let Some(t) = self
            .tree
            .items
            .iter()
            .find(|i| i.class == ItemClass::Trash && i.item_type == ItemType::Root)
        {
            return Ok(t.handle.clone());
        }
        let item = self.create_item(ItemSpec {
            parent: None,
            item_type: ItemType::Root,
            class: ItemClass::Trash,
            layout: None,
            name: "Trash".into(),
            heading: None,
        })?;
        Ok(item.handle)
    }
}

fn next_sibling_order(tree: &NwxTree, parent: Option<&str>) -> i32 {
    tree.items
        .iter()
        .filter(|i| i.parent.as_deref() == parent)
        .map(|i| i.order)
        .max()
        .map(|n| n + 1)
        .unwrap_or(0)
}

fn last_in_subtree(tree: &NwxTree, parent: Option<&str>) -> Option<String> {
    let Some(p) = parent else {
        return tree.items.last().map(|i| i.handle.clone());
    };
    let mut last = Some(p.to_string());
    for item in &tree.items {
        if is_in_subtree(tree, &item.handle, p) {
            last = Some(item.handle.clone());
        }
    }
    last
}

fn is_in_subtree(tree: &NwxTree, handle: &str, ancestor: &str) -> bool {
    if handle == ancestor {
        return true;
    }
    let mut cur = handle;
    for _ in 0..64 {
        match tree.item(cur).and_then(|i| i.parent.as_deref()) {
            None => return false,
            Some(p) if p == ancestor => return true,
            Some(p) => cur = p,
        }
    }
    false
}

fn resequence_siblings(
    tree: &mut NwxTree,
    parent: Option<&str>,
    placed: &str,
    new_order: i32,
) -> Result<()> {
    let mut sibs: Vec<(i32, String)> = tree
        .items
        .iter()
        .filter(|i| i.parent.as_deref() == parent && i.handle != placed)
        .map(|i| (i.order, i.handle.clone()))
        .collect();
    sibs.sort_by_key(|(o, _)| *o);
    let mut handles: Vec<String> = sibs.into_iter().map(|(_, h)| h).collect();
    let idx = (new_order.max(0) as usize).min(handles.len());
    handles.insert(idx, placed.to_string());
    for (i, h) in handles.iter().enumerate() {
        let raw = xml_store::set_item_attrs(&tree.raw, h, &[("order", &i.to_string())])?;
        tree.apply_raw(raw)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn copy_tiny() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dest = std::env::temp_dir().join(format!("aa-tree-{}-{n}", std::process::id()));
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nw-1.5/tiny");
        copy_tree(&src, &dest);
        dest
    }

    fn copy_tree(src: &Path, dest: &Path) {
        fs::create_dir_all(dest).unwrap();
        for entry in fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let to = dest.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&entry.path(), &to);
            } else {
                fs::copy(entry.path(), to).unwrap();
            }
        }
    }

    #[test]
    fn outline_does_not_read_manuscripts() {
        let dir = copy_tiny();
        let full = NwProject::open(&dir).unwrap();
        let outline = NwProject::open_outline(&dir).unwrap();
        assert!(!full.documents.is_empty());
        assert!(outline.documents.is_empty());
        assert!(outline.lock.is_none());
        assert!(outline.toc.is_empty());
        assert_eq!(outline.tree.items.len(), full.tree.items.len());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn create_scene_then_trash() {
        let dir = copy_tiny();
        let mut p = NwProject::open(&dir).unwrap();
        let scene = p
            .create_item(ItemSpec {
                parent: Some("aaaaaaaaaaaaa".into()),
                item_type: ItemType::File,
                class: ItemClass::Novel,
                layout: Some(ItemLayout::Document),
                name: "New scene".into(),
                heading: None,
            })
            .unwrap();
        assert_eq!(scene.item_type, ItemType::File);
        assert!(dir
            .join(CONTENT_DIR)
            .join(format!("{}.nwd", scene.handle))
            .is_file());
        p.delete_item(&scene.handle).unwrap();
        let trashed = p.tree.item(&scene.handle).unwrap();
        assert_eq!(trashed.class, ItemClass::Novel);
        let trash = p
            .tree
            .items
            .iter()
            .find(|i| i.class == ItemClass::Trash)
            .unwrap();
        assert_eq!(trashed.parent.as_deref(), Some(trash.handle.as_str()));
        assert!(dir
            .join(CONTENT_DIR)
            .join(format!("{}.nwd", scene.handle))
            .is_file());
        p.empty_trash().unwrap();
        assert!(p.tree.item(&scene.handle).is_none());
        assert!(!dir
            .join(CONTENT_DIR)
            .join(format!("{}.nwd", scene.handle))
            .exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn move_item_reorders_and_rejects_cycle() {
        let dir = copy_tiny();
        let mut p = NwProject::open(&dir).unwrap();
        let novel = "aaaaaaaaaaaaa";
        let a = p
            .create_item(ItemSpec {
                parent: Some(novel.into()),
                item_type: ItemType::File,
                class: ItemClass::Novel,
                layout: Some(ItemLayout::Document),
                name: "A".into(),
                heading: Some("H2".into()),
            })
            .unwrap();
        let b = p
            .create_item(ItemSpec {
                parent: Some(novel.into()),
                item_type: ItemType::File,
                class: ItemClass::Novel,
                layout: Some(ItemLayout::Document),
                name: "B".into(),
                heading: Some("H2".into()),
            })
            .unwrap();
        p.move_item(&b.handle, Some(novel), 0).unwrap();
        let kids: Vec<_> = p
            .tree
            .items
            .iter()
            .filter(|i| i.parent.as_deref() == Some(novel))
            .collect();
        let first = kids.iter().min_by_key(|i| i.order).unwrap();
        assert_eq!(first.handle, b.handle);
        let err = p.move_item(novel, Some(&a.handle), 0).unwrap_err();
        assert!(err.to_string().contains("cycle") || err.to_string().contains("parent"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_title_chapter_and_nested_scene() {
        let dir = copy_tiny();
        let mut p = NwProject::open(&dir).unwrap();
        let novel = "aaaaaaaaaaaaa";

        let title = p
            .create_item(ItemSpec {
                parent: Some(novel.into()),
                item_type: ItemType::File,
                class: ItemClass::Novel,
                layout: Some(ItemLayout::Document),
                name: "Title Page".into(),
                heading: Some("H1".into()),
            })
            .unwrap();
        assert_eq!(title.meta.heading.as_deref(), Some("H1"));
        let title_body =
            fs::read_to_string(dir.join(CONTENT_DIR).join(format!("{}.nwd", title.handle)))
                .unwrap();
        assert!(title_body.contains("# Title Page\n"));

        let chapter = p
            .create_item(ItemSpec {
                parent: Some(novel.into()),
                item_type: ItemType::File,
                class: ItemClass::Novel,
                layout: Some(ItemLayout::Document),
                name: "Chapter One".into(),
                heading: Some("H2".into()),
            })
            .unwrap();
        assert_eq!(chapter.meta.heading.as_deref(), Some("H2"));
        let chapter_body = fs::read_to_string(
            dir.join(CONTENT_DIR)
                .join(format!("{}.nwd", chapter.handle)),
        )
        .unwrap();
        assert!(chapter_body.contains("## Chapter One\n"));

        let scene = p
            .create_item(ItemSpec {
                parent: Some(chapter.handle.clone()),
                item_type: ItemType::File,
                class: ItemClass::Novel,
                layout: Some(ItemLayout::Document),
                name: "The Door".into(),
                heading: Some("H3".into()),
            })
            .unwrap();
        assert_eq!(scene.parent.as_deref(), Some(chapter.handle.as_str()));
        assert_eq!(scene.meta.heading.as_deref(), Some("H3"));
        let scene_body =
            fs::read_to_string(dir.join(CONTENT_DIR).join(format!("{}.nwd", scene.handle)))
                .unwrap();
        assert!(scene_body.contains("### The Door\n"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_nwd_parses_nwx_at_most_twice() {
        let dir = copy_tiny();
        let nwx = dir.join(PROJECT_FILE);
        let raw = fs::read_to_string(&nwx).unwrap();
        let raw = raw
            .replace("<project ", "<!-- keep me -->\n  <project ")
            .replace("<content ", "<content xUnknown=\"keep\" ");
        fs::write(&nwx, raw).unwrap();
        let mut p = NwProject::open(&dir).unwrap();

        let before = crate::nwx::APPLY_RAW_CALLS.with(|c| c.get());
        p.write_nwd("bbbbbbbbbbbbb", "### Door\n\nOne two three four five.\n")
            .unwrap();
        let calls = crate::nwx::APPLY_RAW_CALLS.with(|c| c.get()) - before;
        eprintln!("apply_raw calls for one write_nwd: {calls}");
        // counts+totals (one parse) + touch_save (one parse)
        assert!(calls <= 2, "write_nwd parsed nwProject.nwx {calls} times");

        let item = p.tree.item("bbbbbbbbbbbbb").unwrap();
        assert_eq!(item.meta.word_count, Some(6));
        assert_eq!(item.meta.heading.as_deref(), Some("H3"));
        assert_eq!(p.tree.content.novel_words, Some(6));
        assert_eq!(p.tree.content.novel_chars, item.meta.char_count);
        assert_eq!(p.tree.content, p.tree.recompute_content_totals());

        let on_disk = fs::read_to_string(&nwx).unwrap();
        assert!(on_disk.contains("<!-- keep me -->"));
        assert!(on_disk.contains("xUnknown=\"keep\""));
        assert!(on_disk.contains("wordCount=\"6\""));
        assert!(on_disk.contains("saveCount=\"2\""));
        let reopened = NwProject::open(&dir).unwrap();
        assert_eq!(reopened.tree.content.novel_words, Some(6));
        let _ = fs::remove_dir_all(&dir);
    }
}
