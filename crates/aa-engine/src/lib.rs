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

//! The AuthorAssist engine (#555, `docs/v1-design.md` § Engine-first architecture).
//!
//! It owns application state, the `write_mu` / `run_mu` discipline, the universe lifecycle,
//! jobs, the file watcher, Sync and backups, the MCP host, and events. It has no UI
//! dependency: a host (the Tauri desktop app, a test, a future UI) builds an [`Engine`], runs
//! commands through [`registry()`], and drains [`Engine::events`].

// `#[command]` expands to `::aa_engine::...` paths, which must also resolve inside this crate.
extern crate self as aa_engine;

pub use aa_ipc as ipc;
/// The identifier every app folder and keychain entry is derived from: the installed app's, or
/// the separate `.dev` one in a debug build.
pub use aa_secrets::APP_ID;
pub use error::InvokeError;
pub use host::{
    Engine, EngineState, Event, EventQueue, Host, NoUi, PathError, Paths, Runtime, State,
};
pub use path_jail::PathJail;
pub use registry::{registry, CommandSpec, ParamSpec, Registry};

pub mod edits;
pub mod host;
pub mod links;
pub mod registry;

mod agent;
mod attr;
mod caller;
mod commands;
mod diag;
mod drive;
mod error;
mod flags;
mod git_creds;
mod git_ssh;
mod grants_store;
mod jobs;
mod limits_cache;
mod llm;
mod mcp_host;
// Android does not spawn outside MCP servers and does not compile this module.
#[cfg(not(target_os = "android"))]
mod mcp_client;
mod pack_versions;
mod path_jail;
mod plan;
mod rewrite;
mod s3;
mod scratch;
mod settings_file;
mod shutdown;
mod state;
mod story;
mod tool_approval;
mod watch;

#[cfg(test)]
mod lock_e2e;

#[cfg(test)]
mod snapshot_lock;

/// Start-up work once the host has built the engine: stop-signal handling, the MCP listener if
/// Settings has it on, and removal of app-data the app no longer uses.
pub fn start(engine: &Engine) {
    let state = engine.state::<state::AppState>();
    shutdown::watch_stop(std::sync::Arc::clone(&state.open));
    if let Ok(dir) = engine.path().app_config_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = mcp_host::apply(&state, &dir, Some(engine));
        // Typesetting left the app (#562). Remove its memory limit and page cache from
        // app-data. Best effort.
        let _ = std::fs::remove_file(dir.join("settings.memory.json"));
        let _ = std::fs::remove_dir_all(dir.join("typeset-pages"));
    }
}

/// The writing window closed: drop the open universe's locks and stop the MCP listener.
pub fn window_closed(engine: &Engine) {
    let state = engine.state::<state::AppState>();
    commands::close_open_universe(&state);
    mcp_host::stop(&state);
}

/// Blocks stop signals before the host starts threads, so SIGTERM stays pending for the
/// shutdown waiter instead of killing the process in place.
pub fn block_stop_signals() {
    shutdown::block_stop_signals();
}

/// The `--shutdown-probe` child used by the desktop's shutdown test.
pub fn run_shutdown_probe() {
    shutdown::run_shutdown_probe();
}

/// The answer to a git credential prompt when the app runs as `GIT_ASKPASS`.
pub fn git_askpass(prompt: &str) -> String {
    git_sync::askpass_from_env(prompt)
}
