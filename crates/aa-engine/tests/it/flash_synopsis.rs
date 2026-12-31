//! An agent flash synopsis at Act must be listed, and Undo must restore it.

use serde_json::{json, Value};

use crate::mcp::{call, client_runtime, connect, listen};
use crate::Harness;
use aa_ipc::AgentLevel;

fn write_doc(h: &Harness, rel: &str, text: &str) {
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": read["hash"]}),
    );
}

fn flash_ready(h: &Harness) -> (String, String) {
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Spark", "slug": "spark", "preset": "flash"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let tree = h.call("book_tree", json!({"bookId": book}));
    let piece = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["heading"] == "H3")
        .unwrap();
    let rel = piece["rel"].as_str().unwrap().to_owned();
    write_doc(
        h,
        &rel,
        "### Spark\n\n%Synopsis: The line I wrote and want to keep.\n\nMy prose.\n",
    );
    h.call(
        "plan_start",
        json!({"spec": {"bookId": book, "steps": ["sentence"]}}),
    );
    let status = h.call("plan_get", json!({"bookId": book}));
    let note = status["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["id"] == "sentence")
        .unwrap()["noteRel"]
        .as_str()
        .unwrap()
        .to_owned();
    write_doc(
        h,
        &note,
        "# One sentence\n\nA pilot burns her own harbor.\n",
    );
    (book, rel)
}

fn mcp_flash(h: &Harness, book: &str) {
    let token = listen(h, AgentLevel::Act);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let _ = call(
            &client,
            "plan_flash_synopsis",
            json!({"summary": "Fill it", "bookId": book}),
        )
        .await;
        let _ = client.cancel().await;
    });
    drop(rt);
}

#[test]
fn flash_synopsis_at_act_is_listed_with_undo() {
    let h = Harness::new("flash-act");
    let (book, rel) = flash_ready(&h);
    mcp_flash(&h, &book);
    let after = h.call("nwd_read", json!({"rel": rel}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        after.contains("A pilot burns her own harbor."),
        "flash synopsis was not applied:\n{after}"
    );
    let rows = h.call("agent_activity_list", Value::Null);
    assert_eq!(
        rows.as_array().unwrap().len(),
        1,
        "the agent changed the manuscript and no Activity row exists: {rows}"
    );
    let id = rows[0]["id"].as_str().unwrap();
    let undone = h.call("agent_activity_undo", json!({"id": id}));
    assert_eq!(undone["undone"], json!(true), "{undone}");
    let restored = h.call("nwd_read", json!({"rel": rel}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        restored.contains("want to keep"),
        "Undo did not restore the writer's synopsis:\n{restored}"
    );
}

#[test]
fn undo_of_flash_synopsis_refuses_a_later_edit() {
    let h = Harness::new("flash-undo-edit");
    let (book, rel) = flash_ready(&h);
    mcp_flash(&h, &book);
    write_doc(
        &h,
        &rel,
        "### Spark\n\n%Synopsis: A pilot burns her own harbor.\n\nMy prose, edited.\n",
    );
    let rows = h.call("agent_activity_list", Value::Null);
    let id = rows[0]["id"].as_str().unwrap();
    assert_eq!(
        h.fails("agent_activity_undo", json!({"id": id})),
        "undo-conflict"
    );
    let now = h.call("nwd_read", json!({"rel": rel}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(now.contains("edited"), "{now}");
}
