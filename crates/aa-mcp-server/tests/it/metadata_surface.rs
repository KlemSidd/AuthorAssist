//! Metadata writes land on the book and the universe. They do not touch nwx.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::{AttributionOp, AttributionSource};
use aa_mcp_server::{McpServer, OpenUniverseHost, ToolPermissions};
use attribution::FileRef;
use rmcp::model::{CallToolRequestParams, CallToolResult, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};

#[derive(Clone, Default)]
struct Client;

impl ClientHandler for Client {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

fn tmp() -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-mcp-meta-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn tool_text(result: &CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|block| block.as_text().map(|text| text.text.clone()))
        .collect::<Vec<_>>()
        .join("\n")
}

async fn call(
    client: &rmcp::service::RunningService<rmcp::RoleClient, Client>,
    name: &str,
    args: serde_json::Value,
) -> String {
    let params = match args.as_object() {
        Some(obj) => CallToolRequestParams::new(name.to_string()).with_arguments(obj.clone()),
        None => CallToolRequestParams::new(name.to_string()),
    };
    let result = client
        .call_tool(params)
        .await
        .unwrap_or_else(|err| panic!("call {name}: {err}"));
    tool_text(&result)
}

async fn connect(
    server: McpServer,
) -> (
    rmcp::service::RunningService<rmcp::RoleClient, Client>,
    tokio::task::JoinHandle<()>,
) {
    let (server_io, client_io) = tokio::io::duplex(1024 * 1024);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server");
        running.waiting().await.expect("server wait");
    });
    let client = Client.serve(client_io).await.expect("client");
    (client, server_task)
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_and_spans_do_not_rewrite_nwx() {
    let parent = tmp();
    let mut open = universe::create(&parent, "Harbor").unwrap();
    let book = universe::create_book(&mut open, "Harbor", "harbor").unwrap();
    universe::add_spell_word(&mut open, "Quenya").unwrap();
    let universe_id = open.universe.id.clone();
    let nwx = open.root().join(&book.path).join("nwProject.nwx");
    let before = fs::read(&nwx).unwrap();
    let config = parent.join("config");
    fs::create_dir_all(&config).unwrap();
    let (device_id, _) = universe::load_or_create_device(&config).unwrap();
    attribution::Store::open(&config, &universe_id, &device_id)
        .unwrap()
        .mark_whole(
            &FileRef {
                book_id: book.id.clone(),
                path: "books/harbor/content/a1b2c3d4e5f6a.nwd".into(),
            },
            "Hello",
            AttributionSource::User,
            AttributionOp::Create,
        )
        .unwrap();

    let server = McpServer::new(OpenUniverseHost::new(open).with_attribution(&config))
        .with_permissions(
            ToolPermissions::new()
                .permits_read_tools()
                .permits_write_tools(),
        );
    let (client, server_task) = connect(server).await;

    let names: Vec<String> = client
        .list_all_tools()
        .await
        .expect("tools")
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    for absent in [
        "attribution_apply",
        "attribution_observe",
        "attribution_blocked_paste",
        "work_set",
        "book_set_identity",
        "edition_set_subtitle",
        "edition_set_dateline",
    ] {
        assert!(!names.iter().any(|name| name == absent), "{absent}");
    }

    let settings: serde_json::Value =
        serde_json::from_str(&call(&client, "universe_settings_get", serde_json::json!({})).await)
            .unwrap();
    assert_eq!(settings["generateStubNotes"], false);
    assert_eq!(settings["commitChats"], "research");
    assert_eq!(settings["spellWords"][0], "Quenya");

    let empty = call(&client, "universe_settings_set", serde_json::json!({})).await;
    assert!(empty.contains("name a universe setting"), "{empty}");

    let saved: serde_json::Value = serde_json::from_str(
        &call(
            &client,
            "universe_settings_set",
            serde_json::json!({ "generateStubNotes": true, "commitChats": "all" }),
        )
        .await,
    )
    .unwrap();
    assert_eq!(saved["generateStubNotes"], true);
    assert_eq!(saved["commitChats"], "all");
    assert_eq!(saved["spellWords"][0], "Quenya");

    assert_eq!(fs::read(&nwx).unwrap(), before);

    let policy: serde_json::Value =
        serde_json::from_str(&call(&client, "attribution_policy_get", serde_json::json!({})).await)
            .unwrap();
    assert_eq!(policy["disablePaste"], false);

    let next: serde_json::Value = serde_json::from_str(
        &call(
            &client,
            "attribution_policy_set",
            serde_json::json!({ "disablePaste": true }),
        )
        .await,
    )
    .unwrap();
    assert_eq!(next["disablePaste"], true);

    let inspect: serde_json::Value =
        serde_json::from_str(&call(&client, "attribution_inspect", serde_json::json!({})).await)
            .unwrap();
    assert_eq!(inspect["policy"]["disablePaste"], true);
    assert_eq!(
        inspect["files"][0]["path"],
        "books/harbor/content/a1b2c3d4e5f6a.nwd"
    );
    assert_eq!(inspect["files"][0]["counts"][0]["source"], "user");

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}

fn copy_tree(src: &std::path::Path, dest: &std::path::Path) {
    fs::create_dir_all(dest).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dest.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), &to).unwrap();
        }
    }
}

/// The forms fixture: a serial (`tidewatch`) and four other works.
fn forms_universe() -> (PathBuf, universe::OpenUniverse) {
    let dest = tmp().join("forms");
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/universe-forms");
    copy_tree(&src, &dest);
    let open = universe::open(&dest, false).unwrap();
    (dest, open)
}

#[tokio::test(flavor = "multi_thread")]
async fn work_reads_are_read_only_and_follow_the_work() {
    let (dest, mut open) = forms_universe();
    // A plan on one work: its aims are Planning data, not Metadata.
    let spec: aa_ipc::PlanStart =
        serde_json::from_value(serde_json::json!({ "bookId": "salt-lines" })).unwrap();
    universe::plan_start(&mut open, &spec, false).unwrap();
    let expected_rows = universe::release_rows(&open, "tidewatch").unwrap();
    let books = open.universe.books.len();
    let server = McpServer::new(OpenUniverseHost::new(open))
        .with_permissions(ToolPermissions::new().permits_read_tools());
    let (client, server_task) = connect(server).await;

    // Listed at read; no tool writes work.json.
    let names: Vec<String> = client
        .list_all_tools()
        .await
        .expect("tools")
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    for present in ["work_get", "work_status", "release_rows", "reading_order"] {
        assert!(names.iter().any(|name| name == present), "{present}");
    }
    for absent in [
        "work_set",
        "release_set",
        "release_reorder",
        "publication_set",
    ] {
        assert!(!names.iter().any(|name| name == absent), "{absent}");
    }

    let info: serde_json::Value = serde_json::from_str(
        &call(
            &client,
            "work_get",
            serde_json::json!({ "bookId": "tidewatch" }),
        )
        .await,
    )
    .unwrap();
    assert_eq!(info["work"]["form"], "serial", "{info}");
    assert_eq!(info["editable"], false);
    let planned: serde_json::Value = serde_json::from_str(
        &call(
            &client,
            "work_get",
            serde_json::json!({ "bookId": "salt-lines" }),
        )
        .await,
    )
    .unwrap();
    assert!(planned["work"].get("plan").is_none(), "{planned}");
    assert!(planned["work"].get("plans").is_none(), "{planned}");

    let status = call(
        &client,
        "work_status",
        serde_json::json!({ "bookId": "tidewatch" }),
    )
    .await;
    assert!(
        serde_json::from_str::<serde_json::Value>(&status).is_ok(),
        "{status}"
    );

    let rows: serde_json::Value = serde_json::from_str(
        &call(
            &client,
            "release_rows",
            serde_json::json!({ "bookId": "tidewatch" }),
        )
        .await,
    )
    .unwrap();
    assert_eq!(rows, serde_json::to_value(&expected_rows).unwrap());
    assert!(!expected_rows.is_empty());

    let order: serde_json::Value =
        serde_json::from_str(&call(&client, "reading_order", serde_json::json!({})).await).unwrap();
    assert_eq!(order.as_array().map(Vec::len), Some(books), "{order}");

    let unknown = call(
        &client,
        "work_get",
        serde_json::json!({ "bookId": "no-such-book" }),
    )
    .await;
    assert!(
        serde_json::from_str::<serde_json::Value>(&unknown).is_err(),
        "{unknown}"
    );
    assert!(!unknown.is_empty());

    client.cancel().await.unwrap();
    server_task.abort();
    let _ = fs::remove_dir_all(dest.parent().unwrap());
}
