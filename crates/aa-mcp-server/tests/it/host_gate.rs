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

//! Sync and a closed universe become tool errors. The audit hook sees the call.

use std::sync::{Arc, Mutex};

use aa_ipc::{BookIndex, Universe};
use aa_mcp_server::{HostFactory, McpAudit, McpServer, ToolPermissions};
use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};

#[derive(Clone, Default)]
struct Client;

impl ClientHandler for Client {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

struct GateHost {
    message: String,
}

impl HostFactory for GateHost {
    fn host(&self) -> Result<aa_agent::JobHost, String> {
        Err(self.message.clone())
    }

    fn universe(&self) -> Result<Universe, String> {
        Err(self.message.clone())
    }

    fn book_index(&self, _book_id: &str) -> Result<BookIndex, String> {
        Err(self.message.clone())
    }
}

async fn call_list_books(message: &str) -> (rmcp::model::CallToolResult, Vec<McpAudit>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let audit = Arc::clone(&seen);
    let server = McpServer::new(GateHost {
        message: message.to_string(),
    })
    .with_permissions(ToolPermissions::new().permits_read_tools())
    .with_audit(Arc::new(move |event| {
        audit.lock().expect("audit").push(event);
    }));
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server_task = tokio::spawn(async move {
        server
            .run_connection(server_io)
            .await
            .expect("server waits until the client cancels");
    });
    let client = Client.serve(client_io).await.expect("client");
    let result = client
        .call_tool(CallToolRequestParams::new("list_books"))
        .await
        .expect("call");
    client.cancel().await.expect("cancel");
    server_task.await.expect("server task");
    let seen = seen.lock().expect("audit").clone();
    (result, seen)
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_and_closed_universe_are_tool_errors() {
    for message in ["Sync is running.", "universe uni_1 is not open"] {
        let (result, seen) = call_list_books(message).await;
        assert_eq!(result.is_error, Some(true), "{message}");
        let text = result
            .content
            .iter()
            .filter_map(|block| block.as_text().map(|text| text.text.clone()))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(text, message);
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert_eq!(seen[0].tool, "list_books");
        assert!(!seen[0].ok);
        assert!(seen[0].paths.is_empty());
        assert!(seen[0].patch_id.is_none());
    }
}
