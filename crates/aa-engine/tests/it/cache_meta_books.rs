//! Books whose folders are named cache or meta must sync, export, and restore.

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

#[test]
fn books_named_cache_and_meta_sync_export_and_restore() {
    let remote = Scratch::new("cache-meta-remote");
    let origin = remote.path().join("novel.git");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-q", "-b", "main"]);
    let url = format!("file://{}", origin.display());

    let h = Harness::new("cache-meta");
    let id = str_at(
        &h.call("universe_create", json!({"name": "Ember Sea"})),
        "/universe/id",
    )
    .to_owned();
    let mut rels = Vec::new();
    for title in ["Cache", "Meta"] {
        let book = h.call("book_create", json!({"title": title, "slug": ""}));
        let rel = first_doc(&h, str_at(&book, "/id"));
        write_doc(&h, &rel, "### One\n\nThe whole novel.\n");
        rels.push(rel);
    }
    h.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
    h.call("sync_set_remote", json!({"url": url}));
    let report = h.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(report["pushed"], true, "{report}");

    let remote_tree = git(&origin, &["ls-tree", "-r", "--name-only", "main"]);
    let out = Scratch::new("cache-meta-out");
    let folder = h.call(
        "universe_export",
        json!({"id": id, "dest": out.path().display().to_string()}),
    );
    let folder = PathBuf::from(folder.as_str().unwrap());
    for rel in &rels {
        assert!(
            remote_tree.lines().any(|line| line == rel),
            "remote missing {rel} in {remote_tree}"
        );
        assert!(folder.join(rel).is_file(), "export missing {rel}");
    }

    let live = replica(&h, &id);
    h.call("universe_close", Value::Null);
    universe::restore_replica_files(&live, &folder).unwrap();
    for rel in &rels {
        assert!(live.join(rel).is_file(), "restore lost {rel}");
    }
}

#[test]
fn opening_upgrades_gitignore_so_a_cache_book_can_sync() {
    let remote = Scratch::new("cache-upgrade-remote");
    let origin = remote.path().join("novel.git");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-q", "-b", "main"]);
    let url = format!("file://{}", origin.display());

    let h = Harness::new("cache-upgrade");
    let id = str_at(
        &h.call("universe_create", json!({"name": "Ember Sea"})),
        "/universe/id",
    )
    .to_owned();
    let book = h.call("book_create", json!({"title": "Cache", "slug": ""}));
    let rel = first_doc(&h, str_at(&book, "/id"));
    write_doc(&h, &rel, "### One\n\nLeft out of the old ignore.\n");

    let live = replica(&h, &id);
    let old = std::fs::read_to_string(live.join(".gitignore")).unwrap();
    std::fs::write(
        live.join(".gitignore"),
        old.replace("books/*/meta/", "**/meta/")
            .replace("books/*/cache/", "**/cache/"),
    )
    .unwrap();
    h.call("universe_close", Value::Null);
    h.call("universe_open", json!({"id": id}));
    let upgraded = std::fs::read_to_string(live.join(".gitignore")).unwrap();
    assert!(upgraded.contains("books/*/cache/"), "{upgraded}");
    assert!(!upgraded.contains("**/cache/"), "{upgraded}");

    h.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
    h.call("sync_set_remote", json!({"url": url}));
    h.call("sync_run", json!({"mode": "sync"}));
    let remote_tree = git(&origin, &["ls-tree", "-r", "--name-only", "main"]);
    assert!(
        remote_tree.lines().any(|line| line == rel),
        "remote missing {rel} in {remote_tree}"
    );
}
