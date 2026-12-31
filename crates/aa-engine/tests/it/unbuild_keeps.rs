//! Undo build must leave written scenes, and never trash a scene the build did not create.

use serde_json::{json, Value};

use crate::mcp::{call, client_runtime, connect, listen};
use crate::Harness;
use aa_ipc::AgentLevel;

fn trail(h: &Harness, book: &str, handle: &str) -> String {
    let tree = h.call("book_tree", json!({"bookId": book}));
    let items = tree.as_array().unwrap();
    let mut out = Vec::new();
    let mut cur = Some(handle.to_string());
    while let Some(id) = cur {
        let Some(item) = items.iter().find(|i| i["handle"] == id) else {
            break;
        };
        out.push(item["name"].as_str().unwrap_or("").to_string());
        cur = item["parent"].as_str().map(str::to_string);
    }
    out.join(" < ")
}

fn write_scene(h: &Harness, rel: &str, text: &str) {
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": read["hash"]}),
    );
}

fn row(ch: &str, title: &str) -> Value {
    json!({
        "rowId": null,
        "chapter": ch,
        "title": title,
        "pov": null,
        "synopsis": "Something happens.",
        "plan": {},
        "notes": []
    })
}

#[test]
fn the_apps_undo_build_leaves_written_scenes() {
    let h = Harness::new("unbuild-app");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    h.call(
        "plan_start",
        json!({"spec": {"bookId": book, "steps": ["sentence", "scenes"]}}),
    );
    h.call(
        "plan_set_scene_rows",
        json!({"bookId": book, "rows": [row("One", "Dawn")]}),
    );
    let built = h.call("plan_build_outline", json!({"bookId": book}));
    let rel = built["scenes"][0]["rel"].as_str().unwrap().to_owned();
    let handle = built["scenes"][0]["handle"].as_str().unwrap().to_owned();
    write_scene(
        &h,
        &rel,
        "### Dawn\n\n%Synopsis: Something happens.\n\nFour thousand words of mine.\n",
    );
    let status = h.call(
        "plan_unbuild",
        json!({"bookId": book, "handles": built["created"]}),
    );
    let after = trail(&h, &book, &handle);
    assert!(
        !after.to_lowercase().contains("trash"),
        "Undo build trashed a scene written since: {after}"
    );
    let kept = status["kept"].as_array().cloned().unwrap_or_default();
    assert!(
        kept.iter().any(|name| name.as_str() == Some("Dawn")),
        "Undo build did not say it kept Dawn: {status}"
    );
}

#[test]
fn an_agent_unbuild_does_not_trash_a_linked_draft_scene() {
    let h = Harness::new("unbuild-agent");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let tree = h.call("book_tree", json!({"bookId": book}));
    let scene = tree
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|item| item["heading"] == "H3")
        .unwrap();
    let rel = scene["rel"].as_str().unwrap().to_owned();
    let handle = scene["handle"].as_str().unwrap().to_owned();
    write_scene(&h, &rel, "### Opening\n\nFour thousand words of mine.\n");
    h.call(
        "plan_start",
        json!({"spec": {"bookId": book, "fromOutline": true}}),
    );
    let token = listen(&h, AgentLevel::Act);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let _ = call(
            &client,
            "plan_unbuild",
            json!({"summary": "Tidy", "bookId": book, "handles": [handle]}),
        )
        .await;
        let _ = client.cancel().await;
    });
    drop(rt);
    let after = trail(&h, &book, &handle);
    assert!(
        !after.to_lowercase().contains("trash"),
        "an agent at Planning Act trashed a written scene: {after}"
    );
}

#[test]
fn undo_of_an_agent_unbuild_restores_trashed_items() {
    let h = Harness::new("unbuild-undo");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    h.call(
        "plan_start",
        json!({"spec": {"bookId": book, "steps": ["sentence", "scenes"]}}),
    );
    h.call(
        "plan_set_scene_rows",
        json!({"bookId": book, "rows": [row("One", "Dawn")]}),
    );
    let built = h.call("plan_build_outline", json!({"bookId": book}));
    let handle = built["scenes"][0]["handle"].as_str().unwrap().to_owned();
    let token = listen(&h, AgentLevel::Act);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let _ = call(
            &client,
            "plan_unbuild",
            json!({"summary": "Tidy", "bookId": book, "handles": built["created"]}),
        )
        .await;
        let _ = client.cancel().await;
    });
    drop(rt);
    let trashed = trail(&h, &book, &handle);
    assert!(
        trashed.to_lowercase().contains("trash"),
        "empty built scene should go to Trash: {trashed}"
    );
    let rows = h.call("agent_activity_list", Value::Null);
    let id = rows[0]["id"].as_str().unwrap();
    let undone = h.call("agent_activity_undo", json!({"id": id}));
    assert_eq!(undone["undone"], json!(true), "{undone}");
    let after = trail(&h, &book, &handle);
    assert!(
        !after.to_lowercase().contains("trash"),
        "Undo reported success but left the scene in Trash: {after}"
    );
}
