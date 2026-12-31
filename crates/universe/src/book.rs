//! Import a FileFormatSpec 1.5 project into `books/<slug>/`.

use std::fs;
use std::path::Path;

use aa_ipc::{BookRef, NodeRole, WorkPreset};
use nw_format::{NwProject, LOCK_FILE};

use crate::error::{Error, Result};
use crate::id::slugify;
use crate::open::{rfc3339_now, save_doc, OpenUniverse};

pub(crate) fn book_at(books: &[BookRef], index: usize) -> Result<&BookRef> {
    books
        .get(index)
        .ok_or_else(|| Error::UnknownBook(format!("index {index}")))
}

pub(crate) fn book_at_mut(books: &mut [BookRef], index: usize) -> Result<&mut BookRef> {
    books
        .get_mut(index)
        .ok_or_else(|| Error::UnknownBook(format!("index {index}")))
}

const SKIP_DIR_OR_FILE: &[&str] = &[".git", "meta", "cache", LOCK_FILE];

/// The project file parses and at least one scene file parses. Each scene is dropped.
fn confirm_copy(root: &Path) -> Result<()> {
    NwProject::open_outline(root)?;
    require_scenes(root)
}

fn require_scenes(root: &Path) -> Result<()> {
    let handles = nw_format::scan_content(root.join(nw_format::CONTENT_DIR))?;
    if handles.is_empty() {
        return Err(Error::NoNwdDocuments);
    }
    for handle in handles {
        nw_format::NwdDocument::read_file(
            root.join(nw_format::CONTENT_DIR)
                .join(format!("{handle}.nwd")),
        )?;
    }
    Ok(())
}

pub fn import_nw(open: &mut OpenUniverse, src: impl AsRef<Path>, slug: &str) -> Result<BookRef> {
    let src = fs::canonicalize(src.as_ref())?;
    if src.starts_with(open.root()) {
        return Err(Error::PathEscape(format!(
            "source is already inside the universe: {}",
            src.display()
        )));
    }

    let project = NwProject::open_outline(&src)?;
    require_scenes(&src)?;

    let title = project
        .tree
        .project
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Untitled");

    let slug = if slug.trim().is_empty() {
        slugify(title)?
    } else {
        slugify(slug.trim())?
    };

    reclaim_vacant_slug(open, &slug)?;

    let rel = format!("books/{slug}");
    let dest = open.jail.resolve(&rel)?;

    if let Err(e) = copy_book(&src, &dest) {
        let _ = fs::remove_dir_all(&dest);
        return Err(e);
    }

    // The copy must still be a 1.5 project. Each scene is read and dropped.
    if let Err(e) = confirm_copy(&dest) {
        let _ = fs::remove_dir_all(&dest);
        return Err(e);
    }

    let order = open
        .universe
        .books
        .iter()
        .map(|b| b.order)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let book = BookRef {
        id: slug.clone(),
        slug: slug.clone(),
        title: title.to_string(),
        order,
        path: rel,
        extra: Default::default(),
    };
    open.universe.books.push(book.clone());
    open.universe.updated_at = Some(rfc3339_now());
    if let Err(e) = save_doc(open.root(), &open.universe) {
        let _ = fs::remove_dir_all(&dest);
        open.universe.books.pop();
        return Err(e);
    }
    let _ = crate::index::rebuild_book_index(open, &book.id);
    Ok(book)
}

/// A new novel: today's seed and no `work.json`.
pub fn create_book(open: &mut OpenUniverse, title: &str, slug: &str) -> Result<BookRef> {
    create_work(open, title, slug, WorkPreset::Novel)
}

/// A new work of any form. The novel preset writes no `work.json`, so it is
/// the same as [`create_book`]. Every other preset seeds its outline and
/// writes the preset record, with roles on seeded story folders and front
/// matter.
pub fn create_work(
    open: &mut OpenUniverse,
    title: &str,
    slug: &str,
    preset: WorkPreset,
) -> Result<BookRef> {
    let title = title.trim();
    if title.is_empty() {
        return Err(Error::InvalidName);
    }
    let slug = if slug.trim().is_empty() {
        slugify(title)?
    } else {
        slugify(slug.trim())?
    };
    reclaim_vacant_slug(open, &slug)?;
    let rel = format!("books/{slug}");
    let dest = open.jail.resolve(&rel)?;
    fs::create_dir_all(&dest)?;
    nw_format::NwProject::create(
        &dest,
        nw_format::NewBook {
            name: title.to_string(),
            author: None,
            timestamp: None,
            scene_name: Some(scene_name(preset).into()),
            seed: seed_layout(preset),
        },
    )
    .inspect_err(|_| {
        let _ = fs::remove_dir_all(&dest);
    })?;
    let seeded = seeded_roles(&dest, preset);
    let order = open
        .universe
        .books
        .iter()
        .map(|b| b.order)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let book = BookRef {
        id: slug.clone(),
        slug: slug.clone(),
        title: title.to_string(),
        order,
        path: rel,
        extra: Default::default(),
    };
    open.universe.books.push(book.clone());
    open.universe.updated_at = Some(rfc3339_now());
    if let Err(e) = save_doc(open.root(), &open.universe) {
        let _ = fs::remove_dir_all(&dest);
        open.universe.books.pop();
        return Err(e);
    }
    crate::nwd::honor_book_lock(open, &slug, &dest, false)?;
    if preset != WorkPreset::Novel {
        let mut work = crate::work::preset(preset.form(), preset.collection_kind());
        for (role, handle) in seeded {
            work.nodes.insert(handle, crate::work::role_node(role));
        }
        if let Err(e) = crate::work::write_unchecked(open, &book, &work) {
            let _ = delete_book(open, &book.id);
            return Err(e);
        }
    }
    let _ = crate::index::rebuild_book_index(open, &book.id);
    Ok(book)
}

fn seed_layout(preset: WorkPreset) -> nw_format::SeedLayout {
    use nw_format::SeedLayout;
    match preset {
        WorkPreset::Novel | WorkPreset::Novella | WorkPreset::Custom => SeedLayout::Novel,
        WorkPreset::Novelette | WorkPreset::ShortStory | WorkPreset::Flash => {
            SeedLayout::ScenesOnly
        }
        WorkPreset::Serial => SeedLayout::Serial,
        WorkPreset::Collection => SeedLayout::StoryFolders,
        WorkPreset::CompiledCollection => SeedLayout::CompiledCollection,
    }
}

fn scene_name(preset: WorkPreset) -> &'static str {
    match preset {
        WorkPreset::Flash => "Piece",
        _ => "Scene",
    }
}

/// Roles for seeded items: the story folder of a collection written as
/// one, and the Introduction (second root document) of a compiled
/// collection. Read by position from the new outline, never by name.
fn seeded_roles(dest: &std::path::Path, preset: WorkPreset) -> Vec<(NodeRole, String)> {
    let Ok(tree) = nw_format::NwxTree::read_file(dest.join(nw_format::PROJECT_FILE)) else {
        return Vec::new();
    };
    let Some(root) = crate::work::novel_root_of(&tree.items) else {
        return Vec::new();
    };
    let mut top: Vec<&nw_format::NwxItem> = tree
        .items
        .iter()
        .filter(|i| i.parent.as_deref() == Some(root.handle.as_str()))
        .collect();
    top.sort_by_key(|i| i.order);
    match preset {
        WorkPreset::Collection => top
            .iter()
            .filter(|i| i.item_type == nw_format::ItemType::Folder)
            .map(|i| (NodeRole::Story, i.handle.clone()))
            .collect(),
        WorkPreset::CompiledCollection => top
            .iter()
            .filter(|i| i.item_type == nw_format::ItemType::File)
            .skip(1)
            .map(|i| (NodeRole::FrontMatter, i.handle.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

/// Remove a book from the universe, including its project folder and index.
/// Its id leaves every series shelf. A lock held by another app is left in
/// place and the book stays.
pub fn delete_book(open: &mut OpenUniverse, book_id: &str) -> Result<()> {
    let idx = open
        .universe
        .books
        .iter()
        .position(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))?;
    let book = book_at(&open.universe.books, idx)?.clone();
    let dest = open.jail.resolve(&book.path)?;
    refuse_foreign_lock(open, &dest)?;
    let series_before = open.universe.series.clone();
    let updated_before = open.universe.updated_at.clone();
    open.universe.books.remove(idx);
    if let Some(series) = open.universe.series.as_mut() {
        for shelf in series.iter_mut() {
            shelf.book_ids.retain(|id| *id != book.id);
        }
    }
    open.universe.updated_at = Some(rfc3339_now());
    if let Err(e) = save_doc(open.root(), &open.universe) {
        open.universe.books.insert(idx, book);
        open.universe.series = series_before;
        open.universe.updated_at = updated_before;
        return Err(e);
    }
    if dest.exists() {
        fs::remove_dir_all(&dest)?;
    }
    let index = open.jail.resolve(crate::index::index_rel(&book.id))?;
    match fs::remove_file(&index) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    open.book_locks.remove(&book.slug);
    open.book_locks.remove(&book.id);
    Ok(())
}

/// A same-slug book with no `.nwd` files is a shell. Drop it so the slug can
/// be used again. A book that still has a manuscript stays and reports
/// [`Error::AlreadyExists`].
fn reclaim_vacant_slug(open: &mut OpenUniverse, slug: &str) -> Result<()> {
    if let Some(book) = open
        .universe
        .books
        .iter()
        .find(|b| b.slug == slug || b.id == slug)
        .cloned()
    {
        let dest = open.jail.resolve(&book.path)?;
        if has_manuscript(&dest)? {
            return Err(Error::AlreadyExists(dest));
        }
        delete_book(open, &book.id)?;
    }
    let dest = open.jail.resolve(format!("books/{slug}"))?;
    if !dest.exists() {
        return Ok(());
    }
    if has_manuscript(&dest)? {
        return Err(Error::AlreadyExists(dest));
    }
    fs::remove_dir_all(dest)?;
    Ok(())
}

fn has_manuscript(dest: &Path) -> Result<bool> {
    let entries = match fs::read_dir(dest.join("content")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        if entry.file_name().to_string_lossy().ends_with(".nwd") {
            return Ok(true);
        }
    }
    Ok(false)
}

fn refuse_foreign_lock(open: &OpenUniverse, root: &Path) -> Result<()> {
    if !root.exists() {
        return Ok(());
    }
    let path = nw_format::ProjectLock::path(root);
    match nw_format::ProjectLock::read_file(&path) {
        Ok(existing) if existing.is_authorassist_on_host(&open.lock.host) => Ok(()),
        Ok(existing) => Err(Error::BookLocked {
            host: existing.host,
            app: existing.os_or_app,
            semver: existing.kernel_or_semver,
            unix_secs: existing.unix_secs,
        }),
        Err(nw_format::Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn copy_book(src: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    copy_tree(src, dest)
}

fn copy_tree(src: &Path, dest: &Path) -> Result<()> {
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if SKIP_DIR_OR_FILE.iter().any(|s| *s == name_str) || name_str.contains(".tmp.") {
            continue;
        }
        let ty = entry.file_type()?;
        if ty.is_symlink() {
            continue;
        }
        let from = entry.path();
        let to = dest.join(&name);
        if ty.is_dir() {
            fs::create_dir_all(&to)?;
            copy_tree(&from, &to)?;
        } else if ty.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{close, create};
    use nw_format::PROJECT_FILE;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nw-1.5")
    }

    fn tmp() -> PathBuf {
        // A counter as well as the clock: two calls in one test (universe and
        // source folder) must never share a directory.
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-import-{}-{n}-{seq}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn every_preset_is_a_valid_1_5_project_with_its_slots() {
        use aa_ipc::{WorkForm, WorkLevelKind};
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let cases = [
            (WorkPreset::Novel, WorkForm::Novel, 1usize, false),
            (WorkPreset::Novella, WorkForm::Novella, 1, true),
            (WorkPreset::Novelette, WorkForm::Novelette, 1, true),
            (WorkPreset::ShortStory, WorkForm::ShortStory, 1, true),
            (WorkPreset::Flash, WorkForm::Flash, 1, true),
            (WorkPreset::Serial, WorkForm::Serial, 1, true),
            (WorkPreset::Collection, WorkForm::Collection, 1, true),
            (
                WorkPreset::CompiledCollection,
                WorkForm::Collection,
                0,
                true,
            ),
            (WorkPreset::Custom, WorkForm::Custom, 1, true),
        ];
        for (i, (preset, form, slots, stored)) in cases.into_iter().enumerate() {
            let title = format!("Work {i}");
            let book = create_work(&mut uni, &title, "", preset).unwrap();
            let root = uni.root().join(&book.path);
            // Golden open, round trip, and ToC.
            let project = NwProject::open_outline(&root).unwrap();
            assert_eq!(project.tree.file_version, nw_format::FILE_VERSION);
            assert_eq!(project.tree.file_revision, Some(6));
            let toc = fs::read_to_string(root.join(nw_format::TOC_FILE)).unwrap();
            for item in project
                .tree
                .items
                .iter()
                .filter(|i| i.item_type == nw_format::ItemType::File)
            {
                assert!(root
                    .join("content")
                    .join(format!("{}.nwd", item.handle))
                    .is_file());
                assert!(
                    toc.contains(&item.handle),
                    "{preset:?} ToC misses {}",
                    item.name
                );
            }
            let raw = fs::read_to_string(root.join(PROJECT_FILE)).unwrap();
            let reparsed = nw_format::NwxTree::parse(&raw).unwrap();
            assert_eq!(reparsed.items.len(), project.tree.items.len());
            let info = crate::work::info(&uni, &book.id).unwrap();
            assert_eq!(info.stored, stored, "{preset:?}");
            assert_eq!(info.work.form, form, "{preset:?}");
            let index = crate::index::rebuild_book_index(&uni, &book.id).unwrap();
            assert_eq!(index.scenes.len(), slots, "{preset:?} slots");
            let outline = crate::work::book_outline(&uni, &book.id).unwrap();
            match preset {
                WorkPreset::Serial => {
                    assert!(outline
                        .iter()
                        .any(|n| n.level == Some(WorkLevelKind::Group)));
                    assert!(outline.iter().any(|n| n.level == Some(WorkLevelKind::Unit)));
                    assert_eq!(info.work.levels.unit.label, "Episode");
                }
                WorkPreset::Collection => {
                    let story = info
                        .work
                        .nodes
                        .values()
                        .filter(|n| n.role == Some(NodeRole::Story));
                    assert_eq!(story.count(), 1);
                }
                WorkPreset::CompiledCollection => {
                    assert!(info.work.is_compiled());
                    let front = info
                        .work
                        .nodes
                        .values()
                        .filter(|n| n.role == Some(NodeRole::FrontMatter));
                    assert_eq!(front.count(), 1);
                }
                WorkPreset::Flash => assert_eq!(info.work.levels.scene.label, "Piece"),
                _ => {}
            }
        }
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn novel_preset_matches_create_book_apart_from_handles() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let a = create_book(&mut uni, "Same", "a").unwrap();
        let b = create_work(&mut uni, "Same", "b", WorkPreset::Novel).unwrap();
        let shape = |rel: &str| {
            let tree =
                nw_format::NwxTree::read_file(uni.root().join(rel).join(PROJECT_FILE)).unwrap();
            tree.items
                .iter()
                .map(|i| (i.item_type, i.meta.heading.clone(), i.name.clone(), i.order))
                .collect::<Vec<_>>()
        };
        assert_eq!(shape(&a.path), shape(&b.path));
        assert!(!uni
            .root()
            .join(&b.path)
            .join(crate::work::WORK_FILE)
            .exists());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn lone_title_document_is_a_slot_only_for_short_forms() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        for (slug, preset) in [
            ("lone-a", WorkPreset::ShortStory),
            ("lone-b", WorkPreset::Flash),
        ] {
            let want = 1usize;
            let book = create_work(&mut uni, "Lone", slug, preset).unwrap();
            lone_title(&mut uni, &book);
            let index = crate::index::rebuild_book_index(&uni, &book.id).unwrap();
            assert_eq!(index.scenes.len(), want, "{preset:?}");
        }
        // A novel keeps today's rule: a title page is never a slot.
        let novel = create_work(&mut uni, "Lone novel", "", WorkPreset::ShortStory).unwrap();
        lone_title(&mut uni, &novel);
        fs::remove_file(uni.root().join(&novel.path).join(crate::work::WORK_FILE)).unwrap();
        let index = crate::index::rebuild_book_index(&uni, &novel.id).unwrap();
        assert_eq!(index.scenes.len(), 0);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    /// Leave only the H1 title document, with prose under its heading.
    fn lone_title(uni: &mut OpenUniverse, book: &BookRef) {
        let tree =
            nw_format::NwxTree::read_file(uni.root().join(&book.path).join(PROJECT_FILE)).unwrap();
        let title = tree
            .items
            .iter()
            .find(|i| i.meta.heading.as_deref() == Some("H1"))
            .unwrap()
            .handle
            .clone();
        let scenes: Vec<String> = tree
            .items
            .iter()
            .filter(|i| i.item_type == nw_format::ItemType::File && i.handle != title)
            .map(|i| i.handle.clone())
            .collect();
        for h in scenes {
            crate::items::delete_item(uni, &book.id, &h, false).unwrap();
        }
        crate::items::empty_trash(uni, &book.id, false).unwrap();
        let rel = format!("{}/content/{title}.nwd", book.path);
        let read = crate::nwd::read_nwd(uni, &rel).unwrap();
        let next = format!("{}The whole story fits here.\n", read.text);
        crate::nwd::write_nwd(uni, &rel, &next, &read.hash, false).unwrap();
    }

    #[test]
    fn imports_tiny_and_updates_universe_json() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let book = import_nw(&mut uni, fixtures().join("tiny"), "").unwrap();
        assert_eq!(book.slug, "tiny-book");
        assert_eq!(book.id, "tiny-book");
        assert_eq!(book.title, "Tiny Book");
        assert_eq!(book.order, 1);
        assert_eq!(book.path, "books/tiny-book");
        assert_eq!(uni.universe.books.len(), 1);

        let dest = uni.root().join("books/tiny-book");
        assert!(dest.join(PROJECT_FILE).is_file());
        assert!(dest.join("content/bbbbbbbbbbbbb.nwd").is_file());
        assert!(!dest.join(LOCK_FILE).exists());
        let src_nwx = fs::read(fixtures().join("tiny").join(PROJECT_FILE)).unwrap();
        let dest_nwx = fs::read(dest.join(PROJECT_FILE)).unwrap();
        assert_eq!(src_nwx, dest_nwx);

        close(&uni).unwrap();
        let reopened = crate::open::open(uni.root(), false).unwrap();
        assert_eq!(reopened.universe.books.len(), 1);
        assert_eq!(reopened.universe.books[0].slug, "tiny-book");
        close(&reopened).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn duplicate_slug_is_refused() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        import_nw(&mut uni, fixtures().join("tiny"), "tiny-book").unwrap();
        let err = import_nw(&mut uni, fixtures().join("tiny"), "tiny-book").unwrap_err();
        assert!(matches!(err, Error::AlreadyExists(_)));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn refuses_md_content() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let src = tmp();
        fs::create_dir_all(src.join("content")).unwrap();
        fs::copy(
            fixtures().join("tiny/nwProject.nwx"),
            src.join("nwProject.nwx"),
        )
        .unwrap();
        fs::write(src.join("content/aaaaaaaaaaaaa.md"), "# no\n").unwrap();
        let err = import_nw(&mut uni, &src, "md-book").unwrap_err();
        assert!(matches!(
            err,
            Error::Format(nw_format::Error::MdNotSupported)
        ));
        assert!(!uni.root().join("books/md-book").exists());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
        let _ = fs::remove_dir_all(&src);
    }

    #[test]
    fn refuses_pre_1_5() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let src = tmp();
        fs::write(
            src.join("nwProject.nwx"),
            "<novelWriterXML fileVersion=\"1.4\"></novelWriterXML>\n",
        )
        .unwrap();
        fs::create_dir_all(src.join("content")).unwrap();
        let err = import_nw(&mut uni, &src, "old").unwrap_err();
        assert!(matches!(
            err,
            Error::Format(nw_format::Error::UnsupportedFileVersion(_))
        ));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
        let _ = fs::remove_dir_all(&src);
    }

    #[test]
    fn create_book_writes_1_5_and_scene() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        assert_eq!(book.slug, "the-wake");
        assert_eq!(book.path, "books/the-wake");
        assert!(uni
            .root()
            .join("books/the-wake")
            .join(PROJECT_FILE)
            .is_file());
        let project = nw_format::NwProject::open(uni.root().join("books/the-wake")).unwrap();
        assert_eq!(project.tree.file_version, "1.5");
        assert_eq!(project.tree.hex_version.as_deref(), Some("0x0"));
        assert!(project.tree.items.iter().any(|i| {
            i.item_type == nw_format::ItemType::File && i.meta.heading.as_deref() == Some("H1")
        }));
        assert!(project.tree.items.iter().any(|i| {
            i.item_type == nw_format::ItemType::File
                && i.meta.heading.as_deref() == Some("H2")
                && i.name == "Chapter"
        }));
        assert!(project
            .tree
            .items
            .iter()
            .any(|i| i.item_type == nw_format::ItemType::File && i.name == "Scene"));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn delete_book_removes_the_record_folder_and_index() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let root = uni.root().to_path_buf();
        let index = root
            .join(".authorassist/index")
            .join(format!("{}.json", book.id));
        assert!(index.is_file());
        assert!(root
            .join("books/the-wake/content")
            .read_dir()
            .unwrap()
            .next()
            .is_some());
        delete_book(&mut uni, "the-wake").unwrap();
        assert!(uni.universe.books.is_empty());
        assert!(!root.join("books/the-wake").exists());
        assert!(!index.exists());
        close(&uni).unwrap();
        let reopened = crate::open::open(&root, false).unwrap();
        assert!(reopened.universe.books.is_empty());
        close(&reopened).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn delete_book_leaves_every_series_shelf_and_keeps_other_books() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let wake = create_book(&mut uni, "The Wake", "").unwrap();
        let tide = create_book(&mut uni, "The Tide", "").unwrap();
        uni.universe.series = Some(vec![
            aa_ipc::SeriesRef {
                id: "s-sea".into(),
                name: "Sea".into(),
                book_ids: vec![wake.id.clone(), tide.id.clone()],
                extra: Default::default(),
            },
            aa_ipc::SeriesRef {
                id: "s-again".into(),
                name: "Again".into(),
                book_ids: vec![wake.id.clone()],
                extra: Default::default(),
            },
        ]);
        save_doc(uni.root(), &uni.universe).unwrap();
        delete_book(&mut uni, &wake.id).unwrap();
        let root = uni.root().to_path_buf();
        assert!(root.join("books/the-tide").join(PROJECT_FILE).is_file());
        close(&uni).unwrap();
        let reopened = crate::open::open(&root, false).unwrap();
        let ids: Vec<_> = reopened
            .universe
            .books
            .iter()
            .map(|b| b.id.clone())
            .collect();
        assert_eq!(ids, vec![tide.id.clone()]);
        let series = reopened.universe.series.clone().unwrap();
        assert_eq!(series[0].book_ids, vec![tide.id.clone()]);
        assert!(series[1].book_ids.is_empty());
        close(&reopened).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn vacant_shell_can_be_created_again() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        create_book(&mut uni, "Mara's Harbor", "").unwrap();
        let content = uni.root().join("books/maras-harbor/content");
        for entry in fs::read_dir(&content).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("nwd") {
                fs::remove_file(path).unwrap();
            }
        }
        let again = create_book(&mut uni, "Mara's Harbor", "").unwrap();
        assert_eq!(again.slug, "maras-harbor");
        assert_eq!(uni.universe.books.len(), 1);
        assert!(has_nwd(&content));
        let err = create_book(&mut uni, "Mara's Harbor", "").unwrap_err();
        assert!(matches!(err, Error::AlreadyExists(_)));
        assert_eq!(uni.universe.books.len(), 1);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn foreign_lock_keeps_the_book() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        create_book(&mut uni, "The Wake", "").unwrap();
        let book = uni.root().join("books/the-wake");
        fs::write(book.join(LOCK_FILE), "other-host;Linux;6.8.0;111\n").unwrap();
        let err = delete_book(&mut uni, "the-wake").unwrap_err();
        assert!(matches!(err, Error::BookLocked { .. }));
        assert_eq!(uni.universe.books.len(), 1);
        assert!(book.join(PROJECT_FILE).is_file());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    fn has_nwd(content: &Path) -> bool {
        fs::read_dir(content).unwrap().any(|entry| {
            entry
                .unwrap()
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                == Some("nwd")
        })
    }
}
