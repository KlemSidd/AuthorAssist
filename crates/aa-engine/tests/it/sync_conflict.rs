//! A snapshot during an unresolved merge must not commit conflict markers.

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

fn git(dir: &Path, args: &[&str]) -> String {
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
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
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

fn write_doc(h: &Harness, rel: &str, text: &str) {
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": str_at(&read, "/hash")}),
    );
}

fn first_doc(h: &Harness, book_id: &str) -> String {
    let docs = h.call("book_list_docs", json!({"bookId": book_id}));
    str_at(&docs, "/0/rel").to_owned()
}

fn committed(dir: &Path, rel: &str) -> String {
    git(dir, &["show", &format!("HEAD:{rel}")])
}

fn conflicted(remote: &Scratch) -> (Harness, String, String) {
    let origin = remote.path().join("novel.git");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-q", "-b", "main"]);
    let url = format!("file://{}", origin.display());

    let a = Harness::new("conflict-a");
    let created = a.call("universe_create", json!({"name": "Ember Sea"}));
    let id = str_at(&created, "/universe/id").to_owned();
    let book = a.call("book_create", json!({"title": "Tidewater", "slug": ""}));
    let rel = first_doc(&a, str_at(&book, "/id"));
    write_doc(&a, &rel, "### One\n\nBase line.\n");
    ident(&a);
    a.call("sync_set_remote", json!({"url": url.clone()}));
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    let b = Harness::new("conflict-b");
    b.call("universe_open_remote", json!({"url": url}));
    b.call("universe_open", json!({"id": id.clone()}));
    ident(&b);

    a.call("universe_open", json!({"id": id.clone()}));
    write_doc(&a, &rel, "### One\n\nWritten on A.\n");
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    write_doc(&b, &rel, "### One\n\nWritten on B.\n");
    let report = b.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(report["status"]["chip"], "conflict", "{report}");
    (b, id, rel)
}

#[test]
fn sync_again_during_a_conflict_does_not_commit_markers() {
    let remote = Scratch::new("conflict-sync");
    let (b, id, rel) = conflicted(&remote);
    let again = b.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(again["committed"], false, "{again}");
    assert_eq!(again["pushed"], false, "{again}");
    assert!(
        !again["conflicts"].as_array().unwrap().is_empty(),
        "{again}"
    );
    let head = committed(&replica(&b, &id), &rel);
    assert!(!head.contains("<<<<<<<"), "{head}");
    let work = std::fs::read_to_string(replica(&b, &id).join(&rel)).unwrap();
    assert!(work.contains("<<<<<<<"), "{work}");
}

#[test]
fn save_to_remote_during_a_conflict_does_not_commit_markers() {
    let remote = Scratch::new("conflict-save");
    let (b, id, rel) = conflicted(&remote);
    let saved = b.call("sync_run", json!({"mode": "save-to-remote"}));
    assert_eq!(saved["committed"], false, "{saved}");
    assert_eq!(saved["pushed"], false, "{saved}");
    assert!(
        !saved["conflicts"].as_array().unwrap().is_empty(),
        "{saved}"
    );
    let head = committed(&replica(&b, &id), &rel);
    assert!(!head.contains("<<<<<<<"), "{head}");
    let work = std::fs::read_to_string(replica(&b, &id).join(&rel)).unwrap();
    assert!(work.contains("<<<<<<<"), "{work}");
}

#[test]
fn close_during_a_conflict_keeps_both_versions() {
    let remote = Scratch::new("conflict-close");
    let (b, id, rel) = conflicted(&remote);
    b.call("universe_close", Value::Null);
    let live = replica(&b, &id);
    let head = committed(&live, &rel);
    assert!(!head.contains("<<<<<<<"), "{head}");

    b.call("universe_open", json!({"id": id.clone()}));
    let status = b.call("sync_status", Value::Null);
    assert_eq!(status["chip"], "conflict", "{status}");
    assert!(
        !status["conflicts"].as_array().unwrap().is_empty(),
        "{status}"
    );
    let files = b.call("sync_conflict_files", Value::Null);
    let scene = files
        .as_array()
        .unwrap()
        .iter()
        .find(|f| str_at(f, "/path") == rel)
        .unwrap_or_else(|| panic!("scene missing from {files}"));
    let ours = str_at(scene, "/ours");
    let theirs = str_at(scene, "/theirs");
    assert!(
        ours.contains("Written on B.") || theirs.contains("Written on B."),
        "{scene}"
    );
    assert!(
        ours.contains("Written on A.") || theirs.contains("Written on A."),
        "{scene}"
    );

    b.call("sync_abort_merge", Value::Null);
    let restored = b.call("nwd_read", json!({"rel": rel}));
    assert_eq!(str_at(&restored, "/text"), "### One\n\nWritten on B.\n");
}
