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

//! A book whose grant is off stays off for every path spelling and for
//! tree-wide `grep`/`find` (#482).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::{BookIndex, Universe};
use aa_mcp_server::{HostFactory, McpServer, OpenUniverseHost, ToolPermissions};
use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};

const WAKE_SENTINEL: &str = "WAKE_SENTINEL_482";
const OPEN_SENTINEL: &str = "OPEN_SENTINEL_482";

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
    let dir = std::env::temp_dir().join(format!("aa-mcp-scope-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Refuses every call that targets the `wake` book.
struct DenyBook {
    inner: OpenUniverseHost,
    denied: String,
}

impl HostFactory for DenyBook {
    fn host(&self) -> Result<aa_agent::JobHost, String> {
        self.inner.host()
    }

    fn universe(&self) -> Result<Universe, String> {
        self.inner.universe()
    }

    fn book_index(&self, book_id: &str) -> Result<BookIndex, String> {
        self.inner.book_index(book_id)
    }

    fn scope_ok(&self, _tool: &str, book_id: Option<&str>) -> Result<(), String> {
        if book_id == Some(self.denied.as_str()) {
            Err("off for this book".into())
        } else {
            Ok(())
        }
    }
}

fn first_scene(root: &Path, slug: &str) -> PathBuf {
    fs::read_dir(root.join(format!("books/{slug}/content")))
        .unwrap()
        .filter_map(|ent| ent.ok())
        .map(|ent| ent.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "nwd"))
        .unwrap()
}

fn plant(scene: &Path, sentinel: &str) {
    let mut text = fs::read_to_string(scene).unwrap();
    text.push_str(&format!("\n{sentinel}\n"));
    fs::write(scene, text).unwrap();
}

fn tool_text(result: &rmcp::model::CallToolResult) -> String {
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
    let obj = args.as_object().cloned().unwrap_or_default();
    let params = CallToolRequestParams::new(name.to_string()).with_arguments(obj);
    let result = client
        .call_tool(params)
        .await
        .unwrap_or_else(|err| panic!("call {name}: {err}"));
    tool_text(&result)
}

#[tokio::test(flavor = "multi_thread")]
async fn off_book_stays_off_for_every_spelling() {
    let parent = tmp();
    let mut open = universe::create(&parent, "Scope").unwrap();
    let wake = universe::create_book(&mut open, "Wake", "wake").unwrap();
    universe::create_book(&mut open, "Open", "open").unwrap();
    let root = open.root().to_path_buf();
    let wake_scene = first_scene(&root, "wake");
    let open_scene = first_scene(&root, "open");
    plant(&wake_scene, WAKE_SENTINEL);
    plant(&open_scene, OPEN_SENTINEL);
    let wake_rel = wake_scene
        .strip_prefix(&root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    let open_rel = open_scene
        .strip_prefix(&root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");

    let factory = DenyBook {
        inner: OpenUniverseHost::new(open),
        denied: wake.id.clone(),
    };
    let server =
        McpServer::new(factory).with_permissions(ToolPermissions::new().permits_read_tools());
    let (server_io, client_io) = tokio::io::duplex(1024 * 1024);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server");
        running.waiting().await.expect("server wait");
    });
    let client = Client.serve(client_io).await.expect("client");

    // A link outside the book that points at its scene counts as the book.
    fs::create_dir_all(root.join("notes")).unwrap();
    std::os::unix::fs::symlink(&wake_scene, root.join("notes/leak.nwd")).unwrap();

    let spellings = [
        wake_rel.clone(),
        format!("./{wake_rel}"),
        format!("compendium/../{wake_rel}"),
        wake_scene.to_string_lossy().into_owned(),
        "notes/leak.nwd".to_string(),
    ];
    for path in spellings {
        let text = call(&client, "read", serde_json::json!({ "path": path })).await;
        assert!(!text.contains(WAKE_SENTINEL), "{path}: {text}");
        assert!(text.contains("off"), "{path}: {text}");
    }

    let grep = call(
        &client,
        "grep",
        serde_json::json!({ "pattern": "SENTINEL" }),
    )
    .await;
    assert!(grep.contains(OPEN_SENTINEL), "{grep}");
    assert!(!grep.contains(WAKE_SENTINEL), "{grep}");

    let find = call(&client, "find", serde_json::json!({ "pattern": "*.nwd" })).await;
    assert!(!find.contains("books/wake/"), "{find}");
    assert!(!find.contains("leak.nwd"), "{find}");
    assert!(find.contains("books/open/"), "{find}");

    let read = call(&client, "read", serde_json::json!({ "path": open_rel })).await;
    assert!(read.contains(OPEN_SENTINEL), "{read}");

    client.cancel().await.unwrap();
    server_task.abort();
    let _ = fs::remove_dir_all(&parent);
}
