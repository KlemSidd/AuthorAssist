//! `.nwd` files on disk that are not in `nwProject.nwx`.

use std::collections::HashSet;
use std::fs;

use aa_ipc::OrphanNwd;
use nw_format::{is_handle, NwProject, NwdDocument, CONTENT_DIR};

use crate::error::{Error, Result};
use crate::open::OpenUniverse;

pub fn list(open: &OpenUniverse) -> Result<Vec<OrphanNwd>> {
    let mut out = Vec::new();
    for book in &open.universe.books {
        let root = open.jail.resolve(&book.path)?;
        let project = match NwProject::open_outline(&root) {
            Ok(p) => p,
            Err(_) => continue,
        };
        let in_tree: HashSet<&str> = project
            .tree
            .items
            .iter()
            .map(|i| i.handle.as_str())
            .collect();
        let content = root.join(CONTENT_DIR);
        if !content.is_dir() {
            continue;
        }
        let mut handles = Vec::new();
        for entry in fs::read_dir(&content)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("nwd") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_handle(stem) || in_tree.contains(stem) {
                continue;
            }
            handles.push(stem.to_string());
        }
        handles.sort();
        for handle in handles {
            let rel = format!("{}/content/{handle}.nwd", book.path);
            let name = NwdDocument::read_file(content.join(format!("{handle}.nwd")))
                .ok()
                .and_then(|d| d.recovery.name);
            out.push(OrphanNwd {
                book_id: book.id.clone(),
                handle,
                rel,
                name,
            });
        }
    }
    Ok(out)
}

pub fn delete(open: &OpenUniverse, rel: &str) -> Result<()> {
    let (slug, handle) = crate::nwd::parse_book_nwd_rel(rel)?;
    let book = open
        .universe
        .books
        .iter()
        .find(|b| b.slug == slug || b.id == slug)
        .ok_or(Error::UnknownBook(slug))?;
    let root = open.jail.resolve(&book.path)?;
    let project = NwProject::open_outline(&root)?;
    if project.tree.item(&handle).is_some() {
        return Err(Error::InvalidPatch(
            "refusing to delete a scene that is still in the tree".into(),
        ));
    }
    let abs = open.jail.resolve(rel)?;
    if abs.is_file() {
        fs::remove_file(&abs)?;
    }
    Ok(())
}

pub fn restore(
    open: &mut OpenUniverse,
    book_id: &str,
    handle: &str,
    force: bool,
) -> Result<aa_ipc::ItemDto> {
    let book = open
        .universe
        .books
        .iter()
        .find(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))?
        .clone();
    let handle = handle.to_string();
    let item = crate::items::with_book(open, book_id, force, move |p| {
        p.adopt_file(&handle, None, "")
    })?;
    let _ = crate::index::rebuild_book_index(open, book_id);
    Ok(crate::items::item_dto(&book.path, &item))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::open::{close, create};
    use nw_format::atomic_write_str;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-orphan-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lists_and_restores_orphan_nwd() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let handle = "c0ffee0ffee00";
        let rel = format!("{}/content/{handle}.nwd", book.path);
        let abs = uni.root().join(&rel);
        atomic_write_str(&abs, "%%~name: Lost scene\n### Lost scene\n\nhi\n").unwrap();
        let orphans = list(&uni).unwrap();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].handle, handle);
        restore(&mut uni, &book.id, handle, false).unwrap();
        assert!(list(&uni).unwrap().is_empty());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }
}
