//! Export and import. Export writes a copy outside the replica.
//! It does not write a PDF or an EPUB, and it does not take an ISBN.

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

const WRITES: &[&str] = &[
    "interchange_export",
    "attribution_export",
    "interchange_import",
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
    let dir = std::env::temp_dir().join(format!("aa-mcp-export-{}-{n}", std::process::id()));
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
    let (server_io, client_io) = tokio::io::duplex(1024 * 1024);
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

fn universe_doc(root: &Path) -> serde_json::Value {
    let text = fs::read_to_string(root.join("universe.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn book_count(root: &Path) -> usize {
    universe_doc(root)["books"]
        .as_array()
        .map(|books| books.len())
        .unwrap_or(0)
}

fn has_product(root: &Path) -> bool {
    fn walk(dir: &Path) -> bool {
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if walk(&path) {
                    return true;
                }
            } else if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                let lower = name.to_ascii_lowercase();
                if lower.ends_with(".pdf") || lower.ends_with(".epub") {
                    return true;
                }
            }
        }
        false
    }
    walk(root)
}

#[tokio::test(flavor = "multi_thread")]
async fn export_writes_copies_outside_the_replica_and_import_places_a_book() {
    let parent = tmp();
    let mut open = universe::create(&parent, "Harbor").unwrap();
    let book = universe::create_book(&mut open, "Harbor", "harbor").unwrap();
    let book_id = book.id.clone();
    let root = open.root().to_path_buf();
    let config = parent.join("config");
    fs::create_dir_all(&config).unwrap();
    let (device_id, _) = universe::load_or_create_device(&config).unwrap();
    attribution::Store::open(&config, &open.universe.id, &device_id).unwrap();
    let books_before = book_count(&root);
    let host = OpenUniverseHost::new(open.clone()).with_attribution(&config);

    let read_only =
        McpServer::new(host).with_permissions(ToolPermissions::new().permits_read_tools());
    let (client, server_task) = connect(read_only).await;
    let names = tool_names(&client).await;
    assert!(
        names.iter().any(|name| name == "interchange_preview"),
        "{names:?}"
    );
    for name in WRITES {
        assert!(!names.iter().any(|listed| listed == name), "{name}");
    }
    for name in ["installment_export", "manuscript_export"] {
        assert!(!names.iter().any(|listed| listed == name), "{name}");
    }
    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");

    let server = McpServer::new(OpenUniverseHost::new(open).with_attribution(&config))
        .with_permissions(
            ToolPermissions::new()
                .permits_read_tools()
                .permits_write_tools(),
        );
    let (client, server_task) = connect(server).await;
    let names = tool_names(&client).await;
    assert!(names.iter().any(|name| name == "interchange_preview"));
    for name in WRITES {
        assert!(names.iter().any(|listed| listed == name), "{name}");
    }
    for name in ["installment_export", "manuscript_export"] {
        assert!(!names.iter().any(|listed| listed == name), "{name}");
    }

    let smuggle = parent.join("smuggle");
    let smuggled = call(
        &client,
        "interchange_export",
        serde_json::json!({
            "format": "markdown",
            "dest": smuggle.display().to_string(),
            "keys": [format!("book:{book_id}")],
            "isbn": "978-0-306-40615-7"
        }),
    )
    .await;
    assert!(
        smuggled.contains("unknown field") || smuggled.contains("isbn"),
        "{smuggled}"
    );
    assert!(!smuggle.exists());

    let pdf_dest = parent.join("pdf-out");
    let pdf = call(
        &client,
        "interchange_export",
        serde_json::json!({
            "format": "pdf",
            "dest": pdf_dest.display().to_string(),
            "keys": [format!("book:{book_id}")]
        }),
    )
    .await;
    assert!(pdf.contains("PDF"), "{pdf}");
    assert!(!pdf_dest.exists());

    let escaped = call(
        &client,
        "interchange_export",
        serde_json::json!({
            "format": "markdown",
            "dest": root.display().to_string(),
            "keys": [format!("book:{book_id}")]
        }),
    )
    .await;
    assert!(escaped.contains("path escapes the universe"), "{escaped}");

    let dest = parent.join("out");
    fs::create_dir_all(&dest).unwrap();
    let written = call(
        &client,
        "interchange_export",
        serde_json::json!({
            "format": "markdown",
            "dest": dest.display().to_string(),
            "keys": [format!("book:{book_id}")]
        }),
    )
    .await;
    let written_path = PathBuf::from(written.trim());
    assert!(written_path.is_file(), "{written}");
    assert!(written_path.starts_with(&dest), "{written_path:?}");
    assert!(!written_path.starts_with(&root), "{written_path:?}");
    let name = written_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    assert!(name.ends_with(".md"), "{name}");
    assert!(
        !name.ends_with(".pdf") && !name.ends_with(".epub"),
        "{name}"
    );

    // IDML takes a page size in inches; one outside 2-24 is refused.
    let idml_dest = parent.join("idml-out");
    fs::create_dir_all(&idml_dest).unwrap();
    let too_small = call(
        &client,
        "interchange_export",
        serde_json::json!({
            "format": "idml",
            "dest": idml_dest.display().to_string(),
            "keys": [format!("book:{book_id}")],
            "page": { "widthIn": 1, "heightIn": 9 }
        }),
    )
    .await;
    assert!(too_small.contains("between 2 and 24 inches"), "{too_small}");
    let idml = call(
        &client,
        "interchange_export",
        serde_json::json!({
            "format": "idml",
            "dest": idml_dest.display().to_string(),
            "keys": [format!("book:{book_id}")],
            "page": { "widthIn": 5.5, "heightIn": 8.5 }
        }),
    )
    .await;
    let idml_path = PathBuf::from(idml.trim());
    assert!(idml_path.is_file(), "{idml}");
    assert_eq!(idml_path.extension().and_then(|e| e.to_str()), Some("idml"));
    let bytes = fs::read(&idml_path).unwrap();
    let doc = craft_idml::Package::open(&bytes)
        .unwrap()
        .document()
        .unwrap();
    let pref = doc
        .top
        .iter()
        .find(|e| e.name == "DocumentPreference")
        .unwrap();
    assert_eq!(pref.attr("PageWidth"), Some("396"));
    assert_eq!(pref.attr("PageHeight"), Some("612"));

    // Pandoc Markdown carries lang and the subtitle in its YAML header.
    let md = call(
        &client,
        "interchange_export",
        serde_json::json!({
            "format": "pandoc",
            "dest": idml_dest.display().to_string(),
            "keys": [format!("book:{book_id}")],
            "language": "fr",
            "subtitle": "Roman"
        }),
    )
    .await;
    let md_path = PathBuf::from(md.trim());
    assert_eq!(
        md_path.extension().and_then(|e| e.to_str()),
        Some("md"),
        "{md}"
    );
    let md_text = fs::read_to_string(&md_path).unwrap();
    assert!(md_text.starts_with("---\n"), "{md_text}");
    assert!(md_text.contains("\nsubtitle: \"Roman\"\n"), "{md_text}");
    assert!(md_text.contains("\nlang: \"fr\"\n"), "{md_text}");

    let src = parent.join("wake.md");
    fs::write(
        &src,
        "# The Wake\n\n## Harbor\n\nThe tide pulled.\n\n## Night\n\nGulls.\n",
    )
    .unwrap();
    let preview = call(
        &client,
        "interchange_preview",
        serde_json::json!({
            "format": "markdown",
            "src": src.display().to_string()
        }),
    )
    .await;
    let preview: serde_json::Value = serde_json::from_str(&preview).expect(&preview);
    assert_eq!(preview["title"], "The Wake");
    assert_eq!(preview["chapters"][0]["name"], "Harbor");

    let imported = call(
        &client,
        "interchange_import",
        serde_json::json!({
            "format": "markdown",
            "src": src.display().to_string(),
            "place": "book",
            "splitScenes": false
        }),
    )
    .await;
    let imported: serde_json::Value = serde_json::from_str(&imported).expect(&imported);
    assert!(imported["bookId"].as_str().is_some(), "{imported}");
    assert!(imported["created"].as_u64().unwrap_or(0) > 0, "{imported}");
    assert!(src.is_file());
    assert!(!src.starts_with(&root));
    assert!(
        book_count(&root) > books_before,
        "import did not add a book"
    );

    let attr_dest = parent.join("attr");
    fs::create_dir_all(&attr_dest).unwrap();
    let inside = call(
        &client,
        "attribution_export",
        serde_json::json!({ "dest": root.display().to_string() }),
    )
    .await;
    assert!(inside.contains("path escapes the universe"), "{inside}");
    let attr = call(
        &client,
        "attribution_export",
        serde_json::json!({ "dest": attr_dest.display().to_string() }),
    )
    .await;
    let attr_path = PathBuf::from(attr.trim());
    assert!(attr_path.is_dir(), "{attr}");
    assert!(attr_path.starts_with(&attr_dest), "{attr_path:?}");
    assert!(!attr_path.starts_with(&root), "{attr_path:?}");
    assert!(!has_product(&root));
    assert!(!has_product(&parent));

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}
