//! Resolving a picture conflict must write the chosen side's bytes.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

use crate::{Harness, Scratch};

fn str_at<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{pointer} missing in {value}"))
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn replica(h: &Harness, id: &str) -> PathBuf {
    h.scratch.path().join("data/universes").join(id)
}

fn ident(h: &Harness) {
    h.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
}

fn png(n: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend((0..4000u32).map(|i| (i as u8).wrapping_mul(n)));
    bytes
}

fn set_portrait(h: &Harness, n: u8) {
    let file = h.scratch.path().join("mara.png");
    std::fs::write(&file, png(n)).unwrap();
    let entry = h.call("compendium_read", json!({"id": "mara"}));
    h.call(
        "compendium_set_image",
        json!({
            "id": "mara",
            "source": file.display().to_string(),
            "expectedEntryHash": str_at(&entry, "/entryHash"),
        }),
    );
}

fn conflicted_portrait(remote: &Scratch) -> (Harness, String) {
    let origin = remote.path().join("novel.git");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-q", "-b", "main"]);
    let url = format!("file://{}", origin.display());

    let a = Harness::new("pic-a");
    let id = str_at(
        &a.call("universe_create", json!({"name": "Ember Sea"})),
        "/universe/id",
    )
    .to_owned();
    a.call(
        "compendium_create",
        json!({"type": "character", "name": "Mara"}),
    );
    set_portrait(&a, 3);
    ident(&a);
    a.call("sync_set_remote", json!({"url": url.clone()}));
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    let b = Harness::new("pic-b");
    b.call("universe_open_remote", json!({"url": url}));
    b.call("universe_open", json!({"id": id.clone()}));
    ident(&b);

    a.call("universe_open", json!({"id": id.clone()}));
    set_portrait(&a, 5);
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    set_portrait(&b, 7);
    let report = b.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(report["status"]["chip"], "conflict", "{report}");
    (b, id)
}

fn portrait_conflict(h: &Harness) -> Value {
    let files = h.call("sync_conflict_files", Value::Null);
    files
        .as_array()
        .unwrap()
        .iter()
        .find(|file| str_at(file, "/path") == "compendium/characters/mara.png")
        .cloned()
        .unwrap_or_else(|| panic!("portrait missing from {files}"))
}

fn kept_bytes(h: &Harness, id: &str) -> Vec<u8> {
    std::fs::read(replica(h, id).join("compendium/characters/mara.png")).unwrap()
}

#[test]
fn keeping_ours_writes_the_picture_bytes() {
    let remote = Scratch::new("pic-ours");
    let (b, id) = conflicted_portrait(&remote);
    let conflict = portrait_conflict(&b);
    assert_eq!(conflict["binary"], true, "{conflict}");
    assert_eq!(conflict["kind"], "other", "{conflict}");
    b.call(
        "sync_resolve_file",
        json!({"path": "compendium/characters/mara.png", "side": "ours"}),
    );
    b.call("sync_commit_merge", Value::Null);
    assert_eq!(kept_bytes(&b, &id), png(7));
}

#[test]
fn keeping_theirs_writes_the_picture_bytes() {
    let remote = Scratch::new("pic-theirs");
    let (b, id) = conflicted_portrait(&remote);
    let conflict = portrait_conflict(&b);
    assert_eq!(conflict["binary"], true, "{conflict}");
    b.call(
        "sync_resolve_file",
        json!({"path": "compendium/characters/mara.png", "side": "theirs"}),
    );
    b.call("sync_commit_merge", Value::Null);
    assert_eq!(kept_bytes(&b, &id), png(5));
}
