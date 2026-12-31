//! A Compendium change an agent makes at Act (#414): applied with Accept's code, listed in
//! Activity, and undone from there. Through the registry, with a scripted model.

use serde_json::{json, Value};

use crate::story::{fake_model, new_session, pending_patches, use_model, wait_for_end, Reply};
use crate::Harness;

const INES_JSON: &str = "compendium/characters/ines-vale.json";
const INES_PAGE: &str = "compendium/characters/ines-vale.nwd";

fn at(h: &Harness, surface: &str, areas: Value) {
    h.call(
        "agent_grants_set",
        json!({"surface": surface, "store": {"application": areas}}),
    );
}

/// A universe with a page, Mara, and the panel's Compendium at Act.
fn world(tag: &str) -> Harness {
    let h = Harness::new(tag);
    h.call("universe_create", json!({"name": "Ember Sea"}));
    h.call(
        "compendium_create",
        json!({"type": "character", "name": "Mara Voss"}),
    );
    at(&h, "panel", json!({"Compendium": "act"}));
    h
}

fn root(h: &Harness) -> std::path::PathBuf {
    h.call("universe_current", Value::Null)["path"]
        .as_str()
        .unwrap()
        .into()
}

fn page(h: &Harness, rel: &str) -> Option<String> {
    std::fs::read_to_string(root(h).join(rel)).ok()
}

fn role(value: &str) -> Value {
    json!({
        "summary": "Give Mara a role",
        "files": [{
            "path": "compendium/characters/mara-voss.json",
            "set": {"fields": {"role": value}}
        }]
    })
}

fn ines() -> Value {
    json!({
        "summary": "Add Ines",
        "files": [
            {"path": INES_JSON, "newFile": true, "set": {
                "schemaVersion": 1, "id": "ines-vale", "slug": "ines-vale", "type": "character",
                "name": "Ines Vale", "nwd": INES_PAGE, "tags": ["Ines"]
            }},
            {"path": INES_PAGE, "newFile": true, "nwd": "# Ines Vale\n\nA smuggler.\n"}
        ]
    })
}

/// One message whose only tool call is `args`. Returns the end event and what the agent read
/// as the tool's result.
fn send(h: &Harness, session: &str, args: Value, level: Value) -> (Value, String) {
    let model = fake_model(
        vec![
            Reply::Tool("propose_compendium_patch", args),
            Reply::Text("Done."),
        ],
        false,
    );
    use_model(h, &model);
    h.call(
        "story_send",
        json!({"sessionId": session, "text": "Go on.", "levels": {"Compendium": level}}),
    );
    let end = wait_for_end(h, session);
    assert!(end["error"].is_null(), "{end}");
    let bodies = model.bodies.lock().unwrap();
    let result = bodies[1]["messages"].as_array().unwrap().last().unwrap()["content"].to_string();
    (end, result)
}

fn activity(h: &Harness) -> Vec<Value> {
    h.call("agent_activity_list", Value::Null)
        .as_array()
        .unwrap()
        .clone()
}

/// The paths `doc:replaced` named, and whether each other event was sent.
fn replaced(h: &Harness) -> (Vec<String>, Vec<String>) {
    let mut paths = Vec::new();
    let mut names = Vec::new();
    for event in h.engine.events().drain() {
        if event.name == "doc:replaced" {
            for path in event.payload["paths"].as_array().unwrap() {
                paths.push(path.as_str().unwrap().to_owned());
            }
        }
        names.push(event.name);
    }
    (paths, names)
}

#[test]
fn a_change_at_act_applies_is_listed_and_undoes() {
    let h = world("act-apply");
    let mara = "compendium/characters/mara-voss.json";
    let before = page(&h, mara).unwrap();
    // A chat and Workshop follow the same rule.
    for kind in ["chat", "workshop"] {
        let session = h.call(
            "story_session_create",
            json!({"title": "Notes", "attachments": [], "kind": kind}),
        );
        let session = session["id"].as_str().unwrap();
        let (end, reply) = send(&h, session, role("captain"), json!("act"));
        assert!(reply.contains("Applied pat_"), "{reply}");
        assert_eq!(end["turn"]["applied"].as_array().unwrap().len(), 1, "{end}");
        assert_eq!(end["turn"]["proposals"], json!([]), "{end}");
        assert!(pending_patches(&h).is_empty());
        assert!(page(&h, mara).unwrap().contains("captain"));

        let row = activity(&h).remove(0);
        assert_eq!(row["area"], "Compendium");
        assert_eq!(
            row["pages"],
            json!([{"id": "mara-voss", "name": "Mara Voss", "created": false}])
        );
        assert_eq!(row["bookId"], Value::Null);
        assert_eq!(row["patchId"], end["turn"]["applied"][0]);

        replaced(&h);
        let undone = h.call("agent_activity_undo", json!({"id": row["id"]}));
        assert_eq!(undone["undone"], true);
        assert_eq!(page(&h, mara).unwrap(), before);
        // Undo tells an open sheet and the outline, as Accept does.
        let (paths, names) = replaced(&h);
        assert_eq!(paths, [mara]);
        for name in ["agent:activity", "work:changed"] {
            assert!(names.iter().any(|n| n == name), "{names:?}");
        }
        assert_eq!(
            h.fails("agent_activity_undo", json!({"id": row["id"]})),
            "agent-activity"
        );
    }
}

/// The open sheet and editor follow `doc:replaced`; without it an open sheet would keep
/// showing, and later save, the old fields.
#[test]
fn applying_at_act_sends_the_events_accept_sends() {
    let h = world("act-events");
    let session = new_session(&h);
    let model = fake_model(
        vec![
            Reply::Tool("propose_compendium_patch", ines()),
            Reply::Text("Done."),
        ],
        false,
    );
    use_model(&h, &model);
    h.engine.events().drain();
    h.call(
        "story_send",
        json!({"sessionId": session, "text": "Go on.", "levels": {"Compendium": "act"}}),
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let (mut paths, mut names) = (Vec::new(), Vec::new());
    while !names.iter().any(|n| n == "agent:activity") {
        assert!(std::time::Instant::now() < deadline, "{names:?}");
        h.engine
            .events()
            .wait(std::time::Duration::from_millis(100));
        let (p, n) = replaced(&h);
        paths.extend(p);
        names.extend(n);
    }
    assert_eq!(paths, [INES_JSON, INES_PAGE]);
}

#[test]
fn a_message_at_queue_leaves_the_change_waiting() {
    let h = world("act-lowered");
    let session = new_session(&h);
    let (end, reply) = send(&h, &session, role("captain"), json!("propose"));
    assert!(reply.contains("Enqueued pat_"), "{reply}");
    assert_eq!(end["turn"]["applied"], json!([]), "{end}");
    assert_eq!(pending_patches(&h).len(), 1);
    assert!(activity(&h).is_empty());

    // And a message cannot raise the setting.
    at(&h, "panel", json!({"Compendium": "propose"}));
    send(&h, &session, ines(), json!("act"));
    assert_eq!(pending_patches(&h).len(), 2);
    assert_eq!(page(&h, INES_JSON), None);
}

#[test]
fn a_delete_waits_at_act_even_beside_an_edit() {
    let h = world("act-delete");
    let session = new_session(&h);
    let nwd = "compendium/characters/mara-voss.nwd";
    let mut mixed = role("captain");
    mixed["files"]
        .as_array_mut()
        .unwrap()
        .push(json!({"path": nwd, "deleteFile": true}));
    let (end, reply) = send(&h, &session, mixed, json!("act"));
    assert!(reply.contains("Enqueued pat_"), "{reply}");
    assert!(reply.contains("always waits for the writer"), "{reply}");
    // The Inbox link still gets the bare id.
    assert_eq!(end["turn"]["proposals"][0], pending_patches(&h)[0]["id"]);
    assert!(page(&h, nwd).is_some());
    assert!(!page(&h, "compendium/characters/mara-voss.json")
        .unwrap()
        .contains("captain"));
    assert!(activity(&h).is_empty());
}

/// An agent at Act could otherwise unhide a page and then read it.
#[test]
fn a_change_to_a_page_hidden_from_ai_waits_at_act() {
    let h = world("act-hidden");
    let json_rel = "compendium/characters/mara-voss.json";
    let nwd_rel = "compendium/characters/mara-voss.nwd";
    let mut sheet = h.call("compendium_read", json!({"id": "mara-voss"}));
    sheet["entry"]["includeInAi"] = json!(false);
    h.call(
        "compendium_write",
        json!({"entry": sheet["entry"], "expectedEntryHash": sheet["entryHash"]}),
    );
    let before = (page(&h, json_rel), page(&h, nwd_rel));
    // The page text is refused before it is queued: the agent cannot have read it.
    for (file, why) in [
        (
            json!({"path": json_rel, "set": {"includeInAi": true}}),
            "that sheet is not available",
        ),
        (
            json!({"path": json_rel, "set": {"fields": {"role": "captain"}}}),
            "that sheet is not available",
        ),
        (
            json!({"path": nwd_rel, "nwd": "# Mara Voss\n\nNot mine.\n"}),
            "that sheet is not available",
        ),
    ] {
        let session = new_session(&h);
        let args = json!({"summary": "Change Mara", "files": [file]});
        let (_, reply) = send(&h, &session, args, json!("act"));
        assert!(reply.contains(why), "{reply}");
        assert!(pending_patches(&h).is_empty());
        assert_eq!((page(&h, json_rel), page(&h, nwd_rel)), before);
    }
    assert!(activity(&h).is_empty());
}

#[test]
fn a_change_that_cannot_be_listed_is_not_applied() {
    let h = world("act-nolog");
    let session = new_session(&h);
    let log = h.scratch.path().join("config/agent-activity");
    std::fs::write(&log, "a file where the folder goes").unwrap();
    let (end, reply) = send(&h, &session, role("captain"), json!("act"));
    assert!(reply.contains("Enqueued pat_"), "{reply}");
    assert!(reply.contains("could not be listed in Activity"), "{reply}");
    assert_eq!(end["turn"]["proposals"][0], pending_patches(&h)[0]["id"]);
    assert!(!page(&h, "compendium/characters/mara-voss.json")
        .unwrap()
        .contains("captain"));
    // The writer can still accept it.
    let id = pending_patches(&h)[0]["id"].clone();
    h.call("patch_apply", json!({"id": id, "resolvedFiles": null}));
    assert!(page(&h, "compendium/characters/mara-voss.json")
        .unwrap()
        .contains("captain"));
}

#[test]
fn undo_after_a_later_edit_refuses_and_can_be_tried_again() {
    let h = world("act-refuse");
    let session = new_session(&h);
    let mara = "compendium/characters/mara-voss.json";
    send(&h, &session, role("captain"), json!("act"));
    send(&h, &session, role("admiral"), json!("act"));
    let rows = activity(&h);
    assert_eq!(rows.len(), 2);
    let now = page(&h, mara);
    // Newest first: the older one is under the newer.
    assert_eq!(
        h.fails("agent_activity_undo", json!({"id": rows[1]["id"]})),
        "undo-conflict"
    );
    assert_eq!(page(&h, mara), now);
    assert_eq!(activity(&h)[1]["undone"], false);
    h.call("agent_activity_undo", json!({"id": rows[0]["id"]}));
    h.call("agent_activity_undo", json!({"id": rows[1]["id"]}));
    assert!(!page(&h, mara).unwrap().contains("captain"));
}

#[test]
fn undo_says_which_note_it_kept() {
    let h = world("act-note");
    let book = h.call("book_create", json!({"title": "Wake", "slug": "wake"}))["id"].clone();
    h.call(
        "item_create",
        json!({"bookId": book, "spec": {"itemType": "ROOT", "class": "CHARACTER", "name": "Characters"}}),
    );
    let mut settings = h.call("universe_settings_get", Value::Null);
    settings["generateStubNotes"] = json!(true);
    h.call("universe_settings_set", json!({"settings": settings}));
    let session = new_session(&h);
    send(&h, &session, ines(), json!("act"));
    let note = h
        .call("book_tree", json!({"bookId": book}))
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "Ines Vale")
        .expect("a note")["rel"]
        .as_str()
        .unwrap()
        .to_owned();
    let read = h.call("nwd_read", json!({"rel": note}));
    h.call(
        "nwd_write",
        json!({"rel": note, "contents": "# Ines Vale\n\nMine.\n", "expectedHash": read["hash"]}),
    );
    let id = activity(&h)[0]["id"].clone();
    let row = h.call("agent_activity_undo", json!({"id": id}));
    assert_eq!(
        row["keptNotes"],
        json!([{"bookId": book, "name": "Ines Vale"}])
    );
    assert_eq!(activity(&h)[0]["keptNotes"], row["keptNotes"]);
    assert_eq!(page(&h, INES_JSON), None);
    assert!(page(&h, &note).unwrap().contains("Mine."));
}

#[cfg(all(unix, not(target_os = "android")))]
#[test]
fn a_connection_at_act_applies_its_page_change_and_nothing_else() {
    use crate::mcp::{call, client_runtime, connect, listen};
    let h = world("act-mcp");
    let book = h.call("book_create", json!({"title": "Wake", "slug": "wake"}))["id"].clone();
    let universe = h.call("universe_current", Value::Null)["universe"]["id"].clone();
    let token = listen(&h, aa_ipc::AgentLevel::Act);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let (_, reply) = call(&client, "propose_compendium_patch", role("captain")).await;
        assert!(reply.starts_with("Applied pat_"), "{reply}");
        let row = activity(&h).remove(0);
        assert_eq!((&row["surface"], &row["who"]), (&json!("mcp"), &json!("Outside")));
        assert!(pending_patches(&h).is_empty());

        let delete = json!({"summary": "Drop Mara", "files": [
            {"path": "compendium/characters/mara-voss.nwd", "deleteFile": true}
        ]});
        let (_, reply) = call(&client, "propose_compendium_patch", delete).await;
        assert!(reply.starts_with("Enqueued pat_"), "{reply}");
        assert!(reply.contains("always waits"), "{reply}");

        let source = h.scratch.path().join("mara.png");
        std::fs::write(&source, b"not really").unwrap();
        let image = json!({"summary": "A face", "id": "mara-voss", "source": source});
        let (_, reply) = call(&client, "compendium_set_image", image).await;
        assert!(reply.starts_with("Enqueued pat_"), "{reply}");
        assert_eq!(pending_patches(&h).len(), 2);
        assert_eq!(activity(&h).len(), 1);

        // No level for one work: a book's own Compendium level changes nothing.
        let store = json!({
            "application": {"Compendium": "propose"},
            "books": {format!("{}/{}", universe.as_str().unwrap(), book.as_str().unwrap()): {"Compendium": "act"}}
        });
        h.call("agent_grants_set", json!({"surface": "mcp", "store": store}));
        let (_, reply) = call(&client, "propose_compendium_patch", ines()).await;
        assert!(reply.starts_with("Enqueued pat_"), "{reply}");
        assert_eq!(page(&h, INES_JSON), None);
        client.cancel().await.unwrap();
    });
    drop(rt);
    aa_engine::window_closed(&h.engine);
}

/// Planning keeps a record it cannot apply, too.
#[test]
fn a_plan_change_that_cannot_be_listed_waits() {
    let h = world("act-plan");
    let book = h.call("book_create", json!({"title": "Wake", "slug": "wake"}))["id"].clone();
    let plan = h.call("plan_start", json!({"spec": {"bookId": book}}));
    let step = plan["steps"][0]["id"].clone();
    at(&h, "panel", json!({"Planning": "act"}));
    std::fs::write(h.scratch.path().join("config/agent-activity"), "x").unwrap();
    let action = json!({"summary": "Skip it", "action": {
        "op": "planState", "bookId": book,
        "change": {"change": "setStep", "step": step, "state": "skipped"}
    }});
    let model = fake_model(
        vec![
            Reply::Tool("queue_plan_action", action),
            Reply::Text("Done."),
        ],
        false,
    );
    use_model(&h, &model);
    let session = h.call(
        "story_session_create",
        json!({"title": "Plan", "attachments": [], "kind": "planning",
               "plan": {"bookId": book, "step": step}}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    h.call(
        "story_send",
        json!({"sessionId": session, "text": "Skip it."}),
    );
    let end = wait_for_end(&h, &session);
    let pending = pending_patches(&h);
    assert_eq!(pending.len(), 1, "{end}");
    assert_eq!(end["turn"]["proposals"][0], pending[0]["id"]);
    let after = h.call("plan_get", json!({"bookId": book}));
    assert_eq!(after["steps"][0]["state"], plan["steps"][0]["state"]);
}
