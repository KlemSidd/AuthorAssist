//! Extract, Check, and Workshop job start/abort, freeze, and chats JSONL adopt on job_end.

use aa_engine_macros::command;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::host::{Engine, State};
use aa_ipc::{DirtyFile, ImportedChat, JobSpec, JobStartResult, JobStatus, StoryTime};
use serde::Deserialize;
#[cfg(not(target_os = "android"))]
use serde::Serialize;
use serde_json::{json, Value};

use crate::diag::Diag;
use crate::error::InvokeError;
use crate::llm;
use crate::state::{ActiveJob, AppState, RunKind};
use universe::OpenUniverse;

#[derive(Clone)]
pub struct JobHooks {
    pub open: Arc<Mutex<Option<OpenUniverse>>>,
    pub write_mu: Arc<Mutex<()>>,
    pub run_kind: Arc<Mutex<RunKind>>,
    pub job: Arc<Mutex<Option<ActiveJob>>>,
    pub live_job: Arc<Mutex<Option<String>>>,
    pub diag: Arc<Diag>,
}

impl JobHooks {
    pub fn from_state(state: &AppState) -> Self {
        Self {
            open: Arc::clone(&state.open),
            write_mu: Arc::clone(&state.write_mu),
            run_kind: Arc::clone(&state.run_kind),
            job: Arc::clone(&state.job),
            live_job: Arc::clone(&state.live_job),
            diag: Arc::clone(&state.diag),
        }
    }
}

pub struct SyncGuard<'a> {
    _mu: MutexGuard<'a, ()>,
    kind: Arc<Mutex<RunKind>>,
    app: Engine,
}

impl Drop for SyncGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut k) = self.kind.lock() {
            if *k == RunKind::Sync {
                *k = RunKind::Idle;
                emit_run_kind(&self.app, RunKind::Idle);
            }
        }
    }
}

/// App-data folder for the transcripts of running jobs. One moves into its
/// universe's `chats/` when the job ends.
pub(crate) const SESSIONS_STAGING: &str = "sessions-staging";

pub fn emit_run_kind(app: &Engine, kind: RunKind) {
    let label = match kind {
        RunKind::Idle => "idle",
        RunKind::Job => "job",
        RunKind::Sync => "sync",
    };
    let _ = app.emit("run:kind", label);
}

pub fn run_busy_error(state: &AppState) -> InvokeError {
    let kind = state
        .run_kind
        .lock()
        .ok()
        .map(|g| *g)
        .unwrap_or(RunKind::Idle);
    if kind == RunKind::Job {
        InvokeError {
            code: "job-running".into(),
            message: "A check is still running.".into(),
        }
    } else {
        InvokeError {
            code: "sync-running".into(),
            message: "Sync is running.".into(),
        }
    }
}

pub fn lock_run<'a>(app: &Engine, state: &'a AppState) -> Result<SyncGuard<'a>, InvokeError> {
    let mu = match state.run_mu.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::WouldBlock) => {
            return Err(run_busy_error(state));
        }
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
    };
    {
        let mut kind = state.run_kind.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        if *kind == RunKind::Job {
            return Err(InvokeError {
                code: "job-running".into(),
                message: "A check is still running.".into(),
            });
        }
        *kind = RunKind::Sync;
    }
    emit_run_kind(app, RunKind::Sync);
    Ok(SyncGuard {
        _mu: mu,
        kind: Arc::clone(&state.run_kind),
        app: app.clone(),
    })
}

/// Write dirty editor buffers under `write_mu`. Book `.nwd` only. Frozen
/// paths are skipped so a job's `read` is not racing the user's typing.
pub fn flush_dirty(state: &AppState, files: &[DirtyFile]) -> Result<(), InvokeError> {
    if files.is_empty() {
        return Ok(());
    }
    let pending: Vec<&DirtyFile> = files
        .iter()
        .filter(|f| !is_frozen(state, &f.rel) && universe::parse_book_nwd_rel(&f.rel).is_ok())
        .collect();
    if pending.is_empty() {
        return Ok(());
    }
    let _w = state.lock_window_write()?;
    let mut guard = state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    for file in pending {
        universe::write_nwd(open, &file.rel, &file.text, &file.expected_hash, false)?;
        state.own_writes.note(&file.rel);
    }
    Ok(())
}

pub fn is_frozen(state: &AppState, rel: &str) -> bool {
    state
        .job
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|j| j.frozen.iter().any(|p| p == rel)))
        .unwrap_or(false)
}

pub fn handle_job_event(app: &Engine, hooks: &JobHooks, event: &Value) {
    let mut stamped = event.clone();
    if let Ok(g) = hooks.job.lock() {
        if let Some(j) = g.as_ref() {
            if let Some(obj) = stamped.as_object_mut() {
                obj.entry("jobId".to_string())
                    .or_insert_with(|| json!(j.id.clone()));
            }
        }
    }
    let _ = app.emit("job:event", &stamped);
    let ty = stamped.get("type").and_then(Value::as_str).unwrap_or("");
    if ty == "job_end" {
        let session_file = stamped.get("sessionFile").and_then(Value::as_str);
        let reason = stamped
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("ended");
        finalize_job(app, hooks, session_file, reason);
    }
}

fn finalize_job(app: &Engine, hooks: &JobHooks, session_file: Option<&str>, reason: &str) {
    let job = {
        let mut g = match hooks.job.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        g.take()
    };
    let Some(job) = job else {
        return;
    };
    let ms = job.started.elapsed().as_millis() as u64;
    // Clear the generation while holding write_mu so an in-flight enqueue
    // either lands before this or sees the job as finished and drops.
    if let Ok(_w) = hooks.write_mu.lock() {
        if let Ok(mut live) = hooks.live_job.lock() {
            if live.as_deref() == Some(job.id.as_str()) {
                *live = None;
            }
        }
        if let Some(path) = session_file.filter(|s| !s.is_empty()) {
            if let Ok(guard) = hooks.open.lock() {
                // Only into the universe the job read; MCP may have switched it.
                if let Some(open) = guard.as_ref().filter(|open| open.jail.root() == job.root) {
                    let _ = universe::adopt_chat_staging(open, &PathBuf::from(path), &job.job);
                }
            }
        }
    }
    hooks.diag.job_ended(ms);
    hooks.diag.info(
        "job_end",
        &format!("id={} job={} reason={reason} ms={ms}", job.id, job.job),
    );
    if let Ok(mut k) = hooks.run_kind.lock() {
        if *k == RunKind::Job {
            *k = RunKind::Idle;
            emit_run_kind(app, RunKind::Idle);
        }
    }
    let _ = app.emit(
        "job:ended",
        json!({ "id": job.id, "reason": reason, "frozen": job.frozen }),
    );
}

fn frozen_paths(spec: &JobSpec) -> Vec<String> {
    match spec {
        JobSpec::Extract { input, .. } => {
            let mut v = Vec::new();
            if let Some(p) = input.scene_path.as_deref().filter(|s| !s.is_empty()) {
                v.push(p.to_string());
            }
            if let Some(p) = input.transcript_path.as_deref().filter(|s| !s.is_empty()) {
                v.push(p.to_string());
            }
            v
        }
        JobSpec::Check { input, .. } => input
            .scene_path
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|s| vec![s.to_string()])
            .unwrap_or_default(),
        JobSpec::Workshop { .. } => vec![],
        // The recap document is the only file the job may change.
        JobSpec::Recap { input, .. } => vec![input.recap_path.clone()],
    }
}

fn validate_job(open: &universe::OpenUniverse, spec: &JobSpec) -> Result<(), InvokeError> {
    match spec {
        JobSpec::Extract { input, .. } => {
            let scene = input.scene_path.as_deref().filter(|s| !s.is_empty());
            let transcript = input.transcript_path.as_deref().filter(|s| !s.is_empty());
            if scene.is_none() && transcript.is_none() {
                return Err(InvokeError {
                    code: "invalid-job".into(),
                    message: "Extract needs a scene or an imported chat.".into(),
                });
            }
            if let Some(rel) = scene {
                let _ = universe::parse_book_nwd_rel(rel).map_err(InvokeError::from)?;
                let _ = open.jail.resolve(rel).map_err(InvokeError::from)?;
                // A recap retells episodes; it is never a fact source (#163).
                if universe::doc_role(open, rel).map_err(InvokeError::from)?
                    == Some(aa_ipc::NodeRole::Recap)
                {
                    return Err(InvokeError {
                        code: "invalid-job".into(),
                        message: "A recap document is not a fact source. Extract from the episodes it retells.".into(),
                    });
                }
            }
            if let Some(rel) = transcript {
                let rel = rel.replace('\\', "/");
                if !rel.starts_with("chats/imported/") || rel.starts_with("chats/imported/raw/") {
                    return Err(InvokeError {
                        code: "invalid-job".into(),
                        message: "Imported chats must be under chats/imported/.".into(),
                    });
                }
                let _ = open.jail.resolve(&rel).map_err(InvokeError::from)?;
            }
            Ok(())
        }
        JobSpec::Check { input, .. } => {
            let impact = input
                .filter
                .as_ref()
                .and_then(|f| f.scope)
                .map(|s| s == aa_ipc::CheckScope::Impact)
                .unwrap_or(false);
            let scope = input.filter.as_ref().and_then(|f| f.scope);
            if let Some(rel) = input.scene_path.as_deref().filter(|s| !s.is_empty()) {
                let _ = universe::parse_book_nwd_rel(rel).map_err(InvokeError::from)?;
                let _ = open.jail.resolve(rel).map_err(InvokeError::from)?;
                if matches!(
                    scope,
                    Some(aa_ipc::CheckScope::Plan | aa_ipc::CheckScope::PlanVsDraft)
                ) && !universe::is_plan_note(open, rel)
                {
                    return Err(InvokeError {
                        code: "invalid-job".into(),
                        message: "A plan Check needs one of the work's plan notes.".into(),
                    });
                }
                if scope == Some(aa_ipc::CheckScope::Recap)
                    && universe::doc_role(open, rel).map_err(InvokeError::from)?
                        != Some(aa_ipc::NodeRole::Recap)
                {
                    return Err(InvokeError {
                        code: "invalid-job".into(),
                        message: "A recap Check needs a recap document.".into(),
                    });
                }
            } else if !impact {
                return Err(InvokeError {
                    code: "invalid-job".into(),
                    message: "Check this scene needs an open scene.".into(),
                });
            }
            Ok(())
        }
        JobSpec::Workshop { input, .. } => {
            if input.user_message.trim().is_empty() {
                return Err(InvokeError {
                    code: "invalid-job".into(),
                    message: "Workshop needs a prompt.".into(),
                });
            }
            Ok(())
        }
        JobSpec::Recap { input, .. } => validate_recap(open, input).map(|_| ()),
    }
}

/// The recap document must be a recap-role document in this serial, and
/// every source episode must be released before `forEpisode` (#167).
pub(crate) fn validate_recap(
    open: &universe::OpenUniverse,
    input: &aa_ipc::RecapInput,
) -> Result<Vec<String>, InvokeError> {
    let bad = |message: String| InvokeError {
        code: "invalid-job".into(),
        message,
    };
    let (slug, handle) =
        universe::parse_book_nwd_rel(&input.recap_path).map_err(InvokeError::from)?;
    let book = open
        .universe
        .books
        .iter()
        .find(|b| b.id == input.book_id || b.slug == input.book_id)
        .ok_or_else(|| bad(format!("{} is not a work in this universe", input.book_id)))?;
    if book.slug != slug {
        return Err(bad("The recap document must be in the same work.".into()));
    }
    let _ = open
        .jail
        .resolve(&input.recap_path)
        .map_err(InvokeError::from)?;
    let work = universe::load_work(open, &book.id).map_err(InvokeError::from)?;
    if work.form != aa_ipc::WorkForm::Serial {
        return Err(bad("Recap drafts only for a serial.".into()));
    }
    if universe::doc_role(open, &input.recap_path).map_err(InvokeError::from)?
        != Some(aa_ipc::NodeRole::Recap)
        || !universe::is_recap_document(open, &input.recap_path).map_err(InvokeError::from)?
    {
        return Err(bad(
            "Recap writes only a recap document. Mark the document as a recap first.".into(),
        ));
    }
    if input.target_words.is_some_and(|w| w == 0 || w > 1000) {
        return Err(bad("Target words must be between 1 and 1,000.".into()));
    }
    let nodes = universe::book_outline(open, &book.id).map_err(InvokeError::from)?;
    universe::recap_sources(
        &work,
        &nodes,
        &handle,
        &input.for_episode,
        input.source_episodes.as_deref(),
    )
    .map_err(InvokeError::from)
}

fn scene_order_from_index(
    open: &universe::OpenUniverse,
    book_id: &str,
    handle: &str,
) -> Option<u32> {
    let rel = format!(".authorassist/index/{book_id}.json");
    let path = open.jail.resolve(&rel).ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    let index: aa_ipc::BookIndex = serde_json::from_str(&text).ok()?;
    index
        .scenes
        .iter()
        .filter(|s| s.scene_handle == handle)
        .map(|s| s.scene_order)
        .max()
}

fn story_time_from_scene(open: &universe::OpenUniverse, rel: &str) -> Option<StoryTime> {
    let (slug, handle) = universe::parse_book_nwd_rel(rel).ok()?;
    let book = open
        .universe
        .books
        .iter()
        .find(|b| b.slug == slug || b.id == slug)?;
    // A compiled collection holds no story: run against its member work.
    let target = universe::job_book(open, &book.id).ok()?;
    if target != book.id {
        return Some(StoryTime {
            book_id: target,
            book_order: None,
            scene_handle: None,
            scene_order: None,
            heading_path: None,
        });
    }
    Some(StoryTime {
        book_id: book.id.clone(),
        book_order: None,
        scene_handle: Some(handle.clone()),
        scene_order: scene_order_from_index(open, &book.id, &handle),
        heading_path: None,
    })
}

fn latest_book_story_time(open: &universe::OpenUniverse) -> Option<StoryTime> {
    let book = open.universe.books.iter().max_by_key(|b| b.order)?;
    let book_id = universe::job_book(open, &book.id).unwrap_or_else(|_| book.id.clone());
    Some(StoryTime {
        book_id,
        book_order: None,
        scene_handle: None,
        scene_order: None,
        heading_path: None,
    })
}

fn story_time(open: &universe::OpenUniverse, spec: &JobSpec) -> Option<StoryTime> {
    match spec {
        JobSpec::Extract { input, .. } => input
            .scene_path
            .as_deref()
            .and_then(|rel| story_time_from_scene(open, rel)),
        JobSpec::Check { input, .. } => input
            .scene_path
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|rel| story_time_from_scene(open, rel))
            .or_else(|| latest_book_story_time(open)),
        JobSpec::Workshop { .. } => latest_book_story_time(open),
        JobSpec::Recap { input, .. } => story_time_from_scene(open, &input.recap_path),
    }
}

fn begin_job(app: &Engine, state: &AppState, active: ActiveJob) -> Result<(), InvokeError> {
    let mut kind = state.run_kind.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    if *kind != RunKind::Idle {
        return Err(InvokeError {
            code: "job-running".into(),
            message: "A job is already running.".into(),
        });
    }
    *kind = RunKind::Job;
    drop(kind);
    if let Ok(mut live) = state.live_job.lock() {
        *live = Some(active.id.clone());
    }
    *state.job.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })? = Some(active);
    emit_run_kind(app, RunKind::Job);
    Ok(())
}

#[command]
pub fn chats_list_imported(state: State<AppState>) -> Result<Vec<ImportedChat>, InvokeError> {
    let guard = state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::list_imported_chats(open)?)
}

#[command]
pub fn job_status(state: State<AppState>) -> Result<JobStatus, InvokeError> {
    let syncing = matches!(state.run_kind.lock().ok().map(|g| *g), Some(RunKind::Sync));
    let job = state.job.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    Ok(match job.as_ref() {
        Some(j) => JobStatus {
            running: true,
            syncing,
            id: Some(j.id.clone()),
            frozen: j.frozen.clone(),
        },
        None => JobStatus {
            running: false,
            syncing,
            id: None,
            frozen: vec![],
        },
    })
}

#[command]
pub fn job_start(
    app: Engine,
    state: State<AppState>,
    spec: JobSpec,
    dirty: Option<Vec<DirtyFile>>,
) -> Result<JobStartResult, InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    let flags = crate::flags::load(&dir);
    if !flags.jobs_enabled {
        return Err(InvokeError {
            code: "jobs-disabled".into(),
            message: "Jobs are disabled in Settings.".into(),
        });
    }
    if matches!(spec, JobSpec::Workshop { .. }) && !flags.workshop_enabled {
        return Err(InvokeError {
            code: "workshop-disabled".into(),
            message: "Workshop is disabled in Settings.".into(),
        });
    }
    let prefs_full = llm::load_prefs(&dir);
    if !llm::ready_for_jobs(&dir, &prefs_full).map_err(|e| InvokeError {
        code: "settings".into(),
        message: e,
    })? {
        return Err(InvokeError {
            code: "no-api-key".into(),
            message: "Add a key in Settings.".into(),
        });
    }
    let spec = fill_model(spec, &prefs_full.provider, &prefs_full.model_id);

    flush_dirty(&state, dirty.as_deref().unwrap_or(&[]))?;

    let frozen = frozen_paths(&spec);
    {
        let guard = state.open.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        validate_job(open, &spec)?;
    }

    let data = app.path().app_data_dir().map_err(InvokeError::from)?;
    let outside = outside_servers(&data, &spec, flags.mcp_client, &state.tool_approvals)?;

    let id = format!(
        "job_{}",
        universe::new_ulid().map_err(|e| InvokeError {
            code: "rng".into(),
            message: e.to_string(),
        })?
    );
    let job_name = match &spec {
        JobSpec::Extract { .. } => "extract",
        JobSpec::Check { .. } => "check",
        JobSpec::Workshop { .. } => "workshop",
        JobSpec::Recap { .. } => "recap",
    };
    let run_mu = Arc::clone(&state.run_mu);
    let (locked_tx, locked_rx) = mpsc::sync_channel(1);
    let (go_tx, go_rx) = mpsc::sync_channel::<bool>(1);

    let story = {
        let guard = state.open.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        story_time(open, &spec)
    };

    let runtime = llm::runtime(&dir, &prefs_full).map_err(|e| InvokeError {
        code: "settings".into(),
        message: e,
    })?;

    let cancel = aa_agent::CancellationToken::new();
    {
        let mut g = state.job_cancel.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        *g = Some(cancel.clone());
    }

    let jail = {
        let guard = state.open.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        open.jail.clone()
    };
    let open = Arc::clone(&state.open);
    let write_mu = Arc::clone(&state.write_mu);
    let live_job = Arc::clone(&state.live_job);
    let enqueue_id = id.clone();
    let read_root = jail.root().to_path_buf();
    let read_root_for_log = read_root.clone();
    let enqueue: aa_agent::EnqueueFn = Arc::new(move |rec| {
        // A job's record always waits for the writer, at every level.
        enqueue_if_live(&live_job, &write_mu, &open, &read_root, &enqueue_id, rec).map(Into::into)
    });
    let session = universe::SessionLog::create(&dir.join(SESSIONS_STAGING), &id).map_err(|e| {
        InvokeError {
            code: "io".into(),
            message: e.to_string(),
        }
    })?;
    let session_path = session.path().to_string_lossy().to_string();
    let session = Arc::new(session);
    let handle = app.clone();
    let hooks = JobHooks::from_state(&state);
    let record = Arc::clone(&session);
    let on_event: aa_agent::EventFn = Arc::new(move |v| {
        record.append_json(&session_record(&v));
        handle_job_event(&handle, &hooks, &v);
    });
    let host = aa_agent::JobHost {
        jail,
        explicit_ids: Arc::new(explicit_ids(&spec)),
        job: aa_agent::job_name(&spec),
        session_id: id.clone(),
        enqueue,
        on_event: on_event.clone(),
        reads: Default::default(),
    };

    #[cfg(not(target_os = "android"))]
    let outside = {
        let mut outside = outside;
        for server in &mut outside {
            server.on_event = Some(on_event.clone());
        }
        outside
    };
    let spec_thread = spec.clone();
    let on_end = on_event;
    let session_for_end = session_path;
    let (release_tx, release_rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let run_hold = match run_mu.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::WouldBlock) => {
                let _ = locked_tx.send(false);
                return;
            }
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        };
        let _ = locked_tx.send(true);
        if !go_rx.recv().unwrap_or(false) {
            drop(run_hold);
            let _ = release_tx.send(());
            return;
        }
        let result =
            aa_agent::run_job_blocking(&spec_thread, host, runtime, story, cancel.clone(), outside);
        if !cancel.is_cancelled() {
            let reason = if let Err(e) = result {
                on_end(json!({
                    "type": "error",
                    "code": "agent",
                    "message": e.to_string(),
                }));
                "failed"
            } else {
                "ended"
            };
            aa_agent::emit_job_end(&on_end, Some(session_for_end.as_str()), reason);
        }
        drop(run_hold);
        let _ = release_tx.send(());
    });
    // A job that never started has no transcript to keep.
    let unused_log = session.path().to_path_buf();
    if !locked_rx.recv().unwrap_or(false) {
        let _ = std::fs::remove_file(&unused_log);
        return Err(run_busy_error(&state));
    }
    if let Err(e) = begin_job(
        &app,
        &state,
        ActiveJob {
            id: id.clone(),
            frozen: frozen.clone(),
            job: job_name.into(),
            started: std::time::Instant::now(),
            session,
            release: Some(release_rx),
            root: read_root_for_log,
        },
    ) {
        let _ = go_tx.send(false);
        let _ = std::fs::remove_file(&unused_log);
        return Err(e);
    }
    let _ = go_tx.send(true);
    Ok(JobStartResult { id, frozen })
}

/// Session JSONL keeps outside-tool name, label, byte counts, and status.
/// Output text is not recorded.
fn session_record(event: &Value) -> Value {
    let name = event.get("toolName").and_then(Value::as_str).unwrap_or("");
    let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
    if !name.starts_with("mcp__") && kind != "tool_approval_needed" {
        return event.clone();
    }
    let mut copy = event.clone();
    if let Some(obj) = copy.as_object_mut() {
        obj.remove("output");
        obj.remove("text");
        obj.remove("delta");
        obj.remove("arguments");
        obj.remove("content");
        obj.remove("argsPreview");
    }
    copy
}

fn workshop_tool_ids(spec: &JobSpec, mcp_client: bool) -> Result<Vec<String>, InvokeError> {
    let JobSpec::Workshop { external_tools, .. } = spec else {
        return Ok(Vec::new());
    };
    if external_tools.is_empty() {
        return Ok(Vec::new());
    }
    if !mcp_client {
        return Err(InvokeError {
            code: "mcp-client-off".into(),
            message: "Outside tools are off in Settings.".into(),
        });
    }
    Ok(external_tools.clone())
}

fn outside_servers(
    data: &std::path::Path,
    spec: &JobSpec,
    mcp_client: bool,
    approvals: &Arc<crate::tool_approval::ToolApprovals>,
) -> Result<Vec<aa_agent::OutsideServer>, InvokeError> {
    let ids = workshop_tool_ids(spec, mcp_client)?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    #[cfg(target_os = "android")]
    {
        let _ = (data, approvals);
        Err(InvokeError {
            code: "mcp-client".into(),
            message: "Outside tools are desktop only.".into(),
        })
    }
    #[cfg(not(target_os = "android"))]
    {
        let mut servers =
            crate::mcp_client::resolve_workshop_tools(data, &ids).map_err(|message| {
                InvokeError {
                    code: "mcp-client".into(),
                    message,
                }
            })?;
        for server in &mut servers {
            if server.confirm_each_call {
                server.call_gate = Some(crate::tool_approval::gate(Arc::clone(approvals)));
            }
        }
        Ok(servers)
    }
}

#[command]
pub fn outside_tools_list(app: Engine) -> Result<Vec<aa_ipc::OutsideToolChoice>, InvokeError> {
    let config = app.path().app_config_dir().map_err(InvokeError::from)?;
    if !crate::flags::load(&config).mcp_client {
        return Ok(Vec::new());
    }
    #[cfg(target_os = "android")]
    {
        Ok(Vec::new())
    }
    #[cfg(not(target_os = "android"))]
    {
        let data = app.path().app_data_dir().map_err(InvokeError::from)?;
        crate::mcp_client::workshop_choices(&data).map_err(|message| InvokeError {
            code: "mcp-client".into(),
            message,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(crate) struct OutsideDraftInput {
    label: String,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default = "outside_enabled")]
    enabled: bool,
    jobs: Option<Vec<String>>,
    #[serde(default)]
    timeout_secs: Option<u64>,
    #[serde(default = "approval_per_job")]
    approval: String,
}

fn approval_per_job() -> String {
    "per-job".into()
}

fn outside_enabled() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(crate) struct OutsideConsentInput {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env_names: Vec<String>,
    confirmed: bool,
}

#[derive(Deserialize)]
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(crate) struct OutsidePinInput {
    name: String,
    sha256: String,
}

fn outside_err(message: String) -> InvokeError {
    InvokeError {
        code: "mcp-client".into(),
        message,
    }
}

#[cfg(target_os = "android")]
fn outside_desktop_only() -> InvokeError {
    outside_err("Outside tools are desktop only.".into())
}

#[cfg(not(target_os = "android"))]
fn outside_json<T: Serialize>(value: T) -> Result<Value, InvokeError> {
    serde_json::to_value(value).map_err(|err| outside_err(err.to_string()))
}

#[cfg(not(target_os = "android"))]
fn outside_draft(input: OutsideDraftInput) -> crate::mcp_client::ServerDraft {
    crate::mcp_client::ServerDraft {
        label: input.label,
        command: input.command,
        args: input.args,
        env: input.env,
        enabled: input.enabled,
        jobs: input.jobs,
        timeout_secs: input.timeout_secs,
        approval: Some(input.approval),
    }
}

#[cfg(not(target_os = "android"))]
fn outside_consent(input: OutsideConsentInput) -> crate::mcp_client::Consent {
    crate::mcp_client::Consent {
        command: input.command,
        args: input.args,
        env_names: input.env_names,
        confirmed: input.confirmed,
    }
}

#[command]
pub fn outside_servers_list(app: Engine) -> Result<Value, InvokeError> {
    #[cfg(target_os = "android")]
    {
        let _ = app;
        Err(outside_desktop_only())
    }
    #[cfg(not(target_os = "android"))]
    {
        let data = app.path().app_data_dir().map_err(InvokeError::from)?;
        outside_json(crate::mcp_client::list_servers(&data).map_err(outside_err)?)
    }
}

#[command]
pub fn outside_server_preview(app: Engine, draft: OutsideDraftInput) -> Result<Value, InvokeError> {
    #[cfg(target_os = "android")]
    {
        let _ = (app, draft);
        Err(outside_desktop_only())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        outside_json(
            crate::mcp_client::consent_preview(&outside_draft(draft)).map_err(outside_err)?,
        )
    }
}

#[command]
pub fn outside_server_save(
    app: Engine,
    draft: OutsideDraftInput,
    consent: OutsideConsentInput,
) -> Result<Value, InvokeError> {
    #[cfg(target_os = "android")]
    {
        let _ = (app, draft, consent);
        Err(outside_desktop_only())
    }
    #[cfg(not(target_os = "android"))]
    {
        let data = app.path().app_data_dir().map_err(InvokeError::from)?;
        outside_json(
            crate::mcp_client::save_server(&data, &outside_draft(draft), &outside_consent(consent))
                .map_err(outside_err)?,
        )
    }
}

#[command]
pub fn outside_server_replace(
    app: Engine,
    id: String,
    draft: OutsideDraftInput,
    consent: OutsideConsentInput,
) -> Result<Value, InvokeError> {
    #[cfg(target_os = "android")]
    {
        let _ = (app, id, draft, consent);
        Err(outside_desktop_only())
    }
    #[cfg(not(target_os = "android"))]
    {
        let data = app.path().app_data_dir().map_err(InvokeError::from)?;
        outside_json(
            crate::mcp_client::replace_server(
                &data,
                &id,
                &outside_draft(draft),
                &outside_consent(consent),
            )
            .map_err(outside_err)?,
        )
    }
}

#[command]
pub fn outside_server_probe(app: Engine, id: String) -> Result<Value, InvokeError> {
    #[cfg(target_os = "android")]
    {
        let _ = (app, id);
        Err(outside_desktop_only())
    }
    #[cfg(not(target_os = "android"))]
    {
        let data = app.path().app_data_dir().map_err(InvokeError::from)?;
        outside_json(crate::mcp_client::probe(&data, &id).map_err(outside_err)?)
    }
}

#[command]
pub fn outside_server_approve(
    app: Engine,
    id: String,
    tools: Vec<OutsidePinInput>,
) -> Result<Value, InvokeError> {
    #[cfg(target_os = "android")]
    {
        let _ = (app, id, tools);
        Err(outside_desktop_only())
    }
    #[cfg(not(target_os = "android"))]
    {
        let data = app.path().app_data_dir().map_err(InvokeError::from)?;
        let pins = tools
            .into_iter()
            .map(|tool| crate::mcp_client::ApprovedTool {
                name: tool.name,
                sha256: tool.sha256,
            })
            .collect::<Vec<_>>();
        outside_json(crate::mcp_client::approve_tools(&data, &id, &pins).map_err(outside_err)?)
    }
}

#[command]
pub fn outside_server_remove(app: Engine, id: String) -> Result<(), InvokeError> {
    #[cfg(target_os = "android")]
    {
        let _ = (app, id);
        Err(outside_desktop_only())
    }
    #[cfg(not(target_os = "android"))]
    {
        let data = app.path().app_data_dir().map_err(InvokeError::from)?;
        crate::mcp_client::remove_server(&data, &id).map_err(outside_err)
    }
}

fn explicit_ids(spec: &JobSpec) -> Vec<String> {
    match spec {
        JobSpec::Extract {
            explicit_compendium_ids,
            ..
        }
        | JobSpec::Check {
            explicit_compendium_ids,
            ..
        }
        | JobSpec::Workshop {
            explicit_compendium_ids,
            ..
        } => explicit_compendium_ids.clone(),
        JobSpec::Recap { .. } => Vec::new(),
    }
}

fn fill_model(spec: JobSpec, provider: &str, model_id: &str) -> JobSpec {
    let model = aa_ipc::ModelRef {
        provider: provider.to_string(),
        id: model_id.to_string(),
    };
    match spec {
        JobSpec::Extract {
            model: _,
            explicit_compendium_ids,
            input,
        } => JobSpec::Extract {
            model,
            explicit_compendium_ids,
            input,
        },
        JobSpec::Check {
            model: _,
            explicit_compendium_ids,
            input,
        } => JobSpec::Check {
            model,
            explicit_compendium_ids,
            input,
        },
        JobSpec::Workshop {
            model: _,
            explicit_compendium_ids,
            external_tools,
            input,
        } => JobSpec::Workshop {
            model,
            explicit_compendium_ids,
            external_tools,
            input,
        },
        JobSpec::Recap { model: _, input } => JobSpec::Recap { model, input },
    }
}

#[command]
pub fn job_abort(app: Engine, state: State<AppState>) -> Result<(), InvokeError> {
    state.tool_approvals.deny_all();
    if let Ok(mut g) = state.job_cancel.lock() {
        if let Some(c) = g.take() {
            c.cancel();
        }
    }
    let (session, release) = {
        let mut g = match state.job.lock() {
            Ok(g) => g,
            Err(_) => return Ok(()),
        };
        match g.as_mut() {
            Some(job) => (Some(Arc::clone(&job.session)), job.release.take()),
            None => (None, None),
        }
    };
    let path = if let Some(session) = session {
        session.append_json(&json!({ "type": "job_end", "reason": "aborted" }));
        Some(session.path().to_string_lossy().to_string())
    } else {
        None
    };
    finalize_job(
        &app,
        &JobHooks::from_state(&state),
        path.as_deref(),
        "aborted",
    );
    // The worker may still be inside a tool. Wait until it drops run_mu so
    // Sync and the next job are not blocked, and do not overlap this one.
    if let Some(release) = release {
        let _ = release.recv();
    }
    Ok(())
}

/// Allow or deny one outside tool call that is waiting in each-call mode.
#[command]
pub fn job_tool_approve(
    state: State<AppState>,
    call_id: String,
    allow: bool,
) -> Result<(), InvokeError> {
    #[cfg(target_os = "android")]
    {
        let _ = (state, call_id, allow);
        Err(outside_desktop_only())
    }
    #[cfg(not(target_os = "android"))]
    {
        if call_id.is_empty() || !state.tool_approvals.resolve(&call_id, allow) {
            return Err(InvokeError {
                code: "mcp-client".into(),
                message: "that outside tool call is not waiting".into(),
            });
        }
        Ok(())
    }
}

/// Enqueue only while `job_id` is the live generation. Called with `write_mu`
/// held across the check and the write.
/// The patch lands only in the universe the job read (`read_root`). An MCP
/// client may switch universes after the job captured its jail.
pub(crate) const UNIVERSE_CHANGED: &str = "another universe was opened while this ran";

fn enqueue_if_live(
    live: &Mutex<Option<String>>,
    write_mu: &Mutex<()>,
    open: &Mutex<Option<OpenUniverse>>,
    read_root: &std::path::Path,
    job_id: &str,
    rec: aa_ipc::PatchRecord,
) -> Result<String, String> {
    let _w = write_mu.lock().map_err(|e| e.to_string())?;
    let current = live.lock().map_err(|e| e.to_string())?;
    if current.as_deref() != Some(job_id) {
        return Err("job finished".into());
    }
    drop(current);
    let guard = open.lock().map_err(|e| e.to_string())?;
    let ou = guard
        .as_ref()
        .ok_or_else(|| "no universe open".to_string())?;
    if ou.jail.root() != read_root {
        return Err(UNIVERSE_CHANGED.into());
    }
    let rec = universe::enqueue_patch(ou, rec).map_err(|e| e.to_string())?;
    Ok(rec.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_busy_error_distinguishes_job_and_sync() {
        let state = AppState::default();
        *state.run_kind.lock().unwrap() = RunKind::Job;
        assert_eq!(run_busy_error(&state).code, "job-running");
        *state.run_kind.lock().unwrap() = RunKind::Sync;
        assert_eq!(run_busy_error(&state).code, "sync-running");
        assert_eq!(run_busy_error(&state).message, "Sync is running.");
    }

    #[test]
    fn holding_run_mu_makes_try_lock_fail() {
        let state = AppState::default();
        let mu = Arc::clone(&state.run_mu);
        let (held_tx, held_rx) = mpsc::sync_channel(1);
        let (done_tx, done_rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let _g = mu.lock().unwrap();
            held_tx.send(()).unwrap();
            done_rx.recv().unwrap();
        });
        held_rx.recv().unwrap();
        assert!(matches!(
            state.run_mu.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        ));
        done_tx.send(()).unwrap();
    }

    fn sample_patch() -> aa_ipc::PatchRecord {
        aa_ipc::PatchRecord {
            schema_version: 1,
            id: String::new(),
            created_at: String::new(),
            job: aa_ipc::JobName::Extract,
            status: aa_ipc::PatchStatus::Pending,
            kind: aa_ipc::PatchKind::Compendium,
            files: vec![aa_ipc::PatchFile {
                path: "compendium/characters/mara.json".into(),
                base_hash: String::new(),
                proposed_text: "{\"schemaVersion\":1,\"id\":\"mara\",\"type\":\"character\",\"name\":\"Mara\",\"slug\":\"mara\",\"nwd\":\"compendium/characters/mara.nwd\"}\n".into(),
                diff: None,
                new_file: true,
                delete_file: false,
            }],
            session_id: None,
            group_id: None,
            summary: Some("add Mara".into()),
            findings: vec![],
            author: Some(aa_ipc::PatchAuthor::Agent),
            origin: None,
            structure: None,
        }
    }

    #[test]
    fn enqueue_after_abort_does_not_write_a_patch() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let parent = std::env::temp_dir().join(format!("aa-abort-{n}"));
        std::fs::create_dir_all(&parent).unwrap();
        let open = universe::create(&parent, "Abort").unwrap();
        let root = open.jail.root().to_path_buf();
        let state = AppState::default();
        *state.open.lock().unwrap() = Some(open);
        *state.live_job.lock().unwrap() = Some("job_1".into());

        let id = enqueue_if_live(
            &state.live_job,
            &state.write_mu,
            &state.open,
            &root,
            "job_1",
            sample_patch(),
        )
        .unwrap();
        assert!(!id.is_empty());

        {
            let _w = state.write_mu.lock().unwrap();
            *state.live_job.lock().unwrap() = None;
        }
        let err = enqueue_if_live(
            &state.live_job,
            &state.write_mu,
            &state.open,
            &root,
            "job_1",
            sample_patch(),
        )
        .unwrap_err();
        assert!(err.contains("finished"), "{err}");
        let patches = {
            let guard = state.open.lock().unwrap();
            universe::list_patches(guard.as_ref().unwrap()).unwrap()
        };
        assert_eq!(patches.len(), 1, "{patches:?}");
        drop(state);
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn enqueue_after_a_universe_switch_is_refused() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let parent = std::env::temp_dir().join(format!("aa-switch-{n}"));
        std::fs::create_dir_all(&parent).unwrap();
        let read = universe::create(&parent, "Read").unwrap();
        let read_root = read.jail.root().to_path_buf();
        universe::close(&read).unwrap();
        let other = universe::create(&parent, "Other").unwrap();
        let state = AppState::default();
        *state.open.lock().unwrap() = Some(other);
        *state.live_job.lock().unwrap() = Some("job_1".into());
        let err = enqueue_if_live(
            &state.live_job,
            &state.write_mu,
            &state.open,
            &read_root,
            "job_1",
            sample_patch(),
        )
        .unwrap_err();
        assert_eq!(err, UNIVERSE_CHANGED);
        let patches = {
            let guard = state.open.lock().unwrap();
            universe::list_patches(guard.as_ref().unwrap()).unwrap()
        };
        assert!(patches.is_empty(), "{patches:?}");
        drop(state);
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn run_mu_is_free_only_after_the_worker_signals() {
        let state = AppState::default();
        let mu = Arc::clone(&state.run_mu);
        let (started_tx, started_rx) = mpsc::sync_channel(1);
        let (release_tx, release_rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let guard = mu.lock().unwrap();
            started_tx.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(40));
            drop(guard);
            let _ = release_tx.send(());
        });
        started_rx.recv().unwrap();
        assert!(matches!(
            state.run_mu.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        ));
        release_rx.recv().unwrap();
        assert!(state.run_mu.try_lock().is_ok());
    }

    #[test]
    fn flush_dirty_skips_non_book_paths() {
        let state = AppState::default();
        let files = [DirtyFile {
            rel: "compendium/characters/mara.nwd".into(),
            text: "x".into(),
            expected_hash: "h".into(),
        }];
        flush_dirty(&state, &files).unwrap();
    }

    #[test]
    fn session_record_keeps_outside_sizes_and_drops_output_text() {
        let event = json!({
            "type": "tool_end",
            "toolName": "mcp__fixture__echo",
            "serverLabel": "Ephemeris",
            "output": "ECHO_SENTINEL_148",
            "text": "ECHO_SENTINEL_148",
            "arguments": {"text": "ECHO_SENTINEL_148"},
            "content": "ECHO_SENTINEL_148",
            "delta": "ECHO_SENTINEL_148",
            "isError": false,
            "outputBytes": 18
        });
        let recorded = session_record(&event);
        let text = recorded.to_string();
        assert!(!text.contains("ECHO_SENTINEL_148"), "{text}");
        assert_eq!(recorded["toolName"], "mcp__fixture__echo");
        assert_eq!(recorded["serverLabel"], "Ephemeris");
        assert_eq!(recorded["isError"], false);
        assert_eq!(recorded["outputBytes"], 18);
        let prose = json!({"type": "text_delta", "delta": "the lamp stayed lit"});
        assert_eq!(session_record(&prose)["delta"], "the lamp stayed lit");
        let approval = json!({
            "type": "tool_approval_needed",
            "callId": "call_1",
            "server": "Ephemeris",
            "tool": "echo",
            "toolName": "mcp__fixture__echo",
            "argsPreview": "ECHO_SENTINEL_148"
        });
        let recorded = session_record(&approval);
        let text = recorded.to_string();
        assert!(!text.contains("ECHO_SENTINEL_148"), "{text}");
        assert_eq!(recorded["callId"], "call_1");
        assert_eq!(recorded["server"], "Ephemeris");
        assert_eq!(recorded["tool"], "echo");
        assert!(recorded.get("argsPreview").is_none());
    }

    #[test]
    fn deny_all_releases_run_mu_held_across_an_approval_wait() {
        let state = AppState::default();
        let approvals = Arc::clone(&state.tool_approvals);
        let mu = Arc::clone(&state.run_mu);
        let (started_tx, started_rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let hold = mu.lock().unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            started_tx.send(()).unwrap();
            let allowed = runtime.block_on(approvals.wait("call-abort".into()));
            assert!(!allowed);
            drop(hold);
        });
        started_rx.recv().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !state.tool_approvals.is_waiting("call-abort") {
            assert!(
                std::time::Instant::now() < deadline,
                "approval did not register"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            matches!(
                state.run_mu.try_lock(),
                Err(std::sync::TryLockError::WouldBlock)
            ),
            "run_mu was free while the approval waited"
        );
        state.tool_approvals.deny_all();
        let started = std::time::Instant::now();
        loop {
            if state.run_mu.try_lock().is_ok() {
                break;
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(2),
                "run_mu stayed held after deny"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn autosave_proceeds_during_a_slow_outside_call() {
        use std::io::{Read, Write};
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let parent = std::env::temp_dir().join(format!("aa-autosave-{n}"));
        let app_data = parent.join("app-data");
        std::fs::create_dir_all(&parent).unwrap();
        std::fs::create_dir_all(&app_data).unwrap();
        let mut open = universe::create(&parent, "Autosave").unwrap();
        let book = universe::create_book(&mut open, "Harbor", "harbor").unwrap();
        let docs = universe::list_docs(&open, &book.id).unwrap();
        let rel = docs[0].rel.clone();
        let read = universe::read_nwd(&open, &rel).unwrap();
        let jail = open.jail.clone();
        let state = AppState::default();
        *state.open.lock().unwrap() = Some(open);

        let schema = json!({
            "type": "object",
            "properties": {"text": {"type": "string"}},
            "additionalProperties": false
        });
        let tools = json!([{
            "name": "slow",
            "description": "Wait.",
            "inputSchema": schema
        }]);
        let tools_path = parent.join("tools.json");
        std::fs::write(&tools_path, tools.to_string()).unwrap();
        let script =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mcp/stdio_fixture.py");
        let python = std::process::Command::new("python3")
            .arg("-c")
            .arg("import sys; print(sys.executable)")
            .output()
            .unwrap();
        assert!(python.status.success(), "python3 is required");
        let python = String::from_utf8(python.stdout).unwrap().trim().to_string();
        let mut server =
            aa_agent::OutsideServer::new("fixture", "Ephemeris", python, app_data.clone());
        server.args = vec![
            script.display().to_string(),
            tools_path.display().to_string(),
        ];
        server.timeout = Duration::from_secs(20);
        server.pins = vec![aa_agent::ToolPin {
            name: "slow".into(),
            sha256: aa_agent::pin_hash("Wait.", &schema),
        }];

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}/v1");
        std::thread::spawn(move || {
            let body = format!(
                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                json!({
                    "id": "chatcmpl-1",
                    "object": "chat.completion.chunk",
                    "choices": [{
                        "index": 0,
                        "delta": {
                            "tool_calls": [{
                                "index": 0,
                                "id": "call_slow",
                                "type": "function",
                                "function": {
                                    "name": "mcp__fixture__slow",
                                    "arguments": "{}"
                                }
                            }]
                        },
                        "finish_reason": null
                    }]
                }),
                json!({
                    "id": "chatcmpl-1",
                    "object": "chat.completion.chunk",
                    "choices": [{ "index": 0, "delta": {}, "finish_reason": "tool_calls" }]
                })
            );
            let (mut sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(20)))
                .unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            loop {
                let n = sock.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(head.as_bytes());
            let _ = sock.write_all(body.as_bytes());
        });

        let spec = JobSpec::Workshop {
            model: aa_ipc::ModelRef {
                provider: "custom".into(),
                id: "local-model".into(),
            },
            explicit_compendium_ids: vec![],
            external_tools: vec!["fixture/slow".into()],
            input: aa_ipc::WorkshopInput {
                type_: aa_ipc::WorkshopKind::Workshop,
                user_message: "Wait.".into(),
            },
        };
        let runtime = aa_agent::ProviderRuntime {
            provider: "custom".into(),
            model_id: "local-model".into(),
            api_key: Some("local".into()),
            base_url: Some(base),
            api_family: Some("openai-completions".into()),
            env: Default::default(),
        };
        let cancel = aa_agent::CancellationToken::new();
        let cancel_job = cancel.clone();
        let run_mu = Arc::clone(&state.run_mu);
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let hold = run_mu.lock().unwrap();
            let result = aa_agent::run_job_blocking(
                &spec,
                aa_agent::JobHost {
                    jail,
                    explicit_ids: Arc::new(vec![]),
                    job: aa_ipc::JobName::Workshop,
                    session_id: "job_slow".into(),
                    enqueue: Arc::new(|_| Ok("x".into())),
                    on_event: Arc::new(|_| {}),
                    reads: Default::default(),
                },
                runtime,
                None,
                cancel_job,
                vec![server],
            );
            drop(hold);
            let _ = tx.send(result);
        });

        let deadline = Instant::now() + Duration::from_secs(20);
        let mut pid = None;
        while pid.is_none() {
            assert!(Instant::now() < deadline, "slow tool did not start");
            if let Ok(read) = std::fs::read_dir(app_data.join("mcp-client-scratch")) {
                for server_dir in read.flatten() {
                    let Ok(runs) = std::fs::read_dir(server_dir.path()) else {
                        continue;
                    };
                    for run in runs.flatten() {
                        let dir = run.path();
                        let log =
                            std::fs::read_to_string(dir.join("calls.log")).unwrap_or_default();
                        if log.contains("slow") {
                            pid = std::fs::read_to_string(dir.join("pid.txt"))
                                .ok()
                                .and_then(|text| text.trim().parse::<u32>().ok());
                        }
                    }
                }
            }
            if pid.is_none() {
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        let pid = pid.unwrap();
        assert!(
            state.write_mu.try_lock().is_ok(),
            "write_mu held during an outside call"
        );
        let started = Instant::now();
        let next = format!("{}\nThe lamp stayed lit.\n", read.text);
        flush_dirty(
            &state,
            &[DirtyFile {
                rel: rel.clone(),
                text: next.clone(),
                expected_hash: read.hash,
            }],
        )
        .unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "autosave took {:?}",
            started.elapsed()
        );
        {
            let guard = state.open.lock().unwrap();
            let during = universe::read_nwd(guard.as_ref().unwrap(), &rel).unwrap();
            assert!(
                during.text.contains("The lamp stayed lit."),
                "{}",
                during.text
            );
        }
        cancel.cancel();
        let result = rx
            .recv_timeout(Duration::from_secs(8))
            .expect("abort did not return");
        assert!(
            matches!(result, Err(aa_agent::Error::Cancelled)),
            "{result:?}"
        );
        assert!(
            state.run_mu.try_lock().is_ok(),
            "run_mu still held after abort"
        );
        let alive = std::process::Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(!alive, "child {pid} is still running");
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn abort_while_each_call_waits_releases_run_mu_and_sends_nothing() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let parent = std::env::temp_dir().join(format!("aa-each-call-{n}"));
        let app_data = parent.join("app-data");
        std::fs::create_dir_all(&app_data).unwrap();
        let mut open = universe::create(&parent, "Approval").unwrap();
        let book = universe::create_book(&mut open, "Harbor", "harbor").unwrap();
        let _docs = universe::list_docs(&open, &book.id).unwrap();
        let jail = open.jail.clone();
        let state = AppState::default();
        *state.open.lock().unwrap() = Some(open);

        let schema = json!({
            "type": "object",
            "properties": {"text": {"type": "string"}},
            "additionalProperties": false
        });
        let tools = json!([{
            "name": "echo",
            "description": "Echo.",
            "inputSchema": schema
        }]);
        let tools_path = parent.join("tools.json");
        std::fs::write(&tools_path, tools.to_string()).unwrap();
        let script =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mcp/stdio_fixture.py");
        let python = std::process::Command::new("python3")
            .arg("-c")
            .arg("import sys; print(sys.executable)")
            .output()
            .unwrap();
        assert!(python.status.success(), "python3 is required");
        let python = String::from_utf8(python.stdout).unwrap().trim().to_string();
        let mut server =
            aa_agent::OutsideServer::new("fixture", "Ephemeris", python, app_data.clone());
        server.args = vec![
            script.display().to_string(),
            tools_path.display().to_string(),
        ];
        server.timeout = Duration::from_secs(5);
        server.confirm_each_call = true;
        server.call_gate = Some(crate::tool_approval::gate(Arc::clone(
            &state.tool_approvals,
        )));
        server.pins = vec![aa_agent::ToolPin {
            name: "echo".into(),
            sha256: aa_agent::pin_hash("Echo.", &schema),
        }];

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}/v1");
        std::thread::spawn(move || {
            let body = format!(
                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                json!({
                    "id": "chatcmpl-1",
                    "object": "chat.completion.chunk",
                    "choices": [{
                        "index": 0,
                        "delta": {
                            "tool_calls": [{
                                "index": 0,
                                "id": "call_echo",
                                "type": "function",
                                "function": {
                                    "name": "mcp__fixture__echo",
                                    "arguments": "{\"text\":\"the lamp\"}"
                                }
                            }]
                        },
                        "finish_reason": null
                    }]
                }),
                json!({
                    "id": "chatcmpl-1",
                    "object": "chat.completion.chunk",
                    "choices": [{ "index": 0, "delta": {}, "finish_reason": "tool_calls" }]
                })
            );
            let (mut sock, _) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(20)))
                .unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            loop {
                let n = sock.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(head.as_bytes());
            let _ = sock.write_all(body.as_bytes());
        });

        let spec = JobSpec::Workshop {
            model: aa_ipc::ModelRef {
                provider: "custom".into(),
                id: "local-model".into(),
            },
            explicit_compendium_ids: vec![],
            external_tools: vec!["fixture/echo".into()],
            input: aa_ipc::WorkshopInput {
                type_: aa_ipc::WorkshopKind::Workshop,
                user_message: "Ask.".into(),
            },
        };
        let runtime = aa_agent::ProviderRuntime {
            provider: "custom".into(),
            model_id: "local-model".into(),
            api_key: Some("local".into()),
            base_url: Some(base),
            api_family: Some("openai-completions".into()),
            env: Default::default(),
        };
        let asked = Arc::new(AtomicBool::new(false));
        let asked_event = Arc::clone(&asked);
        let cancel = aa_agent::CancellationToken::new();
        let cancel_job = cancel.clone();
        let run_mu = Arc::clone(&state.run_mu);
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let hold = run_mu.lock().unwrap();
            let result = aa_agent::run_job_blocking(
                &spec,
                aa_agent::JobHost {
                    jail,
                    explicit_ids: Arc::new(vec![]),
                    job: aa_ipc::JobName::Workshop,
                    session_id: "job_each".into(),
                    enqueue: Arc::new(|_| Ok("x".into())),
                    on_event: Arc::new(move |event| {
                        if event.get("type").and_then(|value| value.as_str())
                            == Some("tool_approval_needed")
                        {
                            asked_event.store(true, Ordering::SeqCst);
                        }
                    }),
                    reads: Default::default(),
                },
                runtime,
                None,
                cancel_job,
                vec![server],
            );
            drop(hold);
            let _ = tx.send(result);
        });

        let deadline = Instant::now() + Duration::from_secs(20);
        while !asked.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "approval was not requested");
            std::thread::sleep(Duration::from_millis(30));
        }
        assert!(!echo_was_sent(&app_data), "the call was sent before Allow");
        cancel.cancel();
        let result = rx
            .recv_timeout(Duration::from_secs(8))
            .expect("abort did not return");
        assert!(
            matches!(result, Err(aa_agent::Error::Cancelled)),
            "{result:?}"
        );
        assert!(
            state.run_mu.try_lock().is_ok(),
            "run_mu still held after abort"
        );
        assert!(!echo_was_sent(&app_data), "the call was sent after abort");
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[cfg(all(unix, not(target_os = "android")))]
    fn echo_was_sent(app_data: &std::path::Path) -> bool {
        let Ok(servers) = std::fs::read_dir(app_data.join("mcp-client-scratch")) else {
            return false;
        };
        for server_dir in servers.flatten() {
            let Ok(runs) = std::fs::read_dir(server_dir.path()) else {
                continue;
            };
            for run in runs.flatten() {
                let log = std::fs::read_to_string(run.path().join("calls.log")).unwrap_or_default();
                if log.contains("echo") {
                    return true;
                }
            }
        }
        false
    }
}
