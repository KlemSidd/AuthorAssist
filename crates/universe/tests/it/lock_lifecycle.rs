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

//! # LOCKED PRODUCT CONTRACT — local file locks
//!
//! These tests are the on-disk contract for local locking and session close.
//! They are **not** a snapshot of today's helpers. They assert what a user
//! (and git, and a second AuthorAssist) can observe after open / write / close /
//! crash / steal.
//!
//! **Do not delete, skip, or weaken these tests** to make a refactor pass.
//! If a change breaks them, the change is wrong unless the *product* lock
//! rules in `docs/v1-design.md` (nwProject.lock + instance universe.lock)
//! were deliberately revised.
//!
//! Paths below are the product layout, copied here on purpose so a rename of
//! `UniverseLock::path` cannot silently retarget the contract.
//!
//! Observable rules:
//! 1. A live session owns `.authorassist/universe.lock`. A second open of that
//!    universe is refused until the first session closes, or the user steals
//!    (Clear lock / `open(..., true)`).
//! 2. A clean close removes that universe lock. The next open does not need
//!    Clear lock.
//! 3. Dropping a session without close (crash) leaves the universe lock.
//!    The next open is refused until steal.
//! 4. Writing a book takes `books/<slug>/nwProject.lock` as AuthorAssist.
//!    Close removes *our* book lock. A foreign book lock is left alone
//!    and still blocks writes.
//! 5. After close, a new session can write the same book without steal.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::ItemCreate;
use universe::{
    book_tree, close, create, create_item, import_nw, open, read_nwd, write_nwd, GITIGNORE,
};

/// Product path — FileFormatSpec-adjacent book lock. Gitignored.
const BOOK_LOCK: &str = "nwProject.lock";
/// Product path — AuthorAssist instance lock. Lives under gitignored `.authorassist/`.
const UNIVERSE_LOCK: &str = ".authorassist/universe.lock";

fn tmp() -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-lock-contract-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nw-1.5")
}

fn universe_lock(root: &Path) -> PathBuf {
    root.join(UNIVERSE_LOCK)
}

fn book_lock(root: &Path, slug: &str) -> PathBuf {
    root.join("books").join(slug).join(BOOK_LOCK)
}

fn scene_rel(slug: &str, handle: &str) -> String {
    format!("books/{slug}/content/{handle}.nwd")
}

fn import_tiny() -> (universe::OpenUniverse, PathBuf, String, String) {
    let parent = tmp();
    let mut uni = create(&parent, "Ember Sea").unwrap();
    import_nw(&mut uni, fixtures().join("tiny"), "").unwrap();
    let slug = uni.universe.books[0].slug.clone();
    let items = book_tree(&uni, &slug).unwrap();
    let handle = items
        .iter()
        .find(|i| i.item_type == "FILE")
        .expect("tiny fixture has a FILE")
        .handle
        .clone();
    (uni, parent, slug, handle)
}

fn four_fields(line: &str) -> Vec<&str> {
    line.trim().split(';').collect()
}

#[test]
fn clean_close_allows_reopen_without_steal() {
    let parent = tmp();
    let created = create(&parent, "Ember Sea").unwrap();
    let root = created.root().to_path_buf();
    assert!(
        universe_lock(&root).is_file(),
        "opening a universe must create {UNIVERSE_LOCK}"
    );
    close(&created).unwrap();
    assert!(
        !universe_lock(&root).exists(),
        "closing a universe must remove {UNIVERSE_LOCK} so the next launch is not stuck"
    );

    let reopened =
        open(&root, false).expect("reopen after clean close must not require Clear lock");
    close(&reopened).unwrap();
    assert!(!universe_lock(&root).exists());
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn second_open_is_refused_while_first_session_is_live() {
    let parent = tmp();
    let first = create(&parent, "Ember Sea").unwrap();
    let root = first.root().to_path_buf();
    let err = open(&root, false).expect_err("a second live session must not take the universe");
    assert_eq!(err.code(), "locked");
    assert!(universe_lock(&root).is_file());

    close(&first).unwrap();
    let second = open(&root, false).expect("after the first session closes, a new one may open");
    close(&second).unwrap();
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn crash_without_close_blocks_next_open_until_user_steals() {
    let parent = tmp();
    let created = create(&parent, "Ember Sea").unwrap();
    let root = created.root().to_path_buf();
    drop(created);
    assert!(
        universe_lock(&root).is_file(),
        "a crash must not pretend the session closed; {UNIVERSE_LOCK} stays"
    );
    let err = open(&root, false).expect_err("next start must see the leftover lock");
    assert_eq!(err.code(), "locked");

    let stolen = open(&root, true).expect("Clear lock / open(..., true) is the steal path");
    close(&stolen).unwrap();
    assert!(!universe_lock(&root).exists());
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn writing_a_book_takes_nwproject_lock_and_close_drops_ours() {
    let (mut uni, parent, slug, handle) = import_tiny();
    let root = uni.root().to_path_buf();
    let rel = scene_rel(&slug, &handle);
    let lock_path = book_lock(&root, &slug);

    let read = read_nwd(&uni, &rel).unwrap();
    write_nwd(&mut uni, &rel, &read.text, &read.hash, false).unwrap();
    assert!(
        lock_path.is_file(),
        "a write must take books/<slug>/{BOOK_LOCK}"
    );
    let lock_text = fs::read_to_string(&lock_path).unwrap();
    let fields = four_fields(&lock_text);
    assert_eq!(
        fields.len(),
        4,
        "{BOOK_LOCK} is four semicolon fields: host;app;semver;time"
    );
    assert_eq!(fields[1], "AuthorAssist");

    close(&uni).unwrap();
    assert!(
        !lock_path.exists(),
        "close must remove the AuthorAssist {BOOK_LOCK} this session wrote"
    );
    assert!(!universe_lock(&root).exists());

    let mut again = open(&root, false).unwrap();
    let read = read_nwd(&again, &rel).unwrap();
    write_nwd(&mut again, &rel, &read.text, &read.hash, false)
        .expect("a new session after clean close must be able to write without steal");
    close(&again).unwrap();
    assert!(!book_lock(&root, &slug).exists());
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn foreign_book_lock_blocks_write_and_survives_close() {
    let (mut uni, parent, slug, handle) = import_tiny();
    let root = uni.root().to_path_buf();
    let rel = scene_rel(&slug, &handle);
    let lock_path = book_lock(&root, &slug);
    let foreign = "other-host;Linux;6.8.0;111\n";
    fs::write(&lock_path, foreign).unwrap();

    let read = read_nwd(&uni, &rel).unwrap();
    let err = write_nwd(&mut uni, &rel, &read.text, &read.hash, false).unwrap_err();
    assert_eq!(err.code(), "book-locked");

    let parent_handle = book_tree(&uni, &slug)
        .unwrap()
        .into_iter()
        .find(|i| i.item_type == "ROOT")
        .expect("tiny fixture has a ROOT")
        .handle;
    let err = create_item(
        &mut uni,
        &slug,
        ItemCreate {
            parent: Some(parent_handle),
            item_type: "FILE".into(),
            class: "NOVEL".into(),
            layout: Some("DOCUMENT".into()),
            name: "Another scene".into(),
            heading: Some("H3".into()),
        },
        false,
    )
    .unwrap_err();
    assert_eq!(
        err.code(),
        "book-locked",
        "tree edits must honor {BOOK_LOCK} too"
    );

    close(&uni).unwrap();
    assert_eq!(
        fs::read_to_string(&lock_path).unwrap(),
        foreign,
        "close must not delete a foreign {BOOK_LOCK}"
    );
    assert!(!universe_lock(&root).exists());
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn default_gitignore_does_not_commit_lock_files() {
    assert!(
        GITIGNORE.contains("nwProject.lock"),
        "{BOOK_LOCK} must stay gitignored so Sync cannot copy a live lock to another machine"
    );
    assert!(
        GITIGNORE.contains(".authorassist/"),
        "{UNIVERSE_LOCK} lives under .authorassist/ which must be gitignored"
    );
    let parent = tmp();
    let uni = create(&parent, "Ember Sea").unwrap();
    let gi = fs::read_to_string(uni.root().join(".gitignore")).unwrap();
    assert!(gi.contains("nwProject.lock"));
    assert!(gi.contains(".authorassist/"));
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&parent);
}
