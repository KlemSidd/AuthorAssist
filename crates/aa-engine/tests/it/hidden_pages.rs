//! Hidden Compendium pages must stay hidden from MCP clients.

use serde_json::{json, Value};

use crate::mcp::{call, client_runtime, connect, listen};
use crate::Harness;
use aa_ipc::AgentLevel;

const SECRET: &str = "is-the-drowned-king";

fn hide_mara(h: &Harness) {
    h.call(
        "compendium_create",
        json!({"type": "character", "name": "Mara Voss"}),
    );
    let mut sheet = h.call("compendium_read", json!({"id": "mara-voss"}));
    sheet["entry"]["fields"] = json!({"role": SECRET});
    sheet["entry"]["includeInAi"] = json!(false);
    h.call(
        "compendium_write",
        json!({"entry": sheet["entry"], "expectedEntryHash": sheet["entryHash"]}),
    );
}

fn mcp_calls(h: &Harness, level: AgentLevel, calls: &[(&str, Value)]) -> Vec<(bool, String)> {
    let token = listen(h, level);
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

#[test]
fn hidden_page_cannot_be_proposed_or_listed() {
    let h = Harness::new("hidden-queue");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    hide_mara(&h);
    let out = mcp_calls(
        &h,
        AgentLevel::Propose,
        &[
            ("compendium_read", json!({"id": "mara-voss"})),
            (
                "propose_compendium_patch",
                json!({
                    "summary": "tag",
                    "files": [{
                        "path": "compendium/characters/mara-voss.json",
                        "set": {"tags": ["Mara"]}
                    }]
                }),
            ),
            ("patch_list", json!({})),
            ("grep", json!({"pattern": SECRET})),
            ("find", json!({"pattern": "*mara-voss*"})),
            (
                "read",
                json!({"path": "compendium/characters/mara-voss.json"}),
            ),
        ],
    );
    assert!(!out[0].1.contains(SECRET), "{}", out[0].1);
    assert!(
        out[1].0 || !out[1].1.contains("Enqueued"),
        "propose should refuse a hidden page: {}",
        out[1].1
    );
    assert!(
        !out[2].1.contains(SECRET),
        "patch_list shows the hidden page"
    );
    assert!(!out[3].1.contains(SECRET), "grep shows the hidden page");
    assert!(!out[4].1.contains(SECRET), "find shows the hidden page");
    assert!(!out[5].1.contains(SECRET), "read shows the hidden page");
}

#[test]
fn a_page_hidden_after_queue_is_not_listed() {
    let h = Harness::new("hidden-later");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    h.call(
        "compendium_create",
        json!({"type": "character", "name": "Mara Voss"}),
    );
    let queued = mcp_calls(
        &h,
        AgentLevel::Propose,
        &[(
            "propose_compendium_patch",
            json!({
                "summary": "role",
                "files": [{
                    "path": "compendium/characters/mara-voss.json",
                    "set": {"fields": {"role": SECRET}}
                }]
            }),
        )],
    );
    assert!(queued[0].1.contains("Enqueued"), "{}", queued[0].1);
    hide_mara_existing(&h);
    let out = mcp_calls(
        &h,
        AgentLevel::Read,
        &[
            ("patch_list", json!({})),
            ("grep", json!({"pattern": SECRET})),
        ],
    );
    assert!(
        !out[0].1.contains(SECRET),
        "patch_list shows a page hidden later"
    );
    assert!(!out[1].1.contains(SECRET), "grep shows a page hidden later");
}

fn hide_mara_existing(h: &Harness) {
    let mut sheet = h.call("compendium_read", json!({"id": "mara-voss"}));
    sheet["entry"]["includeInAi"] = json!(false);
    h.call(
        "compendium_write",
        json!({"entry": sheet["entry"], "expectedEntryHash": sheet["entryHash"]}),
    );
}

#[test]
fn agent_export_leaves_hidden_pages_out() {
    let h = Harness::new("hidden-export");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    hide_mara(&h);
    let dest = h.scratch.path().join("out.md");
    let out = mcp_calls(
        &h,
        AgentLevel::Act,
        &[(
            "interchange_export",
            json!({
                "format": "markdown",
                "dest": dest.display().to_string(),
                "keys": ["comp-type:character"]
            }),
        )],
    );
    let got = std::fs::read_to_string(&dest).unwrap_or_default();
    assert!(!got.contains(SECRET), "agent export wrote the hidden page");
    assert!(!got.contains("Mara"), "agent export wrote the hidden page");
    assert!(
        out[0].1.to_lowercase().contains("hidden") || out[0].1.to_lowercase().contains("left out"),
        "export should say hidden pages were left out: {}",
        out[0].1
    );

    let writer_dest = h.scratch.path().join("writer.md");
    h.call(
        "interchange_export",
        json!({
            "format": "markdown",
            "dest": writer_dest.display().to_string(),
            "keys": ["comp-type:character"]
        }),
    );
    let writer = std::fs::read_to_string(&writer_dest).unwrap();
    assert!(
        writer.contains(SECRET),
        "the writer's export still includes the page"
    );
}
