//! Undo of an agent's build must not trash items the writer added or moved in.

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

fn item_named<'a>(tree: &'a Value, name: &str) -> &'a Value {
    tree.as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == name)
        .unwrap_or_else(|| panic!("no item {name}"))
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

fn planned_build(h: &Harness) -> String {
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
        json!({"bookId": book, "rows": [row("One", "Dawn"), row("Two", "Noon")]}),
    );
    let token = listen(h, AgentLevel::Act);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let _ = call(
            &client,
            "plan_build_outline",
            json!({"summary": "Build", "bookId": book}),
        )
        .await;
        let _ = client.cancel().await;
    });
    drop(rt);
    book
}

fn undo_build(h: &Harness) -> Result<Value, String> {
    let rows = h.call("agent_activity_list", Value::Null);
    let id = rows[0]["id"].as_str().unwrap();
    match h
        .registry
        .invoke(&h.engine, "agent_activity_undo", json!({"id": id}))
    {
        Ok(v) => Ok(v),
        Err(e) => Err(e.code),
    }
}

#[test]
fn undo_of_a_build_keeps_a_scene_the_writer_added() {
    let h = Harness::new("undo-added");
    let book = planned_build(&h);
    let tree = h.call("book_tree", json!({"bookId": book}));
    let two = item_named(&tree, "Two");
    let mine = h.call(
        "item_create",
        json!({"bookId": book, "spec": {
            "parent": two["handle"],
            "itemType": "FILE",
            "class": "NOVEL",
            "layout": "DOCUMENT",
            "name": "My own scene",
            "heading": "H3"
        }}),
    );
    let rel = mine["rel"].as_str().unwrap();
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({
            "rel": rel,
            "contents": "### My own scene\n\nFour thousand words of mine.\n",
            "expectedHash": read["hash"]
        }),
    );
    let handle = mine["handle"].as_str().unwrap().to_owned();
    let undone = undo_build(&h);
    let after = trail(&h, &book, &handle);
    assert!(
        !after.to_lowercase().contains("trash"),
        "Undo trashed the writer's scene: {after}; {undone:?}"
    );
}

#[test]
fn undo_of_a_build_keeps_a_scene_the_writer_moved_in() {
    let h = Harness::new("undo-moved");
    let book = planned_build(&h);
    let tree = h.call("book_tree", json!({"bookId": book}));
    let dawn = item_named(&tree, "Dawn");
    let two = item_named(&tree, "Two");
    h.call(
        "item_move",
        json!({
            "bookId": book,
            "handle": dawn["handle"],
            "newParent": two["handle"],
            "newOrder": 1
        }),
    );
    let handle = dawn["handle"].as_str().unwrap().to_owned();
    let undone = undo_build(&h);
    let after = trail(&h, &book, &handle);
    assert!(
        !after.to_lowercase().contains("trash"),
        "Undo trashed a scene the writer moved: {after}; {undone:?}"
    );
}

#[test]
fn undo_of_a_build_keeps_an_earlier_scene_moved_in() {
    let h = Harness::new("undo-earlier");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let tree = h.call("book_tree", json!({"bookId": book}));
    let seed = tree
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|item| item["heading"] == "H3")
        .unwrap();
    let seed_handle = seed["handle"].as_str().unwrap().to_owned();
    h.call(
        "plan_start",
        json!({"spec": {"bookId": book, "steps": ["sentence", "scenes"]}}),
    );
    h.call(
        "plan_set_scene_rows",
        json!({"bookId": book, "rows": [row("One", "Dawn"), row("Two", "Noon")]}),
    );
    let token = listen(&h, AgentLevel::Act);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let _ = call(
            &client,
            "plan_build_outline",
            json!({"summary": "Build", "bookId": book}),
        )
        .await;
        let _ = client.cancel().await;
    });
    drop(rt);
    let tree = h.call("book_tree", json!({"bookId": book}));
    let two = item_named(&tree, "Two");
    h.call(
        "item_move",
        json!({
            "bookId": book,
            "handle": seed_handle,
            "newParent": two["handle"],
            "newOrder": 1
        }),
    );
    let undone = undo_build(&h);
    let after = trail(&h, &book, &seed_handle);
    assert!(
        !after.to_lowercase().contains("trash"),
        "Undo trashed an earlier scene the writer moved in: {after}; {undone:?}"
    );
}
