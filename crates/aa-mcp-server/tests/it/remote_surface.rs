//! Remotes. Status carries no token, password, or key.
//! A chapter conflict is resolved one file at a time.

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
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use aa_mcp_server::{McpServer, OpenUniverseHost, ToolPermissions};
use rmcp::model::{CallToolRequestParams, CallToolResult, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};

const READS: &[&str] = &[
    "sync_status",
    "github_status",
    "git_https_status",
    "s3_status",
    "s3_list",
    "drive_status",
    "drive_list",
    "sync_conflict_files",
];

const WRITES: &[&str] = &[
    "sync_set_identity",
    "sync_set_remote",
    "sync_run",
    "sync_resolve_file",
    "sync_commit_merge",
    "sync_abort_merge",
    "github_create_private_repo",
    "s3_backup",
    "s3_restore",
    "drive_backup",
    "drive_restore",
];

const EXCLUDED: &[&str] = &[
    "github_sign_in_pat",
    "git_https_set",
    "s3_set",
    "drive_connect",
    "github_device_start",
];

const PASSWORD: &str = "pw-DoNotEcho-9f3a";
const TOKEN: &str = "ghp_DoNotEcho9f3a";
const ACCESS_KEY: &str = "AKIA_DO_NOT_ECHO";
const SECRET_KEY: &str = "sk-DoNotEcho9f3a";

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
    let dir = std::env::temp_dir().join(format!("aa-mcp-remote-{}-{n}", std::process::id()));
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

fn assert_no_secret(text: &str) {
    assert!(!text.contains(PASSWORD), "{text}");
    assert!(!text.contains(TOKEN), "{text}");
    assert!(!text.contains(ACCESS_KEY), "{text}");
    assert!(!text.contains(SECRET_KEY), "{text}");
    assert!(!text.contains("ghp_secret"), "{text}");
}

fn init_bare(path: &std::path::Path) {
    let status = Command::new("git")
        .args(["-c", "init.defaultBranch=main", "init", "--bare"])
        .arg(path)
        .status()
        .expect("git init");
    assert!(status.success(), "git init --bare failed");
}

#[tokio::test(flavor = "multi_thread")]
async fn remotes_report_status_without_keys_and_resolve_one_file() {
    let parent = tmp();
    let open = universe::create(&parent, "Harbor").unwrap();
    let root = open.root().to_path_buf();

    let read_only = McpServer::new(OpenUniverseHost::new(open.clone()))
        .with_permissions(ToolPermissions::new().permits_read_tools());
    let (client, server_task) = connect(read_only).await;
    let names = tool_names(&client).await;
    for name in READS {
        assert!(
            names.iter().any(|listed| listed == name),
            "{name} {names:?}"
        );
    }
    for name in WRITES.iter().chain(EXCLUDED.iter()) {
        assert!(!names.iter().any(|listed| listed == name), "{name}");
    }
    let status = call(&client, "sync_status", serde_json::json!({})).await;
    let github = call(&client, "github_status", serde_json::json!({})).await;
    let https = call(&client, "git_https_status", serde_json::json!({})).await;
    let s3 = call(&client, "s3_status", serde_json::json!({})).await;
    let s3_list = call(&client, "s3_list", serde_json::json!({})).await;
    let drive = call(&client, "drive_status", serde_json::json!({})).await;
    let drive_list = call(&client, "drive_list", serde_json::json!({})).await;
    let body = format!("{status}\n{github}\n{https}\n{s3}\n{s3_list}\n{drive}\n{drive_list}");
    assert_no_secret(&body);
    assert!(!body.contains("password"), "{body}");
    assert!(!body.contains("token"), "{body}");
    assert!(!body.contains("accessKey"), "{body}");
    assert!(!body.contains("secretKey"), "{body}");
    let github: serde_json::Value = serde_json::from_str(&github).expect(&github);
    assert_eq!(github["signedIn"], false);
    let https: serde_json::Value = serde_json::from_str(&https).expect(&https);
    assert_eq!(https["hasCreds"], false);
    let s3: serde_json::Value = serde_json::from_str(&s3).expect(&s3);
    assert_eq!(s3["configured"], false);
    assert_eq!(s3["hasKeys"], false);
    let drive: serde_json::Value = serde_json::from_str(&drive).expect(&drive);
    assert_eq!(drive["signedIn"], false);
    assert_eq!(s3_list, "[]");
    assert_eq!(drive_list, "[]");
    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");

    let server = McpServer::new(OpenUniverseHost::new(open)).with_permissions(
        ToolPermissions::new()
            .permits_read_tools()
            .permits_write_tools(),
    );
    let (client, server_task) = connect(server).await;
    let names = tool_names(&client).await;
    for name in READS.iter().chain(WRITES.iter()) {
        assert!(names.iter().any(|listed| listed == name), "{name}");
    }
    for name in EXCLUDED {
        assert!(!names.iter().any(|listed| listed == name), "{name}");
    }

    let smuggled = [
        call(
            &client,
            "sync_status",
            serde_json::json!({ "password": PASSWORD }),
        )
        .await,
        call(
            &client,
            "sync_set_remote",
            serde_json::json!({ "url": "file:///tmp/unused", "token": TOKEN }),
        )
        .await,
        call(
            &client,
            "sync_run",
            serde_json::json!({ "mode": "sync", "dirty": ["note.txt"], "password": PASSWORD }),
        )
        .await,
        call(
            &client,
            "s3_backup",
            serde_json::json!({ "accessKey": ACCESS_KEY, "secretKey": SECRET_KEY }),
        )
        .await,
        call(
            &client,
            "s3_restore",
            serde_json::json!({ "confirm": true, "accessKey": ACCESS_KEY }),
        )
        .await,
        call(
            &client,
            "github_create_private_repo",
            serde_json::json!({ "name": "harbor", "token": TOKEN }),
        )
        .await,
    ];
    for text in &smuggled {
        assert!(text.contains("unknown field"), "{text}");
        assert_no_secret(text);
    }

    for (name, args) in [
        (
            "github_create_private_repo",
            serde_json::json!({ "name": "harbor" }),
        ),
        ("s3_backup", serde_json::json!({})),
        ("s3_restore", serde_json::json!({ "confirm": true })),
        ("drive_backup", serde_json::json!({})),
        ("drive_restore", serde_json::json!({ "confirm": true })),
    ] {
        let text = call(&client, name, args).await;
        assert!(
            text.contains("that remote stays in the desktop app"),
            "{name}: {text}"
        );
        assert_no_secret(&text);
    }

    let secret = call(
        &client,
        "sync_resolve_file",
        serde_json::json!({ "path": "github-token.json", "text": TOKEN }),
    )
    .await;
    assert!(secret.contains("that file stays in the app"), "{secret}");
    assert_no_secret(&secret);
    assert!(!root.join("github-token.json").exists());

    let escaped = call(
        &client,
        "sync_resolve_file",
        serde_json::json!({ "path": "../outside.txt", "text": "nope" }),
    )
    .await;
    assert!(escaped.contains("path escapes"), "{escaped}");
    assert!(!parent.join("outside.txt").exists());

    let https_url = format!("https://writer:ghp_secret@{TOKEN}.example/book.git");
    let refused = call(
        &client,
        "sync_set_remote",
        serde_json::json!({ "url": https_url }),
    )
    .await;
    assert!(refused.contains("local path"), "{refused}");
    assert_no_secret(&refused);
    let after = call(&client, "sync_status", serde_json::json!({})).await;
    assert_no_secret(&after);
    assert!(!after.contains("ghp_secret"), "{after}");
    assert!(!after.contains("writer:"), "{after}");

    let identity = call(
        &client,
        "sync_set_identity",
        serde_json::json!({ "name": "Ada", "email": "ada@example.com" }),
    )
    .await;
    assert_eq!(identity, "{}");

    let origin = parent.join("origin.git");
    init_bare(&origin);
    let url = format!("file://{}", origin.display());
    let set = call(
        &client,
        "sync_set_remote",
        serde_json::json!({ "url": url }),
    )
    .await;
    assert_eq!(set, "{}", "{set}");

    fs::write(root.join("note.txt"), "base\n").unwrap();
    let saved = call(
        &client,
        "sync_run",
        serde_json::json!({ "mode": "save-to-remote" }),
    )
    .await;
    assert!(saved.contains("Saved"), "{saved}");

    let other = parent.join("other");
    git_sync::ensure_repo(&other).unwrap();
    git_sync::set_identity(&other, "Ada", "ada@example.com").unwrap();
    git_sync::set_remote(&other, &url).unwrap();
    git_sync::fetch(&other, None).unwrap();
    git_sync::integrate(&other).unwrap();
    fs::write(other.join("note.txt"), "theirs\n").unwrap();
    git_sync::snapshot(&other, "t1").unwrap();
    git_sync::push(&other, None).unwrap();

    fs::write(root.join("note.txt"), "ours\n").unwrap();
    let conflicted = call(&client, "sync_run", serde_json::json!({ "mode": "sync" })).await;
    assert!(conflicted.contains("Conflicts"), "{conflicted}");
    assert!(conflicted.contains("ours"), "{conflicted}");
    assert!(conflicted.contains("theirs"), "{conflicted}");
    let files = call(&client, "sync_conflict_files", serde_json::json!({})).await;
    assert!(files.contains("note.txt"), "{files}");
    assert!(files.contains("ours"), "{files}");
    assert!(files.contains("theirs"), "{files}");

    let resolved = call(
        &client,
        "sync_resolve_file",
        serde_json::json!({ "path": "note.txt", "text": "merged\n" }),
    )
    .await;
    assert_eq!(resolved, "{}", "{resolved}");
    let finished = call(&client, "sync_commit_merge", serde_json::json!({})).await;
    assert!(finished.contains("Merge finished."), "{finished}");
    assert_eq!(
        fs::read_to_string(root.join("note.txt")).unwrap(),
        "merged\n"
    );

    git_sync::fetch(&other, None).unwrap();
    git_sync::integrate(&other).unwrap();
    fs::write(other.join("note.txt"), "theirs-2\n").unwrap();
    git_sync::snapshot(&other, "t2").unwrap();
    git_sync::push(&other, None).unwrap();
    fs::write(root.join("note.txt"), "ours-2\n").unwrap();
    let again = call(&client, "sync_run", serde_json::json!({ "mode": "sync" })).await;
    assert!(again.contains("Conflicts"), "{again}");
    let aborted = call(&client, "sync_abort_merge", serde_json::json!({})).await;
    assert_eq!(aborted, "{}", "{aborted}");
    assert_eq!(
        fs::read_to_string(root.join("note.txt")).unwrap(),
        "ours-2\n"
    );

    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let _ = fs::remove_dir_all(&parent);
}
