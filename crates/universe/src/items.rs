//! item_create / move / rename / delete / empty_trash and tag list.

use std::collections::BTreeSet;

use aa_ipc::{ItemCreate, ItemDto};
use nw_format::{ItemClass, ItemLayout, ItemSpec, ItemType, NwProject, NwxItem};

use crate::error::{Error, Result};
use crate::nwd::honor_book_lock;
use crate::open::{rfc3339_now, save_doc, OpenUniverse};

fn book_root(open: &OpenUniverse, book_id: &str) -> Result<(String, std::path::PathBuf)> {
    let book = open
        .universe
        .books
        .iter()
        .find(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))?;
    let slug = book.slug.clone();
    let path = book.path.clone();
    let root = open.jail.resolve(&path)?;
    Ok((slug, root))
}

pub(crate) fn item_dto(book_path: &str, item: &NwxItem) -> ItemDto {
    let rel = if item.item_type == ItemType::File {
        Some(format!("{}/content/{}.nwd", book_path, item.handle))
    } else {
        None
    };
    ItemDto {
        handle: item.handle.clone(),
        parent: item.parent.clone(),
        order: item.order,
        item_type: item.item_type.as_str().to_string(),
        class: item.class.as_str().to_string(),
        layout: item.layout.map(|l| l.as_str().to_string()),
        name: item.name.clone(),
        rel,
        word_count: item.meta.word_count,
        heading: item.meta.heading.clone(),
    }
}

fn parse_spec(spec: ItemCreate) -> Result<ItemSpec> {
    let item_type = ItemType::parse(&spec.item_type)
        .ok_or_else(|| Error::Format(nw_format::Error::Xml("unknown item type".into())))?;
    let class = ItemClass::parse(&spec.class)
        .ok_or_else(|| Error::Format(nw_format::Error::Xml("unknown item class".into())))?;
    let layout = spec.layout.as_deref().and_then(ItemLayout::parse);
    let parent = spec.parent.filter(|p| p != "None" && !p.is_empty());
    Ok(ItemSpec {
        parent,
        item_type,
        class,
        layout,
        name: nw_format::one_line_name(&spec.name),
        heading: spec.heading,
    })
}

pub(crate) fn with_book<T>(
    open: &mut OpenUniverse,
    book_id: &str,
    force: bool,
    f: impl FnOnce(&mut NwProject) -> nw_format::Result<T>,
) -> Result<T> {
    let (slug, root) = book_root(open, book_id)?;
    honor_book_lock(open, &slug, &root, force)?;
    let mut project = NwProject::open_outline(&root)?;
    let out = f(&mut project)?;
    Ok(out)
}

pub fn tree(open: &OpenUniverse, book_id: &str) -> Result<Vec<ItemDto>> {
    let book_id = crate::work::split_scope(book_id).0;
    let book = open
        .universe
        .books
        .iter()
        .find(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))?
        .clone();
    let root = open.jail.resolve(&book.path)?;
    let project = NwProject::open_outline(&root)?;
    let items = nw_format::attach_unreachable_items(&project.tree.items);
    Ok(items.iter().map(|i| item_dto(&book.path, i)).collect())
}

/// Items in the order the outline shows: each parent, then its children by
/// `order`. Roots keep a stable order among themselves.
pub fn in_outline_order(tree: &[ItemDto]) -> Vec<ItemDto> {
    let handles: BTreeSet<&str> = tree.iter().map(|item| item.handle.as_str()).collect();
    let mut roots: Vec<&ItemDto> = tree
        .iter()
        .filter(|item| match item.parent.as_deref() {
            None | Some("") | Some("None") => true,
            Some(parent) => !handles.contains(parent),
        })
        .collect();
    roots.sort_by(|a, b| a.order.cmp(&b.order).then(a.handle.cmp(&b.handle)));
    let mut out = Vec::with_capacity(tree.len());
    let mut seen = BTreeSet::new();
    for root in roots {
        walk_outline(tree, root, &mut seen, &mut out);
    }
    for item in tree {
        if seen.insert(item.handle.clone()) {
            out.push(item.clone());
        }
    }
    out
}

fn walk_outline(
    tree: &[ItemDto],
    item: &ItemDto,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<ItemDto>,
) {
    if !seen.insert(item.handle.clone()) {
        return;
    }
    out.push(item.clone());
    let mut kids: Vec<&ItemDto> = tree
        .iter()
        .filter(|kid| kid.parent.as_deref() == Some(item.handle.as_str()))
        .collect();
    kids.sort_by(|a, b| a.order.cmp(&b.order).then(a.handle.cmp(&b.handle)));
    for kid in kids {
        walk_outline(tree, kid, seen, out);
    }
}

pub fn create_item(
    open: &mut OpenUniverse,
    book_id: &str,
    spec: ItemCreate,
    force: bool,
) -> Result<ItemDto> {
    let book = open
        .universe
        .books
        .iter()
        .find(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))?
        .clone();
    let parsed = parse_spec(spec)?;
    let item = with_book(open, book_id, force, move |p| p.create_item(parsed))?;
    let _ = crate::index::rebuild_book_index(open, book_id);
    Ok(item_dto(&book.path, &item))
}

pub fn move_item(
    open: &mut OpenUniverse,
    book_id: &str,
    handle: &str,
    new_parent: &str,
    new_order: i32,
    force: bool,
) -> Result<()> {
    let parent = if new_parent.is_empty() || new_parent == "None" {
        None
    } else {
        Some(new_parent)
    };
    with_book(open, book_id, force, |p| {
        p.move_item(handle, parent, new_order)
    })?;
    let _ = crate::index::rebuild_book_index(open, book_id);
    Ok(())
}

pub fn rename_item(
    open: &mut OpenUniverse,
    book_id: &str,
    handle: &str,
    name: &str,
    force: bool,
) -> Result<()> {
    let name = nw_format::one_line_name(name);
    if name.is_empty() {
        return Err(Error::InvalidName);
    }
    // The Novel root name is the book title. Document renames stay on that item.
    let novel_root = tree(open, book_id)?
        .iter()
        .any(|item| item.handle == handle && item.item_type == "ROOT" && item.class == "NOVEL");
    with_book(open, book_id, force, |project| {
        project.rename_item(handle, &name)
    })?;
    if novel_root {
        let book = open
            .universe
            .books
            .iter_mut()
            .find(|b| b.id == book_id || b.slug == book_id)
            .ok_or_else(|| Error::UnknownBook(book_id.to_string()))?;
        book.title = name.to_string();
        open.universe.updated_at = Some(rfc3339_now());
        save_doc(open.root(), &open.universe)?;
    }
    let _ = crate::index::rebuild_book_index(open, book_id);
    Ok(())
}

/// Rename a book. `books[].title`, the Novel root, and `<project><name>`
/// take the new title, so the Library and the outline agree. The slug, the
/// folder, and every handle stay. The title page is manuscript and is left
/// as the writer wrote it.
pub fn rename_book(open: &mut OpenUniverse, book_id: &str, title: &str) -> Result<aa_ipc::BookRef> {
    let title = title.trim();
    if title.is_empty() {
        return Err(Error::InvalidName);
    }
    let idx = open
        .universe
        .books
        .iter()
        .position(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))?;
    let id = crate::book::book_at(&open.universe.books, idx)?.id.clone();
    let root = tree(open, &id)?
        .into_iter()
        .find(|item| item.item_type == "ROOT" && item.class == "NOVEL")
        .map(|item| (item.handle, item.name));
    let (_, project_root) = book_root(open, &id)?;
    let old_project = NwProject::open_outline(&project_root)?.tree.project.name;
    with_book(open, &id, false, |project| match &root {
        Some((handle, _)) => project.rename_item(handle, title),
        None => project.set_project_name(title),
    })?;
    let old_title = std::mem::replace(
        &mut crate::book::book_at_mut(&mut open.universe.books, idx)?.title,
        title.to_string(),
    );
    let old_updated = open.universe.updated_at.replace(rfc3339_now());
    if let Err(e) = save_doc(open.root(), &open.universe) {
        // Put the project back so the outline and the Library still agree.
        crate::book::book_at_mut(&mut open.universe.books, idx)?.title = old_title;
        open.universe.updated_at = old_updated;
        let _ = with_book(open, &id, false, |project| {
            if let Some((handle, name)) = &root {
                project.rename_item(handle, name)?;
            }
            match old_project
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
            {
                Some(name) => project.set_project_name(name),
                None => Ok(()),
            }
        });
        return Err(e);
    }
    let _ = crate::index::rebuild_book_index(open, &id);
    Ok(crate::book::book_at(&open.universe.books, idx)?.clone())
}

pub fn delete_item(
    open: &mut OpenUniverse,
    book_id: &str,
    handle: &str,
    force: bool,
) -> Result<()> {
    with_book(open, book_id, force, |p| p.delete_item(handle))?;
    let _ = crate::index::rebuild_book_index(open, book_id);
    Ok(())
}

/// Split the current FILE at a confirmed cut. `below` becomes a new scene,
/// chapter, or act folder + remainder document. Current hash is checked.
pub fn split_item(
    open: &mut OpenUniverse,
    spec: &aa_ipc::ItemSplit,
) -> Result<aa_ipc::ItemSplitResult> {
    let name = nw_format::one_line_name(&spec.name);
    if name.is_empty() {
        return Err(Error::InvalidName);
    }
    let below = nw_format::unix_newlines(spec.below.trim_start_matches('\u{feff}'));
    if below.trim().is_empty() {
        return Err(Error::EmptySelection);
    }
    let above = nw_format::unix_newlines(spec.above.trim_start_matches('\u{feff}'));
    let rows = tree(open, &spec.book_id)?;
    let item = rows
        .iter()
        .find(|i| i.handle == spec.handle)
        .ok_or_else(|| Error::NotNwd(spec.handle.clone()))?
        .clone();
    if item.item_type != "FILE" {
        return Err(Error::NotNwd(spec.handle.clone()));
    }
    let rel = item
        .rel
        .clone()
        .ok_or_else(|| Error::NotNwd(spec.handle.clone()))?;
    let current = crate::nwd::read_nwd(open, &rel)?;
    if current.hash != spec.expected_hash {
        return Err(Error::Stale(rel.clone()));
    }
    let root_handle = rows
        .iter()
        .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
        .map(|i| i.handle.clone())
        .ok_or(Error::InvalidName)?;
    let top_order = top_level(&rows, &item, &root_handle).order;
    let item_order = item.order;
    let kind = spec.kind.trim().to_ascii_lowercase();
    let (parent, heading) = match kind.as_str() {
        "scene" => (
            item.parent.clone().unwrap_or_else(|| root_handle.clone()),
            "H3",
        ),
        "chapter" => (root_handle.clone(), "H2"),
        "act" => (root_handle.clone(), "H2"),
        _ => return Err(Error::InvalidName),
    };
    drop(rows);
    let hashes = if heading == "H2" { "##" } else { "###" };
    let below_body = crate::interchange::ensure_heading(below.trim(), hashes, &name);
    let new_parent = if kind == "act" {
        let folder = create_item(
            open,
            &spec.book_id,
            ItemCreate {
                parent: Some(root_handle.clone()),
                item_type: "FOLDER".into(),
                class: "NOVEL".into(),
                layout: None,
                name: name.to_string(),
                heading: None,
            },
            false,
        )?;
        let _ = move_item(
            open,
            &spec.book_id,
            &folder.handle,
            &root_handle,
            top_order + 1,
            false,
        );
        folder.handle
    } else {
        parent
    };
    let created = create_item(
        open,
        &spec.book_id,
        ItemCreate {
            parent: Some(new_parent.clone()),
            item_type: "FILE".into(),
            class: "NOVEL".into(),
            layout: Some("DOCUMENT".into()),
            name: name.to_string(),
            heading: Some(heading.into()),
        },
        false,
    )?;
    if kind != "act" {
        let _ = move_item(
            open,
            &spec.book_id,
            &created.handle,
            &new_parent,
            if kind == "scene" {
                item_order + 1
            } else {
                top_order + 1
            },
            false,
        );
    }
    let new_rel = created
        .rel
        .clone()
        .ok_or_else(|| Error::NotNwd(created.handle.clone()))?;
    let seed = crate::nwd::read_nwd(open, &new_rel)?;
    crate::nwd::write_nwd(open, &new_rel, &below_body, &seed.hash, false)?;
    let _ = current;
    let above_body = if above.ends_with('\n') || above.is_empty() {
        above
    } else {
        format!("{above}\n")
    };
    let ack = crate::nwd::write_nwd(open, &rel, &above_body, &spec.expected_hash, false)?;
    let item = tree(open, &spec.book_id)?
        .into_iter()
        .find(|i| i.handle == created.handle)
        .unwrap_or(created);
    Ok(aa_ipc::ItemSplitResult {
        item,
        hash: ack.hash,
    })
}

fn top_level<'a>(tree: &'a [ItemDto], item: &'a ItemDto, root: &str) -> &'a ItemDto {
    let mut cur = item;
    while let Some(p) = cur.parent.as_deref() {
        if p == root {
            return cur;
        }
        match tree.iter().find(|i| i.handle == p) {
            Some(parent) => cur = parent,
            None => break,
        }
    }
    cur
}

pub fn empty_trash(open: &mut OpenUniverse, book_id: &str, force: bool) -> Result<()> {
    with_book(open, book_id, force, |p| p.empty_trash())?;
    let _ = crate::index::rebuild_book_index(open, book_id);
    Ok(())
}

pub fn list_tags(open: &OpenUniverse, book_id: &str) -> Result<Vec<String>> {
    let index = crate::index::rebuild_book_index(open, book_id)?;
    let mut tags: Vec<String> = index.tags.into_iter().map(|t| t.name).collect();
    tags.sort();
    tags.dedup();
    Ok(tags)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::nwd::{read_nwd, write_nwd};
    use crate::open::{close, create as create_universe};
    use aa_ipc::ItemSplit;
    use nw_format::NwProject;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> std::path::PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-split-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn split_scene_writes_two_nwd_and_keeps_hash_gate() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let tree = tree(&uni, &book.id).unwrap();
        let scene = tree
            .iter()
            .find(|i| i.item_type == "FILE" && i.heading.as_deref() == Some("H3"))
            .cloned()
            .expect("scene");
        let rel = scene.rel.clone().unwrap();
        let read = read_nwd(&uni, &rel).unwrap();
        write_nwd(
            &mut uni,
            &rel,
            "### Scene\n\nAbove the cut.\n\nBelow the cut.\n",
            &read.hash,
            false,
        )
        .unwrap();
        let read = read_nwd(&uni, &rel).unwrap();
        let out = split_item(
            &mut uni,
            &ItemSplit {
                book_id: book.id.clone(),
                handle: scene.handle.clone(),
                expected_hash: read.hash.clone(),
                above: "### Scene\n\nAbove the cut.\n".into(),
                below: "Below the cut.\n".into(),
                kind: "scene".into(),
                name: "After".into(),
            },
        )
        .unwrap();
        assert_eq!(out.item.name, "After");
        assert_eq!(out.item.heading.as_deref(), Some("H3"));
        let upper = read_nwd(&uni, &rel).unwrap();
        assert!(upper.text.contains("Above the cut"));
        assert!(!upper.text.contains("Below the cut"));
        assert_eq!(upper.hash, out.hash);
        let lower = read_nwd(&uni, out.item.rel.as_deref().unwrap()).unwrap();
        assert!(lower.text.contains("Below the cut"));
        assert!(lower.text.contains("### After"));
        let stale = split_item(
            &mut uni,
            &ItemSplit {
                book_id: book.id.clone(),
                handle: scene.handle.clone(),
                expected_hash: read.hash,
                above: "x".into(),
                below: "y".into(),
                kind: "scene".into(),
                name: "Nope".into(),
            },
        );
        assert!(matches!(stale, Err(Error::Stale(_))));
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn rename_book_changes_the_title_and_keeps_slug_and_handles() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Shelf").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let before: Vec<_> = tree(&uni, &book.id)
            .unwrap()
            .into_iter()
            .map(|i| i.handle)
            .collect();
        let renamed = rename_book(&mut uni, &book.id, "  The Long Wake ").unwrap();
        assert_eq!(renamed.title, "The Long Wake");
        assert_eq!(renamed.slug, "the-wake");
        assert_eq!(renamed.path, "books/the-wake");
        let after = tree(&uni, &book.id).unwrap();
        assert_eq!(
            after.iter().map(|i| i.handle.clone()).collect::<Vec<_>>(),
            before
        );
        let root = after
            .iter()
            .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
            .unwrap();
        assert_eq!(root.name, "The Long Wake");
        let project = NwProject::open(uni.root().join(&book.path)).unwrap();
        assert_eq!(project.tree.project.name.as_deref(), Some("The Long Wake"));
        let root_path = uni.root().to_path_buf();
        close(&uni).unwrap();
        let reopened = crate::open::open(&root_path, false).unwrap();
        assert_eq!(reopened.universe.books[0].title, "The Long Wake");
        // The title page still says the old title, so publishing keeps the new one.
        assert_eq!(
            crate::epub::resolved_title(&reopened, &book.id).unwrap(),
            "The Long Wake"
        );
        let mut reopened = reopened;
        let err = rename_book(&mut reopened, &book.id, "  ").unwrap_err();
        assert!(matches!(err, Error::InvalidName));
        assert_eq!(reopened.universe.books[0].title, "The Long Wake");
        close(&reopened).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn renaming_the_novel_root_renames_the_book_and_keeps_the_slug() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Shelf").unwrap();
        let book = create_book(&mut uni, "Untitled", "").unwrap();
        let tree = tree(&uni, &book.id).unwrap();
        let root = tree
            .iter()
            .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
            .unwrap()
            .handle
            .clone();
        let chapter = tree
            .iter()
            .find(|i| i.heading.as_deref() == Some("H2"))
            .unwrap()
            .handle
            .clone();
        rename_item(&mut uni, &book.id, &root, "  Book 1  ", false).unwrap();
        assert_eq!(uni.universe.books[0].title, "Book 1");
        assert_eq!(uni.universe.books[0].slug, "untitled");
        assert_eq!(uni.universe.books[0].path, "books/untitled");
        let project = NwProject::open(uni.root().join(&book.path)).unwrap();
        assert_eq!(project.tree.project.name.as_deref(), Some("Book 1"));
        assert_eq!(project.tree.item(&root).unwrap().name, "Book 1");
        assert!(project.tree.raw.contains("<name>Book 1</name>"));

        rename_item(&mut uni, &book.id, &chapter, "Harbor", false).unwrap();
        assert_eq!(uni.universe.books[0].title, "Book 1");
        assert_eq!(
            NwProject::open(uni.root().join(&book.path))
                .unwrap()
                .tree
                .project
                .name
                .as_deref(),
            Some("Book 1")
        );

        let err = rename_item(&mut uni, &book.id, &root, "   ", false).unwrap_err();
        assert!(matches!(err, Error::InvalidName));
        assert_eq!(uni.universe.books[0].title, "Book 1");

        rename_item(&mut uni, &book.id, &root, "A & B", false).unwrap();
        assert_eq!(uni.universe.books[0].title, "A & B");
        let project = NwProject::open(uni.root().join(&book.path)).unwrap();
        assert_eq!(project.tree.project.name.as_deref(), Some("A & B"));
        assert_eq!(project.tree.item(&root).unwrap().name, "A & B");
        assert!(project.tree.raw.contains("<name>A &amp; B</name>"));
        assert!(!project.tree.raw.contains("<name>A & B</name>"));

        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }
}
