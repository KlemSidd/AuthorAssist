//! Tool-calling probe for a saved provider (#325).
//!
//! One short request with one harmless tool. No manuscript or Compendium text
//! is sent, and nothing is written to the replica.

use futures::StreamExt;
use rig_agent::agent::MultiTurnStreamItem;
use rig_agent::streaming::{Item, PartKind, StreamEvent};
use rig_core::tool::Tool;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::provider::{builder_at, redact, ProviderRuntime};
use crate::tools::ToolErr;

pub const PROBE_TOOL: &str = "connection_check";

const PROBE_PREAMBLE: &str =
    "This is an automated connection check. Call the connection_check tool once. Do not write anything else.";
const PROBE_PROMPT: &str = "Call the connection_check tool now.";

/// What the probe saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "kebab-case")]
pub enum ProbeOutcome {
    /// Connected, and the model called the tool.
    Called,
    /// Connected, and the model answered without calling the tool.
    NoToolCall,
    /// The request failed. `message` is the provider's error, with keys removed.
    Failed { message: String },
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct ProbeArgs {}

#[derive(Debug, Clone, Copy)]
struct ProbeTool;

impl Tool for ProbeTool {
    const NAME: &'static str = PROBE_TOOL;
    type Args = ProbeArgs;
    type Output = String;
    type Error = ToolErr;

    fn description(&self) -> String {
        "Confirms that the connection works. Takes no arguments.".into()
    }

    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": {}, "additionalProperties": false })
    }

    async fn call(
        &self,
        _context: &mut rig_core::tool::ToolContext,
        _arguments: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        Ok("ok".to_string())
    }
}

/// Send the probe to the configured provider.
pub async fn probe_tools(rt: &ProviderRuntime) -> ProbeOutcome {
    probe_at(rt, None).await
}

pub(crate) async fn probe_at(rt: &ProviderRuntime, vendor_base: Option<&str>) -> ProbeOutcome {
    let builder = match builder_at(rt, vendor_base).await {
        Ok(b) => b,
        Err(e) => {
            return ProbeOutcome::Failed {
                message: redact(rt, &e.to_string()),
            }
        }
    };
    let agent = builder.preamble(PROBE_PREAMBLE).tool(ProbeTool).build();
    let mut stream = agent.prompt(PROBE_PROMPT).max_turns(1).stream();
    while let Some(item) = stream.next().await {
        match item {
            Ok(MultiTurnStreamItem::StreamAssistantItem(Item::Event(StreamEvent::Start {
                kind: PartKind::ToolCall,
                ..
            }))) => return ProbeOutcome::Called,
            Ok(MultiTurnStreamItem::ToolExecutionCommitted { .. }) => return ProbeOutcome::Called,
            Ok(_) => {}
            Err(e) => {
                let mut message = e.to_string();
                let mut source = std::error::Error::source(&e);
                while let Some(next) = source {
                    message.push_str(": ");
                    message.push_str(&next.to_string());
                    source = next.source();
                }
                return ProbeOutcome::Failed {
                    message: redact(rt, &message),
                };
            }
        }
    }
    ProbeOutcome::NoToolCall
}

/// Blocking wrapper for the desktop command thread.
pub fn probe_tools_blocking(rt: &ProviderRuntime) -> ProbeOutcome {
    match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime.block_on(probe_tools(rt)),
        Err(e) => ProbeOutcome::Failed {
            message: e.to_string(),
        },
    }
}
