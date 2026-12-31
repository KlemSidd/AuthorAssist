use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use aa_agent::CancellationToken;
use github::DeviceSession;
use universe::OpenUniverse;

use crate::diag::Diag;
use crate::watch::{FsWatch, OwnWrites};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunKind {
    Idle,
    Job,
    Sync,
}

pub struct ActiveJob {
    pub id: String,
    pub frozen: Vec<String>,
    pub job: String,
    pub started: Instant,
    /// App-data JSONL adopted into `chats/` when the job ends, fails, or is aborted.
    pub session: Arc<universe::SessionLog>,
    /// Signalled after the worker drops `run_mu`. Abort waits on this.
    pub release: Option<mpsc::Receiver<()>>,
    /// Replica root the job read. Its transcript is filed only there.
    pub root: std::path::PathBuf,
}

/// Split locks (design: `write_mu` vs `run_mu`).
///
/// - `write_mu` is short: local worktree mutations only (`nwd_write`, Compendium
///   write, `patch.enqueue` / `patch_apply`, git add/commit). Never hold
///   it across an LLM round-trip or `git fetch`/`push`.
/// - `run_mu` serializes the whole job **or** the whole Sync (including LLM /
///   fetch/push). Autosave of unfrozen files takes only `write_mu`.
pub struct AppState {
    pub open: Arc<Mutex<Option<OpenUniverse>>>,
    pub write_mu: Arc<Mutex<()>>,
    pub run_mu: Arc<Mutex<()>>,
    pub run_kind: Arc<Mutex<RunKind>>,
    pub job: Arc<Mutex<Option<ActiveJob>>>,
    /// Id of the job that may still enqueue. Cleared under `write_mu` on finalize.
    pub live_job: Arc<Mutex<Option<String>>>,
    /// In-memory device-flow session. `device_code` never hits disk or git.
    pub github_device: Mutex<Option<DeviceSession>>,
    pub job_cancel: Mutex<Option<CancellationToken>>,
    pub watcher: Mutex<Option<FsWatch>>,
    pub own_writes: OwnWrites,
    pub diag: Arc<Diag>,
    /// `None` while `mcpServer` is off. The listener never runs on Android.
    pub mcp: Mutex<Option<crate::mcp_host::Control>>,
    /// Pending Allow/Deny waits for outside tools set to confirm each call.
    pub tool_approvals: Arc<crate::tool_approval::ToolApprovals>,
    /// An MCP client switched universes and the window has not reloaded yet.
    /// Window writes are refused until it calls `universe_follow`, so a save
    /// meant for the old universe can never land in the new one.
    pub window_behind: Arc<std::sync::atomic::AtomicBool>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            open: Arc::new(Mutex::new(None)),
            write_mu: Arc::new(Mutex::new(())),
            run_mu: Arc::new(Mutex::new(())),
            run_kind: Arc::new(Mutex::new(RunKind::Idle)),
            job: Arc::new(Mutex::new(None)),
            live_job: Arc::new(Mutex::new(None)),
            github_device: Mutex::new(None),
            job_cancel: Mutex::new(None),
            watcher: Mutex::new(None),
            own_writes: OwnWrites::default(),
            diag: Diag::new(),
            mcp: Mutex::new(None),
            tool_approvals: Arc::new(crate::tool_approval::ToolApprovals::default()),
            window_behind: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }
}

impl AppState {
    /// Refused while an MCP switch waits for the window to reload. For window
    /// commands that change the open universe without taking `write_mu`. A command an
    /// MCP connection runs passes that connection's check instead (`crate::caller`).
    pub fn refuse_window_behind(&self) -> Result<(), crate::error::InvokeError> {
        if let Some(checked) = crate::caller::connection_check() {
            return checked;
        }
        if self.window_behind.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(crate::error::InvokeError {
                code: "universe-switched".into(),
                message: "Another universe was opened over MCP. The window is reloading.".into(),
            });
        }
        Ok(())
    }

    /// `write_mu` for a command the window sent. Refused, under the lock, while
    /// an MCP client has switched universes and the window has not reloaded:
    /// a write the window meant for the old universe never lands in the new one.
    pub fn lock_window_write(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, ()>, crate::error::InvokeError> {
        let guard = self
            .write_mu
            .lock()
            .map_err(|e| crate::error::InvokeError {
                code: "lock".into(),
                message: e.to_string(),
            })?;
        // An MCP connection's command passes that connection's check, under this lock.
        if let Some(checked) = crate::caller::connection_check() {
            checked?;
            return Ok(guard);
        }
        if self.window_behind.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(crate::error::InvokeError {
                code: "universe-switched".into(),
                message: "Another universe was opened over MCP. The window is reloading.".into(),
            });
        }
        Ok(guard)
    }
}

/// Test hook for #606: runs on the calling thread after a snapshot's write lock is
/// dropped and before any zip or EPUB byte is produced, so a test can show that
/// `write_mu` is free while the bytes are made.
#[cfg(test)]
pub(crate) mod snapshot_gate {
    use std::cell::RefCell;

    thread_local! {
        static GATE: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    }

    pub(crate) fn set(gate: impl FnOnce() + 'static) {
        GATE.with(|g| *g.borrow_mut() = Some(Box::new(gate)));
    }

    pub(crate) fn run() {
        if let Some(gate) = GATE.with(|g| g.borrow_mut().take()) {
            gate();
        }
    }
}
