//! Universe open, edit and save, the patch queue, and Sync, all through the registry.

use serde_json::{json, Value};

use crate::Harness;

fn str_at<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{pointer} missing in {value}"))
}

/// Creates a universe with one novel and returns `(universe id, first document rel)`.
fn universe_with_a_scene(h: &Harness) -> (String, String) {
    let created = h.call("universe_create", json!({"name": "Ember Sea"}));
    let id = str_at(&created, "/universe/id").to_owned();
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    );
    let book_id = str_at(&book, "/id").to_owned();
    let docs = h.call("book_list_docs", json!({"bookId": book_id}));
    let rel = str_at(&docs, "/0/rel").to_owned();
    (id, rel)
}

#[test]
fn open_edit_save_and_reopen() {
    let h = Harness::new("edit");
    let (id, rel) = universe_with_a_scene(&h);
    let current = h.call("universe_current", Value::Null);
    assert_eq!(str_at(&current, "/universe/id"), id);

    let read = h.call("nwd_read", json!({"rel": rel}));
    let before = str_at(&read, "/text").to_owned();
    let hash = str_at(&read, "/hash").to_owned();
    let after = format!("{before}\nThe tide turned at noon.\n");
    let ack = h.call(
        "nwd_write",
        json!({"rel": rel, "contents": after, "expectedHash": hash}),
    );
    assert_ne!(str_at(&ack, "/hash"), hash);

    // A save against a stale hash is refused, and the text stays.
    let stale = h.fails(
        "nwd_write",
        json!({"rel": rel, "contents": "lost", "expectedHash": hash}),
    );
    assert!(!stale.is_empty());

    // The save is journaled as one span edit that replays and reverts.
    let edits = h.engine.edits().since(0);
    assert_eq!(edits.len(), 1, "{edits:?}");
    let edit = &edits[0];
    assert_eq!(edit.rel, rel);
    assert_eq!(edit.removed, "");
    assert!(edit.inserted.contains("The tide turned at noon."));
    assert_eq!(edit.apply(&before).as_deref(), Some(after.as_str()));
    assert_eq!(edit.revert(&after).as_deref(), Some(before.as_str()));

    h.call("universe_close", Value::Null);
    assert_eq!(h.fails("universe_current", Value::Null), "no-universe-open");
    h.call("universe_open", json!({"id": id}));
    let again = h.call("nwd_read", json!({"rel": rel}));
    assert_eq!(str_at(&again, "/text"), after);
}

fn compendium_patch(path: &str, base_hash: &str, text: &str, summary: &str) -> Value {
    json!({
        "schemaVersion": 1,
        "id": "",
        "createdAt": "",
        "job": "extract",
        "status": "pending",
        "kind": "compendium",
        "files": [{
            "path": path,
            "baseHash": base_hash,
            "proposedText": text,
            "newFile": false,
            "deleteFile": false
        }],
        "summary": summary,
        "author": "agent"
    })
}

#[test]
fn patches_enqueue_apply_and_reject() {
    let h = Harness::new("patch");
    universe_with_a_scene(&h);
    let mara = h.call(
        "compendium_create",
        json!({"type": "character", "name": "Mara"}),
    );
    let id = str_at(&mara, "/entry/id").to_owned();
    let nwd = str_at(&mara, "/entry/nwd").to_owned();
    let text = str_at(&mara, "/nwd").to_owned();
    let hash = str_at(&mara, "/hash").to_owned();

    let accepted = h.call(
        "patch_enqueue",
        json!({"record": compendium_patch(&nwd, &hash, &format!("{text}\nA harbor pilot.\n"), "pilot")}),
    );
    let accepted_id = str_at(&accepted, "/id").to_owned();
    assert!(!accepted_id.is_empty());
    let rejected = h.call(
        "patch_enqueue",
        json!({"record": compendium_patch(&nwd, &hash, &format!("{text}\nA smuggler.\n"), "smuggler")}),
    );
    let rejected_id = str_at(&rejected, "/id").to_owned();

    let pending = h.call("patch_list", Value::Null);
    let pending_ids: Vec<&str> = pending
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["status"] == "pending")
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert!(pending_ids.contains(&accepted_id.as_str()));
    assert!(pending_ids.contains(&rejected_id.as_str()));

    h.call("patch_reject", json!({"id": rejected_id}));
    h.call("patch_apply", json!({"id": accepted_id}));

    let now = h.call("compendium_read", json!({"id": id}));
    let now_text = str_at(&now, "/nwd");
    assert!(now_text.contains("A harbor pilot."));
    assert!(!now_text.contains("A smuggler."));
    let after = h.call("patch_list", Value::Null);
    let still_pending = after
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["status"] == "pending")
        .count();
    assert_eq!(still_pending, 0, "{after}");
}

#[test]
fn sync_pushes_to_a_remote_and_reports_status() {
    let h = Harness::new("sync");
    universe_with_a_scene(&h);
    let origin = h.scratch.path().join("origin.git");
    std::fs::create_dir_all(&origin).unwrap();
    let status = std::process::Command::new("git")
        .args(["-c", "init.defaultBranch=main", "init", "--bare", "-q"])
        .arg(&origin)
        .status()
        .unwrap();
    assert!(status.success());

    h.call(
        "sync_set_identity",
        json!({"name": "Test Writer", "email": "writer@example.invalid"}),
    );
    h.call(
        "sync_set_remote",
        json!({"url": format!("file://{}", origin.display())}),
    );
    h.engine.events().drain();
    let report = h.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(report["pushed"], true, "{report}");
    assert_eq!(report["committed"], true, "{report}");

    // The Sync claimed `run_mu` and said so, then went idle.
    let kinds: Vec<Value> = h
        .engine
        .events()
        .drain()
        .into_iter()
        .filter(|e| e.name == "run:kind")
        .map(|e| e.payload)
        .collect();
    assert_eq!(kinds.first(), Some(&json!("sync")), "{kinds:?}");
    assert_eq!(kinds.last(), Some(&json!("idle")), "{kinds:?}");

    let log = std::process::Command::new("git")
        .arg("--git-dir")
        .arg(&origin)
        .args(["log", "--oneline", "-1"])
        .output()
        .unwrap();
    assert!(log.status.success(), "the remote has a commit");
    let status = h.call("sync_status", Value::Null);
    assert!(status.is_object());
}

fn bare_remote(dir: &std::path::Path) -> String {
    let out = std::process::Command::new("git")
        .args(["init", "--bare", "-q", "-b", "main"])
        .arg(dir)
        .status()
        .unwrap();
    assert!(out.success());
    format!("file://{}", dir.display())
}

fn staged_left(h: &Harness) -> usize {
    std::fs::read_dir(h.scratch.path().join("data/universe-staging"))
        .map(|entries| entries.count())
        .unwrap_or(0)
}

fn listed(h: &Harness) -> Vec<String> {
    let cases = h.call("universe_list_recents", Value::Null);
    cases
        .as_array()
        .unwrap()
        .iter()
        .map(|case| str_at(case, "/id").to_owned())
        .collect()
}

#[test]
fn open_an_existing_universe_from_its_remote() {
    let remote = crate::Scratch::new("remote");
    let url = bare_remote(&remote.path().join("novel.git"));

    let first = Harness::new("remote-first");
    let (id, rel) = universe_with_a_scene(&first);
    let read = first.call("nwd_read", json!({"rel": rel}));
    let text = format!("{}\nThe tide turned at noon.\n", str_at(&read, "/text"));
    first.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": str_at(&read, "/hash")}),
    );
    first.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
    first.call("sync_set_remote", json!({"url": url}));
    first.call("sync_run", json!({"mode": "save-to-remote"}));

    // The first computer still holds the lease: that stops saving, not opening.
    let second = Harness::new("remote-second");
    let added = second.call("universe_open_remote", json!({"url": format!("  {url}  ")}));
    assert_eq!(str_at(&added, "/universe/id"), id);
    assert_eq!(str_at(&added, "/universe/name"), "Ember Sea");
    assert_eq!(listed(&second), vec![id.clone()]);
    assert_eq!(staged_left(&second), 0);
    // Added, not switched to.
    assert_eq!(
        second.fails("universe_current", Value::Null),
        "no-universe-open"
    );

    second.call("universe_open", json!({"id": id}));
    // Closing on the first computer releases the lease.
    first.call("universe_close", Value::Null);
    let again = second.call("nwd_read", json!({"rel": rel}));
    assert_eq!(str_at(&again, "/text"), text);
    second.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
    let report = second.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(
        report
            .pointer("/conflicts")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "{report}"
    );

    // A second open of the same remote changes nothing.
    assert_eq!(
        second.fails("universe_open_remote", json!({"url": url})),
        "already-here"
    );
    assert_eq!(listed(&second), vec![id]);
    assert_eq!(staged_left(&second), 0);
    let kept = second.call("nwd_read", json!({"rel": rel}));
    assert_eq!(str_at(&kept, "/text"), text);
}

#[test]
fn a_remote_without_a_universe_adds_nothing() {
    let remote = crate::Scratch::new("remote-bad");
    let empty = bare_remote(&remote.path().join("empty.git"));

    // A repository with a commit, but not a universe.
    let other = remote.path().join("other");
    let other_url = bare_remote(&remote.path().join("other.git"));
    git_sync::init(&other).unwrap();
    git_sync::set_identity(&other, "Ada", "ada@example.com").unwrap();
    std::fs::write(other.join("notes.txt"), "not a universe").unwrap();
    git_sync::snapshot(&other, "t0").unwrap();
    git_sync::set_remote(&other, &other_url).unwrap();
    git_sync::push(&other, None).unwrap();

    let h = Harness::new("remote-none");
    for url in [&empty, &other_url] {
        assert_eq!(
            h.fails("universe_open_remote", json!({"url": url})),
            "not-a-universe"
        );
        assert_eq!(staged_left(&h), 0);
    }
    let missing = format!("file://{}", remote.path().join("nowhere.git").display());
    assert_eq!(
        h.fails("universe_open_remote", json!({"url": missing})),
        "git"
    );
    assert_eq!(
        h.fails("universe_open_remote", json!({"url": "  "})),
        "need-remote"
    );
    assert_eq!(staged_left(&h), 0);
    assert!(listed(&h).is_empty());
}

#[test]
fn loading_the_library_clears_a_crashed_download() {
    let h = Harness::new("remote-crash");
    let left = h
        .scratch
        .path()
        .join("data/universe-staging/aa-open-1-dead");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join("universe.json"), "{}").unwrap();
    assert!(listed(&h).is_empty());
    assert!(!left.exists());
}

#[test]
fn export_a_universe_and_open_it_from_the_folder() {
    let out = crate::Scratch::new("folder-out");
    let dest = out.path().display().to_string();
    let first = Harness::new("folder-first");
    let (id, rel) = universe_with_a_scene(&first);
    let read = first.call("nwd_read", json!({"rel": rel}));
    let text = format!("{}\nThe tide turned at noon.\n", str_at(&read, "/text"));
    first.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": str_at(&read, "/hash")}),
    );

    let written = first.call("universe_export", json!({"id": id, "dest": dest}));
    let folder = std::path::PathBuf::from(written.as_str().unwrap());
    assert!(folder.ends_with("ember-sea"));
    assert!(!folder.join(".git").exists());
    assert!(!folder.join(".authorassist").exists());
    assert!(!folder.join("attribution").exists());

    // A second export asks first.
    assert_eq!(
        first.fails("universe_export", json!({"id": id, "dest": dest})),
        "export-exists"
    );
    first.call(
        "universe_export",
        json!({"id": id, "dest": dest, "replace": true}),
    );
    // Neither command reaches the app's own folders.
    let inside = first.scratch.path().join("data").display().to_string();
    assert_eq!(
        first.fails("universe_export", json!({"id": id, "dest": inside})),
        "path"
    );
    assert_eq!(
        first.fails("universe_open_folder", json!({"src": inside})),
        "path"
    );

    let second = Harness::new("folder-second");
    // The folder it was put in is not the universe itself.
    assert_eq!(
        second.fails("universe_open_folder", json!({"src": dest})),
        "not-a-universe"
    );
    let src = folder.display().to_string();
    // What a hand-made folder adds does not come in.
    std::fs::create_dir_all(folder.join(".git/hooks")).unwrap();
    std::fs::write(folder.join(".git/hooks/pre-commit"), "x").unwrap();
    let added = second.call("universe_open_folder", json!({"src": src}));
    assert_eq!(str_at(&added, "/universe/id"), id);
    assert_eq!(listed(&second), vec![id.clone()]);
    assert_eq!(staged_left(&second), 0);
    let live = second.scratch.path().join("data/universes").join(&id);
    assert!(!live.join(".git/hooks/pre-commit").exists());

    second.call("universe_open", json!({"id": id}));
    let again = second.call("nwd_read", json!({"rel": rel}));
    assert_eq!(str_at(&again, "/text"), text);
    assert_eq!(
        second.fails("universe_open_folder", json!({"src": src})),
        "already-here"
    );

    // A universe that is not open exports too.
    second.call("universe_close", Value::Null);
    let other = crate::Scratch::new("folder-closed");
    second.call(
        "universe_export",
        json!({"id": id, "dest": other.path().display().to_string()}),
    );
    assert!(other.path().join("ember-sea/universe.json").is_file());
}
