//! After Sync rewrites the replica, the open universe must match `universe.json`.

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

fn bare_remote(dir: &Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "--bare", "-q", "-b", "main"]);
    format!("file://{}", dir.display())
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

fn book_titles(value: &Value, pointer: &str) -> Vec<String> {
    value
        .pointer(pointer)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|book| str_at(book, "/title").to_owned())
        .collect()
}

fn disk_titles(dir: &Path) -> Vec<String> {
    let doc: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("universe.json")).unwrap()).unwrap();
    book_titles(&doc, "/books")
}

fn library_titles(h: &Harness) -> Vec<String> {
    book_titles(&h.call("universe_current", Value::Null), "/universe/books")
}

fn remote_titles(origin: &Path) -> Vec<String> {
    let doc: Value = serde_json::from_str(&git(origin, &["show", "main:universe.json"])).unwrap();
    book_titles(&doc, "/books")
}

fn disk_doc(dir: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(dir.join("universe.json")).unwrap()).unwrap()
}

/// Two computers sharing one universe. A has let go of the lease; B is open.
fn pair(remote: &Scratch) -> (Harness, Harness, String, String) {
    let url = bare_remote(&remote.path().join("novel.git"));
    let a = Harness::new("sync-a");
    let created = a.call("universe_create", json!({"name": "Ember Sea"}));
    let id = str_at(&created, "/universe/id").to_owned();
    let book = a.call("book_create", json!({"title": "Tidewater", "slug": ""}));
    let book_id = str_at(&book, "/id").to_owned();
    let rel = first_doc(&a, &book_id);
    write_doc(&a, &rel, "### One\n\nBase line.\n");
    ident(&a);
    a.call("sync_set_remote", json!({"url": url.clone()}));
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    let b = Harness::new("sync-b");
    b.call("universe_open_remote", json!({"url": url}));
    b.call("universe_open", json!({"id": id.clone()}));
    ident(&b);
    (a, b, id, rel)
}

fn add_harbor(a: &Harness, id: &str) {
    a.call("universe_open", json!({"id": id}));
    let harbor = a.call("book_create", json!({"title": "Harbor", "slug": ""}));
    let rel = first_doc(a, str_at(&harbor, "/id"));
    write_doc(a, &rel, "### One\n\nA whole second novel.\n");
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);
}

#[test]
fn a_book_from_the_other_computer_survives_a_new_book_here() {
    let remote = Scratch::new("sync-reload-book");
    let origin = remote.path().join("novel.git");
    let (a, b, id, _) = pair(&remote);
    add_harbor(&a, &id);

    let report = b.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(
        report["conflicts"].as_array().map(Vec::len),
        Some(0),
        "{report}"
    );
    let live = replica(&b, &id);
    assert_eq!(disk_titles(&live), ["Tidewater", "Harbor"]);
    assert_eq!(library_titles(&b), ["Tidewater", "Harbor"]);

    b.call("book_create", json!({"title": "Third", "slug": ""}));
    assert_eq!(disk_titles(&live), ["Tidewater", "Harbor", "Third"]);
    b.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(remote_titles(&origin), ["Tidewater", "Harbor", "Third"]);
}

#[test]
fn get_latest_shows_a_book_from_the_other_computer() {
    let remote = Scratch::new("sync-reload-latest");
    let (a, b, id, _) = pair(&remote);
    add_harbor(&a, &id);

    let report = b.call("sync_run", json!({"mode": "get-latest"}));
    assert_eq!(
        report["conflicts"].as_array().map(Vec::len),
        Some(0),
        "{report}"
    );
    assert_eq!(library_titles(&b), ["Tidewater", "Harbor"]);
    b.call("book_create", json!({"title": "Third", "slug": ""}));
    assert_eq!(
        disk_titles(&replica(&b, &id)),
        ["Tidewater", "Harbor", "Third"]
    );
}

#[test]
fn a_series_and_setting_from_the_other_computer_survive_the_next_change() {
    let remote = Scratch::new("sync-reload-meta");
    let (a, b, id, _) = pair(&remote);
    a.call("universe_open", json!({"id": id.clone()}));
    a.call("series_create", json!({"name": "Coast"}));
    a.call(
        "universe_settings_set",
        json!({"settings": {"spellEnabled": false}}),
    );
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    b.call("sync_run", json!({"mode": "sync"}));
    let current = b.call("universe_current", Value::Null);
    assert_eq!(
        current["universe"]["series"][0]["name"].as_str(),
        Some("Coast"),
        "{current}"
    );
    assert_eq!(
        current["universe"]["settings"]["spellEnabled"],
        json!(false),
        "{current}"
    );

    b.call("book_create", json!({"title": "Third", "slug": ""}));
    let disk = disk_doc(&replica(&b, &id));
    assert_eq!(disk["series"][0]["name"].as_str(), Some("Coast"), "{disk}");
    assert_eq!(disk["settings"]["spellEnabled"], json!(false), "{disk}");
}

#[test]
fn finishing_a_merge_keeps_the_other_computer_book() {
    let remote = Scratch::new("sync-reload-merge");
    let origin = remote.path().join("novel.git");
    let (a, b, id, rel) = pair(&remote);

    a.call("universe_open", json!({"id": id.clone()}));
    let harbor = a.call("book_create", json!({"title": "Harbor", "slug": ""}));
    write_doc(
        &a,
        &first_doc(&a, str_at(&harbor, "/id")),
        "### One\n\nA whole second novel.\n",
    );
    write_doc(&a, &rel, "### One\n\nA wrote this line.\n");
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    write_doc(&b, &rel, "### One\n\nB wrote this line.\n");
    let report = b.call("sync_run", json!({"mode": "sync"}));
    let conflicts = report["conflicts"].as_array().cloned().unwrap_or_default();
    assert!(!conflicts.is_empty(), "{report}");
    assert!(
        conflicts.iter().all(|c| str_at(c, "/path") == rel),
        "{conflicts:?}"
    );
    b.call(
        "sync_resolve_file",
        json!({
            "path": rel,
            "text": "### One\n\nA wrote this line.\nB wrote this line.\n"
        }),
    );
    let left = b.call("sync_conflict_files", Value::Null);
    assert_eq!(left.as_array().map(Vec::len), Some(0), "{left}");
    // The desktop finishes the merge the same way: list conflicts, then commit.
    let finished = b.call("sync_commit_merge", Value::Null);
    assert_eq!(
        finished["conflicts"].as_array().map(Vec::len),
        Some(0),
        "{finished}"
    );

    assert_eq!(library_titles(&b), ["Tidewater", "Harbor"]);
    b.call("book_create", json!({"title": "Third", "slug": ""}));
    assert_eq!(
        disk_titles(&replica(&b, &id)),
        ["Tidewater", "Harbor", "Third"]
    );
    b.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(remote_titles(&origin), ["Tidewater", "Harbor", "Third"]);
}

#[test]
fn aborting_a_merge_restores_the_universe_the_engine_holds() {
    let remote = Scratch::new("sync-reload-abort");
    let (a, b, id, rel) = pair(&remote);

    a.call("universe_open", json!({"id": id.clone()}));
    let harbor = a.call("book_create", json!({"title": "Harbor", "slug": ""}));
    write_doc(
        &a,
        &first_doc(&a, str_at(&harbor, "/id")),
        "### One\n\nA whole second novel.\n",
    );
    write_doc(&a, &rel, "### One\n\nA wrote this line.\n");
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    write_doc(&b, &rel, "### One\n\nB wrote this line.\n");
    let report = b.call("sync_run", json!({"mode": "sync"}));
    assert!(
        !report["conflicts"].as_array().unwrap().is_empty(),
        "{report}"
    );
    b.call("sync_abort_merge", Value::Null);

    let live = replica(&b, &id);
    assert_eq!(disk_titles(&live), library_titles(&b));
    assert_eq!(disk_titles(&live), ["Tidewater"]);
    b.call("book_create", json!({"title": "Third", "slug": ""}));
    assert_eq!(disk_titles(&live), ["Tidewater", "Third"]);
}
