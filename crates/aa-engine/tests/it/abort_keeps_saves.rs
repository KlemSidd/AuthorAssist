//! Abort merge must keep scenes saved after the conflict began.

use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};

use crate::Harness;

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

fn write_doc(h: &Harness, rel: &str, text: &str) {
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": str_at(&read, "/hash")}),
    );
}

fn text(h: &Harness, rel: &str) -> String {
    str_at(&h.call("nwd_read", json!({"rel": rel})), "/text").to_owned()
}

fn conflicted_pair(remote: &crate::Scratch) -> (Harness, String, String) {
    let origin = remote.path().join("novel.git");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-q", "-b", "main"]);
    let url = format!("file://{}", origin.display());

    let a = Harness::new("abort-a");
    let id = str_at(
        &a.call("universe_create", json!({"name": "Ember Sea"})),
        "/universe/id",
    )
    .to_owned();
    let book = a.call("book_create", json!({"title": "Tidewater", "slug": ""}));
    let book_id = str_at(&book, "/id").to_owned();
    let docs = a.call("book_list_docs", json!({"bookId": book_id}));
    let rel1 = str_at(&docs, "/0/rel").to_owned();
    let tree = a.call("book_tree", json!({"bookId": book_id}));
    let novel = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["itemType"] == "ROOT" && item["class"] == "NOVEL")
        .unwrap()["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let item = a.call(
        "item_create",
        json!({"bookId": book_id, "spec": {"parent": novel, "itemType": "FILE", "class": "NOVEL", "layout": "DOCUMENT", "name": "Two", "heading": "H3"}}),
    );
    let rel2 = str_at(&item, "/rel").to_owned();
    write_doc(&a, &rel1, "### One\n\nBase line.\n");
    write_doc(&a, &rel2, "### Two\n\nBase two.\n");
    a.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
    a.call("sync_set_remote", json!({"url": url.clone()}));
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    let b = Harness::new("abort-b");
    b.call("universe_open_remote", json!({"url": url}));
    b.call("universe_open", json!({"id": id}));
    b.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );

    a.call("universe_open", json!({"id": id}));
    write_doc(&a, &rel1, "### One\n\nWritten on A.\n");
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    write_doc(&b, &rel1, "### One\n\nWritten on B.\n");
    let report = b.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(report["status"]["chip"], "conflict", "{report}");
    (b, rel1, rel2)
}

#[test]
fn abort_merge_keeps_a_scene_saved_during_the_conflict() {
    let remote = crate::Scratch::new("abort-keep");
    let (b, rel1, rel2) = conflicted_pair(&remote);
    write_doc(
        &b,
        &rel2,
        "### Two\n\nBase two.\n\nAn hour of new writing.\n",
    );
    b.call("sync_abort_merge", Value::Null);
    let after = text(&b, &rel2);
    assert!(
        after.contains("An hour of new writing."),
        "the saved scene was reset:\n{after}"
    );
    let scene_one = text(&b, &rel1);
    assert!(
        scene_one.contains("Written on B."),
        "abort should restore the conflicted scene:\n{scene_one}"
    );
    assert!(!scene_one.contains("<<<<<<<"), "{scene_one}");
}

#[test]
fn abort_merge_keeps_an_edit_to_the_conflicted_scene() {
    let remote = crate::Scratch::new("abort-overlap");
    let (b, rel1, _) = conflicted_pair(&remote);
    let during = format!(
        "{}\nA note written while the conflict was open.\n",
        text(&b, &rel1)
    );
    write_doc(&b, &rel1, &during);
    b.call("sync_abort_merge", Value::Null);
    let after = text(&b, &rel1);
    assert!(
        after.contains("A note written while the conflict was open."),
        "the writer's later edit was lost:\n{after}"
    );
}
