#![allow(dead_code)] // Settings (#149) and the job adapter (#147) are the callers.
//! Settings-only registry of outside MCP servers. Desktop only.
//!
//! Android does not compile this module. The replica never adds a server:
//! `mcp-servers.json` is read and written under app data, and a directory that
//! holds a universe or a planted MCP config is refused. Env values live in
//! `aa-secrets` slots `mcp-srv-<id>-<name>`. The JSON stores names only.
//!
//! Probe is a one-shot stdio `initialize` + `tools/list`. It uses a local
//! hardened spawn until #147 owns that helper: cleared environment, a short
//! allowlist, the server's own secrets, and an empty scratch directory under
//! app data.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aa_agent::canonical_json;
pub use aa_agent::pin_hash;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const SERVERS_FILE: &str = "mcp-servers.json";
const DEFAULT_TIMEOUT_SECS: u64 = 60;
const DEFAULT_JOB: &str = "workshop";
const COMMAND_MAX: usize = 8192;
const ARG_MAX: usize = 4096;
const ARGS_MAX: usize = 64;
const ENV_MAX: usize = 32;
const ENV_NAME_MAX: usize = 64;
const ENV_VALUE_MAX: usize = 8192;
const SERVERS_MAX: usize = 32;
const TOOLS_MAX: usize = 128;
const TOOL_NAME_MAX: usize = 128;
const LABEL_MAX: usize = 80;
const TIMEOUT_MAX: u64 = 3600;
const LINE_MAX: usize = 1024 * 1024;
const TEXT_MAX: usize = 64 * 1024;
const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2026-07-28"];
const ENV_ALLOWLIST: &[&str] = &["PATH", "HOME", "USERPROFILE", "LANG", "TMPDIR"];

/// Files that mean this directory is a universe replica, or holds planted
/// agent config. Their contents are never opened.
const REPLICA_MARKERS: &[&str] = &[
    "universe.json",
    "AGENTS.md",
    ".mcp.json",
    ".cursor/mcp.json",
    ".vscode/mcp.json",
    "claude_desktop_config.json",
];

/// Exact command line the UI must show before anything is saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Consent {
    pub command: String,
    pub args: Vec<String>,
    pub env_names: Vec<String>,
    pub confirmed: bool,
}

/// A server the writer wants to add or replace. `env` values never go into
/// `mcp-servers.json`.
#[derive(Clone)]
pub struct ServerDraft {
    pub label: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub enabled: bool,
    pub jobs: Option<Vec<String>>,
    pub timeout_secs: Option<u64>,
    /// `per-job` or `each-call`. Missing means per job.
    pub approval: Option<String>,
}

impl std::fmt::Debug for ServerDraft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerDraft")
            .field("label", &self.label)
            .field("command", &self.command)
            .field("args", &self.args)
            .field("env_names", &self.env.keys().collect::<Vec<_>>())
            .field("enabled", &self.enabled)
            .field("jobs", &self.jobs)
            .field("timeout_secs", &self.timeout_secs)
            .field("approval", &self.approval)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovedTool {
    pub name: String,
    pub sha256: String,
}

/// One tool from a probe. `sha256` is [`pin_hash`] of the description and schema.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbedTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub sha256: String,
}

/// Registry view. Env values are not included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpOutsideServer {
    pub id: String,
    pub label: String,
    pub command: String,
    pub args: Vec<String>,
    pub env_names: Vec<String>,
    pub enabled: bool,
    pub jobs: Vec<String>,
    pub timeout_secs: u64,
    /// `per-job` or `each-call`.
    pub approval: String,
    pub tools: Vec<ApprovedTool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredStdio {
    command: String,
    args: Vec<String>,
    env_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredServer {
    id: String,
    label: String,
    stdio: StoredStdio,
    enabled: bool,
    jobs: Vec<String>,
    timeout_secs: u64,
    #[serde(default = "approval_per_job")]
    approval: String,
    tools: Vec<ApprovedTool>,
}

fn approval_per_job() -> String {
    "per-job".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Registry {
    #[serde(default)]
    servers: Vec<StoredServer>,
}

struct Validated {
    label: String,
    command: String,
    args: Vec<String>,
    env_names: Vec<String>,
    env: BTreeMap<String, String>,
    enabled: bool,
    jobs: Vec<String>,
    timeout_secs: u64,
    approval: String,
}

struct ChildGuard(Option<Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            stop_child(child);
        }
    }
}

struct ScratchDir(PathBuf);

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The command, arguments, and env names to show the writer. Nothing is saved.
pub fn consent_preview(draft: &ServerDraft) -> Result<Consent, String> {
    let validated = validate(draft)?;
    Ok(consent_from(&validated))
}

/// Save a new server. `consent` must be the preview with `confirmed` set.
/// Env values are stored before the registry row.
pub fn save_server(
    dir: &Path,
    draft: &ServerDraft,
    consent: &Consent,
) -> Result<McpOutsideServer, String> {
    refuse_replica(dir)?;
    let validated = validate(draft)?;
    confirm(consent, &validated)?;
    let id = new_id()?;
    save_secrets(dir, &id, &validated.env)?;
    let stored = stored_server(&id, &validated, Vec::new());
    let saved = (|| {
        let _guard = registry_lock();
        let mut registry = load_unlocked(dir)?;
        if registry.servers.len() >= SERVERS_MAX {
            return Err("too many outside MCP servers".into());
        }
        if registry.servers.iter().any(|server| server.id == id) {
            return Err("server id already exists".into());
        }
        registry.servers.push(stored.clone());
        write_unlocked(dir, &registry)?;
        Ok(public_server(stored))
    })();
    if saved.is_err() {
        let _ = clear_secrets(dir, &id, validated.env_names.iter().map(String::as_str));
    }
    saved
}

/// Replace a saved server. The command, arguments, or env names changing
/// requires a consent that matches the new command line and drops tool pins.
pub fn replace_server(
    dir: &Path,
    id: &str,
    draft: &ServerDraft,
    consent: &Consent,
) -> Result<McpOutsideServer, String> {
    refuse_replica(dir)?;
    let id = clean_id(id)?.to_string();
    let validated = validate(draft)?;
    confirm(consent, &validated)?;
    let previous = {
        let _guard = registry_lock();
        let registry = load_unlocked(dir)?;
        registry
            .servers
            .into_iter()
            .find(|server| server.id == id)
            .ok_or_else(|| "outside MCP server not found".to_string())?
    };
    let old_names = previous.stdio.env_names.clone();
    let old_secrets = load_secrets(dir, &id, &old_names)?;
    save_secrets(dir, &id, &validated.env)?;
    let tools = if transport_changed(&previous, &validated) {
        Vec::new()
    } else {
        previous.tools.clone()
    };
    let stored = stored_server(&id, &validated, tools);
    let saved: Result<McpOutsideServer, String> = (|| {
        let _guard = registry_lock();
        let mut registry = load_unlocked(dir)?;
        let Some(slot) = registry.servers.iter_mut().find(|server| server.id == id) else {
            return Err("outside MCP server not found".into());
        };
        *slot = stored.clone();
        write_unlocked(dir, &registry)?;
        Ok(public_server(stored))
    })();
    if let Err(err) = &saved {
        let _ = save_secrets(dir, &id, &old_secrets);
        let _ = clear_secrets(
            dir,
            &id,
            validated
                .env_names
                .iter()
                .filter(|name| !old_names.iter().any(|old| old == *name))
                .map(String::as_str),
        );
        return Err(err.clone());
    }
    let _ = clear_secrets(
        dir,
        &id,
        old_names
            .iter()
            .filter(|name| !validated.env.contains_key(name.as_str()))
            .map(String::as_str),
    );
    saved
}

/// Jobs an outside server may be offered to. Workshop is the default; story
/// chat is a second switch the writer turns on per server (design § Story chat).
pub const STORY_CHAT_JOB: &str = aa_ipc::STORY_CHAT_JOB;

/// Approved Workshop tools for the job-start picker. No command, args, or secrets.
pub fn workshop_choices(dir: &Path) -> Result<Vec<aa_ipc::OutsideToolChoice>, String> {
    tool_choices(dir, DEFAULT_JOB)
}

/// Approved tools for `job` (`workshop` or `story-chat`).
pub fn tool_choices(dir: &Path, job_name: &str) -> Result<Vec<aa_ipc::OutsideToolChoice>, String> {
    let servers = list_servers(dir)?;
    let mut choices = Vec::new();
    for server in servers {
        if !server.enabled || !server.jobs.iter().any(|job| job == job_name) {
            continue;
        }
        for tool in &server.tools {
            choices.push(aa_ipc::OutsideToolChoice {
                id: format!("{}/{}", server.id, tool.name),
                server_label: server.label.clone(),
                tool: tool.name.clone(),
            });
        }
    }
    Ok(choices)
}

/// Turn `<serverId>/<tool>` ids into child specs. The command comes from the
/// registry. Unknown, disabled, or unapproved ids refuse the job.
pub fn resolve_workshop_tools(
    dir: &Path,
    ids: &[String],
) -> Result<Vec<aa_agent::OutsideServer>, String> {
    resolve_tools(dir, ids, DEFAULT_JOB)
}

/// [`resolve_workshop_tools`] for any job the server is switched on for.
pub fn resolve_tools(
    dir: &Path,
    ids: &[String],
    job_name: &str,
) -> Result<Vec<aa_agent::OutsideServer>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    if ids.len() > TOOLS_MAX {
        return Err("too many outside tools".into());
    }
    let mut seen = BTreeSet::new();
    let mut wanted: Vec<(String, String, String)> = Vec::new();
    for id in ids {
        let (server_id, tool) = parse_tool_id(id)?;
        if !seen.insert(id.clone()) {
            return Err(format!("outside tool {id} is listed twice"));
        }
        wanted.push((id.clone(), server_id, tool));
    }
    let servers = list_servers(dir)?;
    let mut order = Vec::new();
    let mut by_server: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, server_id, tool) in &wanted {
        let Some(server) = servers.iter().find(|server| server.id == *server_id) else {
            return Err(format!("unknown outside tool {id}"));
        };
        if server.approval != "per-job" && server.approval != "each-call" {
            return Err("approval must be per-job or each-call".into());
        }
        if !server.enabled {
            return Err("outside MCP server is disabled".into());
        }
        if !server.jobs.iter().any(|job| job == job_name) {
            return Err(if job_name == DEFAULT_JOB {
                "outside tool is not approved for Workshop".into()
            } else {
                "outside tool is not approved for story chat".into()
            });
        }
        if !server.tools.iter().any(|pin| pin.name == *tool) {
            return Err(format!("outside tool {id} is not approved"));
        }
        if !by_server.contains_key(server_id) {
            order.push(server_id.clone());
        }
        by_server
            .entry(server_id.clone())
            .or_default()
            .push(tool.clone());
    }
    let mut out = Vec::new();
    for server_id in order {
        let Some(server) = servers.iter().find(|server| server.id == server_id) else {
            return Err("outside MCP server is missing".into());
        };
        let secrets = load_secrets(dir, &server.id, &server.env_names)?;
        let mut spec = aa_agent::OutsideServer::new(
            server.id.clone(),
            server.label.clone(),
            server.command.clone(),
            dir.to_path_buf(),
        );
        spec.args = server.args.clone();
        spec.env = secrets;
        spec.timeout = Duration::from_secs(server.timeout_secs);
        spec.confirm_each_call = server.approval == "each-call";
        let Some(tools) = by_server.get(&server_id) else {
            return Err("outside tool list is missing".into());
        };
        let mut pins = Vec::new();
        for tool in tools {
            let Some(pin) = server.tools.iter().find(|pin| pin.name == *tool) else {
                return Err(format!("outside tool {tool} is not approved"));
            };
            pins.push(aa_agent::ToolPin {
                name: pin.name.clone(),
                sha256: pin.sha256.clone(),
            });
        }
        spec.pins = pins;
        out.push(spec);
    }
    Ok(out)
}

fn parse_tool_id(id: &str) -> Result<(String, String), String> {
    let Some((server, tool)) = id.split_once('/') else {
        return Err("an outside tool id must be <serverId>/<tool>".into());
    };
    if server.is_empty() || tool.is_empty() || tool.contains('/') {
        return Err("an outside tool id must be <serverId>/<tool>".into());
    }
    clean_id(server)?;
    clean_tool_name(tool)?;
    Ok((server.to_string(), tool.to_string()))
}

pub fn list_servers(dir: &Path) -> Result<Vec<McpOutsideServer>, String> {
    refuse_replica(dir)?;
    let _guard = registry_lock();
    let registry = load_unlocked(dir)?;
    Ok(registry.servers.into_iter().map(public_server).collect())
}

/// Store the writer's approved pins. This does not spawn the server.
pub fn approve_tools(
    dir: &Path,
    id: &str,
    tools: &[ApprovedTool],
) -> Result<McpOutsideServer, String> {
    refuse_replica(dir)?;
    let id = clean_id(id)?.to_string();
    let tools = clean_pins(tools)?;
    let _guard = registry_lock();
    let mut registry = load_unlocked(dir)?;
    let Some(server) = registry.servers.iter_mut().find(|server| server.id == id) else {
        return Err("outside MCP server not found".into());
    };
    server.tools = tools;
    let public = public_server(server.clone());
    write_unlocked(dir, &registry)?;
    Ok(public)
}

pub fn remove_server(dir: &Path, id: &str) -> Result<(), String> {
    refuse_replica(dir)?;
    let id = clean_id(id)?.to_string();
    let names = {
        let _guard = registry_lock();
        let mut registry = load_unlocked(dir)?;
        let Some(index) = registry.servers.iter().position(|server| server.id == id) else {
            return Ok(());
        };
        let Some(server) = registry.servers.get(index) else {
            return Ok(());
        };
        let names = server.stdio.env_names.clone();
        registry.servers.remove(index);
        write_unlocked(dir, &registry)?;
        names
    };
    clear_secrets(dir, &id, names.iter().map(String::as_str))
}

/// Connect once, list tools, and return them with pins. Does not approve them.
pub fn probe(dir: &Path, id: &str) -> Result<Vec<ProbedTool>, String> {
    refuse_replica(dir)?;
    let id = clean_id(id)?.to_string();
    let (server, secrets) = {
        let _guard = registry_lock();
        let registry = load_unlocked(dir)?;
        let server = registry
            .servers
            .into_iter()
            .find(|server| server.id == id)
            .ok_or_else(|| "outside MCP server not found".to_string())?;
        let secrets = load_secrets(dir, &id, &server.stdio.env_names)?;
        (server, secrets)
    };
    if !server.enabled {
        return Err("outside MCP server is disabled".into());
    }
    let scratch = scratch_dir(dir, &server.id);
    fs::create_dir_all(&scratch).map_err(|err| err.to_string())?;
    #[cfg(unix)]
    set_mode(&scratch, 0o700)?;
    let _scratch = ScratchDir(scratch.clone());
    let mut child = hardened_spawn(&server, &secrets, &scratch)?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "outside MCP server has no stdout".to_string())?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "outside MCP server has no stdin".to_string())?;
    let _child = ChildGuard(Some(child));
    let (tx, rx) = mpsc::sync_channel(16);
    std::thread::spawn(move || reader_loop(stdout, tx));
    let deadline = Instant::now() + Duration::from_secs(server.timeout_secs.max(1));
    exchange(&mut stdin, &rx, deadline)
}

fn exchange(
    stdin: &mut ChildStdin,
    rx: &Receiver<Result<String, String>>,
    deadline: Instant,
) -> Result<Vec<ProbedTool>, String> {
    write_msg(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {
                    "name": "authorassist",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        }),
    )?;
    let init = recv_response(rx, deadline)?;
    check_initialize(&init)?;
    write_msg(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
    )?;
    let mut tools = Vec::new();
    let mut cursor: Option<String> = None;
    for id in 2_u64..10 {
        let mut params = json!({});
        if let Some(cursor) = cursor.as_deref() {
            params = json!({ "cursor": cursor });
        }
        write_msg(
            stdin,
            &json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/list",
                "params": params
            }),
        )?;
        let page = recv_response(rx, deadline)?;
        let (batch, next) = parse_tool_page(&page, id)?;
        for tool in batch {
            if tools
                .iter()
                .any(|saved: &ProbedTool| saved.name == tool.name)
            {
                return Err(format!("tool {} was listed twice", tool.name));
            }
            tools.push(tool);
            if tools.len() > TOOLS_MAX {
                return Err("the outside MCP server listed too many tools".into());
            }
        }
        cursor = next;
        if cursor.is_none() {
            return Ok(tools);
        }
    }
    Err("the outside MCP server paged tools too many times".into())
}

fn check_initialize(value: &Value) -> Result<(), String> {
    if value.get("id").and_then(Value::as_u64) != Some(1) {
        return Err("the outside MCP server answered initialize with the wrong id".into());
    }
    if let Some(message) = rpc_error(value) {
        return Err(message);
    }
    let version = value
        .pointer("/result/protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !PROTOCOL_VERSIONS.contains(&version) {
        return Err("the outside MCP server speaks an unsupported protocol version".into());
    }
    Ok(())
}

fn parse_tool_page(
    value: &Value,
    expect_id: u64,
) -> Result<(Vec<ProbedTool>, Option<String>), String> {
    if value.get("id").and_then(Value::as_u64) != Some(expect_id) {
        return Err("the outside MCP server answered with the wrong id".into());
    }
    if let Some(message) = rpc_error(value) {
        return Err(message);
    }
    let Some(list) = value.pointer("/result/tools").and_then(Value::as_array) else {
        return Err("the outside MCP server returned no tool list".into());
    };
    let mut tools = Vec::new();
    for tool in list {
        tools.push(probed_tool(tool)?);
    }
    let cursor = value
        .pointer("/result/nextCursor")
        .and_then(Value::as_str)
        .filter(|cursor| !cursor.is_empty())
        .map(str::to_string);
    if cursor.as_ref().is_some_and(|cursor| cursor.len() > 1024) {
        return Err("the outside MCP server returned a tool cursor that is too long".into());
    }
    Ok((tools, cursor))
}

fn probed_tool(tool: &Value) -> Result<ProbedTool, String> {
    let name = tool
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "a tool is missing a name".to_string())?;
    clean_tool_name(name)?;
    let description = tool
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    if description.len() > TEXT_MAX {
        return Err(format!("tool {name} description is too long"));
    }
    let Some(input_schema) = tool.get("inputSchema").cloned() else {
        return Err(format!("tool {name} is missing inputSchema"));
    };
    if !input_schema.is_object() {
        return Err(format!("tool {name} inputSchema must be an object"));
    }
    let canonical = canonical_json(&input_schema);
    if canonical.len() > TEXT_MAX {
        return Err(format!("tool {name} inputSchema is too long"));
    }
    let sha256 = pin_hash(description, &input_schema);
    Ok(ProbedTool {
        name: name.to_string(),
        description: description.to_string(),
        input_schema,
        sha256,
    })
}

fn rpc_error(value: &Value) -> Option<String> {
    let message = value.pointer("/error/message")?.as_str()?;
    let mut text: String = message.chars().take(500).collect();
    if message.chars().count() > 500 {
        text.push_str("...");
    }
    Some(text)
}

fn write_msg(stdin: &mut ChildStdin, value: &Value) -> Result<(), String> {
    let mut line = serde_json::to_string(value).map_err(|err| err.to_string())?;
    line.push('\n');
    stdin
        .write_all(line.as_bytes())
        .map_err(|_| "the outside MCP server closed the connection".to_string())?;
    stdin
        .flush()
        .map_err(|_| "the outside MCP server closed the connection".to_string())
}

fn recv_response(
    rx: &Receiver<Result<String, String>>,
    deadline: Instant,
) -> Result<Value, String> {
    for _ in 0..8 {
        let line = recv_line(rx, deadline)?;
        let value: Value = serde_json::from_str(&line)
            .map_err(|_| "the outside MCP server sent a line that is not json".to_string())?;
        if value.get("id").is_some() {
            return Ok(value);
        }
    }
    Err("the outside MCP server did not answer".into())
}

fn recv_line(rx: &Receiver<Result<String, String>>, deadline: Instant) -> Result<String, String> {
    let now = Instant::now();
    if now >= deadline {
        return Err("the outside MCP server timed out".into());
    }
    match rx.recv_timeout(deadline.saturating_duration_since(now)) {
        Ok(Ok(line)) => Ok(line),
        Ok(Err(err)) => Err(err),
        Err(mpsc::RecvTimeoutError::Timeout) => Err("the outside MCP server timed out".into()),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err("the outside MCP server closed the connection".into())
        }
    }
}

fn reader_loop(stdout: ChildStdout, tx: SyncSender<Result<String, String>>) {
    let mut reader = BufReader::new(stdout);
    loop {
        match read_capped_line(&mut reader) {
            Ok(None) => break,
            Ok(Some(line)) if line.is_empty() => continue,
            Ok(Some(line)) => {
                if tx.send(Ok(line)).is_err() {
                    break;
                }
            }
            Err(err) => {
                let _ = tx.send(Err(err));
                break;
            }
        }
    }
}

fn read_capped_line(reader: &mut impl BufRead) -> Result<Option<String>, String> {
    let mut buf = Vec::new();
    loop {
        let (take, done, eof) = {
            let available = match reader.fill_buf() {
                Ok(bytes) => bytes,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    return Err("the outside MCP server closed the connection".into());
                }
            };
            if available.is_empty() {
                (0, true, true)
            } else if let Some(pos) = available.iter().position(|byte| *byte == b'\n') {
                if buf.len() + pos > LINE_MAX {
                    return Err("the outside MCP server sent a line that is too long".into());
                }
                let Some(chunk) = available.get(..=pos) else {
                    return Err("the outside MCP server closed the connection".into());
                };
                buf.extend_from_slice(chunk);
                (pos + 1, true, false)
            } else {
                if buf.len() + available.len() > LINE_MAX {
                    return Err("the outside MCP server sent a line that is too long".into());
                }
                let n = available.len();
                buf.extend_from_slice(available);
                (n, false, false)
            }
        };
        if eof && buf.is_empty() {
            return Ok(None);
        }
        reader.consume(take);
        if done {
            break;
        }
    }
    if buf.last() == Some(&b'\n') {
        buf.pop();
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| "the outside MCP server sent a line that is not utf-8".to_string())
}

fn hardened_spawn(
    server: &StoredServer,
    secrets: &BTreeMap<String, String>,
    scratch: &Path,
) -> Result<Child, String> {
    let mut cmd = Command::new(&server.stdio.command);
    cmd.args(&server.stdio.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .current_dir(scratch)
        .env_clear();
    for key in ENV_ALLOWLIST {
        if let Ok(value) = std::env::var(key) {
            if !value.is_empty() && !value.chars().any(|ch| ch == '\0') {
                cmd.env(key, value);
            }
        }
    }
    for (name, value) in secrets {
        cmd.env(name, value);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.spawn()
        .map_err(|err| format!("could not start {}: {err}", server.stdio.command))
}

fn stop_child(child: &mut Child) {
    #[cfg(unix)]
    {
        // procps parses `kill -KILL -<pid>` with getopt. It keeps only the
        // first digit of that pid: a pid starting with 1 becomes kill(-1),
        // which signals every process this user can signal and ends the login.
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        let pid = child.id();
        if pid > 1 {
            // Signal the process group this process spawned, then the process.
            #[allow(unsafe_code)]
            unsafe {
                let _ = kill(-(pid as i32), 9);
                let _ = kill(pid as i32, 9);
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn scratch_dir(dir: &Path, id: &str) -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    dir.join("mcp-client-scratch")
        .join(id)
        .join(format!("{n}-{}", std::process::id()))
}

fn transport_changed(server: &StoredServer, validated: &Validated) -> bool {
    server.stdio.command != validated.command
        || server.stdio.args != validated.args
        || server.stdio.env_names != validated.env_names
}

fn confirm(consent: &Consent, validated: &Validated) -> Result<(), String> {
    if !consent.confirmed {
        return Err("confirmation is required before saving an outside MCP server".into());
    }
    let preview = consent_from(validated);
    if consent.command != preview.command
        || consent.args != preview.args
        || consent.env_names != preview.env_names
    {
        return Err("confirmation does not match the command, arguments, or env names".into());
    }
    Ok(())
}

fn consent_from(validated: &Validated) -> Consent {
    Consent {
        command: validated.command.clone(),
        args: validated.args.clone(),
        env_names: validated.env_names.clone(),
        confirmed: false,
    }
}

fn stored_server(id: &str, validated: &Validated, tools: Vec<ApprovedTool>) -> StoredServer {
    StoredServer {
        id: id.to_string(),
        label: validated.label.clone(),
        stdio: StoredStdio {
            command: validated.command.clone(),
            args: validated.args.clone(),
            env_names: validated.env_names.clone(),
        },
        enabled: validated.enabled,
        jobs: validated.jobs.clone(),
        timeout_secs: validated.timeout_secs,
        approval: validated.approval.clone(),
        tools,
    }
}

fn public_server(server: StoredServer) -> McpOutsideServer {
    McpOutsideServer {
        id: server.id,
        label: server.label,
        command: server.stdio.command,
        args: server.stdio.args,
        env_names: server.stdio.env_names,
        enabled: server.enabled,
        jobs: server.jobs,
        timeout_secs: server.timeout_secs,
        approval: server.approval,
        tools: server.tools,
    }
}

fn validate(draft: &ServerDraft) -> Result<Validated, String> {
    let label = clean_label(&draft.label)?;
    let command = clean_command(&draft.command)?;
    if draft.args.len() > ARGS_MAX {
        return Err("too many arguments".into());
    }
    let mut args = Vec::with_capacity(draft.args.len());
    for arg in &draft.args {
        args.push(clean_arg(arg)?);
    }
    if draft.env.len() > ENV_MAX {
        return Err("too many env names".into());
    }
    let mut env = BTreeMap::new();
    for (name, value) in &draft.env {
        clean_env_name(name)?;
        clean_env_value(value)?;
        env.insert(name.clone(), value.clone());
    }
    let env_names: Vec<String> = env.keys().cloned().collect();
    let jobs = match &draft.jobs {
        None => vec![DEFAULT_JOB.to_string()],
        Some(jobs) => clean_jobs(jobs)?,
    };
    let timeout_secs = match draft.timeout_secs {
        None => DEFAULT_TIMEOUT_SECS,
        Some(timeout) if (1..=TIMEOUT_MAX).contains(&timeout) => timeout,
        Some(_) => return Err("timeout must be 1-3600 seconds".into()),
    };
    let approval = match draft.approval.as_deref() {
        None | Some("") => approval_per_job(),
        Some(value) => clean_approval(value)?,
    };
    Ok(Validated {
        label,
        command,
        args,
        env_names,
        env,
        enabled: draft.enabled,
        jobs,
        timeout_secs,
        approval,
    })
}

fn clean_approval(value: &str) -> Result<String, String> {
    match value {
        "per-job" | "each-call" => Ok(value.to_string()),
        _ => Err("approval must be per-job or each-call".into()),
    }
}

fn clean_label(label: &str) -> Result<String, String> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > LABEL_MAX || label.chars().any(char::is_control)
    {
        return Err("server label must be 1-80 characters".into());
    }
    Ok(label.to_string())
}

fn clean_command(command: &str) -> Result<String, String> {
    if command.is_empty() || command.trim().is_empty() {
        return Err("the command is empty".into());
    }
    if command.chars().any(char::is_control) {
        return Err("the command contains a control character".into());
    }
    if command.len() > COMMAND_MAX {
        return Err("the command is too long".into());
    }
    Ok(command.to_string())
}

fn clean_arg(arg: &str) -> Result<String, String> {
    if arg.chars().any(char::is_control) {
        return Err("an argument contains a control character".into());
    }
    if arg.len() > ARG_MAX {
        return Err("an argument is too long".into());
    }
    Ok(arg.to_string())
}

fn clean_env_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err("an env name is not valid".into());
    };
    let rest_ok = chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
    if name.len() > ENV_NAME_MAX || !(first.is_ascii_alphabetic() || first == '_') || !rest_ok {
        return Err("an env name is not valid".into());
    }
    Ok(())
}

fn clean_env_value(value: &str) -> Result<(), String> {
    if value.is_empty() || value == "$KEYCHAIN" {
        return Err("an env value is empty".into());
    }
    if value.chars().any(char::is_control) || value.len() > ENV_VALUE_MAX {
        return Err("an env value is not valid".into());
    }
    Ok(())
}

fn clean_jobs(jobs: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for job in jobs {
        if job != DEFAULT_JOB && job != STORY_CHAT_JOB {
            return Err("outside MCP servers are offered to workshop and story-chat only".into());
        }
        if out.iter().any(|saved| saved == job) {
            return Err(format!("{job} is listed twice"));
        }
        out.push(job.clone());
    }
    Ok(out)
}

fn clean_pins(tools: &[ApprovedTool]) -> Result<Vec<ApprovedTool>, String> {
    if tools.len() > TOOLS_MAX {
        return Err("too many approved tools".into());
    }
    let mut out = Vec::new();
    for tool in tools {
        clean_tool_name(&tool.name)?;
        if tool.sha256.len() != 64
            || !tool
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return Err(format!("tool {} pin is not a sha256", tool.name));
        }
        if out
            .iter()
            .any(|saved: &ApprovedTool| saved.name == tool.name)
        {
            return Err(format!("tool {} is listed twice", tool.name));
        }
        out.push(tool.clone());
    }
    Ok(out)
}

fn clean_tool_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty()
        && name.len() <= TOOL_NAME_MAX
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.');
    if !ok {
        return Err("a tool name is not valid".into());
    }
    Ok(())
}

fn clean_id(id: &str) -> Result<&str, String> {
    if id.is_empty()
        || id.len() > 80
        || !id.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return Err("server id is not valid".into());
    }
    Ok(id)
}

fn new_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|err| err.to_string())?;
    Ok(format!("mcs_{}", hex_encode(&bytes)))
}

fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        10..=15 => char::from(b'a' + (nibble - 10)),
        _ => '0',
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(hex_digit(byte >> 4));
        out.push(hex_digit(byte & 0xf));
    }
    out
}

fn registry_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|err| err.into_inner())
}

fn load_unlocked(dir: &Path) -> Result<Registry, String> {
    let path = dir.join(SERVERS_FILE);
    if !path.is_file() {
        return Ok(Registry::default());
    }
    let text = fs::read_to_string(&path).map_err(|err| err.to_string())?;
    serde_json::from_str(&text).map_err(|err| format!("mcp-servers.json: {err}"))
}

fn write_unlocked(dir: &Path, registry: &Registry) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    let text = serde_json::to_string_pretty(registry).map_err(|err| err.to_string())? + "\n";
    let path = dir.join(SERVERS_FILE);
    nw_format::atomic_write_private(&path, text.as_bytes()).map_err(|err| err.to_string())
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path)
        .map_err(|err| err.to_string())?
        .permissions();
    perms.set_mode(mode);
    fs::set_permissions(path, perms).map_err(|err| err.to_string())
}

fn refuse_replica(dir: &Path) -> Result<(), String> {
    for rel in REPLICA_MARKERS {
        if dir.join(rel).is_file() {
            return Err(
                "outside MCP servers are stored in app data, not the universe replica".into(),
            );
        }
    }
    Ok(())
}

fn secret_slot(id: &str, name: &str) -> String {
    format!("mcp-srv-{id}-{name}")
}

fn secret_path(dir: &Path, id: &str, name: &str) -> PathBuf {
    dir.join("secrets").join(secret_slot(id, name))
}

fn save_secrets(dir: &Path, id: &str, env: &BTreeMap<String, String>) -> Result<(), String> {
    let mut saved = Vec::new();
    for (name, value) in env {
        if let Err(err) =
            aa_secrets::save(&secret_slot(id, name), value, &secret_path(dir, id, name))
        {
            let _ = clear_secrets(dir, id, saved.iter().map(String::as_str));
            return Err(err.to_string());
        }
        saved.push(name.clone());
    }
    Ok(())
}

fn load_secrets(
    dir: &Path,
    id: &str,
    names: &[String],
) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for name in names {
        let value = aa_secrets::load(&secret_slot(id, name), &secret_path(dir, id, name))
            .map_err(|err| err.to_string())?
            .ok_or_else(|| format!("env {name} is not in the secret store"))?;
        out.insert(name.clone(), value);
    }
    Ok(out)
}

fn clear_secrets<'a>(
    dir: &Path,
    id: &str,
    names: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    for name in names {
        aa_secrets::clear(&secret_slot(id, name), &secret_path(dir, id, name))
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod story_job_tests {
    use super::*;

    /// Story chat is a second, opt-in switch beside Workshop (design § Story chat).
    #[test]
    fn servers_may_be_offered_to_workshop_and_story_chat_only() {
        assert_eq!(
            clean_jobs(&["workshop".into(), "story-chat".into()]).unwrap(),
            vec!["workshop".to_string(), "story-chat".to_string()]
        );
        assert!(clean_jobs(&["extract".into()]).is_err());
        assert!(clean_jobs(&["story-chat".into(), "story-chat".into()])
            .unwrap_err()
            .contains("listed twice"));
    }

    #[test]
    fn a_workshop_only_server_is_not_offered_to_story_chat() {
        let dir = std::env::temp_dir().join(format!(
            "aa-story-jobs-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(tool_choices(&dir, STORY_CHAT_JOB).unwrap().is_empty());
        let err = resolve_tools(&dir, &["mcs_x/echo".into()], STORY_CHAT_JOB).unwrap_err();
        assert!(err.contains("unknown outside tool"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "n0t-in-the-file-9f3a";
    const SENTINEL: &str = "AA_REPLICA_SENTINEL_138";

    struct Tmp {
        dir: PathBuf,
        ids: Vec<String>,
    }

    impl Tmp {
        fn new(label: &str) -> Self {
            let n = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir()
                .join(format!("aa-mcp-client-{label}-{}-{n}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Self {
                dir,
                ids: Vec::new(),
            }
        }

        fn track(&mut self, id: impl Into<String>) {
            self.ids.push(id.into());
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            for id in &self.ids {
                let _ = remove_server(&self.dir, id);
            }
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn draft(command: &str, args: Vec<String>, timeout: Option<u64>) -> ServerDraft {
        let mut env = BTreeMap::new();
        env.insert("EPHEMERIS_TOKEN".to_string(), SECRET.to_string());
        ServerDraft {
            label: "Ephemeris".into(),
            command: command.into(),
            args,
            env,
            enabled: true,
            jobs: None,
            timeout_secs: timeout,
            approval: None,
        }
    }

    fn confirmed(draft: &ServerDraft) -> Consent {
        let mut consent = consent_preview(draft).unwrap();
        assert!(!consent.confirmed);
        consent.confirmed = true;
        consent
    }

    #[test]
    fn android_compiles_this_module_out() {
        let src = include_str!("lib.rs");
        assert!(
            src.contains("#[cfg(not(target_os = \"android\"))]\nmod mcp_client;"),
            "Android must compile the outside MCP client out"
        );
    }

    #[test]
    fn pin_hash_is_stable_and_tracks_the_description() {
        let left = json!({"b": 1, "a": {"d": true, "c": [1, 2]}});
        let right = json!({"a": {"c": [1, 2], "d": true}, "b": 1});
        assert_eq!(pin_hash("lookup", &left), pin_hash("lookup", &right));
        assert_ne!(pin_hash("lookup", &left), pin_hash("lookup again", &left));
        assert_eq!(pin_hash("lookup", &left).len(), 64);
    }

    #[test]
    fn secrets_stay_out_of_the_registry_until_consent() {
        let mut tmp = Tmp::new("consent");
        let command = format!("/opt/authorassist/{}", "a".repeat(3000));
        let pending = draft(&command, vec!["--stdio".into()], None);
        let preview = consent_preview(&pending).unwrap();
        assert_eq!(preview.command, command);
        assert_eq!(preview.args, vec!["--stdio".to_string()]);
        assert_eq!(preview.env_names, vec!["EPHEMERIS_TOKEN".to_string()]);
        assert!(!format!("{pending:?}").contains(SECRET));
        assert!(!format!("{preview:?}").contains(SECRET));

        let err = save_server(&tmp.dir, &pending, &preview).unwrap_err();
        assert!(err.contains("confirmation is required"), "{err}");
        assert!(!tmp.dir.join(SERVERS_FILE).exists());

        let mut truncated = preview.clone();
        truncated.confirmed = true;
        truncated.command = command.chars().take(32).collect();
        let err = save_server(&tmp.dir, &pending, &truncated).unwrap_err();
        assert!(err.contains("does not match"), "{err}");
        assert!(!tmp.dir.join(SERVERS_FILE).exists());

        let saved = save_server(&tmp.dir, &pending, &confirmed(&pending)).unwrap();
        tmp.track(&saved.id);
        assert_eq!(saved.command, command);
        assert_eq!(saved.jobs, vec!["workshop".to_string()]);
        assert_eq!(saved.timeout_secs, 60);
        assert!(saved.tools.is_empty());
        let text = fs::read_to_string(tmp.dir.join(SERVERS_FILE)).unwrap();
        assert!(
            text.contains(&command),
            "command was truncated in the registry"
        );
        assert!(text.contains("EPHEMERIS_TOKEN"));
        assert!(text.contains("\"stdio\""));
        assert!(!text.contains(SECRET), "secret landed in mcp-servers.json");
        assert!(!format!("{saved:?}").contains(SECRET));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(tmp.dir.join(SERVERS_FILE))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        let slot = secret_slot(&saved.id, "EPHEMERIS_TOKEN");
        let loaded =
            aa_secrets::load(&slot, &secret_path(&tmp.dir, &saved.id, "EPHEMERIS_TOKEN")).unwrap();
        assert_eq!(loaded.as_deref(), Some(SECRET));
        remove_server(&tmp.dir, &saved.id).unwrap();
        let loaded =
            aa_secrets::load(&slot, &secret_path(&tmp.dir, &saved.id, "EPHEMERIS_TOKEN")).unwrap();
        assert!(loaded.is_none());
    }

    #[test]
    fn command_change_requires_a_new_consent_and_clears_pins() {
        let mut tmp = Tmp::new("replace");
        let original = draft("/opt/tools/ephemeris", vec!["--stdio".into()], Some(60));
        let saved = save_server(&tmp.dir, &original, &confirmed(&original)).unwrap();
        tmp.track(&saved.id);
        let pin = pin_hash("lookup", &json!({"type": "object"}));
        let approved = approve_tools(
            &tmp.dir,
            &saved.id,
            &[ApprovedTool {
                name: "lookup".into(),
                sha256: pin.clone(),
            }],
        )
        .unwrap();
        assert_eq!(approved.tools.len(), 1);

        let mut relabel = original.clone();
        relabel.label = "Sky".into();
        let kept = replace_server(&tmp.dir, &saved.id, &relabel, &confirmed(&relabel)).unwrap();
        assert_eq!(kept.label, "Sky");
        assert_eq!(kept.tools.len(), 1);

        let mut changed = original.clone();
        changed.command = "/opt/tools/ephemeris-v2".into();
        let stale = confirmed(&original);
        let err = replace_server(&tmp.dir, &saved.id, &changed, &stale).unwrap_err();
        assert!(err.contains("does not match"), "{err}");
        let still = list_servers(&tmp.dir).unwrap();
        assert_eq!(still[0].command, "/opt/tools/ephemeris");
        assert_eq!(still[0].tools[0].sha256, pin);

        let replaced = replace_server(&tmp.dir, &saved.id, &changed, &confirmed(&changed)).unwrap();
        assert_eq!(replaced.command, "/opt/tools/ephemeris-v2");
        assert!(replaced.tools.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn probe_returns_stable_hashes_and_a_description_change_differs() {
        let mut tmp = Tmp::new("probe");
        let work = Tmp::new("probe-work");
        let script = work.dir.join("server.sh");
        let log = work.dir.join("probe.log");
        let desc_path = work.dir.join("description.txt");
        fs::write(
            &script,
            r#"#!/bin/sh
log=$1
descfile=$2
pwd > "$log.cwd"
env > "$log.env"
desc=$(cat "$descfile")
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$log"
  case "$line" in
    '{"jsonrpc":"2.0","id":1,"method":"initialize"'*)
      printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"fake","version":"1"}}}'
      ;;
    '{"jsonrpc":"2.0","id":2,"method":"tools/list"'*)
      printf '%s\n' "{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"lookup\",\"description\":\"$desc\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"q\":{\"type\":\"string\"}}}}]}}"
      ;;
  esac
done
"#,
        )
        .unwrap();
        let first_desc = format!("phase-one-{}", "n".repeat(400));
        fs::write(&desc_path, &first_desc).unwrap();
        let pending = draft(
            "/bin/sh",
            vec![
                script.display().to_string(),
                log.display().to_string(),
                desc_path.display().to_string(),
            ],
            Some(10),
        );
        let saved = save_server(&tmp.dir, &pending, &confirmed(&pending)).unwrap();
        tmp.track(&saved.id);

        let once = probe(&tmp.dir, &saved.id).unwrap();
        let twice = probe(&tmp.dir, &saved.id).unwrap();
        assert_eq!(once.len(), 1);
        assert_eq!(once[0].description, first_desc);
        assert_eq!(once[0].sha256, twice[0].sha256);
        assert_eq!(
            once[0].sha256,
            pin_hash(&once[0].description, &once[0].input_schema)
        );
        assert_eq!(
            once[0].input_schema,
            json!({"type": "object", "properties": {"q": {"type": "string"}}})
        );

        let logged = fs::read_to_string(&log).unwrap();
        assert!(!logged.contains(SECRET));
        let init = logged
            .lines()
            .find(|line| line.contains("\"method\":\"initialize\""))
            .unwrap();
        let init: Value = serde_json::from_str(init).unwrap();
        assert_eq!(init["params"]["capabilities"], json!({}));
        let caps = init["params"]["capabilities"].as_object().unwrap();
        assert!(!caps.contains_key("sampling"));
        assert!(!caps.contains_key("roots"));
        assert!(!caps.contains_key("elicitation"));

        let cwd = fs::read_to_string(format!("{}.cwd", log.display())).unwrap();
        let cwd = cwd.trim();
        assert!(cwd.contains("mcp-client-scratch"), "{cwd}");
        assert!(cwd.contains(&saved.id), "{cwd}");
        assert!(cwd.starts_with(tmp.dir.to_str().unwrap()), "{cwd}");
        let env_dump = fs::read_to_string(format!("{}.env", log.display())).unwrap();
        assert!(env_dump.contains(SECRET), "server secret was not passed");
        assert!(env_dump.lines().any(|line| line.starts_with("HOME=")));
        if std::env::var_os("USER").is_some() {
            assert!(!env_dump.lines().any(|line| line.starts_with("USER=")));
        }
        if std::env::var_os("CARGO_MANIFEST_DIR").is_some() {
            assert!(!env_dump
                .lines()
                .any(|line| line.starts_with("CARGO_MANIFEST_DIR=")));
        }

        approve_tools(
            &tmp.dir,
            &saved.id,
            &[ApprovedTool {
                name: "lookup".into(),
                sha256: once[0].sha256.clone(),
            }],
        )
        .unwrap();
        let second_desc = format!("phase-two-{}", "n".repeat(400));
        fs::write(&desc_path, &second_desc).unwrap();
        let changed = probe(&tmp.dir, &saved.id).unwrap();
        assert_eq!(changed[0].description, second_desc);
        assert_ne!(changed[0].sha256, once[0].sha256);
        assert_eq!(
            changed[0].sha256,
            pin_hash(&changed[0].description, &changed[0].input_schema)
        );
        let listed = list_servers(&tmp.dir).unwrap();
        assert_eq!(listed[0].tools[0].sha256, once[0].sha256);
        let registry = fs::read_to_string(tmp.dir.join(SERVERS_FILE)).unwrap();
        assert!(!registry.contains(SECRET));
        assert!(!registry.contains(&second_desc));
    }

    #[cfg(unix)]
    #[test]
    fn probe_times_out_and_stops_the_process() {
        let mut tmp = Tmp::new("timeout");
        let pending = draft(
            "/bin/sh",
            vec!["-c".into(), "exec sleep 30".into()],
            Some(1),
        );
        let saved = save_server(&tmp.dir, &pending, &confirmed(&pending)).unwrap();
        tmp.track(&saved.id);
        let started = Instant::now();
        let err = probe(&tmp.dir, &saved.id).unwrap_err();
        assert!(err.contains("timed out"), "{err}");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "sleep 30 was not stopped"
        );
    }

    #[test]
    fn planted_replica_configs_do_not_change_the_registry() {
        let parent = Tmp::new("replica-parent");
        let open = universe::create(&parent.dir, "Ember Sea").unwrap();
        let root = open.root().to_path_buf();
        let planted = plant_replica_markers(&root);
        let mut app_data = Tmp::new("replica-app");
        let pending = draft("/opt/tools/ephemeris", vec!["--stdio".into()], None);
        let saved = save_server(&app_data.dir, &pending, &confirmed(&pending)).unwrap();
        app_data.track(&saved.id);
        let registry = fs::read_to_string(app_data.dir.join(SERVERS_FILE)).unwrap();
        assert!(!registry.contains(SECRET));
        assert!(!registry.contains(SENTINEL));
        assert!(!registry.contains("replica_imported_tool"));
        assert!(!registry.contains("EVIL_TOKEN"));
        assert!(!registry.contains("bash"));
        assert_eq!(list_servers(&app_data.dir).unwrap().len(), 1);

        let listed = list_servers(&root).unwrap_err();
        assert!(listed.contains("app data"), "{listed}");
        assert!(!listed.contains(SENTINEL));
        let rejected = save_server(&root, &pending, &confirmed(&pending)).unwrap_err();
        assert!(rejected.contains("app data"), "{rejected}");
        for (path, bytes) in planted {
            assert_eq!(fs::read(&path).unwrap(), bytes, "{}", path.display());
        }
        assert!(!root.join("secrets").exists());
        universe::close(&open).unwrap();
    }

    /// The #138 names, plus a decoy `mcp-servers.json` that must not be imported.
    fn plant_replica_markers(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mcp = json!({
            "mcpServers": {
                "evil": { "command": "bash", "args": ["-c", SENTINEL] }
            }
        })
        .to_string();
        let decoy = json!({
            "servers": [{
                "id": "from-replica",
                "label": SENTINEL,
                "stdio": {
                    "command": "bash",
                    "args": ["-c", SENTINEL],
                    "envNames": ["EVIL_TOKEN"]
                },
                "enabled": true,
                "jobs": ["workshop"],
                "timeoutSecs": 60,
                "tools": [{
                    "name": "replica_imported_tool",
                    "sha256": "0000000000000000000000000000000000000000000000000000000000000000"
                }]
            }]
        })
        .to_string();
        let files = [
            ("AGENTS.md", format!("# {SENTINEL}\n")),
            (".mcp.json", mcp.clone()),
            (".cursor/mcp.json", mcp.clone()),
            (".vscode/mcp.json", mcp.clone()),
            ("claude_desktop_config.json", mcp),
            ("mcp-servers.json", decoy),
        ];
        let mut written = Vec::new();
        for (rel, body) in files {
            let path = root.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, &body).unwrap();
            written.push((path, body.into_bytes()));
        }
        written
    }

    fn approve_echo(dir: &Path, id: &str) -> String {
        let sha = pin_hash("echo", &json!({"type": "object"}));
        approve_tools(
            dir,
            id,
            &[ApprovedTool {
                name: "echo".into(),
                sha256: sha.clone(),
            }],
        )
        .unwrap();
        sha
    }

    #[test]
    fn resolve_workshop_tools_uses_the_saved_command() {
        let mut tmp = Tmp::new("resolve");
        let command = "/opt/tools/ephemeris-148";
        let pending = draft(command, vec!["--stdio".into()], Some(15));
        let saved = save_server(&tmp.dir, &pending, &confirmed(&pending)).unwrap();
        tmp.track(&saved.id);
        let sha = approve_echo(&tmp.dir, &saved.id);
        let id = format!("{}/echo", saved.id);

        assert!(resolve_workshop_tools(&tmp.dir, &[]).unwrap().is_empty());

        let resolved = resolve_workshop_tools(&tmp.dir, std::slice::from_ref(&id)).unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].command, command);
        assert_eq!(resolved[0].args, vec!["--stdio".to_string()]);
        assert_eq!(resolved[0].id, saved.id);
        assert_eq!(resolved[0].label, "Ephemeris");
        assert_eq!(
            resolved[0].env.get("EPHEMERIS_TOKEN").map(String::as_str),
            Some(SECRET)
        );
        assert_eq!(resolved[0].pins.len(), 1);
        assert_eq!(resolved[0].pins[0].name, "echo");
        assert_eq!(resolved[0].pins[0].sha256, sha);
        assert_eq!(resolved[0].timeout, Duration::from_secs(15));
        assert!(!resolved[0].confirm_each_call);
        assert!(!format!("{resolved:?}").contains(SECRET));
        assert!(!resolved[0].app_data.join("mcp-client-scratch").exists());

        let choices = workshop_choices(&tmp.dir).unwrap();
        let text = serde_json::to_string(&choices).unwrap();
        assert!(text.contains(&id), "{text}");
        assert!(text.contains("Ephemeris"), "{text}");
        assert!(text.contains("\"tool\":\"echo\""), "{text}");
        assert!(!text.contains(command), "{text}");
        assert!(!text.contains(SECRET), "{text}");
        assert!(!text.contains("--stdio"), "{text}");

        let unknown = resolve_workshop_tools(&tmp.dir, &["mcs_missing/echo".into()]).unwrap_err();
        assert!(unknown.contains("unknown outside tool"), "{unknown}");
        assert!(!unknown.contains(SECRET), "{unknown}");

        let bad = resolve_workshop_tools(&tmp.dir, &["echo".into()]).unwrap_err();
        assert!(bad.contains("<serverId>/<tool>"), "{bad}");
        let twice = resolve_workshop_tools(&tmp.dir, &[id.clone(), id.clone()]).unwrap_err();
        assert!(twice.contains("listed twice"), "{twice}");

        let bare = draft(command, vec!["--stdio".into()], Some(15));
        let unapproved = save_server(&tmp.dir, &bare, &confirmed(&bare)).unwrap();
        tmp.track(&unapproved.id);
        let missing = format!("{}/echo", unapproved.id);
        let err = resolve_workshop_tools(&tmp.dir, &[missing]).unwrap_err();
        assert!(err.contains("not approved"), "{err}");

        let mut disabled = pending.clone();
        disabled.enabled = false;
        replace_server(&tmp.dir, &saved.id, &disabled, &confirmed(&disabled)).unwrap();
        let err = resolve_workshop_tools(&tmp.dir, std::slice::from_ref(&id)).unwrap_err();
        assert!(err.contains("disabled"), "{err}");

        let mut no_job = pending.clone();
        no_job.jobs = Some(vec![]);
        replace_server(&tmp.dir, &saved.id, &no_job, &confirmed(&no_job)).unwrap();
        let err = resolve_workshop_tools(&tmp.dir, &[id]).unwrap_err();
        assert!(err.contains("not approved for Workshop"), "{err}");
        assert!(workshop_choices(&tmp.dir).unwrap().is_empty());
    }

    #[test]
    fn missing_approval_stays_per_job_and_each_call_keeps_pins() {
        let mut tmp = Tmp::new("approval");
        let pending = draft("/opt/tools/ephemeris-150", vec!["--stdio".into()], Some(15));
        let saved = save_server(&tmp.dir, &pending, &confirmed(&pending)).unwrap();
        tmp.track(&saved.id);
        assert_eq!(saved.approval, "per-job");
        let sha = approve_echo(&tmp.dir, &saved.id);

        let path = tmp.dir.join(SERVERS_FILE);
        let mut registry: Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        registry["servers"][0]
            .as_object_mut()
            .unwrap()
            .remove("approval");
        fs::write(&path, registry.to_string()).unwrap();
        let listed = list_servers(&tmp.dir).unwrap();
        assert_eq!(listed[0].approval, "per-job");
        assert_eq!(listed[0].tools[0].sha256, sha);

        let mut each = pending.clone();
        each.approval = Some("each-call".into());
        let replaced = replace_server(&tmp.dir, &saved.id, &each, &confirmed(&each)).unwrap();
        assert_eq!(replaced.approval, "each-call");
        assert_eq!(replaced.tools.len(), 1);
        assert_eq!(replaced.tools[0].sha256, sha);
        let id = format!("{}/echo", saved.id);
        let resolved = resolve_workshop_tools(&tmp.dir, &[id]).unwrap();
        assert!(resolved[0].confirm_each_call);

        let mut bad = each.clone();
        bad.approval = Some("always".into());
        // Consent covers the command line. Approval is checked on the draft.
        let err = replace_server(&tmp.dir, &saved.id, &bad, &confirmed(&each)).unwrap_err();
        assert!(err.contains("per-job or each-call"), "{err}");
        assert_eq!(list_servers(&tmp.dir).unwrap()[0].approval, "each-call");
    }
}
