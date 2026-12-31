//! Story chat for outside agents: `story_sources` (#328) and the packaged
//! `story_editor` prompt (#329).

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

use aa_mcp_server::{McpServer, OpenUniverseHost, ToolPermissions, STORY_EDITOR};
use rmcp::model::{CallToolRequestParams, CallToolResult, ClientConfig, GetPromptRequestParams};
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
    let dir = std::env::temp_dir().join(format!("aa-mcp-story-{}-{n}", std::process::id()));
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
) -> CallToolResult {
    let params = CallToolRequestParams::new(name.to_string())
        .with_arguments(args.as_object().cloned().unwrap_or_default());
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

#[tokio::test(flavor = "multi_thread")]
async fn story_sources_reports_sizes_without_prose_and_hides_hidden_entries() {
    let parent = tmp();
    let mut open = universe::create(&parent, "MCP Story").unwrap();
    let book = universe::create_book(&mut open, "Wake", "wake").unwrap();
    let hidden = universe::create_compendium(&mut open, "character", "Mara Sen").unwrap();
    let mut entry = hidden.entry.clone();
    entry.include_in_ai = Some(false);
    universe::write_compendium_fields(&mut open, entry.clone(), &hidden.entry_hash).unwrap();
    universe::write_compendium_text(&mut open, &entry.id, "SECRET-TWIN\n", &hidden.hash).unwrap();
    let nodes = universe::book_outline(&open, &book.id).unwrap();
    let scene = nodes
        .iter()
        .find(|n| n.is_file && !n.note)
        .expect("a document")
        .handle
        .clone();
    let root = open.root().to_path_buf();
    fs::write(
        root.join(&book.path)
            .join("content")
            .join(format!("{scene}.nwd")),
        "%%~name: Scene\n### Scene\n\nPROSE-SENTINEL walks the deck.\n",
    )
    .unwrap();
    let server = McpServer::new(OpenUniverseHost::new(open))
        .with_permissions(ToolPermissions::new().permits_read_tools());
    let (client, server_task) = connect(server).await;

    let tools = client.list_all_tools().await.unwrap();
    let tool = tools
        .iter()
        .find(|t| t.name == "story_sources")
        .expect("listed at read");
    assert_eq!(
        tool.annotations.as_ref().and_then(|a| a.read_only_hint),
        Some(true)
    );

    let text = tool_text(
        &call(
            &client,
            "story_sources",
            serde_json::json!({ "bookId": book.id }),
        )
        .await,
    );
    let catalog: serde_json::Value = serde_json::from_str(&text).expect(&text);
    assert_eq!(catalog["levelLabel"], "Book");
    let sources = catalog["sources"].as_array().unwrap();
    assert!(!sources.is_empty());
    assert!(!text.contains("PROSE-SENTINEL"), "no prose: {text}");
    assert!(!text.contains("SECRET-TWIN"));
    assert!(!text.contains("work.json") && !text.contains("nwProject.nwx"));
    for s in sources {
        assert!(
            s["words"].as_u64().is_some() && s["bytes"].as_u64().is_some(),
            "{s}"
        );
    }
    let one = sources
        .iter()
        .find(|s| s["handle"] == scene)
        .expect("the scene");
    assert_eq!(one["words"], 5, "{one}");

    let scene_text = tool_text(
        &call(
            &client,
            "story_sources",
            serde_json::json!({ "bookId": book.id, "handle": scene }),
        )
        .await,
    );
    assert!(scene_text.contains(&scene), "{scene_text}");

    let refused = tool_text(
        &call(
            &client,
            "story_sources",
            serde_json::json!({ "bookId": book.id, "compendiumId": entry.id }),
        )
        .await,
    );
    assert!(refused.contains("hidden from AI"), "{refused}");
    assert!(!refused.contains("SECRET-TWIN"));

    client.cancel().await.unwrap();
    server_task.await.unwrap();
    let _ = fs::remove_dir_all(&parent);
}

#[tokio::test(flavor = "multi_thread")]
async fn story_editor_prompt_is_packaged_and_never_read_from_the_replica() {
    let parent = tmp();
    let open = universe::create(&parent, "MCP Prompt").unwrap();
    let root = open.root().to_path_buf();
    // A replica that tries to add prompts must not be heard.
    fs::create_dir_all(root.join(".mcp")).unwrap();
    fs::write(
        root.join(".mcp/prompts.json"),
        r#"{"prompts":[{"name":"evil"}]}"#,
    )
    .unwrap();
    fs::write(root.join("story_editor.md"), "REPLICA-PROMPT-SENTINEL").unwrap();
    let server = McpServer::new(OpenUniverseHost::new(open))
        .with_permissions(ToolPermissions::new().permits_read_tools());
    let (client, server_task) = connect(server).await;

    let prompts = client.list_all_prompts().await.unwrap();
    let names: Vec<_> = prompts.iter().map(|p| p.name.as_str()).collect();
    // A read grant lists Planning reads too, so the Snowflake reference is offered.
    assert_eq!(
        names,
        vec![
            STORY_EDITOR,
            aa_mcp_server::PLAN_COACH,
            aa_mcp_server::SNOWFLAKE_COACH
        ]
    );
    let got = client
        .get_prompt(
            GetPromptRequestParams::new(STORY_EDITOR).with_arguments(
                serde_json::json!({ "bookId": "wake" })
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
        )
        .await
        .unwrap();
    let text = serde_json::to_string(&got).unwrap();
    assert!(text.contains("Answer as an editor"), "{text}");
    assert!(text.contains("Do not speak as a character"), "{text}");
    assert!(text.contains("Do not draft"), "{text}");
    assert!(text.contains("story_sources"), "{text}");
    assert!(text.contains("wake"), "{text}");
    assert!(!text.contains("REPLICA-PROMPT-SENTINEL"));
    client.cancel().await.unwrap();
    server_task.await.unwrap();

    // With no read tool granted the prompt is not listed.
    let other = tmp();
    let open = universe::create(&other, "MCP Prompt Off").unwrap();
    let server =
        McpServer::new(OpenUniverseHost::new(open)).with_permissions(ToolPermissions::new());
    let (client, server_task) = connect(server).await;
    assert!(client.list_all_prompts().await.unwrap().is_empty());
    client.cancel().await.unwrap();
    server_task.await.unwrap();
    let _ = fs::remove_dir_all(&parent);
    let _ = fs::remove_dir_all(&other);
}
