//! The engine handle and what a host supplies: folders, a runtime for background work, and
//! the few services only a UI can perform (opening a link in the OS browser).
//!
//! `docs/v1-design.md` § Engine-first architecture: results, progress and events are drained
//! by the UI from a queue, never pushed into it by a callback; background work runs on the
//! runtime the host passes in; folders match the ones the Tauri app has always used.

use std::collections::VecDeque;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use crate::edits::EditJournal;
use crate::error::InvokeError;
use crate::rewrite::RewriteRun;
use crate::state::AppState;
use crate::story::StoryRun;

/// Services the engine cannot perform itself because they belong to the UI or the OS shell.
pub trait Host: Send + Sync + 'static {
    /// Open an https link outside the app (the OS browser). The engine has already checked that
    /// the link is https and not the app's own origin.
    fn open_url(&self, url: &str) -> Result<(), String>;

    /// Something was queued on [`Engine::events`]. A host that drains on its own schedule can
    /// ignore this; the desktop wakes its event forwarder.
    fn wake(&self) {}
}

/// A host for tests and headless tools: links are refused.
#[derive(Debug, Default)]
pub struct NoUi;

impl Host for NoUi {
    fn open_url(&self, _url: &str) -> Result<(), String> {
        Err("this host cannot open links".into())
    }
}

/// A folder the host could not resolve.
#[derive(Debug, Clone)]
pub struct PathError(pub String);

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PathError {}

impl From<PathError> for InvokeError {
    fn from(err: PathError) -> Self {
        InvokeError {
            code: "path".into(),
            message: err.0,
        }
    }
}

/// The app's folders. Config holds settings, recents, logs and app-data keys; data holds the
/// universe replicas. Local data and logs are listed so the MCP host can keep them out of reach.
#[derive(Debug, Clone)]
pub struct Paths {
    config: Result<PathBuf, PathError>,
    data: Result<PathBuf, PathError>,
    local_data: Result<PathBuf, PathError>,
    log: Result<PathBuf, PathError>,
}

impl Paths {
    /// Folders the host already resolved (the desktop passes Tauri's; Android's are inside the
    /// app sandbox).
    pub fn new(config: PathBuf, data: PathBuf, local_data: PathBuf, log: PathBuf) -> Self {
        Paths {
            config: Ok(config),
            data: Ok(data),
            local_data: Ok(local_data),
            log: Ok(log),
        }
    }

    /// The desktop folders for `identifier`, resolved the way Tauri 2 resolves
    /// `app_config_dir()`, `app_data_dir()`, `app_local_data_dir()` and `app_log_dir()`. Use
    /// [`crate::APP_ID`] so a debug build never opens the installed app's universes.
    pub fn desktop(identifier: &str) -> Self {
        let under = |base: Option<PathBuf>, what: &str| {
            base.map(|dir| dir.join(identifier))
                .ok_or_else(|| PathError(format!("no {what} folder on this system")))
        };
        #[cfg(target_os = "macos")]
        let log = dirs::home_dir()
            .map(|home| home.join("Library/Logs").join(identifier))
            .ok_or_else(|| PathError("no home folder on this system".into()));
        #[cfg(not(target_os = "macos"))]
        let log = under(dirs::data_local_dir(), "local data").map(|dir| dir.join("logs"));
        Paths {
            config: under(dirs::config_dir(), "config"),
            data: under(dirs::data_dir(), "data"),
            local_data: under(dirs::data_local_dir(), "local data"),
            log,
        }
    }

    pub fn app_config_dir(&self) -> Result<PathBuf, PathError> {
        self.config.clone()
    }

    pub fn app_data_dir(&self) -> Result<PathBuf, PathError> {
        self.data.clone()
    }

    pub fn app_local_data_dir(&self) -> Result<PathBuf, PathError> {
        self.local_data.clone()
    }

    pub fn app_log_dir(&self) -> Result<PathBuf, PathError> {
        self.log.clone()
    }
}

/// One event for the UI: a name the UI listens for and its JSON payload.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub name: String,
    pub payload: Value,
}

/// Events waiting for the UI, in the order the engine raised them.
#[derive(Default)]
pub struct EventQueue {
    queue: Mutex<VecDeque<Event>>,
    ready: Condvar,
}

impl EventQueue {
    fn push(&self, event: Event) {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.push_back(event);
        self.ready.notify_all();
    }

    /// Everything queued so far. Never blocks on the engine's work.
    pub fn drain(&self) -> Vec<Event> {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.drain(..).collect()
    }

    /// Waits up to `timeout` for at least one event; returns whether one is queued.
    pub fn wait(&self, timeout: Duration) -> bool {
        let queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        let (queue, _) = self
            .ready
            .wait_timeout_while(queue, timeout, |q| q.is_empty())
            .unwrap_or_else(|e| e.into_inner());
        !queue.is_empty()
    }
}

/// How the host runs background work.
pub enum Runtime {
    /// The host's tokio runtime (the desktop passes Tauri's).
    Handle(tokio::runtime::Handle),
    /// The engine starts its own (tests, headless tools).
    Own,
}

struct Inner {
    app: AppState,
    story: StoryRun,
    rewrite: RewriteRun,
    paths: Paths,
    host: Box<dyn Host>,
    events: EventQueue,
    edits: EditJournal,
    handle: tokio::runtime::Handle,
    _own: Option<tokio::runtime::Runtime>,
}

/// The engine. Cheap to clone; every clone is the same engine.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

impl fmt::Debug for Engine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Engine")
            .field("paths", &self.inner.paths)
            .finish_non_exhaustive()
    }
}

impl Engine {
    pub fn new(paths: Paths, host: impl Host, runtime: Runtime) -> std::io::Result<Engine> {
        let (handle, own) = match runtime {
            Runtime::Handle(handle) => (handle, None),
            Runtime::Own => {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()?;
                (rt.handle().clone(), Some(rt))
            }
        };
        Ok(Engine {
            inner: Arc::new(Inner {
                app: AppState::default(),
                story: StoryRun::default(),
                rewrite: RewriteRun::default(),
                paths,
                host: Box::new(host),
                events: EventQueue::default(),
                edits: EditJournal::default(),
                handle,
                _own: own,
            }),
        })
    }

    /// One of the engine's shared states (`AppState`, `StoryRun`, `RewriteRun`).
    pub fn state<T: EngineState>(&self) -> State<'_, T> {
        State(T::get(self))
    }

    pub fn path(&self) -> &Paths {
        &self.inner.paths
    }

    pub fn host(&self) -> &dyn Host {
        self.inner.host.as_ref()
    }

    /// Queue an event for the UI.
    pub fn emit<S: Serialize>(&self, name: &str, payload: S) -> Result<(), serde_json::Error> {
        let payload = serde_json::to_value(payload)?;
        self.inner.events.push(Event {
            name: name.to_owned(),
            payload,
        });
        self.inner.host.wake();
        Ok(())
    }

    pub fn events(&self) -> &EventQueue {
        &self.inner.events
    }

    /// Text edits the engine wrote, as operations (`docs/v1-design.md` engine constraint 4).
    pub fn edits(&self) -> &EditJournal {
        &self.inner.edits
    }

    /// Runs a future to completion on the host's runtime. Call from a plain thread, not from
    /// inside that runtime.
    pub fn block_on<F: std::future::Future>(&self, fut: F) -> F::Output {
        self.inner.handle.block_on(fut)
    }

    pub fn spawn_blocking<F, R>(&self, f: F) -> tokio::task::JoinHandle<R>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        self.inner.handle.spawn_blocking(f)
    }

    pub fn runtime(&self) -> &tokio::runtime::Handle {
        &self.inner.handle
    }
}

/// A state the engine owns, borrowed for the life of a call.
pub struct State<'a, T>(&'a T);

impl<T> Clone for State<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for State<'_, T> {}

impl<'a, T: EngineState> State<'a, T> {
    /// Used by `#[command]` to supply a `State<..>` parameter.
    pub fn of(engine: &'a Engine) -> Self {
        engine.state::<T>()
    }
}

impl<'a, T> State<'a, T> {
    pub fn inner(&self) -> &'a T {
        self.0
    }
}

impl<T> std::ops::Deref for State<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0
    }
}

/// A state stored in the engine.
pub trait EngineState: Sized + 'static {
    fn get(engine: &Engine) -> &Self;
}

impl EngineState for AppState {
    fn get(engine: &Engine) -> &Self {
        &engine.inner.app
    }
}

impl EngineState for StoryRun {
    fn get(engine: &Engine) -> &Self {
        &engine.inner.story
    }
}

impl EngineState for RewriteRun {
    fn get(engine: &Engine) -> &Self {
        &engine.inner.rewrite
    }
}
