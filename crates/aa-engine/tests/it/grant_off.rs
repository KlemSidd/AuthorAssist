//! Off for a universe or a book must cover export, as-of reads, and queued patches.

use serde_json::{json, Value};

use crate::mcp::{call, client_runtime, connect, listen};
use crate::Harness;
use aa_ipc::AgentLevel;

fn also(h: &Harness, universes: Value, books: Value) {
    let view = h.call("agent_grants_get", Value::Null);
    h.call(
        "agent_grants_set",
        json!({"surface": "mcp", "store": {
            "application": view["mcp"]["grants"]["application"],
            "universes": universes,
            "books": books
        }}),
    );
}

fn mcp_calls(
    h: &Harness,
    level: AgentLevel,
    universes: Value,
    books: Value,
    calls: &[(&str, Value)],
) -> Vec<(bool, String)> {
    let token = listen(h, level);
    also(h, universes, books);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    let out = rt.block_on(async {
        let client = connect(&sock, &token).await;
        let mut out = Vec::new();
        for (tool, args) in calls {
            out.push(call(&client, tool, args.clone()).await);
        }
        let _ = client.cancel().await;
        out
    });
    drop(rt);
    out
}

fn scene_rel(h: &Harness, book: &str) -> String {
    let tree = h.call("book_tree", json!({"bookId": book}));
    tree.as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|item| item["heading"] == "H3")
        .unwrap()["rel"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn write_scene(h: &Harness, rel: &str, text: &str) {
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": read["hash"]}),
    );
}

#[test]
fn as_of_obeys_a_universe_off() {
    let h = Harness::new("off-as-of");
    let universe = h.call("universe_create", json!({"name": "Ember Sea"}))["universe"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    h.call(
        "compendium_create",
        json!({"type": "character", "name": "Mara Voss"}),
    );
    let out = mcp_calls(
        &h,
        AgentLevel::Read,
        json!({universe: {"Compendium": "off"}}),
        json!({}),
        &[
            ("compendium_list", json!({})),
            ("compendium_read", json!({"id": "mara-voss"})),
            ("compendium_as_of", json!({"bookId": book})),
        ],
    );
    assert!(!out[0].1.contains("Mara Voss"), "{}", out[0].1);
    assert!(!out[1].1.contains("Mara Voss"), "{}", out[1].1);
    assert!(
        !out[2].1.contains("Mara Voss"),
        "compendium_as_of ignored universe Off: {}",
        out[2].1
    );
}

#[test]
fn export_obeys_a_books_off() {
    let h = Harness::new("off-export");
    let universe = h.call("universe_create", json!({"name": "Ember Sea"}))["universe"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let rel = scene_rel(&h, &book);
    write_scene(&h, &rel, "### Opening\n\nMara cut the mooring rope.\n");
    let key = format!("{universe}/{book}");
    let dest = h.scratch.path().join("out.md");
    let out = mcp_calls(
        &h,
        AgentLevel::Act,
        json!({}),
        json!({key: {"Export": "off", "Editing": "off", "Library": "off", "Publishing": "off"}}),
        &[
            ("read", json!({"path": rel})),
            (
                "epub_export",
                json!({"bookId": book, "dest": h.scratch.path().join("out.epub")}),
            ),
            (
                "interchange_export",
                json!({
                    "format": "markdown",
                    "dest": dest,
                    "keys": [format!("book:{book}")]
                }),
            ),
        ],
    );
    assert!(!out[0].1.contains("mooring rope"), "{}", out[0].1);
    assert!(
        out[1].0 || out[1].1.contains("not permitted"),
        "{}",
        out[1].1
    );
    let got = std::fs::read_to_string(&dest).unwrap_or_default();
    assert!(
        !got.contains("mooring rope"),
        "a work with Export Off was exported"
    );
}

#[test]
fn a_books_off_covers_its_queued_text() {
    let h = Harness::new("off-queue");
    let universe = h.call("universe_create", json!({"name": "Ember Sea"}))["universe"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let rel = scene_rel(&h, &book);
    write_scene(&h, &rel, "### Opening\n\nMara cut the mooring rope.\n");
    mcp_calls(
        &h,
        AgentLevel::Propose,
        json!({}),
        json!({}),
        &[
            ("read", json!({"path": rel})),
            (
                "propose_manuscript_patch",
                json!({
                    "summary": "Fix",
                    "files": [{"path": rel, "nwd": "### Opening\n\nMara cut the mooring rope at dawn.\n"}]
                }),
            ),
        ],
    );
    let key = format!("{universe}/{book}");
    let out = mcp_calls(
        &h,
        AgentLevel::Propose,
        json!({}),
        json!({key: {"Editing": "off", "Library": "off", "Inbox": "off"}}),
        &[
            ("read", json!({"path": rel})),
            ("grep", json!({"pattern": "mooring rope"})),
            ("patch_list", json!({})),
        ],
    );
    assert!(!out[0].1.contains("mooring rope"), "{}", out[0].1);
    assert!(
        !out[1].1.contains("mooring rope"),
        "grep returned a scene of a work that is Off: {}",
        out[1].1
    );
    assert!(
        !out[2].1.contains("mooring rope"),
        "patch_list returned a scene of a work whose Inbox is Off: {}",
        out[2].1
    );
}

#[test]
fn every_listed_tool_honors_off() {
    let h = Harness::new("off-sweep");
    let universe = h.call("universe_create", json!({"name": "Ember Sea"}))["universe"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let rel = scene_rel(&h, &book);
    write_scene(&h, &rel, "### Opening\n\nMara cut the mooring rope.\n");
    h.call(
        "compendium_create",
        json!({"type": "character", "name": "Mara Voss"}),
    );
    let token = listen(&h, AgentLevel::Act);
    let key = format!("{universe}/{book}");
    also(
        &h,
        json!({universe.clone(): {
            "Library": "off",
            "Editing": "off",
            "Compendium": "off",
            "Inbox": "off",
            "Jobs": "off",
            "Metadata": "off",
            "Publishing": "off",
            "Export": "off",
            "Import": "off",
            "Planning": "off"
        }}),
        json!({key: {
            "Library": "off",
            "Editing": "off",
            "Compendium": "off",
            "Inbox": "off",
            "Jobs": "off",
            "Metadata": "off",
            "Publishing": "off",
            "Export": "off",
            "Import": "off",
            "Planning": "off"
        }}),
    );
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let dest = h.scratch.path().join("sweep.md");
    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let tools = client.list_all_tools().await.expect("tools");
        let args = json!({
            "bookId": book,
            "id": "mara-voss",
            "path": rel,
            "pattern": "mooring rope",
            "format": "markdown",
            "dest": dest,
            "keys": [format!("book:{book}")],
        });
        for tool in tools {
            let name = tool.name.to_string();
            if name == "universe_list_recents" || name == "universe_open" {
                continue;
            }
            let (_, text) = call(&client, &name, args.clone()).await;
            assert!(
                !text.contains("mooring rope") && !text.contains("Mara Voss"),
                "{name} ignored Off: {text}"
            );
        }
        let _ = client.cancel().await;
    });
    drop(rt);
    let got = std::fs::read_to_string(&dest).unwrap_or_default();
    assert!(
        !got.contains("mooring rope"),
        "an Off export still wrote the scene"
    );
}
