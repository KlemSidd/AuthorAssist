//! Inbox preview does not accept. A started job stays on the packaged tools.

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

use aa_ipc::{
    JobName, PatchAuthor, PatchKind, PatchOrigin, PatchOriginKind, PatchRecord, PatchStatus,
};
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
    let dir = std::env::temp_dir().join(format!("aa-mcp-jobs-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn origin(id: &str) -> PatchOrigin {
    PatchOrigin {
        kind: PatchOriginKind::Mcp,
        connection_id: id.into(),
        connection_label: id.into(),
        client_name: Some("cursor".into()),
        client_version: Some("1".into()),
    }
}

fn record(id: &str, connection: Option<&str>, job: JobName) -> PatchRecord {
    PatchRecord {
        schema_version: 1,
        id: id.into(),
        created_at: String::new(),
        job,
        status: PatchStatus::Pending,
        kind: PatchKind::Finding,
        files: vec![],
        session_id: None,
        group_id: None,
        summary: Some(id.into()),
        findings: vec![],
        author: Some(PatchAuthor::User),
        origin: connection.map(origin),
        structure: None,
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

fn recap_spec() -> serde_json::Value {
    serde_json::json!({
        "job": "recap",
        "model": { "provider": "xai", "id": "grok" },
        "input": {
            "type": "recap",
            "bookId": "book",
            "recapPath": "books/serial/content/recap.nwd",
            "forEpisode": "episode"
        }
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn preview_does_not_accept_and_recap_stays_packaged() {
    let parent = tmp();
    let open = universe::create(&parent, "Jobs").unwrap();
    let root = open.root().to_path_buf();
    fs::create_dir_all(root.join("chats/imported")).unwrap();
    fs::write(root.join("chats/imported/notes.txt"), "hello").unwrap();
    universe::enqueue_patch(&open, record("pat_mine", Some("conn_cursor"), JobName::Mcp)).unwrap();
    universe::enqueue_patch(&open, record("pat_other", Some("conn_other"), JobName::Mcp)).unwrap();
    universe::enqueue_patch(&open, record("pat_job", None, JobName::Extract)).unwrap();

    let server = McpServer::new(OpenUniverseHost::new(open).with_patch_queue())
        .with_permissions(
            ToolPermissions::new()
                .permits_read_tools()
                .permits_write_tools(),
        )
        .with_origin(origin("conn_cursor"));
    let (client, server_task) = connect(server).await;

    let chats = tool_text(&call(&client, "chats_list_imported", serde_json::json!({})).await);
    let chats: serde_json::Value = serde_json::from_str(&chats).expect(&chats);
    assert_eq!(chats[0]["name"], "notes.txt");

    let list = tool_text(&call(&client, "patch_list", serde_json::json!({})).await);
    let list: serde_json::Value = serde_json::from_str(&list).expect(&list);
    let ids: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect();
    assert!(ids.contains(&"pat_other".to_string()), "{ids:?}");
    assert!(ids.contains(&"pat_job".to_string()), "{ids:?}");

    let preview = tool_text(
        &call(
            &client,
            "patch_preview",
            serde_json::json!({ "id": "pat_other" }),
        )
        .await,
    );
    let preview: serde_json::Value = serde_json::from_str(&preview).expect(&preview);
    assert_eq!(preview["record"]["status"], "pending");

    let refused = tool_text(
        &call(
            &client,
            "accept_proposal",
            serde_json::json!({ "id": "pat_other" }),
        )
        .await,
    );
    assert!(refused.contains("not from this connection"), "{refused}");
    let again = tool_text(
        &call(
            &client,
            "patch_preview",
            serde_json::json!({ "id": "pat_other" }),
        )
        .await,
    );
    assert!(again.contains("\"pending\""), "{again}");

    let status = tool_text(&call(&client, "job_status", serde_json::json!({})).await);
    let status: serde_json::Value = serde_json::from_str(&status).expect(&status);
    assert_eq!(status["running"], false);

    let started = tool_text(
        &call(
            &client,
            "job_start",
            serde_json::json!({ "spec": recap_spec() }),
        )
        .await,
    );
    let started: serde_json::Value = serde_json::from_str(&started).expect(&started);
    assert!(
        started["id"].as_str().unwrap_or("").starts_with("job_"),
        "{started}"
    );
    let names = aa_agent::tool_names(aa_ipc::JobName::Recap);
    assert!(names.contains(&"propose_recap_patch"));
    assert!(!names.contains(&"propose_manuscript_patch"));
    assert!(!names.contains(&"bash"));
    assert!(!names.contains(&"edit"));
    assert!(!names.contains(&"write"));

    let smuggled = tool_text(
        &call(
            &client,
            "job_start",
            serde_json::json!({
                "spec": {
                    "job": "recap",
                    "tools": ["bash"],
                    "model": { "provider": "xai", "id": "grok" },
                    "input": recap_spec()["input"].clone()
                }
            }),
        )
        .await,
    );
    assert!(
        smuggled.contains("unknown field") || smuggled.contains("tools"),
        "{smuggled}"
    );

    let aborted = tool_text(&call(&client, "job_abort", serde_json::json!({})).await);
    assert_eq!(aborted, "Aborted");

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
