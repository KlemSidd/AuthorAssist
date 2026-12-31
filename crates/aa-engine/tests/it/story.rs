//! `story_send` through the registry (#603): a story chat turn against a scripted
//! OpenAI-compatible model on a loopback port. No key, no outside network.
//!
//! The fake answers `POST .../chat/completions` from a script, one reply per request
//! (a tool call, then a closing text), records each request body, and can hold its first
//! reply until the test lets it go. Every other request (the model-limits probe) gets a
//! 404 at once. Holding is bounded: the model thread waits at most 30 s for the gate,
//! and the test releases it before it waits on anything.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::Harness;

pub(crate) enum Reply {
    Text(&'static str),
    Tool(&'static str, Value),
}

pub(crate) struct FakeModel {
    base: String,
    /// Request bodies of the chat calls, in order.
    pub(crate) bodies: Arc<Mutex<Vec<Value>>>,
    /// Lets the first chat call answer. `None` when the fake was not gated.
    gate: Option<Sender<()>>,
}

impl FakeModel {
    pub(crate) fn calls(&self) -> usize {
        self.bodies.lock().unwrap().len()
    }

    /// Tool names offered on the first chat call.
    pub(crate) fn offered_tools(&self) -> Vec<String> {
        let bodies = self.bodies.lock().unwrap();
        bodies[0]["tools"]
            .as_array()
            .map(|tools| {
                tools
                    .iter()
                    .filter_map(|t| t.pointer("/function/name").and_then(Value::as_str))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn open_gate(&self) {
        if let Some(gate) = &self.gate {
            let _ = gate.send(());
        }
    }
}

pub(crate) fn fake_model(script: Vec<Reply>, gated: bool) -> FakeModel {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&bodies);
    let (gate, gate_rx) = channel::<()>();
    std::thread::spawn(move || {
        for sock in listener.incoming() {
            let Ok(mut sock) = sock else { continue };
            let _ = sock.set_read_timeout(Some(Duration::from_secs(20)));
            let mut buf = Vec::new();
            let mut tmp = [0u8; 8192];
            let head_end = loop {
                let n = sock.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break None;
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break Some(end + 4);
                }
            };
            let Some(start) = head_end else { continue };
            let head = String::from_utf8_lossy(&buf[..start]).to_string();
            let len = head
                .to_lowercase()
                .lines()
                .find_map(|l| l.strip_prefix("content-length:").map(str::to_owned))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            while buf.len() < start + len {
                let n = sock.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let first = head.lines().next().unwrap_or("");
            if !(first.starts_with("POST") && first.contains("chat/completions")) {
                let _ = sock.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                );
                continue;
            }
            let body: Value =
                serde_json::from_slice(&buf[start..start + len]).unwrap_or(Value::Null);
            let index = {
                let mut seen = seen.lock().unwrap();
                seen.push(body);
                seen.len() - 1
            };
            if gated && index == 0 {
                let _ = gate_rx.recv_timeout(Duration::from_secs(30));
            }
            let chunk = |delta: Value, finish: Value| {
                json!({
                    "id": "chatcmpl-1",
                    "object": "chat.completion.chunk",
                    "created": 0,
                    "model": "local-model",
                    "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]
                })
            };
            let (first_delta, finish) = match script.get(index) {
                Some(Reply::Tool(name, args)) => (
                    json!({"role": "assistant", "tool_calls": [{
                        "index": 0,
                        "id": format!("call_{index}"),
                        "type": "function",
                        "function": {"name": name, "arguments": args.to_string()}
                    }]}),
                    "tool_calls",
                ),
                Some(Reply::Text(text)) => (json!({"role": "assistant", "content": text}), "stop"),
                None => (json!({"role": "assistant", "content": "Done."}), "stop"),
            };
            let body = format!(
                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                chunk(first_delta, Value::Null),
                chunk(json!({}), json!(finish)),
            );
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(head.as_bytes());
            let _ = sock.write_all(body.as_bytes());
        }
    });
    FakeModel {
        base: format!("http://127.0.0.1:{port}/v1"),
        bodies,
        gate: gated.then_some(gate),
    }
}

pub(crate) fn use_model(h: &Harness, model: &FakeModel) {
    h.call(
        "settings_provider_set",
        json!({"config": {
            "provider": "custom",
            "modelId": "local-model",
            "baseUrl": model.base,
            "apiFamily": "openai-completions"
        }}),
    );
}

pub(crate) fn new_session(h: &Harness) -> String {
    let session = h.call(
        "story_session_create",
        json!({"title": "Notes", "attachments": []}),
    );
    session["id"].as_str().unwrap().to_owned()
}

/// Waits for this session's `story:event` of type `end`; returns its payload.
pub(crate) fn wait_for_end(h: &Harness, session_id: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut seen = Vec::new();
    loop {
        for event in h.engine.events().drain() {
            if event.name == "story:event"
                && event.payload["type"] == "end"
                && event.payload["sessionId"] == session_id
            {
                return event.payload;
            }
            seen.push(event.name);
        }
        assert!(
            Instant::now() < deadline,
            "the turn did not end; saw {seen:?}"
        );
        h.engine.events().wait(Duration::from_millis(200));
    }
}

pub(crate) fn pending_patches(h: &Harness) -> Vec<Value> {
    h.call("patch_list", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["status"] == "pending")
        .cloned()
        .collect()
}

/// A new-file Compendium proposal for `propose_compendium_patch`.
pub(crate) fn character_proposal() -> Value {
    json!({
        "summary": "Add Mara",
        "files": [{
            "path": "compendium/characters/mara.nwd",
            "newFile": true,
            "nwd": "# Mara\n\nA harbor pilot.\n"
        }]
    })
}

#[test]
fn story_send_is_blocked_without_a_key_and_never_reaches_a_model() {
    let h = Harness::new("story-nokey");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let session = new_session(&h);

    // The default provider needs a key, and the test app-data has none.
    let code = h.fails(
        "story_send",
        json!({"sessionId": session, "text": "Does Mara fit?"}),
    );
    assert_eq!(code, "no-api-key");

    // Nothing ran and nothing was logged: the turn is refused before the message is kept.
    let loaded = h.call("story_session_load", json!({"id": session}));
    assert_eq!(loaded["turns"].as_array().unwrap().len(), 0, "{loaded}");
    let status = h.call("job_status", Value::Null);
    assert_eq!(status["running"], false, "{status}");

    // Empty text is refused first.
    assert_eq!(
        h.fails("story_send", json!({"sessionId": session, "text": "  "})),
        "story"
    );
}

#[test]
fn story_send_offers_the_propose_tool_only_when_the_writer_allows_it() {
    for allow in [false, true] {
        let h = Harness::new("story-propose");
        h.call("universe_create", json!({"name": "Ember Sea"}));
        let model = fake_model(vec![Reply::Text("Mara fits the harbor.")], false);
        use_model(&h, &model);
        let session = new_session(&h);
        h.engine.events().drain();

        h.call(
            "story_send",
            json!({
                "sessionId": session,
                "text": "Does Mara fit?",
                "levels": {"Compendium": if allow { "propose" } else { "read" }}
            }),
        );
        let end = wait_for_end(&h, &session);
        assert!(end["error"].is_null(), "{end}");
        assert_eq!(model.calls(), 1);
        let tools = model.offered_tools();
        assert_eq!(
            tools.iter().any(|t| t == "propose_compendium_patch"),
            allow,
            "{tools:?}"
        );
        assert!(pending_patches(&h).is_empty());
        h.close();
    }
}

/// Whether one message in `session` is offered `propose_compendium_patch`.
fn offers_compendium(h: &Harness, session: &str, levels: Value) -> bool {
    let model = fake_model(vec![Reply::Text("Noted.")], false);
    use_model(h, &model);
    h.engine.events().drain();
    h.call(
        "story_send",
        json!({"sessionId": session, "text": "Add Mara.", "levels": levels}),
    );
    let end = wait_for_end(h, session);
    assert!(end["error"].is_null(), "{end}");
    model
        .offered_tools()
        .iter()
        .any(|t| t == "propose_compendium_patch")
}

#[test]
fn the_compendium_setting_limits_what_a_message_may_queue() {
    let h = Harness::new("story-levels");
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
    let chat = new_session(&h);
    let workshop = h.call(
        "story_session_create",
        json!({"title": "Workshop", "attachments": [], "kind": "workshop"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // Follows the work through its attachment, as the docked panel does.
    let about_book = h.call(
        "story_session_create",
        json!({
            "title": "Tidewater",
            "attachments": [{"kind": "book", "bookId": book, "pinned": false}]
        }),
    );
    assert_eq!(about_book["anchor"]["bookId"], book, "{about_book}");
    let about_book = about_book["id"].as_str().unwrap().to_owned();
    let set = |permissions: Value| {
        h.call(
            "agent_grants_set",
            json!({"surface": "panel", "store": permissions}),
        );
    };
    let level = |book: Option<&str>| {
        h.call("agent_levels", json!({"bookId": book}))["areas"]["Compendium"].clone()
    };
    let propose = json!({"Compendium": "propose"});

    // Untouched settings: only a message that asks for it, in any session.
    assert_eq!(level(None), "propose");
    for session in [&chat, &workshop] {
        assert!(!offers_compendium(&h, session, Value::Null));
        assert!(!offers_compendium(&h, session, json!({"Planning": "act"})));
        assert!(!offers_compendium(
            &h,
            session,
            json!({"Compendium": "read"})
        ));
        assert!(offers_compendium(&h, session, propose.clone()));
    }

    // The message cannot raise the setting.
    set(json!({"application": {"Compendium": "read"}}));
    assert_eq!(level(None), "read");
    for asked in ["propose", "act"] {
        assert!(!offers_compendium(&h, &chat, json!({"Compendium": asked})));
        assert!(!offers_compendium(
            &h,
            &workshop,
            json!({"Compendium": asked})
        ));
    }

    // The universe wins over the application, and the session's work over both.
    set(json!({
        "application": {"Compendium": "read"},
        "universes": {&universe: {"Compendium": "propose"}},
        "books": {format!("{universe}/{book}"): {"Compendium": "read"}}
    }));
    assert_eq!(level(None), "propose");
    assert_eq!(level(Some(&book)), "read");
    assert!(offers_compendium(&h, &chat, propose.clone()));
    assert!(!offers_compendium(&h, &about_book, propose.clone()));

    // A damaged file is off for every area, and the panel is told so.
    let file = h.scratch.path().join("config").join("agent-grants.json");
    assert!(file.is_file());
    std::fs::write(&file, "{").unwrap();
    assert_eq!(
        h.call("agent_levels", json!({"bookId": null}))["areas"],
        json!({"Compendium": "off", "Editing": "off", "Library": "off", "Planning": "off"})
    );
    assert!(!offers_compendium(&h, &workshop, propose));
}

#[test]
fn a_message_level_for_an_unknown_area_is_refused_before_anything_runs() {
    let h = Harness::new("story-area");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let model = fake_model(vec![Reply::Text("Noted.")], false);
    use_model(&h, &model);
    let session = new_session(&h);
    // Editing is a panel area, but no message can change what it does.
    for area in ["compendium", "Editing", "Everything"] {
        assert_eq!(
            h.fails(
                "story_send",
                json!({"sessionId": session, "text": "Hi", "levels": {area: "propose"}}),
            ),
            "story"
        );
    }
    assert_eq!(model.calls(), 0);
    let loaded = h.call("story_session_load", json!({"id": session}));
    assert!(loaded["turns"].as_array().unwrap().is_empty(), "{loaded}");
}

#[test]
fn story_send_queues_a_compendium_patch_for_the_writer_to_accept() {
    let h = Harness::new("story-queue");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let model = fake_model(
        vec![
            Reply::Tool("propose_compendium_patch", character_proposal()),
            Reply::Text("Queued Mara for you."),
        ],
        false,
    );
    use_model(&h, &model);
    let session = new_session(&h);
    h.engine.events().drain();

    h.call(
        "story_send",
        json!({"sessionId": session, "text": "Add Mara.", "levels": {"Compendium": "propose"}}),
    );
    let end = wait_for_end(&h, &session);
    assert!(end["error"].is_null(), "{end}");
    assert_eq!(model.calls(), 2, "tool call, then the closing reply");

    // One pending record, nothing written to the Compendium until Accept.
    let pending = pending_patches(&h);
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert_eq!(pending[0]["job"], "story-chat", "{}", pending[0]);
    let proposals = end["turn"]["proposals"].as_array().unwrap();
    assert_eq!(proposals.len(), 1, "{end}");
    assert_eq!(proposals[0], pending[0]["id"]);
}

#[test]
fn a_planning_turn_at_act_applies_the_plan_change_once() {
    let h = Harness::new("story-act");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    );
    let book_id = book["id"].as_str().unwrap().to_owned();
    let plan = h.call("plan_start", json!({"spec": {"bookId": book_id}}));
    let step = plan["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["state"] != "off" && s["state"] != "skipped")
        .expect("a step to change")["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Planning at Act for the whole app.
    h.call(
        "agent_grants_set",
        json!({"surface": "panel", "store": {"application": {"Planning": "act"}}}),
    );

    let model = fake_model(
        vec![
            Reply::Tool(
                "queue_plan_action",
                json!({
                    "summary": "Skip this step",
                    "action": {
                        "op": "planState",
                        "bookId": book_id,
                        "change": {"change": "setStep", "step": step, "state": "skipped"}
                    }
                }),
            ),
            Reply::Text("Skipped it."),
        ],
        false,
    );
    use_model(&h, &model);
    let session = h.call(
        "story_session_create",
        json!({
            "title": "Plan",
            "attachments": [],
            "kind": "planning",
            "plan": {"bookId": book_id, "step": step}
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    h.engine.events().drain();

    h.call(
        "story_send",
        json!({"sessionId": session, "text": "Skip this step."}),
    );
    let end = wait_for_end(&h, &session);
    assert!(end["error"].is_null(), "{end}");
    assert_eq!(model.calls(), 2);

    // The record applied on enqueue: the step changed, nothing waits in the Inbox, and
    // the Activity log has exactly one row for it.
    assert!(pending_patches(&h).is_empty());
    let after = h.call("plan_get", json!({"bookId": book_id}));
    let state = after["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == step)
        .unwrap()["state"]
        .clone();
    assert_eq!(state, "skipped", "{after}");
    let activity = h.call("agent_activity_list", Value::Null);
    assert_eq!(activity.as_array().unwrap().len(), 1, "{activity}");
}

#[test]
fn a_planning_turn_at_propose_queues_the_plan_change_without_applying_it() {
    let h = Harness::new("story-planprop");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    );
    let book_id = book["id"].as_str().unwrap().to_owned();
    let plan = h.call("plan_start", json!({"spec": {"bookId": book_id}}));
    let first = plan["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["state"] != "off" && s["state"] != "skipped")
        .unwrap()
        .clone();
    let step = first["id"].as_str().unwrap().to_owned();
    h.call(
        "agent_grants_set",
        json!({"surface": "panel", "store": {"application": {"Planning": "propose"}}}),
    );
    let model = fake_model(
        vec![
            Reply::Tool(
                "queue_plan_action",
                json!({
                    "summary": "Skip this step",
                    "action": {
                        "op": "planState",
                        "bookId": book_id,
                        "change": {"change": "setStep", "step": step, "state": "skipped"}
                    }
                }),
            ),
            Reply::Text("Queued."),
        ],
        false,
    );
    use_model(&h, &model);
    let session = h.call(
        "story_session_create",
        json!({
            "title": "Plan",
            "attachments": [],
            "kind": "planning",
            "plan": {"bookId": book_id, "step": step}
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    h.engine.events().drain();

    h.call(
        "story_send",
        json!({"sessionId": session, "text": "Skip this step."}),
    );
    let end = wait_for_end(&h, &session);
    assert!(end["error"].is_null(), "{end}");

    assert_eq!(pending_patches(&h).len(), 1);
    let after = h.call("plan_get", json!({"bookId": book_id}));
    let now = after["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == step)
        .unwrap()["state"]
        .clone();
    assert_eq!(now, first["state"], "{after}");
    assert!(h
        .call("agent_activity_list", Value::Null)
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn a_queued_patch_is_refused_when_the_universe_changed_during_the_turn() {
    let h = Harness::new("story-switch");
    let first = h.call("universe_create", json!({"name": "Ember Sea"}))["universe"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let model = fake_model(
        vec![
            Reply::Tool("propose_compendium_patch", character_proposal()),
            Reply::Text("Tried."),
        ],
        true,
    );
    use_model(&h, &model);
    let session = new_session(&h);
    h.engine.events().drain();

    h.call(
        "story_send",
        json!({"sessionId": session, "text": "Add Mara.", "levels": {"Compendium": "propose"}}),
    );
    // The turn is in flight, held at the model. The writer opens another universe.
    h.call("universe_create", json!({"name": "Salt Road"}));
    model.open_gate();
    let end = wait_for_end(&h, &session);

    // The model asked for the patch and was told no: the refusal is the tool result it
    // saw on its second call.
    assert_eq!(model.calls(), 2, "the tool result went back to the model");
    let second = model.bodies.lock().unwrap()[1].to_string();
    assert!(
        second.contains("another universe was opened while this ran"),
        "{second}"
    );
    assert!(
        end["turn"]["proposals"]
            .as_array()
            .is_none_or(Vec::is_empty),
        "{end}"
    );
    // Nothing queued in the universe now open...
    assert!(pending_patches(&h).is_empty());
    assert!(h
        .call("story_sessions_list", Value::Null)
        .as_array()
        .unwrap()
        .is_empty());
    // ...nor in the one the turn read, which also did not get the reply.
    h.call("universe_open", json!({"id": first}));
    assert!(pending_patches(&h).is_empty());
    let loaded = h.call("story_session_load", json!({"id": session}));
    let turns = loaded["turns"].as_array().unwrap();
    assert_eq!(turns.len(), 1, "only the writer's message: {loaded}");
    assert_eq!(turns[0]["role"], "writer");
}
