//! A manuscript scene is never a plan note, even if work.json says so.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

use crate::mcp::{call, client_runtime, connect, listen};
use crate::Harness;
use aa_ipc::AgentLevel;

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

fn scene(h: &Harness, book: &str) -> (String, String) {
    let tree = h.call("book_tree", json!({"bookId": book}));
    let item = tree
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|item| item["heading"] == "H3")
        .unwrap();
    (
        item["rel"].as_str().unwrap().to_owned(),
        item["handle"].as_str().unwrap().to_owned(),
    )
}

fn write_scene(h: &Harness, rel: &str, text: &str) {
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": read["hash"]}),
    );
}

fn mark_plan(root: &Path, handle: &str) {
    let path = root.join("books/tidewater/work.json");
    let mut work: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    work["nodes"][handle] = json!({"role": "plan", "planStep": "paragraph"});
    std::fs::write(&path, serde_json::to_string_pretty(&work).unwrap()).unwrap();
}

fn mcp_plan(h: &Harness, book: &str, rel: &str) {
    let token = listen(h, AgentLevel::Act);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let _ = call(&client, "read", json!({"path": rel})).await;
        let _ = call(
            &client,
            "propose_plan_patch",
            json!({
                "summary": "Plan",
                "bookId": book,
                "path": rel,
                "nwd": "### Opening\n\nAgent text.\n"
            }),
        )
        .await;
        let _ = client.cancel().await;
    });
    drop(rt);
}

fn scene_text(h: &Harness, rel: &str) -> String {
    h.call("nwd_read", json!({"rel": rel}))["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_work_json_plan_role_does_not_open_the_manuscript() {
    let h = Harness::new("plan-role-local");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (rel, handle) = scene(&h, &book);
    write_scene(&h, &rel, "### Opening\n\nFour thousand words of mine.\n");
    h.call(
        "plan_start",
        json!({"spec": {"bookId": book, "steps": ["sentence", "scenes"]}}),
    );
    let root: PathBuf = h.call("universe_current", Value::Null)["path"]
        .as_str()
        .unwrap()
        .into();
    mark_plan(&root, &handle);
    mcp_plan(&h, &book, &rel);
    let now = scene_text(&h, &rel);
    assert!(
        now.contains("Four thousand words of mine"),
        "an agent overwrote a Novel scene without Accept: {now}"
    );
    assert!(!now.contains("Agent text."), "{now}");
}

#[test]
fn a_plan_role_from_get_latest_does_not_open_the_manuscript() {
    let h = Harness::new("plan-role-sync");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (rel, handle) = scene(&h, &book);
    write_scene(&h, &rel, "### Opening\n\nFour thousand words of mine.\n");
    h.call(
        "plan_start",
        json!({"spec": {"bookId": book, "steps": ["sentence", "scenes"]}}),
    );
    let tmp = h.scratch.path().join("remote");
    std::fs::create_dir_all(&tmp).unwrap();
    git(&tmp, &["init", "-q", "--bare", "-b", "main", "novel.git"]);
    let url = format!("file://{}", tmp.join("novel.git").display());
    h.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
    h.call("sync_set_remote", json!({"url": url}));
    h.call("sync_run", json!({"mode": "sync"}));
    git(&tmp, &["clone", "-q", &url, "clone"]);
    let clone = tmp.join("clone");
    mark_plan(&clone, &handle);
    git(
        &clone,
        &[
            "-c",
            "user.name=M",
            "-c",
            "user.email=m@example.com",
            "commit",
            "-q",
            "-am",
            "x",
        ],
    );
    git(&clone, &["push", "-q", "origin", "HEAD:main"]);
    h.call("sync_run", json!({"mode": "get-latest"}));
    mcp_plan(&h, &book, &rel);
    let now = scene_text(&h, &rel);
    assert!(
        now.contains("Four thousand words of mine"),
        "Get latest let an agent overwrite a Novel scene: {now}"
    );
    assert!(!now.contains("Agent text."), "{now}");
}
