//! Chats left out of Git must not block Get latest or look like unsaved work.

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

fn set_commit_chats(h: &Harness, value: &str) {
    let mut settings = h.call("universe_settings_get", Value::Null);
    settings["commitChats"] = json!(value);
    h.call("universe_settings_set", json!({"settings": settings}));
}

fn pair(remote: &Scratch) -> (Harness, Harness, String, String) {
    let origin = remote.path().join("novel.git");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-q", "-b", "main"]);
    let url = format!("file://{}", origin.display());

    let a = Harness::new("chat-a");
    let id = str_at(
        &a.call("universe_create", json!({"name": "Ember Sea"})),
        "/universe/id",
    )
    .to_owned();
    let book = a.call("book_create", json!({"title": "Tidewater", "slug": ""}));
    let rel = first_doc(&a, str_at(&book, "/id"));
    write_doc(&a, &rel, "### One\n\nBase line.\n");
    ident(&a);
    a.call("sync_set_remote", json!({"url": url.clone()}));
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    let b = Harness::new("chat-b");
    b.call("universe_open_remote", json!({"url": url}));
    b.call("universe_open", json!({"id": id.clone()}));
    ident(&b);
    (a, b, id, rel)
}

fn create_chat(h: &Harness) -> String {
    let session = h.call(
        "story_session_create",
        json!({"title": "Notes", "attachments": []}),
    );
    str_at(&session, "/id").to_owned()
}

fn chat_path(id: &str) -> String {
    format!("chats/story/{id}.jsonl")
}

#[test]
fn get_latest_works_when_chats_are_left_out() {
    let remote = Scratch::new("chat-none");
    let (a, b, id, rel) = pair(&remote);
    set_commit_chats(&b, "none");
    let session = create_chat(&b);
    let chat = replica(&b, &id).join(chat_path(&session));
    let before = std::fs::read(&chat).unwrap();

    let synced = b.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(synced["status"]["dirty"], false, "{synced}");
    b.call("universe_close", Value::Null);

    a.call("universe_open", json!({"id": id.clone()}));
    write_doc(&a, &rel, "### One\n\nFrom A.\n");
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    b.call("universe_open", json!({"id": id.clone()}));
    let latest = b.call("sync_run", json!({"mode": "get-latest"}));
    assert_eq!(latest["status"]["dirty"], false, "{latest}");
    assert_eq!(std::fs::read(&chat).unwrap(), before);
    let text = b.call("nwd_read", json!({"rel": rel}));
    assert_eq!(str_at(&text, "/text"), "### One\n\nFrom A.\n");
}

#[test]
fn research_omits_untagged_chats_from_dirty_status() {
    let remote = Scratch::new("chat-research");
    let (_a, b, id, _) = pair(&remote);
    set_commit_chats(&b, "research");
    create_chat(&b);
    let omitted = replica(&b, &id).join("chats/notes.jsonl");
    std::fs::write(&omitted, "{\"role\":\"user\"}\n").unwrap();

    let synced = b.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(synced["status"]["dirty"], false, "{synced}");
    let latest = b.call("sync_run", json!({"mode": "get-latest"}));
    assert_eq!(latest["message"], "Already up to date.", "{latest}");
    assert_eq!(
        std::fs::read_to_string(&omitted).unwrap(),
        "{\"role\":\"user\"}\n"
    );
}

#[test]
fn all_commits_chats_and_get_latest_still_works() {
    let remote = Scratch::new("chat-all");
    let (_a, b, id, _) = pair(&remote);
    set_commit_chats(&b, "all");
    let session = create_chat(&b);
    let synced = b.call("sync_run", json!({"mode": "sync"}));
    assert_eq!(synced["status"]["dirty"], false, "{synced}");
    let latest = b.call("sync_run", json!({"mode": "get-latest"}));
    assert_eq!(latest["message"], "Already up to date.", "{latest}");
    assert!(replica(&b, &id).join(chat_path(&session)).is_file());
}

#[test]
fn get_latest_still_refuses_an_unsaved_scene() {
    let remote = Scratch::new("chat-dirty-scene");
    let (_a, b, _id, rel) = pair(&remote);
    set_commit_chats(&b, "none");
    create_chat(&b);
    b.call("sync_run", json!({"mode": "sync"}));
    write_doc(&b, &rel, "### One\n\nUnsaved.\n");
    let err = b.fails("sync_run", json!({"mode": "get-latest"}));
    assert_eq!(err, "dirty-worktree");
}

#[test]
fn get_latest_keeps_a_local_chat_the_remote_also_changed() {
    let remote = Scratch::new("chat-keep");
    let (a, b, id, rel) = pair(&remote);
    a.call("universe_open", json!({"id": id.clone()}));
    let session = create_chat(&a);
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);
    b.call("sync_run", json!({"mode": "sync"}));

    set_commit_chats(&b, "none");
    b.call("sync_run", json!({"mode": "sync"}));
    let chat = replica(&b, &id).join(chat_path(&session));
    let local = b"{\"role\":\"user\",\"text\":\"kept locally\"}\n";
    std::fs::write(&chat, local).unwrap();
    b.call("universe_close", Value::Null);

    a.call("universe_open", json!({"id": id.clone()}));
    let remote_chat = replica(&a, &id).join(chat_path(&session));
    std::fs::write(&remote_chat, b"{\"role\":\"user\",\"text\":\"from A\"}\n").unwrap();
    write_doc(&a, &rel, "### One\n\nFrom A.\n");
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    b.call("universe_open", json!({"id": id.clone()}));
    let latest = b.call("sync_run", json!({"mode": "get-latest"}));
    assert_eq!(latest["fetched"], true, "{latest}");
    assert_eq!(std::fs::read(&chat).unwrap(), local);
}
