#![cfg_attr(target_os = "android", allow(dead_code))]
//! Desktop MCP listener. Android builds this module and does not listen.
//!
//! The first line on a connection is `aamcp_` plus 64 hex digits and a newline.
//! Bytes after that line are the MCP newline-JSON stream. A wrong token closes
//! the socket and sends no JSON-RPC. `authorassist-mcp` writes that line from
//! `AUTHORASSIST_MCP_TOKEN`. The app does not spawn the bridge.
//! When `mcpServerHttp` is on, the same process also binds `127.0.0.1`.
//!
//! Layers (#556): `transport` listens and authenticates, `grants` decides the application,
//! universe, and book group for a call, and `session` runs it: a tool in `routes` runs the
//! registry command the window runs, as this connection (`crate::caller`). This file keeps
//! the connection list and its Settings commands, and reads the grant file from before
//! `agent-grants.json`. The grants themselves are saved in `crate::agent`.

#[cfg(not(target_os = "android"))]
mod grants;
#[cfg(not(target_os = "android"))]
mod http;
mod routes;
#[cfg(not(target_os = "android"))]
mod session;
mod transport;

#[cfg(not(target_os = "android"))]
use grants::*;
#[cfg(not(target_os = "android"))]
use session::*;
use transport::*;

#[cfg(not(target_os = "android"))]
pub(crate) use session::refuse_app_private;

/// The window's path commands call this on every platform. Android keeps no
/// MCP host, so there is no path rule to apply there yet (out of scope).
#[cfg(target_os = "android")]
pub(crate) fn refuse_app_private(
    _dirs: &[std::path::PathBuf],
    _key: &str,
    _raw: &str,
) -> Result<(), String> {
    Ok(())
}

use aa_engine_macros::command;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
#[cfg(not(target_os = "android"))]
use std::fs::OpenOptions;
#[cfg(not(target_os = "android"))]
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::host::{Engine, State};
use aa_ipc::{resolve, AgentAreas, AgentLevel, GrantStore, Surface};
#[cfg(not(target_os = "android"))]
use aa_ipc::{widest, JobName, PatchKind, PatchOrigin, PatchOriginKind, PatchRecord, StructureOp};
#[cfg(not(target_os = "android"))]
use aa_mcp_server::{book_id_for_path, scope_allows, scope_error, tool_category};
use aa_mcp_server::{
    known_tool, level_from_policy, parse_tool_permission, permissions_from_grants,
    tool_permission_name, ToolPermissions, CATEGORY_ORDER,
};
#[cfg(not(target_os = "android"))]
use aa_mcp_server::{HostFactory, McpAudit, McpServer};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::InvokeError;
use crate::state::{AppState, RunKind};

const CONNECTIONS: &str = "mcp-connections.json";
const TOKEN_PREFIX: &str = "aamcp_";
const TOKEN_HEX: usize = 64;
const TOKEN_LINE_MAX: usize = 80;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConnection {
    pub id: String,
    pub label: String,
    pub universe_id: String,
    pub tools: BTreeMap<String, String>,
    pub created_at: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConnectionCreated {
    pub connection: McpConnection,
    pub token: String,
    pub snippet: String,
    /// `authorassist-mcp`, or the absolute path when that binary sits next to this app.
    pub command: String,
}

impl std::fmt::Debug for McpConnectionCreated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpConnectionCreated")
            .field("connection", &self.connection)
            .field("token", &"[redacted]")
            .field("snippet", &"[redacted]")
            .field("command", &self.command)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredConnection {
    id: String,
    label: String,
    #[serde(default)]
    universe_id: String,
    tools: BTreeMap<String, String>,
    token_hash: String,
    created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct Registry {
    connections: Vec<StoredConnection>,
}

/// `mcp-policy.json`, the MCP grants before `agent-grants.json`. `write`
/// stands for Propose or Act ([`level_from_policy`]).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OldPolicy {
    read_only: bool,
    categories: BTreeMap<String, String>,
    #[serde(default)]
    universes: BTreeMap<String, BTreeMap<String, String>>,
    /// Keyed `universeId/bookId`.
    #[serde(default)]
    books: BTreeMap<String, BTreeMap<String, String>>,
}

struct SessionTable {
    by_id: HashMap<String, Vec<tokio::task::AbortHandle>>,
    all: Vec<tokio::task::AbortHandle>,
}

struct Shared {
    open: Arc<Mutex<Option<universe::OpenUniverse>>>,
    write_mu: Arc<Mutex<()>>,
    run_kind: Arc<Mutex<RunKind>>,
    diag: Arc<crate::diag::Diag>,
    own_writes: crate::watch::OwnWrites,
    config_dir: PathBuf,
    app: Option<Engine>,
    sessions: Mutex<SessionTable>,
    revoked: Mutex<HashSet<String>>,
    perm_slots: Mutex<HashMap<String, Vec<Arc<Mutex<ToolPermissions>>>>>,
    audit_mu: Mutex<()>,
    #[cfg(not(target_os = "android"))]
    http_hub: Mutex<Option<Arc<http::Hub>>>,
}

pub struct Control {
    stop: tokio::sync::watch::Sender<bool>,
    thread: Option<std::thread::JoinHandle<()>>,
    shared: Arc<Shared>,
    /// `Some` while loopback HTTP is bound. `None` is the socket-only listener.
    http_port: Option<u16>,
}

impl Control {
    fn shutdown(&mut self) {
        let _ = self.stop.send(true);
        let handles: Vec<_> = {
            let Ok(mut sessions) = self.shared.sessions.lock() else {
                return;
            };
            sessions.by_id.clear();
            std::mem::take(&mut sessions.all)
        };
        for handle in handles {
            handle.abort();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        clear_endpoint_files(&self.shared.config_dir);
    }

    fn publish_tools(&self, id: &str, permissions: &ToolPermissions) {
        let Ok(slots) = self.shared.perm_slots.lock() else {
            return;
        };
        let Some(slots) = slots.get(id) else {
            return;
        };
        for slot in slots {
            if let Ok(mut guard) = slot.lock() {
                *guard = permissions.clone();
            }
        }
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Start or stop the listener to match `mcpServer`. The flag defaults off.
///
/// `mcpServerHttp` also binds `127.0.0.1` on the saved port. A failed HTTP bind
/// stops this start before the socket is bound, so the port conflict is visible.
pub fn apply(state: &AppState, config_dir: &Path, app: Option<&Engine>) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let _ = (state, config_dir, app);
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let flags = crate::flags::load(config_dir);
        let mut slot = state.mcp.lock().unwrap_or_else(|err| err.into_inner());
        if !flags.mcp_server {
            if let Some(mut control) = slot.take() {
                control.shutdown();
            }
            clear_endpoint_files(config_dir);
            return Ok(());
        }
        let http_port = if flags.mcp_server_http {
            match http::configured_port(flags.mcp_http_port) {
                Some(port) => Some(port),
                None => {
                    state.diag.warn(
                        "mcp",
                        "The loopback HTTP port must be from 1024 through 65535.",
                    );
                    None
                }
            }
        } else {
            None
        };
        if let Some(control) = slot.as_ref() {
            if control.http_port == http_port {
                return Ok(());
            }
        }
        if let Some(mut control) = slot.take() {
            control.shutdown();
        }
        match Control::start(state, config_dir, app, http_port) {
            Ok(control) => {
                *slot = Some(control);
                Ok(())
            }
            Err(err) => {
                state.diag.warn("mcp", &err);
                Err(err)
            }
        }
    }
}

pub fn stop(state: &AppState) {
    if let Ok(mut slot) = state.mcp.lock() {
        if let Some(mut control) = slot.take() {
            control.shutdown();
        }
    }
}

pub fn list_connections(config_dir: &Path) -> Result<Vec<McpConnection>, String> {
    let registry = load_registry(config_dir)?;
    Ok(registry
        .connections
        .into_iter()
        .map(public_connection)
        .collect())
}

pub fn create_connection(
    config_dir: &Path,
    label: &str,
    universe_id: &str,
    tools: BTreeMap<String, String>,
) -> Result<McpConnectionCreated, String> {
    let label = clean_label(label)?;
    let universe_id = clean_universe_id(universe_id)?;
    let tools = clean_tools(&tools)?;
    let id = new_id()?;
    let token = new_token()?;
    let stored = StoredConnection {
        id: id.clone(),
        label,
        universe_id,
        tools,
        token_hash: hash_token(&token),
        created_at: universe::now_rfc3339(),
    };
    save_secret(config_dir, &id, &token)?;
    let public = public_connection(stored.clone());
    if let Err(err) = insert_connection(config_dir, stored) {
        let _ = clear_secret(config_dir, &id);
        return Err(err);
    }
    let command = bridge_command();
    Ok(McpConnectionCreated {
        connection: public,
        command: command.clone(),
        snippet: client_snippet(&token, &command),
        token,
    })
}

pub fn update_connection(
    state: &AppState,
    config_dir: &Path,
    id: &str,
    label: Option<String>,
    tools: Option<BTreeMap<String, String>>,
) -> Result<McpConnection, String> {
    let id = clean_id(id)?;
    let label = label.as_deref().map(clean_label).transpose()?;
    let tools = tools.as_ref().map(clean_tools).transpose()?;
    let updated = {
        let _guard = registry_lock();
        let mut registry = load_registry_unlocked(config_dir)?;
        let conn = registry
            .connections
            .iter_mut()
            .find(|conn| conn.id == id)
            .ok_or_else(|| "connection was not found".to_string())?;
        if let Some(label) = label {
            conn.label = label;
        }
        if let Some(tools) = tools {
            conn.tools = tools;
        }
        let updated = conn.clone();
        write_registry_unlocked(config_dir, &registry)?;
        updated
    };
    if let Ok(slot) = state.mcp.lock() {
        if let Some(control) = slot.as_ref() {
            control.publish_tools(&updated.id, &to_permissions(config_dir, &updated.tools));
        }
    }
    Ok(public_connection(updated))
}

pub fn revoke_connection(state: &AppState, config_dir: &Path, id: &str) -> Result<(), String> {
    let id = clean_id(id)?.to_string();
    if let Ok(slot) = state.mcp.lock() {
        if let Some(control) = slot.as_ref() {
            #[cfg(not(target_os = "android"))]
            http::forget(&control.shared, &id);
            control
                .shared
                .revoked
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .insert(id.clone());
            let handles = control
                .shared
                .sessions
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .by_id
                .remove(&id)
                .unwrap_or_default();
            for handle in handles {
                handle.abort();
            }
        }
    }
    {
        let _guard = registry_lock();
        let mut registry = load_registry_unlocked(config_dir)?;
        let before = registry.connections.len();
        registry.connections.retain(|conn| conn.id != id);
        if registry.connections.len() == before {
            return Err("connection was not found".into());
        }
        write_registry_unlocked(config_dir, &registry)?;
    }
    clear_secret(config_dir, &id)?;
    Ok(())
}

/// The settings page shows the saved client JSON again. This does not mint a token.
pub fn reveal_connection(config_dir: &Path, id: &str) -> Result<McpConnectionCreated, String> {
    let id = clean_id(id)?;
    let stored = {
        let registry = load_registry(config_dir)?;
        registry
            .connections
            .into_iter()
            .find(|conn| conn.id == id)
            .ok_or_else(|| "connection was not found".to_string())?
    };
    let token = match load_secret(config_dir, &stored.id)? {
        Some(token) if !token.is_empty() => token,
        _ => {
            return Err(
                "This connection's token is missing. Revoke it and create a new one.".into(),
            );
        }
    };
    if !ct_eq(hash_token(&token).as_bytes(), stored.token_hash.as_bytes()) {
        return Err(
            "This connection's saved token does not match. Revoke it and create a new one.".into(),
        );
    }
    let command = bridge_command();
    Ok(McpConnectionCreated {
        connection: public_connection(stored),
        command: command.clone(),
        snippet: client_snippet(&token, &command),
        token,
    })
}

#[command]
pub fn mcp_connections_list(app: Engine) -> Result<Vec<McpConnection>, InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    list_connections(&dir).map_err(mcp_err)
}

#[command]
pub fn mcp_connection_create(
    app: Engine,
    label: String,
    universe_id: String,
    tools: BTreeMap<String, String>,
) -> Result<McpConnectionCreated, InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    create_connection(&dir, &label, &universe_id, tools).map_err(mcp_err)
}

#[command]
pub fn mcp_connection_reveal(app: Engine, id: String) -> Result<McpConnectionCreated, InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    reveal_connection(&dir, &id).map_err(mcp_err)
}

#[command]
pub fn mcp_connection_update(
    app: Engine,
    state: State<AppState>,
    id: String,
    label: Option<String>,
    tools: Option<BTreeMap<String, String>>,
) -> Result<McpConnection, InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    update_connection(&state, &dir, &id, label, tools).map_err(mcp_err)
}

#[command]
pub fn mcp_connection_revoke(
    app: Engine,
    state: State<AppState>,
    id: String,
) -> Result<(), InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    revoke_connection(&state, &dir, &id).map_err(mcp_err)
}

fn mcp_err(message: String) -> InvokeError {
    InvokeError {
        code: "mcp".into(),
        message,
    }
}

fn registry_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|err| err.into_inner())
}

fn load_registry(dir: &Path) -> Result<Registry, String> {
    let _guard = registry_lock();
    load_registry_unlocked(dir)
}

fn load_registry_unlocked(dir: &Path) -> Result<Registry, String> {
    let path = dir.join(CONNECTIONS);
    if !path.is_file() {
        return Ok(Registry::default());
    }
    let text = fs::read_to_string(&path).map_err(|err| err.to_string())?;
    serde_json::from_str(&text).map_err(|err| format!("mcp-connections.json: {err}"))
}

fn write_registry_unlocked(dir: &Path, registry: &Registry) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    let text = serde_json::to_string_pretty(registry).map_err(|err| err.to_string())? + "\n";
    let path = dir.join(CONNECTIONS);
    nw_format::atomic_write_private(&path, text.as_bytes()).map_err(|err| err.to_string())
}

fn insert_connection(dir: &Path, stored: StoredConnection) -> Result<(), String> {
    let _guard = registry_lock();
    let mut registry = load_registry_unlocked(dir)?;
    if registry.connections.iter().any(|conn| conn.id == stored.id) {
        return Err("connection id already exists".into());
    }
    registry.connections.push(stored);
    write_registry_unlocked(dir, &registry)
}

fn connection_by_id(shared: &Shared, id: &str) -> Option<StoredConnection> {
    let _guard = registry_lock();
    let registry = load_registry_unlocked(&shared.config_dir).ok()?;
    registry.connections.into_iter().find(|conn| conn.id == id)
}

fn authenticate(shared: &Shared, token: &str) -> Option<StoredConnection> {
    let hash = hash_token(token);
    let hash_bytes = hash.as_bytes();
    let _guard = registry_lock();
    let registry = load_registry_unlocked(&shared.config_dir).ok()?;
    let mut found = None;
    for conn in registry.connections {
        if ct_eq(hash_bytes, conn.token_hash.as_bytes()) {
            found = Some(conn);
        }
    }
    found
}

fn public_connection(conn: StoredConnection) -> McpConnection {
    McpConnection {
        id: conn.id,
        label: conn.label,
        universe_id: conn.universe_id,
        tools: conn.tools,
        created_at: conn.created_at,
    }
}

fn to_permissions(config_dir: &Path, _tools: &BTreeMap<String, String>) -> ToolPermissions {
    permissions_from_grants(&crate::grants_store::load(config_dir).grants.mcp)
}

/// An unknown group name (a file written by a newer build) is skipped instead
/// of refusing the whole file.
fn parse_group_map(groups: &BTreeMap<String, String>) -> Result<AgentAreas, String> {
    let mut out = BTreeMap::new();
    for (name, level) in groups {
        if !CATEGORY_ORDER.contains(&name.as_str()) {
            continue;
        }
        let Some(level) = level_from_policy(name, level).filter(|_| {
            // Act was a word for Planning only (SD12); other groups stopped at write.
            level != "act" || name == "Planning"
        }) else {
            return Err(format!("{name} must be off, read, or write"));
        };
        out.insert(name.clone(), level);
    }
    Ok(out)
}

fn valid_scope_id(id: &str, label: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 80
        || id.contains('/')
        || id.contains('\\')
        || id.contains("..")
        || id.chars().any(|ch| ch.is_control())
    {
        return Err(format!("{label} is not valid"));
    }
    Ok(())
}

/// Every override key names a universe, or a universe and a book.
pub fn valid_scopes<T>(
    universes: &BTreeMap<String, T>,
    books: &BTreeMap<String, T>,
) -> Result<(), String> {
    for id in universes.keys() {
        valid_scope_id(id, "universe id")?;
    }
    for key in books.keys() {
        let Some((universe_id, book_id)) = key.split_once('/') else {
            return Err("book key must be universeId/bookId".into());
        };
        valid_scope_id(universe_id, "universe id")?;
        valid_scope_id(book_id, "book id")?;
    }
    Ok(())
}

/// The grants in an MCP policy file from before `agent-grants.json`.
pub fn grants_from_old_file(text: &str) -> Result<GrantStore, String> {
    let old: OldPolicy = serde_json::from_str(text).map_err(|err| err.to_string())?;
    valid_scopes(&old.universes, &old.books)?;
    let scopes = |map: &BTreeMap<String, BTreeMap<String, String>>| {
        let mut out = BTreeMap::new();
        for (key, groups) in map {
            let areas = parse_group_map(groups)?;
            if !areas.is_empty() {
                out.insert(key.clone(), areas);
            }
        }
        Ok::<_, String>(out)
    };
    let mut grants = GrantStore {
        application: parse_group_map(&old.categories)?,
        universes: scopes(&old.universes)?,
        books: scopes(&old.books)?,
    };
    if old.read_only {
        grants.cap_application_at_read();
    }
    Ok(grants)
}

/// The MCP Planning level for one work.
pub fn planning_level(dir: &Path, universe_id: &str, book_id: Option<&str>) -> AgentLevel {
    let grants = crate::grants_store::load(dir).grants.mcp;
    resolve(
        &grants,
        Surface::Mcp,
        Some(universe_id),
        book_id,
        "Planning",
    )
}

/// Give every live session the tools the saved grants list.
pub fn republish(state: &AppState, dir: &Path) {
    let Ok(registry) = load_registry(dir) else {
        return;
    };
    let Ok(slot) = state.mcp.lock() else {
        return;
    };
    let Some(control) = slot.as_ref() else {
        return;
    };
    for conn in registry.connections {
        control.publish_tools(&conn.id, &to_permissions(dir, &conn.tools));
    }
}

fn clean_label(label: &str) -> Result<String, String> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 80 || label.chars().any(|ch| ch.is_control()) {
        return Err("connection label must be 1–80 characters".into());
    }
    Ok(label.to_string())
}

fn clean_universe_id(id: &str) -> Result<String, String> {
    let id = id.trim();
    if id.is_empty() {
        return Ok(String::new());
    }
    if id.len() > 80 || id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err("universe id is not valid".into());
    }
    Ok(id.to_string())
}

fn clean_id(id: &str) -> Result<&str, String> {
    if id.is_empty()
        || id.len() > 80
        || !id.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return Err("connection id is not valid".into());
    }
    Ok(id)
}

fn clean_tools(tools: &BTreeMap<String, String>) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for (name, level) in tools {
        if !known_tool(name) {
            return Err(format!("{name} is not an MCP tool"));
        }
        let Some(permission) = parse_tool_permission(level) else {
            return Err(format!("{name} permission must be none, read, or write"));
        };
        out.insert(name.clone(), tool_permission_name(permission).to_string());
    }
    Ok(out)
}

/// `n` random bytes as hex.
#[cfg(not(target_os = "android"))]
fn random_hex(n: usize) -> Result<String, String> {
    let mut bytes = vec![0u8; n];
    getrandom::fill(&mut bytes).map_err(|err| err.to_string())?;
    Ok(hex_encode(&bytes))
}

fn new_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|err| err.to_string())?;
    Ok(format!("mcp_{}", hex_encode(&bytes)))
}

fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; TOKEN_HEX / 2];
    getrandom::fill(&mut bytes).map_err(|err| err.to_string())?;
    Ok(format!("{TOKEN_PREFIX}{}", hex_encode(&bytes)))
}

fn hash_token(token: &str) -> String {
    hex_encode(Sha256::digest(token.as_bytes()).as_slice())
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

fn ct_eq(left: &[u8], right: &[u8]) -> bool {
    let len = left.len().max(right.len());
    let mut diff = left.len() ^ right.len();
    for index in 0..len {
        let x = left.get(index).copied().unwrap_or(0);
        let y = right.get(index).copied().unwrap_or(0);
        diff |= (x ^ y) as usize;
    }
    diff == 0
}

fn secret_path(dir: &Path, id: &str) -> PathBuf {
    dir.join("secrets").join(format!("mcp-conn-{id}"))
}

fn save_secret(dir: &Path, id: &str, token: &str) -> Result<(), String> {
    aa_secrets::save(&format!("mcp-conn-{id}"), token, &secret_path(dir, id))
        .map_err(|err| err.to_string())
}

fn load_secret(dir: &Path, id: &str) -> Result<Option<String>, String> {
    aa_secrets::load(&format!("mcp-conn-{id}"), &secret_path(dir, id))
        .map_err(|err| err.to_string())
}

fn clear_secret(dir: &Path, id: &str) -> Result<(), String> {
    aa_secrets::clear(&format!("mcp-conn-{id}"), &secret_path(dir, id))
        .map_err(|err| err.to_string())
}

fn bridge_command() -> String {
    const NAME: &str = if cfg!(windows) {
        "authorassist-mcp.exe"
    } else {
        "authorassist-mcp"
    };
    let Ok(exe) = std::env::current_exe() else {
        return "authorassist-mcp".to_string();
    };
    let Some(dir) = exe.parent() else {
        return "authorassist-mcp".to_string();
    };
    let sibling = dir.join(NAME);
    if sibling.is_file() {
        sibling.display().to_string()
    } else {
        "authorassist-mcp".to_string()
    }
}

fn client_snippet(token: &str, command: &str) -> String {
    let body = serde_json::json!({
        "mcpServers": {
            "authorassist": {
                "command": command,
                "args": [],
                "env": { "AUTHORASSIST_MCP_TOKEN": token }
            }
        }
    });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&body).unwrap_or_else(|_| "{}".to_string())
    )
}

#[cfg(all(test, unix, not(target_os = "android")))]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use aa_ipc::FeatureFlags;
    use aa_mcp_server::{CATEGORY_ORDER, READ_TOOLS};
    use rmcp::model::{CallToolRequestParams, ClientConfig};
    use rmcp::{ClientHandler, ServiceExt};
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;
    use crate::state::AppState;

    #[derive(Clone, Default)]
    struct Client;

    impl ClientHandler for Client {
        fn get_info(&self) -> ClientConfig {
            ClientConfig::default()
        }
    }

    struct Harness {
        parent: PathBuf,
        config: PathBuf,
        state: AppState,
        open_id: String,
    }

    impl Harness {
        fn new() -> Self {
            let n = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let parent =
                std::env::temp_dir().join(format!("aa-mcp-host-{}-{n}", std::process::id()));
            let config = parent.join("config");
            fs::create_dir_all(&config).unwrap();
            let open = universe::create(&parent, "MCP Host").unwrap();
            let state = AppState::default();
            let open_id = open.universe.id.clone();
            *state.open.lock().unwrap() = Some(open);
            let flags = FeatureFlags {
                mcp_server: true,
                ..FeatureFlags::default()
            };
            crate::flags::save(&config, &flags).unwrap();
            apply(&state, &config, None).unwrap();
            Self {
                parent,
                config,
                state,
                open_id,
            }
        }

        fn socket(&self) -> PathBuf {
            self.config.join("mcp.sock")
        }

        fn enable_http(&self, port: u16) {
            let mut flags = crate::flags::load(&self.config);
            flags.mcp_server = true;
            flags.mcp_server_http = true;
            flags.mcp_http_port = port;
            crate::flags::save(&self.config, &flags).unwrap();
            apply(&self.state, &self.config, None).unwrap();
        }
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            stop(&self.state);
            if let Ok(mut guard) = self.state.open.lock() {
                if let Some(open) = guard.take() {
                    let _ = universe::close(&open);
                }
            }
            let _ = fs::remove_dir_all(&self.parent);
        }
    }

    fn read_tools() -> BTreeMap<String, String> {
        READ_TOOLS
            .iter()
            .map(|name| ((*name).to_string(), "read".to_string()))
            .collect()
    }

    fn write_tools() -> BTreeMap<String, String> {
        let mut tools = read_tools();
        for name in [
            "propose_compendium_patch",
            "report_findings",
            "propose_manuscript_patch",
            "accept_proposal",
            "reject_proposal",
        ] {
            tools.insert(name.to_string(), "write".to_string());
        }
        tools
    }

    async fn connect(
        sock: &Path,
        token: &str,
    ) -> rmcp::service::RunningService<rmcp::RoleClient, Client> {
        let mut stream = tokio::net::UnixStream::connect(sock).await.unwrap();
        stream
            .write_all(format!("{token}\n").as_bytes())
            .await
            .unwrap();
        stream.flush().await.unwrap();
        Client.serve(stream).await.unwrap()
    }

    async fn call(
        client: &rmcp::service::RunningService<rmcp::RoleClient, Client>,
        name: &str,
        args: serde_json::Value,
    ) -> rmcp::model::CallToolResult {
        let params = match args.as_object() {
            Some(obj) => CallToolRequestParams::new(name.to_string()).with_arguments(obj.clone()),
            None => CallToolRequestParams::new(name.to_string()),
        };
        client.call_tool(params).await.unwrap()
    }

    fn tool_text(result: &rmcp::model::CallToolResult) -> String {
        result
            .content
            .iter()
            .filter_map(|block| block.as_text().map(|text| text.text.clone()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn flag_off_binds_nothing_and_on_is_mode_0600() {
        use std::os::unix::fs::PermissionsExt;
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-mcp-flag-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let state = AppState::default();
        apply(&state, &dir, None).unwrap();
        assert!(!dir.join("mcp.sock").exists());
        let mut flags = FeatureFlags {
            mcp_server: true,
            ..FeatureFlags::default()
        };
        crate::flags::save(&dir, &flags).unwrap();
        apply(&state, &dir, None).unwrap();
        let sock = dir.join("mcp.sock");
        assert!(sock.exists());
        let mode = fs::metadata(&sock).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        flags.mcp_server = false;
        crate::flags::save(&dir, &flags).unwrap();
        apply(&state, &dir, None).unwrap();
        assert!(!sock.exists());
        stop(&state);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn socket_bind_leaves_no_temp_dir() {
        use std::os::unix::fs::PermissionsExt;
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-mcp-bind-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let state = AppState::default();
        let flags = FeatureFlags {
            mcp_server: true,
            ..FeatureFlags::default()
        };
        crate::flags::save(&dir, &flags).unwrap();
        apply(&state, &dir, None).unwrap();
        let sock = dir.join("mcp.sock");
        let mode = fs::metadata(&sock).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        let endpoint = fs::read_to_string(dir.join("mcp-endpoint.txt")).unwrap();
        assert_eq!(endpoint.trim(), sock.display().to_string());
        stop(&state);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn registry_rejects_unknown_tools_and_omits_the_token() {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-mcp-reg-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut bad = BTreeMap::new();
        bad.insert("bash".into(), "write".into());
        let err = create_connection(&dir, "Cursor", "uni_1", bad).unwrap_err();
        assert!(err.contains("bash"), "{err}");
        assert!(!dir.join(CONNECTIONS).exists());
        let created = create_connection(&dir, "Cursor", "uni_1", read_tools()).unwrap();
        let text = fs::read_to_string(dir.join(CONNECTIONS)).unwrap();
        assert!(!text.contains(&created.token), "{text}");
        assert!(text.contains("tokenHash"));
        assert!(created.token.starts_with(TOKEN_PREFIX));
        assert_eq!(created.token.len(), TOKEN_PREFIX.len() + TOKEN_HEX);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reveal_returns_the_saved_token_without_rewriting_it() {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-mcp-reveal-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let created = create_connection(&dir, "Cursor", "uni_1", read_tools()).unwrap();
        let id = created.connection.id.clone();
        let shown = reveal_connection(&dir, &id).unwrap();
        assert_eq!(shown.token, created.token);
        assert_eq!(shown.connection.label, "Cursor");
        assert!(shown.snippet.contains("AUTHORASSIST_MCP_TOKEN"));
        assert!(shown.snippet.contains(&created.token));
        let text = fs::read_to_string(dir.join(CONNECTIONS)).unwrap();
        assert!(!text.contains(&created.token), "{text}");

        let missing = reveal_connection(&dir, "mcp_missing").unwrap_err();
        assert!(missing.contains("not found"), "{missing}");
        let invalid = reveal_connection(&dir, "../secret").unwrap_err();
        assert!(invalid.contains("not valid"), "{invalid}");

        let other = format!("{TOKEN_PREFIX}{}", "ab".repeat(TOKEN_HEX / 2));
        save_secret(&dir, &id, &other).unwrap();
        let mismatched = reveal_connection(&dir, &id).unwrap_err();
        assert!(mismatched.contains("does not match"), "{mismatched}");

        clear_secret(&dir, &id).unwrap();
        let gone = reveal_connection(&dir, &id).unwrap_err();
        assert!(gone.contains("missing"), "{gone}");
        assert!(dir.join(CONNECTIONS).is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuse_private_path_blocks_config_dir() {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("aa-mcp-private-{}-{n}", std::process::id()));
        let config = root.join("config");
        let sibling = root.join("exports");
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        let dirs = vec![fs::canonicalize(&config).unwrap()];
        assert!(path_inside(&dirs, &config.join("mcp-policy.json")));
        assert!(path_inside(&dirs, &config.join("new/sub/out.epub")));
        assert!(path_inside(&dirs, &sibling.join("../config/x")));
        // `..` after a folder that does not exist yet still lands in config.
        assert!(path_inside(&dirs, &sibling.join("new/../../config/x")));
        assert!(!path_inside(&dirs, &sibling.join("book.epub")));
        // A symlink before a missing folder and `..` still resolves to config.
        std::os::unix::fs::symlink(&sibling, root.join("link")).unwrap();
        assert!(path_inside(&dirs, &root.join("link/nope/../../config/x")));
        assert!(!path_inside(&dirs, &root.join("link/nope/../out.epub")));
        assert!(!path_inside(&dirs, &root.join("config-other/x")));
        // A dangling link lands where its target would be created.
        std::os::unix::fs::symlink(config.join("new-file"), sibling.join("pwn.md")).unwrap();
        assert!(path_inside(&dirs, &sibling.join("pwn.md")));
        // A link planted in an export folder is found before the write.
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        assert!(check_dest_links(&dirs, &out).is_ok());
        // An existing file destination is fine; rename replaces it.
        fs::write(sibling.join("wake.md"), "old").unwrap();
        assert!(check_dest_links(&dirs, &sibling.join("wake.md")).is_ok());
        std::os::unix::fs::symlink(config.join("mcp-policy.json"), out.join("book-1.epub"))
            .unwrap();
        assert!(check_dest_links(&dirs, &out)
            .unwrap_err()
            .contains("book-1.epub"));
        // A folder that cannot be listed fails closed.
        use std::os::unix::fs::PermissionsExt;
        let blind = root.join("blind");
        fs::create_dir_all(&blind).unwrap();
        fs::set_permissions(&blind, fs::Permissions::from_mode(0o111)).unwrap();
        if fs::read_dir(&blind).is_err() {
            assert!(check_dest_links(&dirs, &blind).is_err());
        }
        fs::set_permissions(&blind, fs::Permissions::from_mode(0o755)).unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    const GRANTS: &str = "agent-grants.json";
    const OLD_POLICY: &str = "mcp-policy.json";

    fn policy_dir(tag: &str) -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-mcp-{tag}-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn corrupt_policy_file_fails_closed() {
        let dir = policy_dir("corrupt");
        fs::write(dir.join(OLD_POLICY), "not json").unwrap();
        let listed = to_permissions(&dir, &BTreeMap::new());
        assert!(!listed.listed("read"));
        assert!(!listed.listed("list_books"));
        assert_eq!(planning_level(&dir, "u1", None), aa_ipc::AgentLevel::Off);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_area_is_ignored_on_load() {
        let dir = policy_dir("future");
        fs::write(
            dir.join(OLD_POLICY),
            r#"{"readOnly":false,"categories":{"Editing":"off","FutureArea":"write"}}"#,
        )
        .unwrap();
        assert!(crate::grants_store::load(&dir)
            .problem(Surface::Mcp)
            .is_none());
        assert!(!to_permissions(&dir, &BTreeMap::new()).listed("read"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_policy_file_is_read() {
        let dir = policy_dir("missing");
        assert_eq!(planning_level(&dir, "u1", None), aa_ipc::AgentLevel::Read);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Every MCP area at `level`, or at the nearest level below it that the
    /// area offers.
    fn every_area(level: AgentLevel) -> AgentAreas {
        CATEGORY_ORDER
            .iter()
            .map(|area| {
                let level = aa_ipc::lowered_to_offered(Surface::Mcp, area, level);
                ((*area).to_string(), level)
            })
            .collect()
    }

    /// What `agent_grants_set` does for MCP.
    fn set_areas(state: &AppState, dir: &Path, application: AgentAreas) {
        let store = GrantStore {
            application,
            ..GrantStore::default()
        };
        crate::agent::save(dir, Surface::Mcp, &store).unwrap();
        republish(state, dir);
    }

    /// Every write tool, with Planning and Compendium still at Propose.
    fn allow_writes(state: &AppState, dir: &Path) {
        let mut areas = every_area(AgentLevel::Act);
        for area in ["Planning", "Compendium"] {
            areas.insert(area.into(), AgentLevel::Propose);
        }
        set_areas(state, dir, areas);
    }

    #[test]
    fn a_lower_level_hides_the_tools_above_it() {
        let dir = policy_dir("levels");
        let state = AppState::default();
        let listed = || to_permissions(&dir, &BTreeMap::new());
        let open = listed();
        assert!(!open.listed("accept_proposal"));
        assert!(open.listed("list_books"));
        assert!(open.listed("diag_snapshot"));

        set_areas(&state, &dir, every_area(AgentLevel::Read));
        assert!(listed().listed("list_books"));
        assert!(!listed().listed("accept_proposal"));

        // Editing and Jobs hold tools that queue and tools that act at once.
        for (level, queues, acts) in [
            (AgentLevel::Read, false, false),
            (AgentLevel::Propose, true, false),
            (AgentLevel::Act, true, true),
        ] {
            set_areas(&state, &dir, every_area(level));
            for tool in ["propose_manuscript_patch", "report_findings"] {
                assert_eq!(listed().listed(tool), queues, "{tool} {level:?}");
            }
            for tool in ["spell_add_word", "job_start"] {
                assert_eq!(listed().listed(tool), acts, "{tool} {level:?}");
            }
        }

        let mut areas = every_area(AgentLevel::Act);
        areas.insert("Inbox".into(), AgentLevel::Off);
        areas.insert("Editing".into(), AgentLevel::Read);
        set_areas(&state, &dir, areas);
        let mixed = listed();
        assert!(!mixed.listed("accept_proposal"));
        assert!(mixed
            .denial("accept_proposal")
            .unwrap()
            .contains("not permitted"));
        assert!(!mixed.listed("propose_manuscript_patch"));
        assert!(mixed.listed("read"));
        assert!(mixed.listed("propose_compendium_patch"));

        fs::write(dir.join(GRANTS), "{").unwrap();
        // A broken file fails closed (#482): nothing is listed.
        assert!(!listed().listed("read"));
        assert!(!listed().listed("accept_proposal"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// `act_apply` decides by the record and the level it finds, whatever the
    /// caller queued.
    #[test]
    fn act_applies_only_this_connections_own_record_in_an_area_at_act() {
        use aa_mcp_server::HostFactory;
        let harness = Harness::new();
        set_areas(&harness.state, &harness.config, every_area(AgentLevel::Act));
        let connection = |label: &str| {
            create_connection(&harness.config, label, "", write_tools())
                .unwrap()
                .connection
                .id
        };
        let (own, other) = (connection("Mine"), connection("Other"));
        let shared = {
            let slot = harness.state.mcp.lock().unwrap();
            Arc::clone(&slot.as_ref().unwrap().shared)
        };
        let host = session::host_for(&shared, &own);
        let queue = |by: Option<&str>, patch: serde_json::Value| {
            let mut record = json!({
                "schemaVersion": 1, "id": "", "createdAt": "", "status": "pending",
                "job": if by.is_some() { "mcp" } else { "extract" },
                "kind": "compendium", "files": []
            });
            if let Some(id) = by {
                record["origin"] =
                    json!({"kind": "mcp", "connectionId": id, "connectionLabel": "Outside"});
            }
            for (key, value) in patch.as_object().unwrap() {
                record[key] = value.clone();
            }
            let record: PatchRecord = serde_json::from_value(record).unwrap();
            let guard = harness.state.open.lock().unwrap();
            universe::enqueue_patch(guard.as_ref().unwrap(), record)
                .unwrap()
                .id
        };
        let page = |slug: &str| {
            json!({"files": [{
                "path": format!("compendium/lore/{slug}.nwd"),
                "baseHash": "", "proposedText": "# Salt\n", "newFile": true, "deleteFile": false
            }]})
        };
        let scene = {
            let mut guard = harness.state.open.lock().unwrap();
            let open = guard.as_mut().unwrap();
            let book = universe::create_book(open, "Wake", "wake").unwrap();
            universe::list_docs(open, &book.id).unwrap()[0].rel.clone()
        };
        let image = json!({"kind": "structure", "structure": {
            "op": "compendiumSetImage", "id": "salt", "source": "/tmp/salt.png"
        }});
        let prose = json!({"kind": "manuscript", "files": [{
            "path": scene, "baseHash": "", "proposedText": "### Scene\n\nNot mine.\n",
            "newFile": false, "deleteFile": false
        }]});
        for (id, why) in [
            (queue(Some(&other), page("a")), "own record"),
            (queue(None, page("b")), "own record"),
            (queue(Some(&own), image), "always waits"),
            (queue(Some(&own), prose), "always waits"),
        ] {
            let err = host.act_apply(&id).unwrap_err();
            assert!(err.contains(why), "{err}");
            let guard = harness.state.open.lock().unwrap();
            let kept = universe::preview_patch(guard.as_ref().unwrap(), &id).unwrap();
            assert_eq!(kept.record.status, aa_ipc::PatchStatus::Pending);
        }

        let mine = queue(Some(&own), page("c"));
        allow_writes(&harness.state, &harness.config);
        let err = host.act_apply(&mine).unwrap_err();
        assert!(err.contains("Compendium is not at act"), "{err}");
        set_areas(&harness.state, &harness.config, every_area(AgentLevel::Act));
        host.act_apply(&mine).unwrap();
        let guard = harness.state.open.lock().unwrap();
        let open = guard.as_ref().unwrap();
        assert!(open.root().join("compendium/lore/c.nwd").is_file());
        assert!(!open.root().join("compendium/lore/a.nwd").exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_live_session_sees_a_saved_level() {
        let harness = Harness::new();
        allow_writes(&harness.state, &harness.config);
        let created =
            create_connection(&harness.config, "Cursor", &harness.open_id, write_tools()).unwrap();
        let client = connect(&harness.socket(), &created.token).await;
        let listed = client.list_all_tools().await.unwrap();
        assert!(listed.iter().any(|tool| tool.name == "accept_proposal"));

        set_areas(
            &harness.state,
            &harness.config,
            every_area(AgentLevel::Read),
        );
        let capped = client.list_all_tools().await.unwrap();
        assert!(capped.iter().any(|tool| tool.name == "list_books"));
        assert!(!capped.iter().any(|tool| tool.name == "accept_proposal"));
        let denied = call(&client, "accept_proposal", json!({ "id": "nope" })).await;
        assert_eq!(denied.is_error, Some(true));
        assert!(
            tool_text(&denied).contains("set to read"),
            "{}",
            tool_text(&denied)
        );

        allow_writes(&harness.state, &harness.config);
        let restored = client.list_all_tools().await.unwrap();
        assert!(restored.iter().any(|tool| tool.name == "accept_proposal"));
        client.cancel().await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn socket_auth_universe_sync_and_redaction() {
        let harness = Harness::new();
        let created =
            create_connection(&harness.config, "Cursor", &harness.open_id, read_tools()).unwrap();
        let sock = harness.socket();
        assert!(sock.exists());

        let mut bad = tokio::net::UnixStream::connect(&sock).await.unwrap();
        bad.write_all(b"aamcp_deadbeef\n").await.unwrap();
        bad.flush().await.unwrap();
        let mut buf = [0u8; 64];
        let n = tokio::time::timeout(Duration::from_secs(2), bad.read(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(n, 0, "wrong token must close with no JSON");

        {
            let mut open = harness.state.open.lock().unwrap();
            universe::create_book(open.as_mut().unwrap(), "Wake Ledger", "wake-ledger").unwrap();
        }
        let client = connect(&sock, &created.token).await;
        let listed = client.list_all_tools().await.unwrap();
        assert!(listed.iter().any(|tool| tool.name == "list_books"));
        let books = call(&client, "list_books", json!({})).await;
        assert_ne!(books.is_error, Some(true), "{}", tool_text(&books));
        assert!(
            tool_text(&books).contains("Wake Ledger"),
            "{}",
            tool_text(&books)
        );
        let counters = call(&client, "diag_snapshot", json!({})).await;
        assert_ne!(counters.is_error, Some(true), "{}", tool_text(&counters));
        let body = tool_text(&counters);
        assert!(body.contains("mcpCalls"), "{body}");
        assert!(!body.contains("lines"), "{body}");
        assert!(!body.contains(&created.token), "{body}");

        let mu = Arc::clone(&harness.state.run_mu);
        let (held_tx, held_rx) = std::sync::mpsc::sync_channel(1);
        let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let _guard = mu.lock().unwrap();
            held_tx.send(()).unwrap();
            release_rx.recv().unwrap();
        });
        held_rx.recv().unwrap();
        let during = tokio::time::timeout(
            Duration::from_secs(3),
            call(&client, "list_books", json!({})),
        )
        .await
        .expect("list_books must not wait on run_mu");
        assert_ne!(during.is_error, Some(true), "{}", tool_text(&during));
        assert!(harness.state.run_mu.try_lock().is_err());
        release_tx.send(()).unwrap();

        *harness.state.run_kind.lock().unwrap() = RunKind::Sync;
        let synced = call(&client, "list_books", json!({})).await;
        assert_eq!(synced.is_error, Some(true));
        assert!(
            tool_text(&synced).contains("Sync is running"),
            "{}",
            tool_text(&synced)
        );
        *harness.state.run_kind.lock().unwrap() = RunKind::Idle;

        let other = create_connection(&harness.config, "Other", "uni_other", read_tools()).unwrap();
        let mismatched = connect(&sock, &other.token).await;
        let missed = call(&mismatched, "list_books", json!({})).await;
        assert_ne!(missed.is_error, Some(true), "{}", tool_text(&missed));
        assert!(
            tool_text(&missed).contains("Wake Ledger"),
            "{}",
            tool_text(&missed)
        );

        let bait = format!("compendium/{}", created.token);
        let _ = call(&client, "read", json!({ "path": bait })).await;
        let log = fs::read_to_string(harness.config.join("logs/mcp-server.jsonl")).unwrap();
        assert!(!log.contains(&created.token), "{log}");
        assert!(!log.contains(&other.token), "{log}");
        for line in harness.state.diag.snapshot().lines {
            assert!(!line.contains(&created.token), "{line}");
        }

        client.cancel().await.unwrap();
        mismatched.cancel().await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn live_update_lists_read_tools_without_reconnect() {
        let harness = Harness::new();
        let mut areas = every_area(AgentLevel::Read);
        areas.insert("Library".into(), AgentLevel::Off);
        set_areas(&harness.state, &harness.config, areas.clone());
        let created =
            create_connection(&harness.config, "Cursor", &harness.open_id, BTreeMap::new())
                .unwrap();
        let client = connect(&harness.socket(), &created.token).await;
        let hidden = client.list_all_tools().await.unwrap();
        assert!(hidden.iter().all(|tool| tool.name != "list_books"));
        let denied = call(&client, "list_books", json!({})).await;
        assert_eq!(denied.is_error, Some(true));
        assert!(
            tool_text(&denied).contains("not permitted"),
            "{}",
            tool_text(&denied)
        );

        areas.insert("Library".into(), AgentLevel::Read);
        set_areas(&harness.state, &harness.config, areas);
        let listed = client.list_all_tools().await.unwrap();
        assert!(listed.iter().any(|tool| tool.name == "list_books"));
        let books = call(&client, "list_books", json!({})).await;
        assert_ne!(books.is_error, Some(true), "{}", tool_text(&books));
        client.cancel().await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn revoked_token_closes_the_session() {
        let harness = Harness::new();
        let created =
            create_connection(&harness.config, "Cursor", &harness.open_id, read_tools()).unwrap();
        let client = connect(&harness.socket(), &created.token).await;
        let _ = call(&client, "list_books", json!({})).await;
        revoke_connection(&harness.state, &harness.config, &created.connection.id).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        let timed = tokio::time::timeout(
            Duration::from_secs(3),
            client.call_tool(CallToolRequestParams::new("list_books")),
        )
        .await;
        assert!(
            timed.is_err() || timed.unwrap().is_err(),
            "revoked session must close"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn enqueue_holds_write_mu_and_leaves_run_mu_free() {
        let harness = Harness::new();
        allow_writes(&harness.state, &harness.config);
        let json_rel = {
            let mut open = harness.state.open.lock().unwrap();
            let created_entry =
                universe::create_compendium(open.as_mut().unwrap(), "character", "Mara").unwrap();
            Path::new(&created_entry.entry.nwd)
                .with_extension("json")
                .to_string_lossy()
                .replace('\\', "/")
        };
        let created =
            create_connection(&harness.config, "Cursor", &harness.open_id, write_tools()).unwrap();
        let client = connect(&harness.socket(), &created.token).await;
        let args = json!({
            "summary": "rename",
            "files": [{ "path": json_rel, "set": { "name": "Wake Noted" } }]
        });

        let mu = Arc::clone(&harness.state.write_mu);
        let (held_tx, held_rx) = std::sync::mpsc::sync_channel(1);
        let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let _guard = mu.lock().unwrap();
            held_tx.send(()).unwrap();
            release_rx.recv().unwrap();
        });
        held_rx.recv().unwrap();
        let client_call = {
            let params = CallToolRequestParams::new("propose_compendium_patch")
                .with_arguments(args.as_object().unwrap().clone());
            tokio::spawn(async move { client.call_tool(params).await })
        };
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(
            harness.state.run_mu.try_lock().is_ok(),
            "an MCP enqueue must not take run_mu"
        );
        assert!(!client_call.is_finished(), "enqueue must wait on write_mu");
        release_tx.send(()).unwrap();
        let result = tokio::time::timeout(Duration::from_secs(5), client_call)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let text = tool_text(&result);
        assert!(text.starts_with("Enqueued "), "{text}");
        assert_ne!(result.is_error, Some(true), "{text}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn accept_changes_the_file_and_reject_does_not() {
        let harness = Harness::new();
        allow_writes(&harness.state, &harness.config);
        let json_rel = {
            let mut open = harness.state.open.lock().unwrap();
            let created_entry =
                universe::create_compendium(open.as_mut().unwrap(), "character", "Mara").unwrap();
            Path::new(&created_entry.entry.nwd)
                .with_extension("json")
                .to_string_lossy()
                .replace('\\', "/")
        };
        let root = harness
            .state
            .open
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .root()
            .to_path_buf();
        let created =
            create_connection(&harness.config, "Cursor", &harness.open_id, write_tools()).unwrap();
        let client = connect(&harness.socket(), &created.token).await;
        let propose = |name: &str| {
            json!({
                "summary": "rename",
                "files": [{ "path": json_rel, "set": { "name": name } }]
            })
        };
        let queued = call(&client, "propose_compendium_patch", propose("Wake Noted")).await;
        let text = tool_text(&queued);
        let id = text.strip_prefix("Enqueued ").unwrap().trim().to_string();
        let accepted = call(&client, "accept_proposal", json!({ "id": id })).await;
        assert!(
            tool_text(&accepted).starts_with("Accepted "),
            "{}",
            tool_text(&accepted)
        );
        let live = fs::read(root.join(&json_rel)).unwrap();
        assert!(std::str::from_utf8(&live).unwrap().contains("Wake Noted"));
        let queued = call(&client, "propose_compendium_patch", propose("Other Name")).await;
        let id = tool_text(&queued)
            .strip_prefix("Enqueued ")
            .unwrap()
            .trim()
            .to_string();
        let rejected = call(&client, "reject_proposal", json!({ "id": id })).await;
        assert!(
            tool_text(&rejected).starts_with("Rejected "),
            "{}",
            tool_text(&rejected)
        );
        let after = fs::read(root.join(&json_rel)).unwrap();
        assert_eq!(after, live);
        client.cancel().await.unwrap();
    }

    async fn http_exchange(
        port: u16,
        host: Option<&str>,
        origin: Option<&str>,
        bearer: Option<&str>,
    ) -> (u16, String) {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let mut head = String::from("POST /mcp HTTP/1.1\r\n");
        if let Some(host) = host {
            head.push_str(&format!("Host: {host}\r\n"));
        }
        if let Some(origin) = origin {
            head.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(bearer) = bearer {
            head.push_str(&format!("Authorization: Bearer {bearer}\r\n"));
        }
        head.push_str(
            "Content-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
        );
        stream.write_all(head.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(3), stream.read_to_end(&mut buf)).await;
        let text = String::from_utf8_lossy(&buf).into_owned();
        let status = text
            .split_whitespace()
            .nth(1)
            .unwrap_or("0")
            .parse()
            .unwrap_or(0);
        (status, text)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn http_gate_and_read_surface() {
        use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
        use rmcp::transport::StreamableHttpClientTransport;

        let harness = Harness::new();
        let probe = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        harness.enable_http(port);
        assert!(harness.socket().exists());

        let created =
            create_connection(&harness.config, "Cursor", &harness.open_id, read_tools()).unwrap();
        let host = format!("127.0.0.1:{port}");

        let (status, body) = http_exchange(port, Some(&host), None, None).await;
        assert_eq!(status, 401, "{body}");
        assert!(body.contains("Bearer token required"), "{body}");
        assert!(
            body.to_ascii_lowercase()
                .contains("www-authenticate: bearer"),
            "{body}"
        );

        let (status, body) = http_exchange(port, Some(&host), None, Some("not-a-token")).await;
        assert_eq!(status, 401, "{body}");
        assert!(!body.contains("not-a-token"), "{body}");

        let (status, body) = http_exchange(port, None, None, Some(&created.token)).await;
        assert_eq!(status, 400, "{body}");
        assert!(!body.contains(&created.token), "{body}");

        let (status, body) =
            http_exchange(port, Some("evil.example"), None, Some(&created.token)).await;
        assert_eq!(status, 403, "{body}");
        assert!(!body.contains(&created.token), "{body}");

        let (status, body) =
            http_exchange(port, Some("127.0.0.1:1"), None, Some(&created.token)).await;
        assert_eq!(status, 403, "{body}");

        let (status, body) = http_exchange(
            port,
            Some(&host),
            Some("http://evil.example"),
            Some(&created.token),
        )
        .await;
        assert_eq!(status, 403, "{body}");
        assert!(body.contains("Origin is not allowed"), "{body}");
        assert!(!body.contains(&created.token), "{body}");

        {
            let mut open = harness.state.open.lock().unwrap();
            universe::create_book(open.as_mut().unwrap(), "Wake Ledger", "wake-ledger").unwrap();
        }
        let transport = StreamableHttpClientTransport::from_config(
            StreamableHttpClientTransportConfig::with_uri(format!("http://127.0.0.1:{port}/mcp"))
                .auth_header(created.token.clone()),
        );
        let client = Client.serve(transport).await.unwrap();
        let listed = client.list_all_tools().await.unwrap();
        assert!(listed.iter().any(|tool| tool.name == "list_books"));
        assert!(!listed
            .iter()
            .any(|tool| tool.name == "propose_manuscript_patch"));
        let books = call(&client, "list_books", json!({})).await;
        assert_ne!(books.is_error, Some(true), "{}", tool_text(&books));
        assert!(
            tool_text(&books).contains("Wake Ledger"),
            "{}",
            tool_text(&books)
        );
        client.cancel().await.unwrap();
    }
}
