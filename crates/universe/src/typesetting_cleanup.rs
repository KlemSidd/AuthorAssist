//! Typesetting left the app on 2026-12-12 (#562). Opening a universe removes
//! what it stored: the book fields Typesetting and Publish kept in
//! `universe.json`, and the replica's `publish/` folder (themes, per-book
//! marks, cover images). Earlier copies stay in the writer's Git history and
//! S3 / Drive snapshots.
//!
//! An older build on another device may write a field back. The next open
//! removes it again; an open with nothing to remove writes nothing.

use std::fs;

use crate::error::Result;
use crate::open::{rfc3339_now, save_doc, OpenUniverse};

/// `books[]` keys that only typesetting and the retail ebook used.
const BOOK_KEYS: &[&str] = &[
    "language",
    "isbn",
    "copyrightYear",
    "trim",
    "paper",
    "hardcoverTrim",
    "themeId",
];

/// Replica folder that held themes, per-book marks, and cover images.
const PUBLISH_DIR: &str = "publish";

/// Remove the stored typesetting data. Returns whether anything was removed.
pub(crate) fn remove_typesetting_data(open: &mut OpenUniverse) -> Result<bool> {
    let mut removed = false;
    for book in &mut open.universe.books {
        for key in BOOK_KEYS {
            removed |= book.extra.remove(*key).is_some();
        }
    }
    if removed {
        open.universe.updated_at = Some(rfc3339_now());
        save_doc(open.root(), &open.universe)?;
    }
    let publish = open.root().join(PUBLISH_DIR);
    if let Ok(meta) = fs::symlink_metadata(&publish) {
        // A link is removed, never followed out of the replica. A folder that
        // cannot be removed now is tried again on the next open.
        let gone = if meta.is_dir() {
            fs::remove_dir_all(&publish)
        } else {
            fs::remove_file(&publish)
        };
        removed |= gone.is_ok();
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use serde_json::Value;

    use crate::open::{close, create, open};

    fn tmp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aa-typeset-cleanup-{}-{}",
            std::process::id(),
            crate::id::new_ulid().unwrap()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn raw(root: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(root.join("universe.json")).unwrap()).unwrap()
    }

    /// Write what an older build stored: every removed book key, a key this
    /// build keeps (`versionOf`), a key from a newer build, and `publish/`.
    fn seed_old_data(root: &Path) {
        let mut doc = raw(root);
        let book = doc["books"][0].as_object_mut().unwrap();
        for (key, value) in [
            ("language", "en-US"),
            ("isbn", "978-0-306-40615-7"),
            ("copyrightYear", "2024"),
            ("trim", "6x9"),
            ("paper", "cream"),
            ("hardcoverTrim", "6x9"),
            ("themeId", "THEME"),
            ("versionOf", "older-book"),
            ("futureKey", "kept"),
        ] {
            book.insert(key.into(), Value::String(value.into()));
        }
        std::fs::write(
            root.join("universe.json"),
            serde_json::to_string_pretty(&doc).unwrap(),
        )
        .unwrap();
        for rel in [
            "publish/themes/THEME/theme.json",
            "publish/books/the-wake.json",
            "publish/covers/the-wake/paperback",
        ] {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"old").unwrap();
        }
    }

    #[test]
    fn opening_removes_typesetting_data_and_keeps_everything_else() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        crate::book::create_book(&mut uni, "The Wake", "").unwrap();
        let root = uni.root().to_path_buf();
        close(&uni).unwrap();
        seed_old_data(&root);

        let uni = open(&root, false).unwrap();
        let book = &raw(&root)["books"][0];
        for key in super::BOOK_KEYS {
            assert!(book.get(*key).is_none(), "{key} is still stored");
        }
        assert_eq!(book["versionOf"], "older-book");
        assert_eq!(book["futureKey"], "kept");
        assert_eq!(book["title"], "The Wake");
        assert!(!root.join("publish").exists());
        assert!(root.join("books/the-wake/nwProject.nwx").is_file());
        close(&uni).unwrap();

        // Nothing left to remove: the next open writes nothing.
        let before = std::fs::read(root.join("universe.json")).unwrap();
        let uni = open(&root, false).unwrap();
        assert_eq!(std::fs::read(root.join("universe.json")).unwrap(), before);
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[cfg(unix)]
    #[test]
    fn a_publish_link_is_removed_without_following_it() {
        let parent = tmp();
        let uni = create(&parent, "Ember Sea").unwrap();
        let root = uni.root().to_path_buf();
        close(&uni).unwrap();
        let outside = parent.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep.txt"), b"keep").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("publish")).unwrap();

        let uni = open(&root, false).unwrap();
        assert!(std::fs::symlink_metadata(root.join("publish")).is_err());
        assert!(outside.join("keep.txt").is_file());
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }
}
