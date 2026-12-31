//! A Compendium patch must not create a second page with an id already in use.

use serde_json::{json, Value};

use crate::mcp::{call, client_runtime, connect, listen};
use crate::Harness;
use aa_ipc::AgentLevel;

fn dune_pages(h: &Harness) -> Vec<String> {
    h.call("compendium_list", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["id"] == "dune")
        .map(|row| row["name"].as_str().unwrap_or("").to_string())
        .collect()
}

fn propose_dune_place(h: &Harness) -> (bool, String) {
    let token = listen(h, AgentLevel::Act);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    let out = rt.block_on(async {
        let client = connect(&sock, &token).await;
        let result = call(
            &client,
            "propose_compendium_patch",
            json!({"summary": "Add Dune", "files": [
                {"path": "compendium/locations/dune.json", "newFile": true, "set": {
                    "schemaVersion": 1,
                    "id": "dune",
                    "slug": "dune",
                    "type": "location",
                    "name": "Dune (place)",
                    "nwd": "compendium/locations/dune.nwd"
                }},
                {"path": "compendium/locations/dune.nwd", "newFile": true, "nwd": "# Dune (place)\n\nSand.\n"}
            ]}),
        )
        .await;
        let _ = client.cancel().await;
        result
    });
    drop(rt);
    out
}

#[test]
fn a_patch_cannot_add_a_second_page_with_one_id() {
    let h = Harness::new("comp-id");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    h.call(
        "compendium_create",
        json!({"type": "character", "name": "Dune"}),
    );
    let (_, text) = propose_dune_place(&h);
    assert!(
        text.contains("already used") || text.contains("dune"),
        "a second page with id dune was accepted: {text}"
    );
    let dunes = dune_pages(&h);
    assert_eq!(dunes, vec!["Dune".to_string()], "{dunes:?}");
    let read = h.call("compendium_read", json!({"id": "dune"}));
    assert_eq!(read["entry"]["name"], json!("Dune"));
}

#[test]
fn a_queued_patch_cannot_reuse_an_id_at_accept() {
    let h = Harness::new("comp-id-accept");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let token = listen(&h, AgentLevel::Propose);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let (err, text) = call(
            &client,
            "propose_compendium_patch",
            json!({"summary": "Add Dune", "files": [
                {"path": "compendium/locations/dune.json", "newFile": true, "set": {
                    "schemaVersion": 1,
                    "id": "dune",
                    "slug": "dune",
                    "type": "location",
                    "name": "Dune (place)",
                    "nwd": "compendium/locations/dune.nwd"
                }},
                {"path": "compendium/locations/dune.nwd", "newFile": true, "nwd": "# Dune (place)\n\nSand.\n"}
            ]}),
        )
        .await;
        assert!(!err, "{text}");
        let _ = client.cancel().await;
    });
    drop(rt);
    h.call(
        "compendium_create",
        json!({"type": "character", "name": "Dune"}),
    );
    let pending = h.call("patch_list", Value::Null);
    let id = pending[0]["id"].as_str().unwrap();
    let err = h.fails("patch_apply", json!({"id": id}));
    assert!(!err.is_empty(), "{err}");
    assert_eq!(dune_pages(&h), vec!["Dune".to_string()]);
}

#[test]
fn a_patch_cannot_rename_an_id_onto_one_in_use() {
    let h = Harness::new("comp-id-rename");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    h.call(
        "compendium_create",
        json!({"type": "character", "name": "Dune"}),
    );
    h.call(
        "compendium_create",
        json!({"type": "character", "name": "Harbor"}),
    );
    let token = listen(&h, AgentLevel::Propose);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    let (_, text) = rt.block_on(async {
        let client = connect(&sock, &token).await;
        let result = call(
            &client,
            "propose_compendium_patch",
            json!({"summary": "Rename", "files": [{
                "path": "compendium/characters/harbor.json",
                "set": {"id": "dune", "slug": "dune"}
            }]}),
        )
        .await;
        let _ = client.cancel().await;
        result
    });
    drop(rt);
    assert!(
        text.contains("invalid patch") || text.contains("already used"),
        "renaming onto an id in use was accepted: {text}"
    );
    let harbor = h.call("compendium_read", json!({"id": "harbor"}));
    assert_eq!(harbor["entry"]["id"], json!("harbor"));
}

#[test]
fn a_duplicate_id_already_on_disk_is_reported() {
    let h = Harness::new("comp-id-dup");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    h.call(
        "compendium_create",
        json!({"type": "character", "name": "Dune"}),
    );
    let root = h.call("universe_current", Value::Null)["path"]
        .as_str()
        .unwrap()
        .to_owned();
    let src = std::path::Path::new(&root).join("compendium/characters/dune.json");
    let dest_dir = std::path::Path::new(&root).join("compendium/locations");
    std::fs::create_dir_all(&dest_dir).unwrap();
    let mut entry: Value = serde_json::from_str(&std::fs::read_to_string(&src).unwrap()).unwrap();
    entry["type"] = json!("location");
    entry["name"] = json!("Dune (place)");
    entry["nwd"] = json!("compendium/locations/dune.nwd");
    std::fs::write(
        dest_dir.join("dune.json"),
        serde_json::to_string_pretty(&entry).unwrap(),
    )
    .unwrap();
    std::fs::write(dest_dir.join("dune.nwd"), "# Dune (place)\n\nSand.\n").unwrap();
    assert_eq!(
        h.fails("compendium_read", json!({"id": "dune"})),
        "invalid-patch"
    );
    assert_eq!(dune_pages(&h).len(), 2);
}
