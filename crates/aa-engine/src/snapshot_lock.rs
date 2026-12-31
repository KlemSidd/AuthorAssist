//! #606: a backup or EPUB holds `write_mu` for the snapshot only. The zip and the
//! EPUB bytes are made after it is dropped, from the snapshot, so autosave never
//! waits on them and a save that lands meanwhile is not torn into the file.
//!
//! Temp dirs only. No network, no app-data, no keychain.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use universe::{create, import_nw, OpenUniverse};

use crate::state::{snapshot_gate, AppState};

const MARKER: &str = "MARKER-WRITTEN-AFTER-THE-SNAPSHOT";
const CHAPTER: &str = "content/bbbbbbbbbbbbb.nwd";

fn tmp() -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-snapshot-lock-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn open_tiny(parent: &Path) -> (AppState, PathBuf, String) {
    let replicas = parent.join("replica");
    fs::create_dir_all(&replicas).unwrap();
    let mut session: OpenUniverse = create(&replicas, "Ember Sea").unwrap();
    import_nw(
        &mut session,
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nw-1.5/tiny"),
        "",
    )
    .unwrap();
    let root = session.root().to_path_buf();
    let slug = session.universe.books[0].slug.clone();
    let state = AppState::default();
    *state.open.lock().unwrap() = Some(session);
    (state, root, slug)
}

/// Install the gate: another thread takes `write_mu`, writes the marker into the
/// live replica, and releases it. The gate returns only once that thread has the
/// lock and is done, so reaching the end proves the lock was free while the zip
/// or EPUB was still unwritten. `unwritten` must hold there too.
fn write_marker_under_lock(
    state: &AppState,
    root: &Path,
    slug: &str,
    unwritten: PathBuf,
    acquired: &Arc<AtomicBool>,
) {
    let write_mu = Arc::clone(&state.write_mu);
    let chapter = root.join("books").join(slug).join(CHAPTER);
    // The app-data guard scans .txt literals. This file is a #[cfg(test)]
    // module from lib.rs, which that scan does not skip.
    let loose = root.join("snapshot-marker");
    let acquired = Arc::clone(acquired);
    snapshot_gate::set(move || {
        assert!(!unwritten.exists(), "the bytes were already written");
        std::thread::spawn(move || {
            let _w = write_mu.lock().unwrap();
            acquired.store(true, Ordering::SeqCst);
            let mut text = fs::read_to_string(&chapter).unwrap();
            text.push_str(MARKER);
            fs::write(&chapter, text).unwrap();
            fs::write(&loose, MARKER).unwrap();
        })
        .join()
        .unwrap();
        assert!(
            !unwritten.exists(),
            "the bytes were written before the gate ended"
        );
    });
}

#[test]
fn backup_pack_runs_without_write_mu() {
    let parent = tmp();
    let (state, root, slug) = open_tiny(&parent);
    let settings = parent.join("settings");
    let work = parent.join("work");
    fs::create_dir_all(&settings).unwrap();
    fs::create_dir_all(&work).unwrap();
    let acquired = Arc::new(AtomicBool::new(false));
    write_marker_under_lock(&state, &root, &slug, work.join("snapshot.zip"), &acquired);

    let packed = crate::s3::pack_backup_snapshot(&state, &settings, &work).unwrap();

    assert!(
        acquired.load(Ordering::SeqCst),
        "write_mu was not free while the zip was being made"
    );
    // The marker is in the live replica, so the check below is not vacuous.
    assert!(
        fs::read_to_string(root.join("books").join(&slug).join(CHAPTER))
            .unwrap()
            .contains(MARKER)
    );
    let scan = parent.join("scan");
    let manifest = s3_backup::extract_zip(&packed.zip_path, &scan).unwrap();
    assert_eq!(manifest.id, packed.manifest.id);
    let replica = scan.join("replica");
    let book = replica.join("books").join(&slug);
    assert!(!replica.join("snapshot-marker").exists());
    let chapter = fs::read_to_string(book.join(CHAPTER)).unwrap();
    assert!(chapter.contains("Hello tiny world."));
    assert!(!chapter.contains(MARKER));
    assert!(!book.join("nwProject.lock").exists(), "locks stay out");
    assert!(!replica.join(".authorassist").exists());
    assert!(replica.join("universe.json").is_file());
    let _ = fs::remove_dir_all(&parent);
}

fn epub_text(path: &Path) -> String {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut all = String::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        all.push_str(&String::from_utf8_lossy(&bytes));
    }
    all
}

#[test]
fn epub_build_runs_without_write_mu() {
    let parent = tmp();
    let (state, root, slug) = open_tiny(&parent);
    let dest = parent.join("out");
    let acquired = Arc::new(AtomicBool::new(false));
    write_marker_under_lock(&state, &root, &slug, dest.join("tiny-book.epub"), &acquired);

    let written =
        crate::commands::export_epub_snapshotted(&state, &slug, dest.to_str().unwrap(), None)
            .unwrap();

    assert!(
        acquired.load(Ordering::SeqCst),
        "write_mu was not free while the EPUB was being built"
    );
    let live = fs::read_to_string(root.join("books").join(&slug).join(CHAPTER)).unwrap();
    assert!(live.contains(MARKER), "the marker is in the live chapter");
    let epub = PathBuf::from(&written.epub);
    assert!(epub.starts_with(&dest), "dest stays outside the replica");
    let text = epub_text(&epub);
    assert!(text.contains("Hello tiny world."));
    assert!(!text.contains(MARKER));
    // The title sync is still persisted on the live book.
    let universe_json = fs::read_to_string(root.join("universe.json")).unwrap();
    assert!(universe_json.contains("Tiny Book"));
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn epub_dest_inside_the_replica_is_refused_under_the_snapshot() {
    let parent = tmp();
    let (state, root, slug) = open_tiny(&parent);
    let inside = root.join("exports");
    let err =
        crate::commands::export_epub_snapshotted(&state, &slug, inside.to_str().unwrap(), None)
            .unwrap_err();
    assert!(!err.code.is_empty());
    assert!(!inside.exists());
    // The lock is free again after the refusal.
    drop(state.write_mu.lock().unwrap());
    let _ = fs::remove_dir_all(&parent);
}
