//! # LOCKED PRODUCT CONTRACT — app teardown vs local locks
//!
//! The window going away (title-bar X, OS quit, last window destroyed) must
//! leave the universe in the same on-disk state as a clean `universe_close`:
//! no `.authorassist/universe.lock`, no AuthorAssist `nwProject.lock`.
//!
//! **Do not delete or weaken these tests** to land a shell refactor. If the
//! teardown function is renamed, update the *single* call in `lib.rs` (window
//! `Destroyed`) and the call in this file. Do not drop the Destroyed hook.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use universe::{close, create, import_nw, open, read_nwd, write_nwd};

use crate::commands::close_open_universe;
use crate::state::AppState;

const UNIVERSE_LOCK: &str = ".authorassist/universe.lock";
const BOOK_LOCK: &str = "nwProject.lock";

fn tmp() -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-app-lock-contract-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nw-1.5")
}

fn universe_lock(root: &Path) -> PathBuf {
    root.join(UNIVERSE_LOCK)
}

#[test]
fn window_destroyed_hook_is_wired_to_lock_release() {
    // The desktop window hooks live in the Tauri adapter; the teardown they call lives here.
    let desktop = include_str!("../../../apps/desktop/src-tauri/src/lib.rs");
    let lib = include_str!("lib.rs");
    assert!(
        desktop.contains("WindowEvent::Destroyed") && desktop.contains("aa_engine::window_closed"),
        "the native window Destroyed event is the last chance to drop {UNIVERSE_LOCK}"
    );
    assert!(
        lib.contains("pub fn window_closed") && lib.contains("close_open_universe"),
        "Destroyed must run the same teardown as the universe_close IPC"
    );
    assert!(
        desktop.contains("aa_engine::block_stop_signals()") && lib.contains("shutdown::block_stop_signals"),
        "SIGTERM must be blocked before Tauri's threads start, or a restart kills the process with the lock still held"
    );
    assert!(
        lib.contains("shutdown::watch_stop"),
        "the stop-signal waiter must release the universe lock"
    );
    let shutdown = include_str!("shutdown.rs");
    assert!(
        shutdown.contains("SIGTERM") && shutdown.contains("release_open_locks"),
        "SIGTERM must call the same lock release as window teardown"
    );
    assert!(
        desktop.contains("label() != \"main\""),
        "closing a Settings child window must not release universe locks"
    );
}

#[test]
fn window_teardown_releases_universe_and_book_locks_so_next_open_writes() {
    let parent = tmp();
    let mut session = create(&parent, "Ember Sea").unwrap();
    import_nw(&mut session, fixtures().join("tiny"), "").unwrap();
    let root = session.root().to_path_buf();
    let slug = session.universe.books[0].slug.clone();
    let rel = format!(
        "books/{slug}/content/{}.nwd",
        universe::book_tree(&session, &slug)
            .unwrap()
            .into_iter()
            .find(|i| i.item_type == "FILE")
            .unwrap()
            .handle
    );
    let read = read_nwd(&session, &rel).unwrap();
    write_nwd(&mut session, &rel, &read.text, &read.hash, false).unwrap();
    assert!(universe_lock(&root).is_file());
    assert!(root.join("books").join(&slug).join(BOOK_LOCK).is_file());

    let state = AppState::default();
    *state.open.lock().unwrap() = Some(session);
    close_open_universe(&state);

    assert!(
        state.open.lock().unwrap().is_none(),
        "teardown must drop the in-memory session"
    );
    assert!(
        !universe_lock(&root).exists(),
        "teardown must remove {UNIVERSE_LOCK}"
    );
    assert!(
        !root.join("books").join(&slug).join(BOOK_LOCK).exists(),
        "teardown must remove the AuthorAssist {BOOK_LOCK}"
    );

    let mut again = open(&root, false).expect("next launch must not require Clear lock");
    let read = read_nwd(&again, &rel).unwrap();
    write_nwd(&mut again, &rel, &read.text, &read.hash, false)
        .expect("next launch must be able to write");
    close(&again).unwrap();
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn teardown_twice_does_not_resurrect_locks() {
    let parent = tmp();
    let open = create(&parent, "Ember Sea").unwrap();
    let root = open.root().to_path_buf();
    let state = AppState::default();
    *state.open.lock().unwrap() = Some(open);
    close_open_universe(&state);
    close_open_universe(&state);
    assert!(!universe_lock(&root).exists());
    let _ = fs::remove_dir_all(&parent);
}
