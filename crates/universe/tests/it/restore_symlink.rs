#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! A folder restore must not drop a scene whose file is a symlink.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use universe::{
    close, create, create_book, export_universe, list_docs, read_nwd, restore_replica_files,
    write_nwd,
};

fn tmp() -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-restore-link-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn restore_refuses_or_keeps_a_symlinked_scene() {
    let d = tmp();
    let live_parent = d.join("live");
    fs::create_dir_all(&live_parent).unwrap();
    let mut u = create(&live_parent, "Ember Sea").unwrap();
    let book = create_book(&mut u, "The Wake", "").unwrap();
    let scene = list_docs(&u, &book.id)
        .unwrap()
        .into_iter()
        .find(|d| d.name == "Scene")
        .unwrap();
    let cur = read_nwd(&u, &scene.rel).unwrap();
    write_nwd(
        &mut u,
        &scene.rel,
        "### Scene\n\nKEEP_THESE_WORDS\n",
        &cur.hash,
        false,
    )
    .unwrap();
    let export_parent = d.join("export");
    fs::create_dir_all(&export_parent).unwrap();
    let exported = export_universe(&u, &export_parent).unwrap();
    let outside = d.join("outside.txt");
    fs::write(&outside, "SECRET\n").unwrap();
    let exported_scene = exported.join(&scene.rel);
    fs::remove_file(&exported_scene).unwrap();
    std::os::unix::fs::symlink(&outside, &exported_scene).unwrap();
    let staged = d.join("staged");
    fs::create_dir_all(&staged).unwrap();
    fs::write(
        staged.join("universe.json"),
        fs::read_to_string(u.root().join("universe.json")).unwrap(),
    )
    .unwrap();
    let r = restore_replica_files(&staged, &exported);
    assert!(r.is_err(), "restore must refuse a symlinked scene");
    assert!(!staged.join(&scene.rel).exists());
    close(&u).unwrap();
    let _ = fs::remove_dir_all(&d);
}
