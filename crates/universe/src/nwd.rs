//! `nwd_read` / `nwd_write` with path jail, expected_hash, and `nwProject.lock`.

use std::fs;

use aa_ipc::{DocStub, NwdRead, WriteAck};
use nw_format::{is_handle, ItemType, NwProject, NwdDocument, ProjectLock};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::open::OpenUniverse;

pub fn content_hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn parse_book_nwd_rel(rel: &str) -> Result<(String, String)> {
    match locate_nwd(rel)? {
        ManuscriptRel::Book { slug, handle } => Ok((slug, handle)),
        ManuscriptRel::Holdings { .. } => Err(Error::NotNwd(rel.replace('\\', "/"))),
    }
}

enum ManuscriptRel {
    Book { slug: String, handle: String },
    Holdings { handle: String },
}

fn locate_nwd(rel: &str) -> Result<ManuscriptRel> {
    let rel = rel.replace('\\', "/");
    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    let handle_of = |file: &str| -> Result<String> {
        let handle = file
            .strip_suffix(".nwd")
            .ok_or_else(|| Error::NotNwd(rel.clone()))?;
        if !is_handle(handle) {
            return Err(Error::NotNwd(rel.clone()));
        }
        Ok(handle.to_string())
    };
    match parts.as_slice() {
        ["books", slug, "content", file] => {
            return Ok(ManuscriptRel::Book {
                slug: (*slug).to_string(),
                handle: handle_of(file)?,
            });
        }
        ["holdings", "content", file] => {
            return Ok(ManuscriptRel::Holdings {
                handle: handle_of(file)?,
            });
        }
        _ => {}
    }
    Err(Error::NotNwd(rel))
}

pub fn list_docs(open: &OpenUniverse, book_id: &str) -> Result<Vec<DocStub>> {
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
    let mut out = Vec::new();
    for item in &project.tree.items {
        if item.item_type != ItemType::File {
            continue;
        }
        let rel = format!("{}/content/{}.nwd", book.path, item.handle);
        let abs = open.jail.resolve(&rel)?;
        if !abs.is_file() {
            continue;
        }
        out.push(DocStub {
            book_id: book.id.clone(),
            handle: item.handle.clone(),
            name: item.name.clone(),
            rel,
        });
    }
    Ok(out)
}

pub fn read_nwd(open: &OpenUniverse, rel: &str) -> Result<NwdRead> {
    match locate_nwd(rel)? {
        ManuscriptRel::Book { slug, .. } => {
            if !open
                .universe
                .books
                .iter()
                .any(|b| b.slug == slug || b.id == slug)
            {
                return Err(Error::UnknownBook(slug));
            }
        }
        ManuscriptRel::Holdings { .. } => {
            let root = open.jail.resolve("holdings")?;
            if !root.join(nw_format::PROJECT_FILE).is_file() {
                return Err(Error::NotNwd(rel.replace('\\', "/")));
            }
        }
    }
    let abs = open.jail.resolve(rel)?;
    if abs.extension().is_some_and(|e| e == "md") {
        return Err(nw_format::Error::MdNotSupported.into());
    }
    let doc = NwdDocument::read_file(&abs)?;
    let hash = content_hash(&doc.body);
    Ok(NwdRead {
        rel: rel.replace('\\', "/"),
        text: doc.body,
        hash,
    })
}

pub fn write_nwd(
    open: &mut OpenUniverse,
    rel: &str,
    contents: &str,
    expected_hash: &str,
    clear_lock: bool,
) -> Result<WriteAck> {
    let located = locate_nwd(rel)?;
    let (project_root, handle, rebuild_slug) = match located {
        ManuscriptRel::Book { slug, handle } => {
            let book = open
                .universe
                .books
                .iter()
                .find(|b| b.slug == slug || b.id == slug)
                .ok_or_else(|| Error::UnknownBook(slug.clone()))?
                .clone();
            let book_root = open.jail.resolve(&book.path)?;
            honor_book_lock(open, &slug, &book_root, clear_lock)?;
            (book_root, handle, Some(slug))
        }
        ManuscriptRel::Holdings { handle } => {
            let root = open.jail.resolve("holdings")?;
            if !root.join(nw_format::PROJECT_FILE).is_file() {
                return Err(Error::NotNwd(rel.replace('\\', "/")));
            }
            honor_book_lock(open, "holdings", &root, clear_lock)?;
            (root, handle, None)
        }
    };

    let abs = open.jail.resolve(rel)?;
    let current = NwdDocument::read_file(&abs)?;
    let on_disk = content_hash(&current.body);
    if on_disk != expected_hash {
        return Err(Error::Stale(rel.to_string()));
    }

    let mut project = NwProject::open_outline(&project_root)?;
    project.write_nwd(&handle, contents)?;
    let written = NwdDocument::read_file(&abs)?;
    if let Some(slug) = rebuild_slug {
        let _ = crate::index::rebuild_book_index(open, &slug);
    }
    Ok(WriteAck {
        hash: content_hash(&written.body),
    })
}

pub fn clear_book_lock(open: &OpenUniverse, book_id: &str) -> Result<()> {
    let root = if book_id == "holdings" {
        open.jail.resolve("holdings")?
    } else {
        let book = open
            .universe
            .books
            .iter()
            .find(|b| b.id == book_id || b.slug == book_id)
            .ok_or_else(|| Error::UnknownBook(book_id.to_string()))?;
        open.jail.resolve(&book.path)?
    };
    let path = ProjectLock::path(&root);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn honor_book_lock(
    open: &mut OpenUniverse,
    slug: &str,
    book_root: &std::path::Path,
    force: bool,
) -> Result<()> {
    let path = ProjectLock::path(book_root);
    let session = open
        .book_locks
        .get(slug)
        .cloned()
        .unwrap_or_else(ProjectLock::current);
    match ProjectLock::read_file(&path) {
        Ok(existing) if existing == session => {
            open.book_locks.insert(slug.to_string(), session);
            Ok(())
        }
        Ok(existing) if force || existing.is_authorassist_on_host(&open.lock.host) => {
            session.write_file(&path)?;
            open.book_locks.insert(slug.to_string(), session);
            Ok(())
        }
        Ok(existing) => Err(Error::BookLocked {
            host: existing.host,
            app: existing.os_or_app,
            semver: existing.kernel_or_semver,
            unix_secs: existing.unix_secs,
        }),
        Err(nw_format::Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            session.write_file(&path)?;
            open.book_locks.insert(slug.to_string(), session);
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

/// Take or adopt `nwProject.lock` for every book. Foreign locks are left
/// in place (later writes still refuse until the user clears them).
pub(crate) fn claim_book_locks(open: &mut OpenUniverse) {
    let books = open.universe.books.clone();
    for book in books {
        let Ok(root) = open.jail.resolve(&book.path) else {
            continue;
        };
        let _ = honor_book_lock(open, &book.slug, &root, false);
    }
    if let Ok(root) = open.jail.resolve("holdings") {
        if root.join(nw_format::PROJECT_FILE).is_file() {
            let _ = honor_book_lock(open, "holdings", &root, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::import_nw;
    use crate::open::{close, create};
    use nw_format::{ProjectLock, LOCK_FILE};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nw-1.5")
    }

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-nwd-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn imported() -> (crate::open::OpenUniverse, PathBuf, String) {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        import_nw(&mut uni, fixtures().join("tiny"), "").unwrap();
        let rel = "books/tiny-book/content/bbbbbbbbbbbbb.nwd".to_string();
        (uni, parent, rel)
    }

    #[test]
    fn round_trip_body_and_hash() {
        let (mut uni, parent, rel) = imported();
        let read = read_nwd(&uni, &rel).unwrap();
        assert!(read.text.contains("Hello tiny world"));
        assert!(!read.text.starts_with("%%~"));
        let next = format!("{}Extra line.\n", read.text);
        let ack = write_nwd(&mut uni, &rel, &next, &read.hash, false).unwrap();
        let again = read_nwd(&uni, &rel).unwrap();
        assert_eq!(again.text, next);
        assert_eq!(again.hash, ack.hash);
        assert_ne!(again.hash, read.hash);
        let disk = std::fs::read_to_string(uni.root().join(&rel)).unwrap();
        assert!(disk.starts_with("%%~name: Opening\n"));
        assert!(disk.contains("Extra line."));
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn stale_hash_is_refused() {
        let (mut uni, parent, rel) = imported();
        let err = write_nwd(&mut uni, &rel, "x\n", "deadbeef", false).unwrap_err();
        assert!(matches!(err, Error::Stale(_)));
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn foreign_lock_is_honored() {
        let (mut uni, parent, rel) = imported();
        let book = uni.root().join("books/tiny-book");
        std::fs::write(book.join(LOCK_FILE), "other-host;Linux;6.8.0;111\n").unwrap();
        let read = read_nwd(&uni, &rel).unwrap();
        let err = write_nwd(&mut uni, &rel, &read.text, &read.hash, false).unwrap_err();
        assert!(matches!(err, Error::BookLocked { .. }));
        write_nwd(&mut uni, &rel, &read.text, &read.hash, true).unwrap();
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn close_releases_session_book_and_universe_locks() {
        let (mut uni, parent, rel) = imported();
        let read = read_nwd(&uni, &rel).unwrap();
        write_nwd(&mut uni, &rel, &read.text, &read.hash, false).unwrap();
        let book_lock = uni.root().join("books/tiny-book").join(LOCK_FILE);
        assert!(book_lock.is_file());
        assert!(crate::lock::UniverseLock::read(uni.root())
            .unwrap()
            .is_some());
        close(&uni).unwrap();
        assert!(!book_lock.exists());
        assert!(crate::lock::UniverseLock::read(uni.root())
            .unwrap()
            .is_none());
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn leftover_authorassist_lock_is_adopted() {
        let (mut uni, parent, rel) = imported();
        let book = uni.root().join("books/tiny-book");
        let mut stale = ProjectLock::current();
        stale.host = uni.lock.host.clone();
        stale.unix_secs = "1".into();
        stale.write_file(book.join(LOCK_FILE)).unwrap();
        let read = read_nwd(&uni, &rel).unwrap();
        write_nwd(&mut uni, &rel, &read.text, &read.hash, false).unwrap();
        crate::items::delete_item(&mut uni, "tiny-book", "bbbbbbbbbbbbb", false).unwrap();
        close(&uni).unwrap();
        assert!(!book.join(LOCK_FILE).exists());
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn close_clears_stale_authorassist_lock_without_session_map() {
        let (uni, parent, _) = imported();
        let book_lock = uni.root().join("books/tiny-book").join(LOCK_FILE);
        let mut stale = ProjectLock::current();
        stale.host = uni.lock.host.clone();
        stale.unix_secs = "1".into();
        stale.write_file(&book_lock).unwrap();
        assert!(uni.book_locks.is_empty());
        close(&uni).unwrap();
        assert!(!book_lock.exists());
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn close_leaves_foreign_book_lock() {
        let (mut uni, parent, rel) = imported();
        let read = read_nwd(&uni, &rel).unwrap();
        write_nwd(&mut uni, &rel, &read.text, &read.hash, false).unwrap();
        let book_lock = uni.root().join("books/tiny-book").join(LOCK_FILE);
        std::fs::write(&book_lock, "other-host;Linux;6.8.0;111\n").unwrap();
        close(&uni).unwrap();
        assert!(book_lock.is_file());
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn list_docs_stub() {
        let (uni, parent, _) = imported();
        let docs = list_docs(&uni, "tiny-book").unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].handle, "bbbbbbbbbbbbb");
        assert_eq!(docs[0].name, "Opening");
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }
}
