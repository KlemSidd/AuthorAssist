//! Publishing writes the reading-copy EPUB outside the replica. It does not
//! store the language it was given, and the typesetting tools are gone (#562).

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
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aa_mcp_server::{McpServer, OpenUniverseHost, ToolPermissions};
use rmcp::model::{CallToolRequestParams, CallToolResult, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};

const PUBLISH: &[&str] = &["epub_export"];

/// Tools that left with typesetting (#562). None of them is listed at any level.
const REMOVED: &[&str] = &[
    "typeset_preview",
    "typeset_page_svgs",
    "cover_art_get",
    "cover_art_set",
    "cover_art_clear",
    "book_set_print",
    "book_set_identity",
    "theme_create",
    "theme_assign",
    "edition_set_subtitle",
    "edition_set_dateline",
    "edition_set_matter",
    "interior_export",
    "cover_export",
    "hardcover_cover_export",
    "epub_publish",
    "typeset_settings_export",
];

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
    let dir = std::env::temp_dir().join(format!("aa-mcp-publish-{}-{n}", std::process::id()));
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

fn files(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(root, &path, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.display().to_string());
        }
    }
}

fn products(root: &Path) -> Vec<String> {
    files(root)
        .into_iter()
        .filter(|path| {
            let lower = path.to_ascii_lowercase();
            lower.ends_with(".pdf") || lower.ends_with(".epub") || lower.ends_with(".jpg")
        })
        .collect()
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
    match client.call_tool(params).await {
        Ok(result) => tool_text(&result),
        Err(err) => err.to_string(),
    }
}

async fn connect(
    server: McpServer,
) -> (
    rmcp::service::RunningService<rmcp::RoleClient, Client>,
    tokio::task::JoinHandle<()>,
) {
    let (server_io, client_io) = tokio::io::duplex(4 * 1024 * 1024);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server");
        running.waiting().await.expect("server wait");
    });
    let client = Client.serve(client_io).await.expect("client");
    (client, server_task)
}

async fn tool_names(
    client: &rmcp::service::RunningService<rmcp::RoleClient, Client>,
) -> Vec<String> {
    client
        .list_all_tools()
        .await
        .expect("tools")
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect()
}

fn outside_file(path: &str, dest: &Path, root: &Path, suffix: &str) -> PathBuf {
    let path = PathBuf::from(path);
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    assert!(name.ends_with(suffix), "{path:?} should end with {suffix}");
    assert!(path.starts_with(dest), "{path:?} is not under {dest:?}");
    assert!(!path.starts_with(root), "{path:?} is inside the replica");
    assert!(path.is_file(), "{path:?} was not written");
    path
}

fn json_at(text: &str, key: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(text).unwrap_or_else(|_| panic!("{text}"));
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} missing in {text}"))
        .to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn epub_export_writes_outside_the_replica_and_stores_nothing() {
    let parent = tmp();
    let mut open = universe::create(&parent, "Harbor").unwrap();
    let book = universe::create_book(&mut open, "Harbor", "harbor").unwrap();
    let book_id = book.id.clone();
    let root = open.root().to_path_buf();
    let nwx = open.root().join(&book.path).join("nwProject.nwx");
    let before = fs::read(&nwx).unwrap();
    let doc = fs::read(root.join("universe.json")).unwrap();

    let read_only = McpServer::new(OpenUniverseHost::new(open.clone()))
        .with_permissions(ToolPermissions::new().permits_read_tools());
    let (client, server_task) = connect(read_only).await;
    let names = tool_names(&client).await;
    for name in PUBLISH.iter().chain(REMOVED) {
        assert!(!names.iter().any(|listed| listed == name), "{name}");
    }
    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");

    let server = McpServer::new(OpenUniverseHost::new(open)).with_permissions(
        ToolPermissions::new()
            .permits_read_tools()
            .permits_write_tools(),
    );
    let (client, server_task) = connect(server).await;
    let names = tool_names(&client).await;
    for name in PUBLISH {
        assert!(names.iter().any(|listed| listed == name), "{name}");
    }
    for name in REMOVED {
        assert!(!names.iter().any(|listed| listed == name), "{name}");
    }

    let smuggled = call(
        &client,
        "epub_export",
        serde_json::json!({
            "bookId": book_id,
            "dest": parent.join("smuggle").display().to_string(),
            "isbn": "978-0-306-40615-7"
        }),
    )
    .await;
    assert!(
        smuggled.contains("unknown field") || smuggled.contains("isbn"),
        "{smuggled}"
    );

    let escaped = call(
        &client,
        "epub_export",
        serde_json::json!({
            "bookId": book_id,
            "dest": root.display().to_string()
        }),
    )
    .await;
    assert!(escaped.contains("path escapes"), "{escaped}");

    let read_dest = parent.join("reading");
    fs::create_dir_all(&read_dest).unwrap();
    let bad_language = call(
        &client,
        "epub_export",
        serde_json::json!({
            "bookId": book_id,
            "dest": read_dest.display().to_string(),
            "language": "not a tag"
        }),
    )
    .await;
    assert!(bad_language.contains("language"), "{bad_language}");
    assert_eq!(products(&read_dest), Vec::<String>::new());
    assert_eq!(products(&root), Vec::<String>::new());

    let reading = call(
        &client,
        "epub_export",
        serde_json::json!({
            "bookId": book_id,
            "dest": read_dest.display().to_string(),
            "language": "en-GB"
        }),
    )
    .await;
    outside_file(&json_at(&reading, "epub"), &read_dest, &root, ".epub");
    assert_eq!(products(&read_dest).len(), 1, "{:?}", products(&read_dest));

    assert_eq!(products(&root), Vec::<String>::new());
    assert_eq!(fs::read(root.join("universe.json")).unwrap(), doc);
    assert_eq!(fs::read(&nwx).unwrap(), before);

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}
