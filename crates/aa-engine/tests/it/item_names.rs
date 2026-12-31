//! Item names stay one line, so a save cannot grow the scene header into the prose.

use serde_json::json;

#[cfg(all(unix, not(target_os = "android")))]
use crate::mcp::{call, client_runtime, connect, listen};
use crate::Harness;
#[cfg(all(unix, not(target_os = "android")))]
use aa_ipc::AgentLevel;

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

fn save_twice(h: &Harness, rel: &str) {
    for _ in 0..2 {
        let text = h.call("nwd_read", json!({"rel": rel}))["text"]
            .as_str()
            .unwrap()
            .to_owned();
        write_scene(h, rel, &text);
    }
}

fn assert_clean(h: &Harness, rel: &str) {
    let now = h.call("nwd_read", json!({"rel": rel}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(now.trim(), "### Opening\n\nMine.", "{now}");
    assert!(
        !now.contains("%%~"),
        "header lines leaked into the prose:\n{now}"
    );
}

#[test]
fn rename_collapses_line_breaks_and_saves_stay_clean() {
    for name in ["Night\nwatch", "Night\rwatch", "Night\r\nwatch"] {
        let h = Harness::new("name-break");
        h.call("universe_create", json!({"name": "Ember Sea"}));
        let book = h.call("book_create", json!({"title": "Tidewater", "slug": ""}))["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let (rel, handle) = scene(&h, &book);
        write_scene(&h, &rel, "### Opening\n\nMine.\n");
        h.call(
            "item_rename",
            json!({"bookId": book, "handle": handle, "name": name}),
        );
        let tree = h.call("book_tree", json!({"bookId": book}));
        let renamed = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["handle"] == handle)
            .unwrap();
        assert_eq!(renamed["name"], json!("Night watch"), "{name:?}");
        save_twice(&h, &rel);
        assert_clean(&h, &rel);
    }
}

#[test]
fn create_collapses_line_breaks_in_the_name() {
    let h = Harness::new("name-create");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call("book_create", json!({"title": "Tidewater", "slug": ""}))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let tree = h.call("book_tree", json!({"bookId": book}));
    let parent = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["heading"] == "H2")
        .unwrap()["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let made = h.call(
        "item_create",
        json!({"bookId": book, "spec": {
            "parent": parent,
            "itemType": "FILE",
            "class": "NOVEL",
            "layout": "DOCUMENT",
            "name": "Night\nwatch",
            "heading": "H3"
        }}),
    );
    assert_eq!(made["name"], json!("Night watch"));
}

#[cfg(all(unix, not(target_os = "android")))]
#[test]
fn an_mcp_rename_with_a_line_break_does_not_grow_the_header() {
    let h = Harness::new("name-mcp");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (rel, handle) = scene(&h, &book);
    write_scene(&h, &rel, "### Opening\n\nMine.\n");
    let token = listen(&h, AgentLevel::Propose);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let _ = call(
            &client,
            "item_rename",
            json!({"summary": "Rename", "bookId": book, "handle": handle, "name": "Night\nwatch"}),
        )
        .await;
        let _ = client.cancel().await;
    });
    drop(rt);
    h.call(
        "patch_apply_remaining",
        json!({"openId": null, "resolvedFiles": null}),
    );
    save_twice(&h, &rel);
    assert_clean(&h, &rel);
}
