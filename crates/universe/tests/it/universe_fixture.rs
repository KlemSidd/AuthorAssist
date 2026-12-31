#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable,
        clippy::indexing_slicing,
        clippy::get_unwrap,
    )
)]

//! Golden `fixtures/universe/` — ember-sea-like tree for tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use universe::{
    book_tree, close, list_compendium, load_doc, open, read_compendium, resolve_compendium,
    GITIGNORE, UNIVERSE_FILE,
};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/universe")
}

fn tmp() -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-uni-fix-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_tree(src: &Path, dest: &Path) {
    fs::create_dir_all(dest).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let to = dest.join(&name);
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

#[test]
fn source_pins_authorassist_universe() {
    let src = fs::read_to_string(fixtures().join("SOURCE.txt")).unwrap();
    assert!(src.contains("AuthorAssist universe fixture"));
    assert!(src.contains("a universe, not only a 1.5 book"));
    assert!(src.contains("FileFormatSpec 1.5"));
}

#[test]
fn fixture_has_no_secrets_locks_or_indexes() {
    let root = fixtures();
    assert!(!root.join(".authorassist").exists());
    assert!(!root.join("books/the-wake/nwProject.lock").exists());
    assert!(!root.join("auth.json").exists());
    let gi = fs::read_to_string(root.join(".gitignore")).unwrap();
    assert_eq!(gi, GITIGNORE);
}

#[test]
fn load_doc_is_read_only() {
    let u = load_doc(fixtures()).unwrap();
    assert_eq!(u.id, "fixture-ember-sea");
    assert_eq!(u.name, "Ember Sea");
    assert_eq!(u.books.len(), 1);
    assert_eq!(u.books[0].path, "books/the-wake");
    assert!(!fixtures().join(".authorassist/universe.lock").exists());
}

#[test]
fn copy_open_reads_compendium_book_and_progression() {
    let dest = tmp();
    copy_tree(&fixtures(), &dest);
    let uni = open(&dest, false).unwrap();
    assert!(dest.join(UNIVERSE_FILE).is_file());
    let listed = list_compendium(&uni).unwrap();
    assert!(listed
        .iter()
        .any(|m| m.id == "mara" && m.type_ == "character"));
    assert!(listed
        .iter()
        .any(|m| m.id == "harbor" && m.type_ == "location"));
    let mara = read_compendium(&uni, "mara").unwrap();
    assert!(mara.nwd.contains("@tag: Mara"));
    assert_eq!(mara.entry.progressions.len(), 1);
    let resolved = resolve_compendium(&uni, "mara", "the-wake").unwrap();
    assert_eq!(
        resolved.fields.get("title").and_then(|v| v.as_str()),
        Some("Captain")
    );
    let tree = book_tree(&uni, "the-wake").unwrap();
    assert!(tree.iter().any(|i| i.name == "Opening"));
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}
