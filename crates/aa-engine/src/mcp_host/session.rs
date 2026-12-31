//! One MCP connection's host. Every transport builds the same [`SessionHost`]; each call
//! passes the grant check in [`super::grants`], then runs an engine command through the
//! registry ([`super::routes`]) or a jailed read.

use super::*;
use serde_json::{json, Value};

#[cfg(not(target_os = "android"))]
pub(super) fn build_server(shared: &Arc<Shared>, conn: &StoredConnection) -> McpServer {
    let origin = PatchOrigin {
        kind: PatchOriginKind::Mcp,
        connection_id: conn.id.clone(),
        connection_label: conn.label.clone(),
        client_name: None,
        client_version: None,
    };
    let audit_shared = Arc::clone(shared);
    let audit_id = conn.id.clone();
    McpServer::new(SessionHost {
        shared: Arc::clone(shared),
        connection_id: conn.id.clone(),
        connection_label: conn.label.clone(),
    })
    .with_permissions(to_permissions(&shared.config_dir, &conn.tools))
    .with_origin(origin)
    .with_audit(Arc::new(move |event| {
        write_audit(&audit_shared, &audit_id, &event);
    }))
}

#[cfg(not(target_os = "android"))]
pub(super) struct PermRegistration {
    shared: Arc<Shared>,
    id: String,
    slot: Arc<Mutex<ToolPermissions>>,
}

#[cfg(not(target_os = "android"))]
impl PermRegistration {
    pub(super) fn new(shared: &Arc<Shared>, id: &str, slot: Arc<Mutex<ToolPermissions>>) -> Self {
        if let Ok(mut slots) = shared.perm_slots.lock() {
            slots
                .entry(id.to_string())
                .or_default()
                .push(Arc::clone(&slot));
        }
        Self {
            shared: Arc::clone(shared),
            id: id.to_string(),
            slot,
        }
    }
}

#[cfg(not(target_os = "android"))]
impl Drop for PermRegistration {
    fn drop(&mut self) {
        let Ok(mut slots) = self.shared.perm_slots.lock() else {
            return;
        };
        let Some(list) = slots.get_mut(&self.id) else {
            return;
        };
        list.retain(|slot| !Arc::ptr_eq(slot, &self.slot));
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn write_audit(shared: &Shared, connection: &str, event: &McpAudit) {
    let line = serde_json::json!({
        "ts": universe::now_rfc3339(),
        "connection": connection,
        "tool": event.tool,
        "paths": event.paths,
        "patchId": event.patch_id,
        "bytes": event.bytes,
        "status": if event.ok { "ok" } else { "error" },
    })
    .to_string();
    let line = shared.diag.redact(&line);
    shared.diag.mcp_call();
    if !event.ok {
        shared.diag.mcp_error();
    }
    let Ok(_lock) = shared.audit_mu.lock() else {
        return;
    };
    let dir = shared.config_dir.join("logs");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("mcp-server.jsonl");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

#[cfg(not(target_os = "android"))]
pub(super) struct SessionHost {
    shared: Arc<Shared>,
    connection_id: String,
    connection_label: String,
}

pub(super) const NO_UNIVERSE: &str = "No universe is open. Call universe_list_recents, then universe_open with an id from that list.";

#[cfg(not(target_os = "android"))]
impl SessionHost {
    fn actor(&self) -> crate::agent::Actor {
        crate::agent::Actor {
            surface: "mcp",
            who: self.connection_label.clone(),
        }
    }

    /// The level for one area now. A Compendium change is about no one work.
    fn act_level(
        &self,
        open: &universe::OpenUniverse,
        area: &str,
        book: Option<&str>,
    ) -> aa_ipc::AgentLevel {
        let book = book.filter(|_| aa_ipc::set_per_work(Surface::Mcp, area));
        let grants = load_page(&self.shared);
        resolve(
            &grants,
            Surface::Mcp,
            Some(open.universe.id.as_str()),
            book,
            area,
        )
    }

    fn ensure(&self) -> Result<(), String> {
        if syncing(&self.shared) {
            return Err("Sync is running.".into());
        }
        let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
        if guard.is_none() {
            return Err(NO_UNIVERSE.to_string());
        }
        Ok(())
    }

    /// Grant for the open universe, or the application when nothing is open.
    fn gate(&self, tool: &str, book_id: Option<String>) -> Result<(), String> {
        let (universe_id, book) = {
            let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
            if let Some(open) = guard.as_ref() {
                let book = book_id.as_deref().map(|id| canonical_book(open, id));
                (Some(open.universe.id.clone()), book)
            } else {
                (None, book_id)
            }
        };
        gate_ids(&self.shared, tool, universe_id.as_deref(), book.as_deref())
    }
}

/// Folders an outside MCP client may never write into or read from: the
/// app's config, data, local-data, and log folders (key fallback files, MCP
/// registry and policy, logs). Each build protects its own folders.
#[cfg(not(target_os = "android"))]
pub(super) fn app_private_dirs(shared: &Shared) -> Vec<PathBuf> {
    let mut dirs = vec![shared.config_dir.clone()];
    if let Some(app) = &shared.app {
        let paths = app.path();
        dirs.extend(
            [
                paths.app_config_dir(),
                paths.app_data_dir(),
                paths.app_local_data_dir(),
                paths.app_log_dir(),
            ]
            .into_iter()
            .filter_map(Result::ok),
        );
    }
    dirs.into_iter()
        .map(|dir| fs::canonicalize(&dir).unwrap_or(dir))
        .collect()
}

/// Where `path` lands once missing folders are created: walked front to back,
/// each existing prefix canonicalized (so a symlink or junction resolves where
/// it sits, even before a `..`), a dangling symlink followed to its target,
/// and `..` after a missing folder stepping back to its real parent, as
/// `create_dir_all` and the OS would. Callers pass absolute paths only.
#[cfg(not(target_os = "android"))]
pub(super) fn landing_path(path: &Path) -> PathBuf {
    landing_path_depth(path, 0)
}

#[cfg(not(target_os = "android"))]
pub(super) fn landing_path_depth(path: &Path, depth: u32) -> PathBuf {
    use std::path::Component;
    let mut cur = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                cur.pop();
            }
            other => {
                cur.push(other.as_os_str());
                if let Ok(real) = fs::canonicalize(&cur) {
                    cur = real;
                } else if depth < 40 {
                    // A dangling link: the OS creates the file at its target.
                    if let Ok(target) = fs::read_link(&cur) {
                        let parent = cur.parent().map(Path::to_path_buf).unwrap_or_default();
                        cur = landing_path_depth(&parent.join(target), depth + 1);
                    }
                }
            }
        }
    }
    cur
}

/// `path` lands under one of `dirs` (each already canonical).
#[cfg(not(target_os = "android"))]
pub(super) fn path_inside(dirs: &[PathBuf], path: &Path) -> bool {
    let full = landing_path(path);
    dirs.iter().any(|dir| full.starts_with(dir))
}

/// Refuse a destination folder that holds a link into the app's folders, or
/// one this cannot fully check (unreadable, or too many entries). Export
/// writes go through temp-then-rename, so a link at the output name itself is
/// replaced, not followed; this also covers links one level deeper.
#[cfg(not(target_os = "android"))]
pub(super) fn check_dest_links(dirs: &[PathBuf], dest: &Path) -> Result<(), String> {
    // Only a folder holds names to plant. A file destination is replaced by
    // rename; a path that cannot be read at all is refused.
    match fs::metadata(dest) {
        Ok(meta) if !meta.is_dir() => return Ok(()),
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(format!("dest cannot be checked: {err}")),
    }
    let mut stack = vec![(dest.to_path_buf(), 0u32)];
    let mut seen = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let entries = fs::read_dir(&dir)
            .map_err(|err| format!("dest cannot be checked ({}): {err}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|err| format!("dest cannot be checked: {err}"))?;
            seen += 1;
            if seen > 5000 {
                return Err("dest holds too many entries to check; pick an emptier folder".into());
            }
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)
                .map_err(|err| format!("dest cannot be checked: {err}"))?;
            if meta.file_type().is_symlink() {
                if path_inside(dirs, &path) {
                    return Err(format!(
                        "dest holds a link into the app's own folders: {}",
                        path.display()
                    ));
                }
            } else if meta.is_dir() && depth < 3 {
                stack.push((path, depth + 1));
            }
        }
    }
    Ok(())
}

/// Refuse an MCP path argument (`dest`, `src`, `source`) inside the app's own
/// folders. A missing key is fine; the tool reports it.
#[cfg(not(target_os = "android"))]
pub(super) fn refuse_private_path(shared: &Shared, args: &str, key: &str) -> Result<(), String> {
    let value: serde_json::Value = serde_json::from_str(args).map_err(|err| err.to_string())?;
    let Some(raw) = value.get(key).and_then(|v| v.as_str()) else {
        return Ok(());
    };
    refuse_app_private(&app_private_dirs(shared), key, raw)
}

/// Refuse one path value (`key` names it in the message) that is relative or
/// lands inside `dirs`, each already canonical. A `dest` also has its folder
/// checked for links into `dirs`. The path need not exist. Shared by the MCP
/// host and the window's path commands, so both refuse the same places.
#[cfg(not(target_os = "android"))]
pub(crate) fn refuse_app_private(dirs: &[PathBuf], key: &str, raw: &str) -> Result<(), String> {
    let path = Path::new(raw);
    // A relative or drive-relative path depends on the app's working folder.
    if !path.is_absolute() {
        return Err(format!("{key} must be an absolute path"));
    }
    if path_inside(dirs, path) {
        return Err(format!("{key} may not be inside the app's own folders"));
    }
    if key == "dest" {
        check_dest_links(dirs, path)?;
    }
    Ok(())
}

/// A queued portrait names a host file. Refuse one inside the app's folders,
/// or one that is not a regular image-sized file, at queue time and at Accept.
#[cfg(not(target_os = "android"))]
pub(super) fn check_record_paths(shared: &Shared, record: &PatchRecord) -> Result<(), String> {
    if let Some(StructureOp::CompendiumSetImage { source, .. }) = &record.structure {
        if !Path::new(source).is_absolute() {
            return Err("source must be an absolute path".into());
        }
        if path_inside(&app_private_dirs(shared), Path::new(source)) {
            return Err("source may not be inside the app's own folders".into());
        }
        let meta = fs::metadata(source).map_err(|err| format!("source: {err}"))?;
        if !meta.is_file() {
            return Err("source is not a regular file".into());
        }
        if meta.len() > universe::IMAGE_SOURCE_MAX_BYTES {
            return Err("source is larger than 64 MiB".into());
        }
    }
    Ok(())
}

/// An interchange `src` must be a regular file or a folder, checked before any
/// lock so a FIFO or device never reaches the locked read.
#[cfg(not(target_os = "android"))]
pub(super) fn precheck_regular_src(args: &str) -> Result<(), String> {
    let value: serde_json::Value = serde_json::from_str(args).map_err(|err| err.to_string())?;
    let Some(raw) = value.get("src").and_then(|v| v.as_str()) else {
        return Ok(());
    };
    // A folder of documents is a valid import; anything else must be a file.
    let meta = fs::metadata(raw).map_err(|err| format!("src: {err}"))?;
    if !meta.is_file() && !meta.is_dir() {
        return Err("src is not a regular file or folder".into());
    }
    Ok(())
}

/// What a connection's command is refused for, besides its grant.
#[derive(Clone, Copy)]
pub(super) enum Refuse {
    /// The connection was revoked.
    Revoked,
    /// The connection was revoked, or Sync is running (local replica writes).
    RevokedOrSync,
}

/// A command's JSON result as tool text. A command that returns nothing reads `{}`.
pub(super) fn json_text(value: Value) -> Result<String, String> {
    if value.is_null() {
        return Ok("{}".into());
    }
    serde_json::to_string(&value).map_err(|err| err.to_string())
}

#[cfg(not(target_os = "android"))]
pub(super) fn connection_live(shared: &Shared, id: &str) -> bool {
    if shared
        .revoked
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .contains(id)
    {
        return false;
    }
    let _guard = registry_lock();
    load_registry_unlocked(&shared.config_dir)
        .ok()
        .is_some_and(|registry| registry.connections.iter().any(|conn| conn.id == id))
}

#[cfg(not(target_os = "android"))]
impl HostFactory for SessionHost {
    fn host(&self) -> Result<aa_agent::JobHost, String> {
        self.ensure()?;
        let jail = {
            let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
            guard
                .as_ref()
                .ok_or_else(|| NO_UNIVERSE.to_string())?
                .jail
                .clone()
        };
        let shared = Arc::clone(&self.shared);
        let connection_id = self.connection_id.clone();
        let read_root = jail.root().to_path_buf();
        let enqueue = Arc::new(move |record: PatchRecord| {
            check_record_paths(&shared, &record)?;
            let _write = shared.write_mu.lock().map_err(|err| err.to_string())?;
            if !connection_live(&shared, &connection_id) {
                return Err("connection is not live".into());
            }
            if syncing(&shared) {
                return Err("Sync is running.".into());
            }
            let guard = shared.open.lock().map_err(|err| err.to_string())?;
            let open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
            // Built against the universe this host read; refuse another.
            if open.jail.root() != read_root {
                return Err(crate::jobs::UNIVERSE_CHANGED.into());
            }
            gate_record(&shared, open, &record)?;
            let mut record = record;
            crate::pack_versions::fill_record(&shared.config_dir, &mut record);
            let stored = universe::enqueue_patch(open, record).map_err(|err| err.to_string())?;
            Ok(stored.id.into())
        });
        Ok(aa_agent::JobHost {
            jail,
            explicit_ids: Arc::new(Vec::new()),
            job: JobName::Mcp,
            session_id: "mcp".into(),
            enqueue,
            on_event: Arc::new(|_| {}),
            reads: Default::default(),
        })
    }

    fn universe(&self) -> Result<aa_ipc::Universe, String> {
        self.ensure()?;
        let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
        let open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
        Ok(open.universe.clone())
    }

    fn book_index(&self, book_id: &str) -> Result<aa_ipc::BookIndex, String> {
        self.ensure()?;
        let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
        let open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
        universe::get_book_index(open, book_id).map_err(|err| err.to_string())
    }

    fn accept_proposal(&self, id: &str) -> Result<String, String> {
        self.ensure()?;
        let _write = self.shared.write_mu.lock().map_err(|err| err.to_string())?;
        if !connection_live(&self.shared, &self.connection_id) {
            return Err("connection is not live".into());
        }
        if syncing(&self.shared) {
            return Err("Sync is running.".into());
        }
        let mut guard = self.shared.open.lock().map_err(|err| err.to_string())?;
        let open = guard.as_mut().ok_or_else(|| NO_UNIVERSE.to_string())?;
        gate_pending(&self.shared, open, id, "accept_proposal")?;
        let out = universe::apply_patch_detailed(open, id, None).map_err(|err| err.to_string())?;
        crate::attr::finish_apply(
            self.shared.app.as_ref(),
            &self.shared.own_writes,
            open,
            &out,
        );
        Ok(format!("Accepted {id}"))
    }

    fn reject_proposal(&self, id: &str) -> Result<String, String> {
        self.ensure()?;
        let _write = self.shared.write_mu.lock().map_err(|err| err.to_string())?;
        if !connection_live(&self.shared, &self.connection_id) {
            return Err("connection is not live".into());
        }
        if syncing(&self.shared) {
            return Err("Sync is running.".into());
        }
        let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
        let open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
        let record = universe::preview_patch(open, id)
            .ok()
            .map(|preview| preview.record);
        if let Some(record) = &record {
            gate_record_as(&self.shared, open, record, "reject_proposal")?;
        } else {
            self.gate("reject_proposal", None)?;
        }
        universe::reject_patch(open, id).map_err(|err| err.to_string())?;
        if let (Some(app), Some(record)) = (&self.shared.app, record) {
            crate::attr::reject_record(app, open, &record);
        }
        Ok(format!("Rejected {id}"))
    }

    fn diagnostics(&self) -> Result<String, String> {
        self.gate("diag_snapshot", None)?;
        let metrics = self.shared.diag.snapshot().metrics;
        serde_json::to_string(&metrics).map_err(|err| err.to_string())
    }

    fn library_read(&self, tool: &str, book_id: &str, handle: &str) -> Result<String, String> {
        self.ensure()?;
        self.gate(tool, some_id(book_id))?;
        // The reads that report what the window's command reports run that command.
        // `story_sources` leaves out hidden entries, so it reads the replica itself.
        let args = match tool {
            "universe_current" | "holdings_tree" | "orphans_list" => Some(json!({})),
            "book_tree" | "book_board" | "book_list_tags" => Some(json!({ "bookId": book_id })),
            "holdings_departure" => Some(json!({ "bookId": book_id, "handle": handle })),
            _ => None,
        };
        if let Some(args) = args {
            return self.library_command(tool, book_id, args);
        }
        let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
        let open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
        aa_mcp_server::read_library(open, tool, book_id, handle)
    }

    fn work_read(&self, tool: &str, book_id: &str) -> Result<String, String> {
        self.ensure()?;
        self.gate(tool, some_id(book_id))?;
        let (text, universe_id) = {
            let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
            let open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
            (
                aa_mcp_server::metadata_work_read(open, tool, book_id)?,
                open.universe.id.clone(),
            )
        };
        if tool != "reading_order" {
            return Ok(text);
        }
        // A work whose Metadata group is off for its book is left out.
        let rows: Vec<aa_ipc::ReadingOrderRow> =
            serde_json::from_str(&text).map_err(|err| err.to_string())?;
        let shown: Vec<_> = rows
            .into_iter()
            .filter(|row| {
                gate_ids(&self.shared, tool, Some(&universe_id), Some(&row.book_id)).is_ok()
            })
            .collect();
        serde_json::to_string(&shown).map_err(|err| err.to_string())
    }

    fn sheet_read(&self, tool: &str, id: &str, book_id: &str) -> Result<String, String> {
        self.ensure()?;
        self.gate(tool, some_id(book_id))?;
        let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
        let open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
        aa_mcp_server::read_sheet(open, tool, id, book_id)
    }

    fn jobs_read(&self, tool: &str, id: &str) -> Result<String, String> {
        self.ensure()?;
        self.gate(tool, None)?;
        let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
        let open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
        let text = aa_mcp_server::jobs_read(open, tool, id)?;
        filter_inbox(self, open, tool, &text)
    }

    fn job_status(&self) -> Result<String, String> {
        self.gate("job_status", None)?;
        let status = self.run_command("job_status", "job_status", json!({}), Refuse::Revoked)?;
        json_text(status)
    }

    fn job_start(&self, spec: &aa_ipc::JobSpec) -> Result<String, String> {
        self.gate("job_start", None)?;
        let started = self.run_command(
            "job_start",
            "job_start",
            json!({ "spec": spec }),
            Refuse::Revoked,
        )?;
        json_text(started)
    }

    fn job_abort(&self) -> Result<String, String> {
        self.gate("job_abort", None)?;
        self.run_command("job_abort", "job_abort", json!({}), Refuse::Revoked)?;
        Ok("Aborted".into())
    }

    fn metadata_read(&self, tool: &str) -> Result<String, String> {
        self.ensure()?;
        self.gate(tool, None)?;
        match tool {
            "universe_settings_get" | "attribution_policy_get" | "attribution_inspect" => {
                json_text(self.run_command(tool, tool, json!({}), Refuse::Revoked)?)
            }
            _ => Err(format!("{tool} is not available")),
        }
    }

    fn metadata_write(&self, tool: &str, args: &str) -> Result<String, String> {
        self.ensure()?;
        self.gate(tool, book_in_json(args))?;
        let args = match tool {
            "universe_settings_set" => aa_mcp_server::metadata_settings_args(args)?,
            "attribution_policy_set" => aa_mcp_server::metadata_policy_args(args)?,
            _ => return Err(format!("{tool} is not available")),
        };
        json_text(self.run_command(tool, tool, args, Refuse::RevokedOrSync)?)
    }

    fn acts(&self, area: &str, book_id: &str) -> Result<bool, String> {
        let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
        let open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
        let book = canonical_book(open, book_id);
        Ok(self.act_level(open, area, Some(&book)) == aa_ipc::AgentLevel::Act)
    }

    fn act_apply(&self, id: &str) -> Result<(), String> {
        self.ensure()?;
        let _write = self.shared.write_mu.lock().map_err(|err| err.to_string())?;
        if !connection_live(&self.shared, &self.connection_id) {
            return Err("connection is not live".into());
        }
        if syncing(&self.shared) {
            return Err("Sync is running.".into());
        }
        let mut guard = self.shared.open.lock().map_err(|err| err.to_string())?;
        let open = guard.as_mut().ok_or_else(|| NO_UNIVERSE.to_string())?;
        let record = universe::preview_patch(open, id)
            .map_err(|err| err.to_string())?
            .record;
        // Only this connection's own record, only an area with Undo, and only
        // at Act.
        let own = record
            .origin
            .as_ref()
            .is_some_and(|o| o.connection_id == self.connection_id);
        if !own {
            return Err("only this connection's own record".into());
        }
        let (area, book) =
            crate::agent::act_area(open, &record).ok_or(crate::agent::ALWAYS_WAITS)?;
        if self.act_level(open, area, book.as_deref()) != aa_ipc::AgentLevel::Act {
            return Err(format!("{area} is not at act"));
        }
        crate::agent::act_on_record(
            self.shared.app.as_ref(),
            &self.shared.config_dir,
            &self.shared.own_writes,
            open,
            id,
            &self.actor(),
        )
    }

    fn planning_read(&self, tool: &str, args: &str) -> Result<String, String> {
        self.ensure()?;
        self.gate(tool, book_in_json(args))?;
        let args = aa_mcp_server::planning_read_args(tool, args)?;
        json_text(self.run_command(tool, tool, args, Refuse::Revoked)?)
    }

    fn planning_write(&self, tool: &str, args: &str) -> Result<String, String> {
        self.ensure()?;
        self.gate(tool, book_in_json(args))?;
        let _write = self.shared.write_mu.lock().map_err(|err| err.to_string())?;
        if !connection_live(&self.shared, &self.connection_id) {
            return Err("connection is not live".into());
        }
        if syncing(&self.shared) {
            return Err("Sync is running.".into());
        }
        let book = book_in_json(args).unwrap_or_default();
        if !self.acts(crate::agent::PLANNING, &book)? {
            return Err(format!("{tool} queues at propose; Planning is not at act"));
        }
        let summary = aa_mcp_server::planning_change_for(tool, args)
            .map(|(_, change)| aa_mcp_server::planning_summary_for(&change))
            .unwrap_or_else(|_| tool.to_string());
        let out = {
            let mut guard = self.shared.open.lock().map_err(|err| err.to_string())?;
            let open = guard.as_mut().ok_or_else(|| NO_UNIVERSE.to_string())?;
            let book = canonical_book(open, &book);
            crate::agent::act_immediate(
                self.shared.app.as_ref(),
                &self.shared.config_dir,
                open,
                &book,
                &self.actor(),
                &summary,
                |open| aa_mcp_server::planning_write(open, tool, args),
            )?
        };
        if let Some(app) = &self.shared.app {
            let _ = app.emit("work:changed", book_in_json(args).unwrap_or_default());
        }
        Ok(out)
    }

    fn publish(&self, tool: &str, args: &str) -> Result<String, String> {
        self.ensure()?;
        self.gate(tool, book_in_json(args))?;
        refuse_private_path(&self.shared, args, "dest")?;
        match tool {
            "epub_export" => {
                let args = aa_mcp_server::publish_epub_args(args)?;
                json_text(self.run_command(tool, tool, args, Refuse::RevokedOrSync)?)
            }
            _ => Err(format!("{tool} is not available")),
        }
    }

    fn exchange(&self, tool: &str, args: &str) -> Result<String, String> {
        if !connection_live(&self.shared, &self.connection_id) {
            return Err("connection is not live".into());
        }
        for book in books_in_export(args) {
            self.gate(tool, book)?;
        }
        match tool {
            "interchange_import" | "interchange_preview" => {
                refuse_private_path(&self.shared, args, "src")?;
                precheck_regular_src(args)?;
            }
            _ => refuse_private_path(&self.shared, args, "dest")?,
        }
        let (args, refuse) = match tool {
            "interchange_preview" => (aa_mcp_server::exchange_preview_args(args)?, Refuse::Revoked),
            "interchange_export" => (aa_mcp_server::exchange_export_args(args)?, Refuse::Revoked),
            "attribution_export" => {
                let args = aa_mcp_server::exchange_attribution_args(args)?;
                let dest = args
                    .get("dest")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
                let open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
                aa_mcp_server::outside_replica(open, Path::new(&dest))?;
                (args, Refuse::Revoked)
            }
            "interchange_import" => (
                aa_mcp_server::exchange_import_args(args)?,
                Refuse::RevokedOrSync,
            ),
            _ => return Err(format!("{tool} is not available")),
        };
        json_text(self.run_command(tool, tool, args, refuse)?)
    }

    fn remote(&self, tool: &str, args: &str) -> Result<String, String> {
        if !connection_live(&self.shared, &self.connection_id) {
            return Err("connection is not live".into());
        }
        self.gate(tool, None)?;
        let request = aa_mcp_server::remote_request(tool, args)?;
        {
            let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
            let _open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
        }
        if let aa_mcp_server::RemoteRequest::Resolve { path, .. } = &request {
            if git_sync::is_secret_path(path) {
                return Err("that file stays in the app".into());
            }
        }
        if request.holds_run_lock() && syncing(&self.shared) {
            return Err("Sync is running.".into());
        }
        // The command holds write_mu only around the local change and releases
        // it before fetch, push, or a snapshot upload. This method does not.
        let (command, args) = request.command_args();
        let value = self.run_command(tool, command, args, Refuse::Revoked)?;
        let value = aa_mcp_server::scrub_command_result(command, value)?;
        json_text(value)
    }

    fn list_recents(&self) -> Result<String, String> {
        gate_widest(&self.shared, "universe_list_recents")?;
        let recents = self.run_command(
            "universe_list_recents",
            "universe_list_recents",
            json!({}),
            Refuse::Revoked,
        )?;
        json_text(recents)
    }

    fn spell_lint(&self, text: &str, extra: &[String]) -> Result<String, String> {
        self.ensure()?;
        self.gate("spell_lint", None)?;
        let args = json!({ "text": text, "extraWords": extra });
        json_text(self.run_command("spell_lint", "spell_lint", args, Refuse::Revoked)?)
    }

    fn scope_ok(&self, tool: &str, book_id: Option<&str>) -> Result<(), String> {
        self.gate(tool, book_id.map(|id| id.to_string()))
    }

    fn open_universe(&self, id: &str) -> Result<String, String> {
        let id = clean_universe_id(id)?;
        if id.is_empty() {
            return Err("universe id is not valid".into());
        }
        gate_ids(&self.shared, "universe_open", Some(&id), None)?;
        let Some(app) = self.shared.app.clone() else {
            return Err("recents are not available".into());
        };
        let state = app.state::<AppState>();
        let dto =
            crate::commands::open_known_universe(&app, &state, &id).map_err(|err| err.message)?;
        serde_json::to_string(&dto).map_err(|err| err.to_string())
    }

    fn spell_add_word(&self, word: &str) -> Result<String, String> {
        self.spell_change(word, true)
    }

    fn spell_remove_word(&self, word: &str) -> Result<String, String> {
        self.spell_change(word, false)
    }
}

#[cfg(not(target_os = "android"))]
impl SessionHost {
    fn spell_change(&self, word: &str, add: bool) -> Result<String, String> {
        self.ensure()?;
        let tool = if add {
            "spell_add_word"
        } else {
            "spell_remove_word"
        };
        self.gate(tool, None)?;
        let settings =
            self.run_command(tool, tool, json!({ "word": word }), Refuse::RevokedOrSync)?;
        json_text(settings)
    }

    /// A Library read through its registry command. `book_tree` is the one tool whose JSON
    /// is not the command's: the command returns the tree, and MCP reports it with the
    /// canonical book id and the form, which come from the open universe after the call.
    fn library_command(&self, tool: &str, book_id: &str, args: Value) -> Result<String, String> {
        let universe_id = self
            .shared
            .open
            .lock()
            .map_err(|err| err.to_string())?
            .as_ref()
            .map(|open| open.universe.id.clone())
            .ok_or_else(|| NO_UNIVERSE.to_string())?;
        let value = self.run_command(tool, tool, args, Refuse::Revoked)?;
        if tool != "book_tree" {
            return json_text(value);
        }
        let guard = self.shared.open.lock().map_err(|err| err.to_string())?;
        let open = guard.as_ref().ok_or_else(|| NO_UNIVERSE.to_string())?;
        // A switch between the call and here would pair this tree with another universe's form.
        if open.universe.id != universe_id {
            return Err("the open universe changed".into());
        }
        aa_mcp_server::book_tree_view(open, book_id, value)
    }

    /// Runs `command` through the engine registry as this connection: the handler the
    /// window's invoke runs. `tool` must route to `command` ([`super::routes::COMMAND_TOOLS`]).
    /// The connection's check runs first, and again under `write_mu` when the command
    /// takes it for a write (`crate::caller`).
    fn run_command(
        &self,
        tool: &str,
        command: &str,
        args: Value,
        refuse: Refuse,
    ) -> Result<Value, String> {
        if !super::routes::runs(tool, command) {
            return Err(format!("{tool} does not run {command}"));
        }
        let app = self
            .shared
            .app
            .clone()
            .ok_or_else(|| format!("{tool} runs in the desktop app"))?;
        let shared = Arc::clone(&self.shared);
        let connection_id = self.connection_id.clone();
        let check = move || {
            if !connection_live(&shared, &connection_id) {
                return Err("connection is not live".to_string());
            }
            if matches!(refuse, Refuse::RevokedOrSync) && syncing(&shared) {
                return Err("Sync is running.".to_string());
            }
            Ok(())
        };
        check()?;
        crate::caller::as_connection(check, || {
            crate::registry::global()
                .invoke(&app, command, args)
                .map_err(|err| err.message)
        })
    }
}

fn filter_inbox(
    host: &SessionHost,
    open: &universe::OpenUniverse,
    tool: &str,
    text: &str,
) -> Result<String, String> {
    if tool == "patch_list" {
        let records: Vec<PatchRecord> =
            serde_json::from_str(text).map_err(|err| err.to_string())?;
        let kept: Vec<_> = records
            .into_iter()
            .filter(|record| gate_record_as(&host.shared, open, record, tool).is_ok())
            .collect();
        return serde_json::to_string(&kept).map_err(|err| err.to_string());
    }
    if tool == "patch_preview" {
        let preview: aa_ipc::PatchPreview =
            serde_json::from_str(text).map_err(|err| err.to_string())?;
        gate_record_as(&host.shared, open, &preview.record, "patch_list")?;
    }
    Ok(text.to_string())
}

#[cfg(all(test, unix, not(target_os = "android")))]
pub(super) fn host_for(shared: &Arc<Shared>, id: &str) -> SessionHost {
    SessionHost {
        shared: Arc::clone(shared),
        connection_id: id.to_string(),
        connection_label: "Outside".into(),
    }
}
