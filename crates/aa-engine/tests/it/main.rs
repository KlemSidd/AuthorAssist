#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Headless engine tests (#555): everything goes through the command registry the desktop
//! forwards to, with no Tauri and no window.

mod abort_keeps_saves;
mod cache_meta_books;
mod compendium_act;
#[cfg(all(unix, not(target_os = "android")))]
mod compendium_ids;
mod export_order;
#[cfg(all(unix, not(target_os = "android")))]
mod flash_synopsis;
#[cfg(all(unix, not(target_os = "android")))]
mod grant_off;
#[cfg(all(unix, not(target_os = "android")))]
mod hidden_pages;
mod item_names;
mod job;
mod journeys;
#[cfg(all(unix, not(target_os = "android")))]
mod mcp;
mod omitted_chats;
mod outline_loop;
mod picture_conflict;
#[cfg(all(unix, not(target_os = "android")))]
mod plan_role;
mod recap_scene;
mod registry;
mod scene_list_notes;
mod stale_split;
mod story;
mod symlink_escape;
mod sync_conflict;
mod sync_push;
mod sync_reload;
#[cfg(all(unix, not(target_os = "android")))]
mod unbuild_keeps;
#[cfg(all(unix, not(target_os = "android")))]
mod undo_build_children;
mod universe_flow;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use aa_engine::{Engine, NoUi, Paths, Registry, Runtime};
use serde_json::Value;

/// A scratch folder under the target dir's temp, removed when dropped.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(tag: &str) -> Scratch {
        static N: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "aa-engine-it-{tag}-{}-{nanos}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An engine whose app folders are all inside `scratch`: never the installed app's.
pub fn engine(scratch: &Scratch) -> Engine {
    let root = scratch.path();
    Engine::new(
        Paths::new(
            root.join("config"),
            root.join("data"),
            root.join("local"),
            root.join("logs"),
        ),
        NoUi,
        Runtime::Own,
    )
    .unwrap()
}

pub struct Harness {
    pub engine: Engine,
    pub registry: Registry,
    pub scratch: Scratch,
}

impl Harness {
    pub fn new(tag: &str) -> Harness {
        let scratch = Scratch::new(tag);
        Harness {
            engine: engine(&scratch),
            registry: aa_engine::registry(),
            scratch,
        }
    }

    /// Runs a command and returns its JSON result; panics with the command's error.
    pub fn call(&self, id: &str, args: Value) -> Value {
        self.registry
            .invoke(&self.engine, id, args)
            .unwrap_or_else(|err| panic!("{id}: {} ({})", err.message, err.code))
    }

    /// Runs a command that must fail and returns its error code.
    pub fn fails(&self, id: &str, args: Value) -> String {
        match self.registry.invoke(&self.engine, id, args) {
            Ok(value) => panic!("{id} should have failed, got {value}"),
            Err(err) => err.code,
        }
    }

    /// Event names drained so far.
    pub fn event_names(&self) -> Vec<String> {
        self.engine
            .events()
            .drain()
            .into_iter()
            .map(|e| e.name)
            .collect()
    }

    pub fn close(&self) {
        let _ = self
            .registry
            .invoke(&self.engine, "universe_close", Value::Null);
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.close();
    }
}
