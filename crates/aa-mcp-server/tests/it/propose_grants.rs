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

//! Grant-gated propose tools over an in-process duplex. No socket and no Tauri.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::{JobName, PatchKind, PatchOrigin, PatchOriginKind, PatchRecord, PatchStatus};
use aa_mcp_server::{
    McpLimits, McpServer, OpenUniverseHost, ToolPermission, ToolPermissions, ACCEPT_PROPOSAL,
    PROPOSE_COMPENDIUM, PROPOSE_MANUSCRIPT, READ_TOOLS, REJECT_PROPOSAL, REPORT_FINDINGS,
    WRITE_TOOLS,
};
use rmcp::model::{CallToolRequestParams, CallToolResult, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};

#[derive(Clone, Default)]
struct Client;

impl ClientHandler for Client {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

struct World {
    parent: PathBuf,
    root: PathBuf,
    json_rel: String,
    json_bytes: Vec<u8>,
    nwd_bytes: Vec<u8>,
    nwd_rel: String,
    scene_rel: String,
    scene_bytes: Vec<u8>,
    open: universe::OpenUniverse,
}

fn tmp() -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-mcp-grant-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn json_sibling(nwd: &str) -> String {
    Path::new(nwd)
        .with_extension("json")
        .to_string_lossy()
        .replace('\\', "/")
}

fn rel_from(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

fn world() -> World {
    let parent = tmp();
    let mut open = universe::create(&parent, "MCP Grants").unwrap();
    universe::create_book(&mut open, "Wake", "wake").unwrap();
    let mara = universe::create_compendium(&mut open, "character", "Mara").unwrap();
    let root = open.root().to_path_buf();
    let json_rel = json_sibling(&mara.entry.nwd);
    let nwd_rel = mara.entry.nwd.replace('\\', "/");
    let scene = fs::read_dir(root.join("books/wake/content"))
        .unwrap()
        .filter_map(|ent| ent.ok())
        .map(|ent| ent.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "nwd"))
        .unwrap();
    World {
        json_bytes: fs::read(root.join(&json_rel)).unwrap(),
        nwd_bytes: fs::read(root.join(&nwd_rel)).unwrap(),
        scene_bytes: fs::read(&scene).unwrap(),
        scene_rel: rel_from(&root, &scene),
        json_rel,
        nwd_rel,
        parent,
        root,
        open,
    }
}

fn cursor_origin() -> PatchOrigin {
    PatchOrigin {
        kind: PatchOriginKind::Mcp,
        connection_id: "conn_cursor".into(),
        connection_label: "Cursor".into(),
        client_name: Some("cursor".into()),
        client_version: Some("1".into()),
    }
}

fn plant_other(root: &Path) {
    let dir = root.join("patches/pending");
    fs::create_dir_all(&dir).unwrap();
    let rec = PatchRecord {
        schema_version: 1,
        id: "pat_other".into(),
        created_at: "2026-01-01T00:00:00Z".into(),
        job: JobName::Mcp,
        status: PatchStatus::Pending,
        kind: PatchKind::Finding,
        files: Vec::new(),
        session_id: None,
        group_id: None,
        summary: Some("other connection".into()),
        findings: Vec::new(),
        author: None,
        origin: Some(PatchOrigin {
            kind: PatchOriginKind::Mcp,
            connection_id: "other".into(),
            connection_label: "Other".into(),
            client_name: None,
            client_version: None,
        }),
        structure: None,
    };
    fs::write(
        dir.join("pat_other.json"),
        serde_json::to_string_pretty(&rec).unwrap(),
    )
    .unwrap();
}

fn pending(root: &Path) -> Vec<PatchRecord> {
    let dir = root.join("patches/pending");
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut paths: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|ent| ent.ok())
        .map(|ent| ent.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            serde_json::from_str(&fs::read_to_string(path).unwrap()).expect("pending patch record")
        })
        .collect()
}

fn ours(root: &Path) -> Vec<PatchRecord> {
    pending(root)
        .into_iter()
        .filter(|rec| {
            rec.origin
                .as_ref()
                .is_some_and(|origin| origin.connection_id == "conn_cursor")
        })
        .collect()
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

fn names_of(tools: &[rmcp::model::Tool]) -> Vec<String> {
    let mut names: Vec<_> = tools.iter().map(|tool| tool.name.to_string()).collect();
    names.sort();
    names
}

fn read_plus(extra: &[&str]) -> Vec<String> {
    let mut names: Vec<_> = READ_TOOLS.iter().map(|name| (*name).to_string()).collect();
    names.extend(extra.iter().copied().map(str::to_string));
    names.sort();
    names
}

struct Live {
    root: PathBuf,
    json_rel: String,
    json_bytes: Vec<u8>,
    nwd_rel: String,
    nwd_bytes: Vec<u8>,
    scene_rel: String,
    scene_bytes: Vec<u8>,
}

fn live_of(world: &World) -> Live {
    Live {
        root: world.root.clone(),
        json_rel: world.json_rel.clone(),
        json_bytes: world.json_bytes.clone(),
        nwd_rel: world.nwd_rel.clone(),
        nwd_bytes: world.nwd_bytes.clone(),
        scene_rel: world.scene_rel.clone(),
        scene_bytes: world.scene_bytes.clone(),
    }
}

fn assert_live(live: &Live) {
    assert_eq!(
        fs::read(live.root.join(&live.json_rel)).unwrap(),
        live.json_bytes
    );
    assert_eq!(
        fs::read(live.root.join(&live.nwd_rel)).unwrap(),
        live.nwd_bytes
    );
    assert_eq!(
        fs::read(live.root.join(&live.scene_rel)).unwrap(),
        live.scene_bytes
    );
}

fn read_permissions() -> ToolPermissions {
    ToolPermissions::new().permits_read_tools()
}

fn write_permissions() -> ToolPermissions {
    read_permissions().permits_write_tools()
}

fn compendium_args(path: &str) -> serde_json::Value {
    serde_json::json!({
        "summary": "rename",
        "files": [{ "path": path, "set": { "name": "Wake Noted" } }]
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn ungranted_propose_tools_are_hidden_and_refused() {
    let world = world();
    let root = world.root.clone();
    let parent = world.parent.clone();
    let live = live_of(&world);
    let server = McpServer::new(OpenUniverseHost::new(world.open).with_patch_queue())
        .with_permissions(read_permissions())
        .with_origin(cursor_origin());
    let (client, server_task) = connect(server).await;

    let tools = client.list_all_tools().await.expect("tools");
    assert_eq!(names_of(&tools), read_plus(&[]));

    for name in [
        PROPOSE_COMPENDIUM,
        REPORT_FINDINGS,
        PROPOSE_MANUSCRIPT,
        ACCEPT_PROPOSAL,
        REJECT_PROPOSAL,
    ] {
        let result = call(&client, name, serde_json::json!({})).await;
        assert_eq!(result.is_error, Some(true), "{name}");
        let text = tool_text(&result);
        assert!(text.contains("not permitted"), "{name}: {text}");
        assert!(text.contains(name), "{text}");
    }

    client
        .call_tool(CallToolRequestParams::new("bash"))
        .await
        .expect_err("bash is not a tool");
    assert!(ours(&root).is_empty());
    assert_live(&live);

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}

#[tokio::test(flavor = "multi_thread")]
async fn none_permission_lists_no_tools() {
    let world = world();
    let parent = world.parent.clone();
    let server = McpServer::new(OpenUniverseHost::new(world.open).with_patch_queue())
        .with_origin(cursor_origin());
    let (client, server_task) = connect(server).await;

    let tools = client.list_all_tools().await.expect("tools");
    assert!(tools.is_empty());
    for name in ["read", PROPOSE_COMPENDIUM, ACCEPT_PROPOSAL, REJECT_PROPOSAL] {
        let result = call(&client, name, serde_json::json!({})).await;
        assert_eq!(result.is_error, Some(true), "{name}");
        assert!(tool_text(&result).contains("not permitted"), "{name}");
    }

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}

#[tokio::test(flavor = "multi_thread")]
async fn granted_proposals_queue_with_origin_until_the_pending_cap() {
    let world = world();
    let root = world.root.clone();
    let json_rel = world.json_rel.clone();
    let scene_rel = world.scene_rel.clone();
    let parent = world.parent.clone();
    let live = live_of(&world);
    plant_other(&root);
    let server = McpServer::new(OpenUniverseHost::new(world.open).with_patch_queue())
        .with_permissions(write_permissions())
        .with_origin(cursor_origin())
        .with_limits(McpLimits {
            pending: 3,
            ..McpLimits::default()
        });
    let (client, server_task) = connect(server).await;

    let tools = client.list_all_tools().await.expect("tools");
    let names = names_of(&tools);
    assert_eq!(names, read_plus(WRITE_TOOLS));
    for absent in [
        "patch_apply",
        "apply",
        "reject",
        "patch_reject",
        "propose_recap_patch",
        "bash",
        "edit",
        "write",
    ] {
        assert!(!names.iter().any(|name| name == absent), "{absent}");
    }

    let nwx = tool_text(
        &call(
            &client,
            PROPOSE_COMPENDIUM,
            serde_json::json!({
                "summary": "no",
                "files": [{ "path": "books/wake/nwProject.nwx", "proposedText": "x" }]
            }),
        )
        .await,
    );
    assert!(nwx.contains("nwx"), "{nwx}");
    let outside = tool_text(
        &call(
            &client,
            PROPOSE_COMPENDIUM,
            serde_json::json!({
                "summary": "no",
                "files": [{ "path": "books/wake/content/scene.nwd", "nwd": "x" }]
            }),
        )
        .await,
    );
    assert!(
        outside.contains("compendium") || outside.contains("escape"),
        "{outside}"
    );
    assert!(ours(&root).is_empty(), "{nwx} {outside}");

    let queued = tool_text(&call(&client, PROPOSE_COMPENDIUM, compendium_args(&json_rel)).await);
    assert!(queued.starts_with("Enqueued "), "{queued}");
    let noted = tool_text(
        &call(
            &client,
            REPORT_FINDINGS,
            serde_json::json!({
                "summary": "note",
                "findings": [{ "message": "The dock moved.", "code": "contradiction" }]
            }),
        )
        .await,
    );
    assert!(noted.starts_with("Enqueued "), "{noted}");
    let scene = tool_text(
        &call(
            &client,
            PROPOSE_MANUSCRIPT,
            serde_json::json!({
                "summary": "scene",
                "files": [{ "path": scene_rel, "nwd": "The dock was empty.\n" }]
            }),
        )
        .await,
    );
    assert!(scene.starts_with("Enqueued "), "{scene}");

    let capped = tool_text(
        &call(
            &client,
            REPORT_FINDINGS,
            serde_json::json!({
                "summary": "again",
                "findings": [{ "message": "One more." }]
            }),
        )
        .await,
    );
    assert!(capped.contains("pending MCP patch cap"), "{capped}");
    assert!(capped.contains("(3)"), "{capped}");

    let records = ours(&root);
    assert_eq!(records.len(), 3, "{capped}");
    assert!(root.join("patches/pending/pat_other.json").is_file());
    for rec in &records {
        assert_eq!(rec.job, JobName::Mcp);
        let origin = rec.origin.as_ref().unwrap();
        assert_eq!(origin.kind, PatchOriginKind::Mcp);
        assert_eq!(origin.connection_id, "conn_cursor");
        assert_eq!(origin.connection_label, "Cursor");
        assert_eq!(origin.client_name.as_deref(), Some("cursor"));
        assert_eq!(origin.client_version.as_deref(), Some("1"));
        let raw = fs::read_to_string(
            root.join("patches/pending")
                .join(format!("{}.json", rec.id)),
        )
        .unwrap();
        assert!(raw.contains("\"job\": \"mcp\""), "{raw}");
    }
    let compendium = records
        .iter()
        .find(|rec| rec.kind == PatchKind::Compendium)
        .unwrap();
    assert!(compendium.files[0].proposed_text.contains("Wake Noted"));
    assert!(!live
        .json_bytes
        .windows(b"Wake Noted".len())
        .any(|bytes| bytes == b"Wake Noted"));
    let finding = records
        .iter()
        .find(|rec| rec.kind == PatchKind::Finding)
        .unwrap();
    assert!(finding.files.is_empty());
    assert_eq!(finding.findings[0].message, "The dock moved.");
    let manuscript = records
        .iter()
        .find(|rec| rec.kind == PatchKind::Manuscript)
        .unwrap();
    assert_eq!(manuscript.files[0].proposed_text, "The dock was empty.\n");

    let before = pending(&root).len();
    for name in [
        "patch_apply",
        "apply",
        "reject",
        "patch_reject",
        "propose_recap_patch",
    ] {
        client
            .call_tool(CallToolRequestParams::new(name.to_string()))
            .await
            .unwrap_err();
    }
    assert_eq!(pending(&root).len(), before);
    assert_live(&live);

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}

#[tokio::test(flavor = "multi_thread")]
async fn proposed_text_over_the_size_cap_is_refused() {
    let world = world();
    let root = world.root.clone();
    let json_rel = world.json_rel.clone();
    let parent = world.parent.clone();
    let live = live_of(&world);
    let server = McpServer::new(OpenUniverseHost::new(world.open).with_patch_queue())
        .with_permissions(write_permissions())
        .with_origin(cursor_origin())
        .with_limits(McpLimits {
            proposed_text_bytes: 32,
            ..McpLimits::default()
        });
    let (client, server_task) = connect(server).await;

    let text = tool_text(&call(&client, PROPOSE_COMPENDIUM, compendium_args(&json_rel)).await);
    assert!(text.contains("proposedText exceeds 32 bytes"), "{text}");
    assert!(text.contains(&json_rel), "{text}");
    assert!(ours(&root).is_empty());
    assert_live(&live);

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}

#[tokio::test(flavor = "multi_thread")]
async fn read_then_edit_then_propose_is_stale_over_mcp() {
    let world = world();
    let root = world.root.clone();
    let scene_rel = world.scene_rel.clone();
    let parent = world.parent.clone();
    let scene_path = root.join(&scene_rel);
    let server = McpServer::new(OpenUniverseHost::new(world.open).with_patch_queue())
        .with_permissions(write_permissions())
        .with_origin(cursor_origin());
    let (client, server_task) = connect(server).await;

    let read = tool_text(&call(&client, "read", serde_json::json!({ "path": scene_rel })).await);
    assert!(read.contains("%%~") || !read.is_empty(), "{read}");

    fs::write(&scene_path, "Writer kept typing.\n").unwrap();

    let text = tool_text(
        &call(
            &client,
            PROPOSE_MANUSCRIPT,
            serde_json::json!({
                "summary": "scene",
                "files": [{ "path": scene_rel, "nwd": "The dock was empty.\n" }]
            }),
        )
        .await,
    );
    let lower = text.to_lowercase();
    assert!(text.contains("enqueue failed"), "{text}");
    assert!(lower.contains("stale"), "{text}");
    assert!(ours(&root).is_empty(), "{text}");

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}

fn enqueued_id(text: &str) -> String {
    text.trim()
        .strip_prefix("Enqueued ")
        .unwrap_or_else(|| panic!("expected enqueue, got {text}"))
        .to_string()
}

fn plant_check(root: &Path) {
    let dir = root.join("patches/pending");
    fs::create_dir_all(&dir).unwrap();
    let rec = PatchRecord {
        schema_version: 1,
        id: "pat_check".into(),
        created_at: "2026-01-01T00:00:00Z".into(),
        job: JobName::Check,
        status: PatchStatus::Pending,
        kind: PatchKind::Finding,
        files: Vec::new(),
        session_id: None,
        group_id: None,
        summary: Some("in-app check".into()),
        findings: Vec::new(),
        author: None,
        origin: None,
        structure: None,
    };
    fs::write(
        dir.join("pat_check.json"),
        serde_json::to_string_pretty(&rec).unwrap(),
    )
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn write_permission_accepts_or_rejects_only_its_own_proposals() {
    let world = world();
    let root = world.root.clone();
    let json_rel = world.json_rel.clone();
    let parent = world.parent.clone();
    let live = live_of(&world);
    plant_other(&root);
    plant_check(&root);
    let server = McpServer::new(OpenUniverseHost::new(world.open).with_patch_queue())
        .with_permissions(write_permissions())
        .with_origin(cursor_origin())
        .with_limits(McpLimits {
            pending: 1,
            ..McpLimits::default()
        });
    let (client, server_task) = connect(server).await;

    let first = tool_text(&call(&client, PROPOSE_COMPENDIUM, compendium_args(&json_rel)).await);
    let first_id = enqueued_id(&first);
    let capped = tool_text(&call(&client, PROPOSE_COMPENDIUM, compendium_args(&json_rel)).await);
    assert!(capped.contains("pending MCP patch cap"), "{capped}");
    assert_live(&live);

    let rejected = tool_text(
        &call(
            &client,
            REJECT_PROPOSAL,
            serde_json::json!({ "id": first_id }),
        )
        .await,
    );
    assert!(rejected.starts_with("Rejected "), "{rejected}");
    assert_live(&live);
    assert!(root
        .join("patches/rejected")
        .join(format!("{first_id}.json"))
        .is_file());
    assert!(!root
        .join("patches/pending")
        .join(format!("{first_id}.json"))
        .is_file());

    let second = tool_text(&call(&client, PROPOSE_COMPENDIUM, compendium_args(&json_rel)).await);
    let second_id = enqueued_id(&second);
    let accepted = tool_text(
        &call(
            &client,
            ACCEPT_PROPOSAL,
            serde_json::json!({ "id": second_id }),
        )
        .await,
    );
    assert!(accepted.starts_with("Accepted "), "{accepted}");
    let live_json = fs::read(root.join(&json_rel)).unwrap();
    assert!(live_json
        .windows(b"Wake Noted".len())
        .any(|bytes| bytes == b"Wake Noted"));
    assert_eq!(fs::read(root.join(&live.nwd_rel)).unwrap(), live.nwd_bytes);
    assert_eq!(
        fs::read(root.join(&live.scene_rel)).unwrap(),
        live.scene_bytes
    );
    assert!(root
        .join("patches/accepted")
        .join(format!("{second_id}.json"))
        .is_file());
    assert!(!root
        .join("patches/pending")
        .join(format!("{second_id}.json"))
        .is_file());

    for id in ["pat_other", "pat_check"] {
        for tool in [ACCEPT_PROPOSAL, REJECT_PROPOSAL] {
            let text = tool_text(&call(&client, tool, serde_json::json!({ "id": id })).await);
            assert!(
                text.contains("not from this connection"),
                "{tool} {id}: {text}"
            );
        }
        assert!(root
            .join("patches/pending")
            .join(format!("{id}.json"))
            .is_file());
    }
    let gone = tool_text(
        &call(
            &client,
            ACCEPT_PROPOSAL,
            serde_json::json!({ "id": first_id }),
        )
        .await,
    );
    assert!(gone.contains("was not found"), "{gone}");

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_tool_keeps_its_own_permission() {
    let world = world();
    let root = world.root.clone();
    let json_rel = world.json_rel.clone();
    let scene_rel = world.scene_rel.clone();
    let parent = world.parent.clone();
    let live = live_of(&world);
    let permissions = ToolPermissions::new()
        .permits_read_tools()
        .permit("read", ToolPermission::Write)
        .permit(PROPOSE_COMPENDIUM, ToolPermission::Write)
        .permit(PROPOSE_MANUSCRIPT, ToolPermission::Read)
        .permit(REJECT_PROPOSAL, ToolPermission::Write);
    let server = McpServer::new(OpenUniverseHost::new(world.open).with_patch_queue())
        .with_permissions(permissions)
        .with_origin(cursor_origin());
    let (client, server_task) = connect(server).await;

    let tools = client.list_all_tools().await.expect("tools");
    assert_eq!(
        names_of(&tools),
        read_plus(&[PROPOSE_COMPENDIUM, REJECT_PROPOSAL])
    );

    let math = tool_text(
        &call(
            &client,
            "calculator",
            serde_json::json!({ "expression": "1+1" }),
        )
        .await,
    );
    assert_eq!(math, "2");
    let opened = tool_text(
        &call(
            &client,
            "read",
            serde_json::json!({ "path": "universe.json" }),
        )
        .await,
    );
    assert!(opened.contains("MCP Grants"), "{opened}");

    let manuscript = call(
        &client,
        PROPOSE_MANUSCRIPT,
        serde_json::json!({
            "summary": "scene",
            "files": [{ "path": scene_rel, "nwd": "The dock was empty.\n" }]
        }),
    )
    .await;
    assert_eq!(manuscript.is_error, Some(true));
    let manuscript_text = tool_text(&manuscript);
    assert!(manuscript_text.contains("set to read"), "{manuscript_text}");
    assert!(ours(&root).is_empty(), "{manuscript_text}");

    for name in [ACCEPT_PROPOSAL, REPORT_FINDINGS] {
        let result = call(&client, name, serde_json::json!({})).await;
        assert_eq!(result.is_error, Some(true), "{name}");
        let text = tool_text(&result);
        assert!(text.contains("not permitted"), "{name}: {text}");
        assert!(text.contains(name), "{text}");
    }
    assert!(ours(&root).is_empty());
    assert_live(&live);

    let queued = tool_text(&call(&client, PROPOSE_COMPENDIUM, compendium_args(&json_rel)).await);
    let id = enqueued_id(&queued);
    let rejected =
        tool_text(&call(&client, REJECT_PROPOSAL, serde_json::json!({ "id": id })).await);
    assert!(rejected.starts_with("Rejected "), "{rejected}");
    assert!(ours(&root).is_empty());
    assert!(root
        .join("patches/rejected")
        .join(format!("{id}.json"))
        .is_file());
    assert_live(&live);

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}

#[tokio::test(flavor = "multi_thread")]
async fn tool_annotations_match_the_spec_hints() {
    let world = world();
    let parent = world.parent.clone();
    let server = McpServer::new(OpenUniverseHost::new(world.open).with_patch_queue())
        .with_permissions(write_permissions())
        .with_origin(cursor_origin());
    let (client, server_task) = connect(server).await;

    let tools = client.list_all_tools().await.expect("tools");
    for name in READ_TOOLS {
        let hint = hints(&tools, name);
        assert_eq!(hint.read_only_hint, Some(true), "{name}");
        assert_eq!(hint.open_world_hint, Some(false), "{name}");
        assert!(hint.destructive_hint.is_none(), "{name}");
        assert!(hint.idempotent_hint.is_none(), "{name}");
        assert!(hint.title.is_some(), "{name}");
    }
    for name in WRITE_TOOLS {
        let hint = hints(&tools, name);
        assert_eq!(hint.read_only_hint, Some(false), "{name}");
        assert_eq!(hint.open_world_hint, Some(false), "{name}");
        assert!(hint.title.is_some(), "{name}");
        let (destructive, idempotent) = match *name {
            "spell_add_word" => (false, true),
            // Plan-state setters: repeating the call changes nothing (#431).
            "plan_set_step" | "plan_still_fine" | "plan_ignore_check" | "plan_rename_step"
            | "plan_reorder_steps" | "plan_set_targets" | "plan_link_row" | "plan_set_cast"
            | "plan_edit_step" | "plan_set_shape" => (false, true),
            "spell_remove_word" | "accept_proposal" | "reject_proposal" => (true, true),
            _ => (false, false),
        };
        assert_eq!(hint.destructive_hint, Some(destructive), "{name}");
        assert_eq!(hint.idempotent_hint, Some(idempotent), "{name}");
    }

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}

fn hints(tools: &[rmcp::model::Tool], name: &str) -> rmcp::model::ToolAnnotations {
    tools
        .iter()
        .find(|tool| tool.name.as_ref() == name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .annotations
        .clone()
        .unwrap_or_else(|| panic!("{name} has no annotations"))
}
