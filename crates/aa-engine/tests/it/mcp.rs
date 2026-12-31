//! MCP tools run the registry commands the window runs (#556), over the real socket, with no
//! Tauri and no window.

use std::collections::BTreeMap;
use std::path::Path;

use aa_ipc::{lowered_to_offered, AgentLevel, Surface, GRANT_AREAS};
use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::service::RunningService;
use rmcp::{ClientHandler, RoleClient, ServiceExt};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;

use crate::Harness;

#[derive(Clone, Default)]
pub(crate) struct Client;

impl ClientHandler for Client {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

/// Sets every MCP area to `level`, or to the nearest level below it that the area offers.
fn set_every_area(h: &Harness, level: AgentLevel) {
    let areas: BTreeMap<&str, AgentLevel> = GRANT_AREAS
        .iter()
        .map(|area| (*area, lowered_to_offered(Surface::Mcp, area, level)))
        .collect();
    let view = h.call(
        "agent_grants_set",
        json!({ "surface": "mcp", "store": { "application": areas } }),
    );
    assert_eq!(view["mcp"]["grants"]["application"], json!(areas));
}

/// Turns the listener on with every area at `level` and returns the
/// connection's token.
pub(crate) fn listen(h: &Harness, level: AgentLevel) -> String {
    let mut flags = h.call("settings_flags_get", Value::Null);
    flags["mcpServer"] = json!(true);
    h.call("settings_flags_set", json!({ "flags": flags }));
    set_every_area(h, level);
    let created = h.call(
        "mcp_connection_create",
        json!({ "label": "Outside", "universeId": "", "tools": {} }),
    );
    created["token"].as_str().unwrap().to_owned()
}

pub(crate) async fn connect(sock: &Path, token: &str) -> RunningService<RoleClient, Client> {
    let mut stream = tokio::net::UnixStream::connect(sock).await.unwrap();
    stream
        .write_all(format!("{token}\n").as_bytes())
        .await
        .unwrap();
    stream.flush().await.unwrap();
    Client.serve(stream).await.unwrap()
}

/// `(is_error, text)` of one tool call.
pub(crate) async fn call(
    client: &RunningService<RoleClient, Client>,
    name: &str,
    args: Value,
) -> (bool, String) {
    let params = CallToolRequestParams::new(name.to_string())
        .with_arguments(args.as_object().cloned().unwrap_or_default());
    let result = client.call_tool(params).await.unwrap();
    let text = result
        .content
        .iter()
        .filter_map(|block| block.as_text().map(|text| text.text.clone()))
        .collect::<Vec<_>>()
        .join("\n");
    (result.is_error == Some(true), text)
}

pub(crate) fn client_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

/// The Library reads that run their registry command return what the window gets, and
/// `book_tree` wraps the window's tree with the book id and the form.
#[test]
fn library_reads_return_the_windows_json() {
    let h = Harness::new("mcp-library");
    h.call("universe_create", json!({ "name": "Ember Sea" }));
    let book = h.call(
        "book_create",
        json!({ "title": "Tidewater", "slug": "tidewater" }),
    );
    let book_id = book["id"].as_str().unwrap().to_owned();
    let token = listen(&h, AgentLevel::Read);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");

    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let args = json!({ "bookId": book_id });
        for (tool, window_args) in [
            ("universe_current", Value::Null),
            ("holdings_tree", Value::Null),
            ("orphans_list", Value::Null),
            ("book_board", args.clone()),
            ("book_list_tags", args.clone()),
        ] {
            let (err, text) = call(&client, tool, window_args.clone()).await;
            assert!(!err, "{tool}: {text}");
            let got: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(got, h.call(tool, window_args), "{tool}");
        }

        // By slug, as before: the id in the reply is the book's canonical id.
        let (err, text) = call(&client, "book_tree", json!({ "bookId": "tidewater" })).await;
        assert!(!err, "{text}");
        let got: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(got["bookId"], json!(book_id), "{text}");
        assert_eq!(got["form"], json!("novel"), "{text}");
        assert_eq!(got["tree"], h.call("book_tree", args), "{text}");
        let keys: Vec<&str> = got
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, ["bookId", "form", "tree"]);

        let (_, text) = call(&client, "book_tree", json!({ "bookId": "no-such-book" })).await;
        assert!(text.contains("not in universe"), "{text}");
        client.cancel().await.unwrap();
    });
    drop(rt);
    aa_engine::window_closed(&h.engine);
}

#[test]
fn tools_run_the_window_commands_and_pass_their_own_check() {
    let h = Harness::new("mcp");
    let first = h.call("universe_create", json!({ "name": "Ember Sea" }));
    let first_id = first["universe"]["id"].as_str().unwrap().to_owned();
    h.call("universe_create", json!({ "name": "Glass Harbor" }));
    let token = listen(&h, AgentLevel::Act);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");

    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;

        // The same handler as the window: the setting lands where the window reads it.
        let (err, text) = call(
            &client,
            "universe_settings_set",
            json!({ "generateStubNotes": true }),
        )
        .await;
        assert!(!err, "{text}");
        let settings = h.call("universe_settings_get", Value::Null);
        assert_eq!(settings["generateStubNotes"], json!(true), "{settings}");

        let (err, text) = call(&client, "spell_add_word", json!({ "word": "Vharrow" })).await;
        assert!(!err, "{text}");
        let settings = h.call("universe_settings_get", Value::Null);
        assert!(
            settings["spellWords"]
                .as_array()
                .is_some_and(|words| words.contains(&json!("Vharrow"))),
            "{settings}"
        );

        // The client switches universes. The window has not reloaded, so its writes are
        // refused; the connection's own writes still pass.
        let (err, text) = call(&client, "universe_open", json!({ "id": first_id })).await;
        assert!(!err, "{text}");
        let code = h.fails(
            "universe_settings_set",
            json!({ "settings": { "generateStubNotes": false } }),
        );
        assert_eq!(code, "universe-switched");
        let (err, text) = call(
            &client,
            "universe_settings_set",
            json!({ "generateStubNotes": false }),
        )
        .await;
        assert!(!err, "{text}");
        let current = h.call("universe_current", Value::Null);
        assert_eq!(current["universe"]["id"], json!(first_id));
        let settings = h.call("universe_settings_get", Value::Null);
        assert_eq!(settings["generateStubNotes"], json!(false), "{settings}");
        h.call("universe_follow", Value::Null);

        // Export checks the tool's arguments, then runs the window's command.
        let out = crate::Scratch::new("mcp-export");
        let (_, text) = call(
            &client,
            "interchange_export",
            json!({ "format": "pdf", "dest": out.path().display().to_string(), "keys": [] }),
        )
        .await;
        assert!(text.contains("does not write a PDF"), "{text}");
        assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0);
        let (err, text) = call(&client, "job_status", json!({})).await;
        assert!(!err, "{text}");
        let status: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(status["running"], json!(false), "{text}");

        client.cancel().await.unwrap();
    });

    // A read grant refuses the write before the command runs.
    set_every_area(&h, AgentLevel::Read);
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let (err, text) = call(
            &client,
            "universe_settings_set",
            json!({ "generateStubNotes": true }),
        )
        .await;
        assert!(err, "{text}");
        let settings = h.call("universe_settings_get", Value::Null);
        assert_eq!(settings["generateStubNotes"], json!(false), "{settings}");
        client.cancel().await.unwrap();
    });
    drop(rt);
    aa_engine::window_closed(&h.engine);
}

/// A save in Settings reaches a client that is already connected, and a refused save
/// changes nothing for it.
#[test]
fn a_saved_level_reaches_a_live_connection() {
    let h = Harness::new("mcp-levels");
    h.call("universe_create", json!({ "name": "Ember Sea" }));
    let token = listen(&h, AgentLevel::Read);
    let sock = h.engine.path().app_config_dir().unwrap().join("mcp.sock");
    let rt = client_runtime();
    rt.block_on(async {
        let client = connect(&sock, &token).await;
        let jobs = || async {
            let tools = client.list_all_tools().await.unwrap();
            ["job_status", "report_findings", "job_start"]
                .map(|name| tools.iter().any(|tool| tool.name == name))
        };
        assert_eq!(jobs().await, [true, false, false]);
        for (level, want) in [
            ("propose", [true, true, false]),
            ("act", [true, true, true]),
            ("off", [false, false, false]),
        ] {
            h.engine.events().drain();
            let view = h.call(
                "agent_grants_set",
                json!({ "surface": "mcp", "store": { "application": { "Jobs": level } } }),
            );
            assert_eq!(view["mcp"]["grants"]["application"]["Jobs"], level);
            assert_eq!(jobs().await, want, "{level}");
            let events = format!("{:?}", h.engine.events().drain());
            assert!(events.contains("agent:permissions"), "{events}");
        }
        // The panel's levels are not the connection's.
        h.call(
            "agent_grants_set",
            json!({ "surface": "panel", "store": { "application": { "Planning": "act" } } }),
        );
        assert_eq!(jobs().await, [false, false, false]);
        for store in [
            json!({ "application": { "Jobs": "off", "Library": "act" } }),
            // Leaving Jobs out would put it back at Read.
            json!({ "application": {} }),
        ] {
            let code = h.fails(
                "agent_grants_set",
                json!({ "surface": "mcp", "store": store }),
            );
            assert_eq!(code, "agent-permissions");
        }
        assert_eq!(jobs().await, [false, false, false]);
        client.cancel().await.unwrap();
    });
    drop(rt);
    aa_engine::window_closed(&h.engine);
}
