//! Accept remaining must return when a queued scene split is out of date.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::Harness;

fn str_at<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{pointer} missing in {value}"))
}

fn write_doc(h: &Harness, rel: &str, text: &str) {
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": str_at(&read, "/hash")}),
    );
}

#[test]
fn accept_remaining_returns_when_a_split_is_stale() {
    let h = Arc::new(Harness::new("stale-split"));
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = str_at(
        &h.call("book_create", json!({"title": "Tidewater", "slug": ""})),
        "/id",
    )
    .to_owned();
    let docs = h.call("book_list_docs", json!({"bookId": book}));
    let rel = str_at(&docs, "/2/rel").to_owned();
    let handle = str_at(&docs, "/2/handle").to_owned();
    write_doc(&h, &rel, "### One\n\nAbove.\n\nBelow.\n");
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "patch_enqueue",
        json!({"record": {
            "schemaVersion": 1,
            "id": "",
            "createdAt": "",
            "job": "mcp",
            "status": "pending",
            "kind": "structure",
            "files": [],
            "summary": "Split One",
            "author": "agent",
            "origin": {"kind": "mcp", "connectionId": "c1", "connectionLabel": "Claude"},
            "structure": {"op": "itemSplit", "spec": {
                "bookId": book,
                "handle": handle,
                "expectedHash": str_at(&read, "/hash"),
                "above": "### One\n\nAbove.\n",
                "below": "Below.\n",
                "kind": "scene",
                "name": "Later"
            }}
        }}),
    );
    write_doc(&h, &rel, "### One\n\nAbove, revised.\n\nBelow.\n");
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = Arc::clone(&h);
    std::thread::spawn(move || {
        let result = worker.registry.invoke(
            &worker.engine,
            "patch_apply_remaining",
            json!({"openId": null, "resolvedFiles": null}),
        );
        let _ = tx.send(result.map_err(|e| e.code));
    });
    let result = rx
        .recv_timeout(Duration::from_secs(8))
        .unwrap_or_else(|_| panic!("patch_apply_remaining has not returned after 8 s"));
    let report = result.expect("accept remaining");
    assert_eq!(report["accepted"], json!(0), "{report}");
    assert_eq!(report["skippedStale"], json!(1), "{report}");
    let pending = h.call("patch_list", Value::Null);
    assert_eq!(pending[0]["status"], json!("stale"), "{pending}");
    let now = h.call("nwd_read", json!({"rel": rel}));
    assert!(
        str_at(&now, "/text").contains("Above, revised."),
        "the stale split must not rewrite the scene"
    );
}
