//! Library reads, structure enqueue, and the personal dictionary.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable,
        clippy::indexing_slicing,
        clippy::get_unwrap,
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
    let dir = std::env::temp_dir().join(format!("aa-mcp-library-{}-{n}", std::process::id()));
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

fn slugs(root: &std::path::Path) -> Vec<String> {
    let doc: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("universe.json")).unwrap()).unwrap();
    doc["books"]
        .as_array()
        .unwrap()
        .iter()
        .map(|book| book["slug"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn book_tree_reports_form_and_a_new_book_waits_for_accept() {
    let parent = tmp();
    let mut open = universe::create(&parent, "MCP Library").unwrap();
    let book = universe::create_book(&mut open, "Wake", "wake").unwrap();
    let root = open.root().to_path_buf();
    let server = McpServer::new(OpenUniverseHost::new(open).with_patch_queue())
        .with_permissions(
            ToolPermissions::new()
                .permits_read_tools()
                .permits_write_tools(),
        )
        .with_origin(origin());
    let (client, server_task) = connect(server).await;

    let tree = tool_text(
        &call(
            &client,
            "book_tree",
            serde_json::json!({ "bookId": book.id }),
        )
        .await,
    );
    let tree: serde_json::Value = serde_json::from_str(&tree).expect(&tree);
    assert_eq!(tree["bookId"], book.id);
    assert_eq!(tree["form"], "novel");
    assert!(tree["tree"].is_array(), "{tree}");

    fs::write(
        root.join(&book.path).join("work.json"),
        "{\n  \"form\": \"serial\"\n}\n",
    )
    .unwrap();
    let again = tool_text(
        &call(
            &client,
            "book_tree",
            serde_json::json!({ "bookId": book.slug }),
        )
        .await,
    );
    let again: serde_json::Value = serde_json::from_str(&again).expect(&again);
    assert_eq!(again["form"], "serial");

    let outline =
        tool_text(&call(&client, "outline", serde_json::json!({ "bookId": book.id })).await);
    let outline: serde_json::Value = serde_json::from_str(&outline).expect(&outline);
    assert_eq!(outline["form"], "novel");

    let queued = tool_text(
        &call(
            &client,
            "book_create",
            serde_json::json!({
                "summary": "Add The Harbor",
                "title": "The Harbor",
                "slug": "the-harbor"
            }),
        )
        .await,
    );
    let id = queued
        .trim()
        .strip_prefix("Enqueued ")
        .unwrap_or_else(|| panic!("expected enqueue, got {queued}"))
        .to_string();
    assert_eq!(slugs(&root), vec!["wake".to_string()]);
    assert!(!root.join("books/the-harbor").exists());
    let pending: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(root.join("patches/pending").join(format!("{id}.json"))).unwrap(),
    )
    .unwrap();
    assert_eq!(pending["kind"], "structure");
    assert_eq!(pending["job"], "mcp");
    assert_eq!(pending["files"], serde_json::json!([]));
    assert_eq!(pending["origin"]["connectionId"], "conn_cursor");
    assert_eq!(pending["structure"]["op"], "bookCreate");

    let accepted =
        tool_text(&call(&client, "accept_proposal", serde_json::json!({ "id": id })).await);
    assert!(accepted.starts_with("Accepted "), "{accepted}");
    let mut names = slugs(&root);
    names.sort();
    assert_eq!(names, vec!["the-harbor".to_string(), "wake".to_string()]);
    assert!(pending_kind_gone(&root, &id));

    let dictionary = tool_text(
        &call(
            &client,
            "spell_add_word",
            serde_json::json!({ "word": "Qyrr" }),
        )
        .await,
    );
    assert!(dictionary.contains("Qyrr"), "{dictionary}");
    let stored = fs::read_to_string(root.join("universe.json")).unwrap();
    assert!(stored.contains("Qyrr"), "{stored}");

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}

fn pending_kind_gone(root: &std::path::Path, id: &str) -> bool {
    let pending = root.join("patches/pending").join(format!("{id}.json"));
    let accepted = root.join("patches/accepted").join(format!("{id}.json"));
    !pending.exists() && accepted.is_file()
}

#[tokio::test(flavor = "multi_thread")]
async fn structure_and_dictionary_tools_stay_hidden_at_read() {
    let parent = tmp();
    let open = universe::create(&parent, "MCP Library").unwrap();
    let server = McpServer::new(OpenUniverseHost::new(open).with_patch_queue())
        .with_permissions(ToolPermissions::new().permits_read_tools())
        .with_origin(origin());
    let (client, server_task) = connect(server).await;

    let tools = client.list_all_tools().await.expect("tools");
    let names: Vec<_> = tools.iter().map(|tool| tool.name.to_string()).collect();
    assert!(names.iter().any(|name| name == "book_tree"));
    assert!(names.iter().any(|name| name == "spell_lint"));
    assert!(!names.iter().any(|name| name == "book_create"));
    assert!(!names.iter().any(|name| name == "spell_add_word"));

    for name in ["book_create", "spell_add_word", "spell_remove_word"] {
        let result = call(&client, name, serde_json::json!({})).await;
        assert_eq!(result.is_error, Some(true), "{name}");
        assert!(tool_text(&result).contains("not permitted"), "{name}");
    }

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}
