//! Compendium sheet reads and a queued portrait.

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

use aa_ipc::{PatchOrigin, PatchOriginKind};
use aa_mcp_server::{McpServer, OpenUniverseHost, ToolPermissions};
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
    let dir = std::env::temp_dir().join(format!("aa-mcp-sheets-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn origin() -> PatchOrigin {
    PatchOrigin {
        kind: PatchOriginKind::Mcp,
        connection_id: "conn_cursor".into(),
        connection_label: "Cursor".into(),
        client_name: Some("cursor".into()),
        client_version: Some("1".into()),
    }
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
) -> CallToolResult {
    let params = match args.as_object() {
        Some(obj) => CallToolRequestParams::new(name.to_string()).with_arguments(obj.clone()),
        None => CallToolRequestParams::new(name.to_string()),
    };
    client
        .call_tool(params)
        .await
        .unwrap_or_else(|err| panic!("call {name}: {err}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn sheets_hide_private_notes_and_a_portrait_waits_for_accept() {
    let parent = tmp();
    let mut open = universe::create(&parent, "Sheets").unwrap();
    let book = universe::create_book(&mut open, "Wake", "wake").unwrap();
    let mara = universe::create_compendium(&mut open, "character", "Mara").unwrap();
    let secret = universe::create_compendium(&mut open, "character", "Secret").unwrap();
    let root = open.root().to_path_buf();
    let secret_json = root.join(secret.entry.nwd.replace(".nwd", ".json"));
    let mut hidden: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&secret_json).unwrap()).unwrap();
    hidden["includeInAi"] = serde_json::json!(false);
    fs::write(&secret_json, serde_json::to_string_pretty(&hidden).unwrap()).unwrap();
    let portrait = parent.join("mara.png");
    fs::write(&portrait, b"png").unwrap();

    let server = McpServer::new(OpenUniverseHost::new(open).with_patch_queue())
        .with_permissions(
            ToolPermissions::new()
                .permits_read_tools()
                .permits_write_tools(),
        )
        .with_origin(origin());
    let (client, server_task) = connect(server).await;

    let list = tool_text(&call(&client, "compendium_list", serde_json::json!({})).await);
    let list: serde_json::Value = serde_json::from_str(&list).expect(&list);
    let names: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, vec!["Mara".to_string()]);

    let sheet = tool_text(
        &call(
            &client,
            "compendium_read",
            serde_json::json!({ "id": mara.entry.id }),
        )
        .await,
    );
    let sheet: serde_json::Value = serde_json::from_str(&sheet).expect(&sheet);
    assert_eq!(sheet["entry"]["name"], "Mara");
    assert!(sheet["nwd"].is_string());

    let denied = tool_text(
        &call(
            &client,
            "compendium_read",
            serde_json::json!({ "id": secret.entry.id }),
        )
        .await,
    );
    assert!(
        denied.contains("not available"),
        "hidden sheet was returned: {denied}"
    );

    let resolved = tool_text(
        &call(
            &client,
            "compendium_resolve",
            serde_json::json!({ "id": mara.entry.id, "bookId": book.id }),
        )
        .await,
    );
    let resolved: serde_json::Value = serde_json::from_str(&resolved).expect(&resolved);
    assert_eq!(resolved["bookId"], book.id);
    assert!(resolved["image"].is_null());

    let queued = tool_text(
        &call(
            &client,
            "compendium_set_image",
            serde_json::json!({
                "summary": "Portrait of Mara",
                "id": mara.entry.id,
                "source": portrait.display().to_string(),
            }),
        )
        .await,
    );
    let id = queued
        .trim()
        .strip_prefix("Enqueued ")
        .unwrap_or_else(|| panic!("expected enqueue, got {queued}"))
        .to_string();
    let stem = mara.entry.nwd.trim_end_matches(".nwd");
    assert!(!root.join(format!("{stem}.png")).exists());

    let accepted =
        tool_text(&call(&client, "accept_proposal", serde_json::json!({ "id": id })).await);
    assert!(accepted.starts_with("Accepted "), "{accepted}");
    assert!(root.join(format!("{stem}.png")).is_file());

    let image = tool_text(
        &call(
            &client,
            "compendium_image_abs",
            serde_json::json!({ "id": mara.entry.id }),
        )
        .await,
    );
    let image: serde_json::Value = serde_json::from_str(&image).expect(&image);
    assert_eq!(image["path"], format!("{stem}.png"));

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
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
