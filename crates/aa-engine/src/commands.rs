use aa_engine_macros::command;
use std::fs;
use std::path::{Path, PathBuf};

use crate::host::{Engine, State};
use aa_ipc::{
    ApplyRemainingReport, AttributionOp, AttributionReason, AttributionSource, BookBoard, BookDto,
    BookIndex, CommitChats, CompendiumEntry, CompendiumMeta, CompendiumRead, CompendiumResolved,
    ConflictedPath, ContactProfile, DiagSnapshot, DirtyFile, DocStub, FactRetarget, FeatureFlags,
    HoldingsItem, HoldingsTree, InstallmentSpec, InstallmentWritten, ItemCreate, ItemDto,
    ItemSplit, ItemSplitResult, LibraryCaseDto, ManuscriptSpec, NwdRead, OrphanNwd, PatchPreview,
    PatchRecord, ProviderConfig, ProviderStatus, Publication, ReadingOrderRow, ReleaseChange,
    ReleaseRow, ResolvedFile, SeriesRef, SpellDialect, SpellHit, SyncChip, SyncMode, SyncReport,
    SyncStatus, Universe, UniverseDto, UniverseSettings, WorkInfo, WorkMeta, WorkPreset,
    WorkStatus, WriteAck,
};
use universe::{self, OpenUniverse};

use crate::error::InvokeError;
use crate::jobs;
use crate::llm;
use crate::state::AppState;

fn recents_path(app: &Engine) -> Result<PathBuf, InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    Ok(dir.join("recents.json"))
}

/// App-owned replica home: desktop `$XDG_DATA_HOME/.../universes/`;
/// Android app-private files (`app_data_dir()/universes/`).
fn universes_dir(app: &Engine) -> Result<PathBuf, InvokeError> {
    let dir = app.path().app_data_dir().map_err(InvokeError::from)?;
    let dir = dir.join("universes");
    fs::create_dir_all(&dir).map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })?;
    Ok(dir)
}

fn remember(app: &Engine, open: &OpenUniverse) -> Result<(), InvokeError> {
    let _ = universe::touch_recents(recents_path(app)?, open)?;
    Ok(())
}

fn swap_open(state: &AppState, next: OpenUniverse) -> Result<OpenUniverse, InvokeError> {
    stop_watch(state);
    let mut guard = state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    if let Some(prev) = guard.take() {
        let _ = universe::close(&prev);
    }
    *guard = Some(next.clone());
    Ok(next)
}

/// Flush-independent lock release used by `universe_close` and window teardown.
pub(crate) fn close_open_universe(state: &AppState) {
    stop_watch(state);
    cancel_job(state);
    release_open_locks(&state.open);
}

/// Drop the open universe's on-disk locks. A command may hold the session
/// mutex for a short write, so wait briefly instead of leaving the lock behind
/// when a stop signal and that write overlap.
pub(crate) fn release_open_locks(open: &std::sync::Mutex<Option<OpenUniverse>>) {
    let started = std::time::Instant::now();
    loop {
        let guard = match open.try_lock() {
            Ok(guard) => Some(guard),
            Err(std::sync::TryLockError::Poisoned(err)) => Some(err.into_inner()),
            Err(std::sync::TryLockError::WouldBlock)
                if started.elapsed() < std::time::Duration::from_millis(750) =>
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
                continue;
            }
            Err(std::sync::TryLockError::WouldBlock) => None,
        };
        if let Some(mut guard) = guard {
            if let Some(prev) = guard.take() {
                let _ = universe::close(&prev);
            }
        }
        return;
    }
}

fn cancel_job(state: &AppState) {
    if let Ok(mut g) = state.job_cancel.lock() {
        if let Some(c) = g.take() {
            c.cancel();
        }
    }
}

/// A universe switch or close drops the open one; never while Sync, a backup,
/// or a restore is using it.
fn refuse_during_sync(state: &AppState) -> Result<(), InvokeError> {
    let kind = *state.run_kind.lock().unwrap_or_else(|err| err.into_inner());
    if kind == crate::state::RunKind::Sync {
        // Same code as `jobs::lock_run`, which the UI already reads as "syncing".
        return Err(InvokeError {
            code: "sync-running".into(),
            message: "Sync is running.".into(),
        });
    }
    Ok(())
}

fn stop_watch(state: &AppState) {
    if let Ok(mut g) = state.watcher.lock() {
        *g = None;
    }
}

fn start_watch(app: &Engine, state: &AppState, root: &Path) {
    stop_watch(state);
    match crate::watch::start(app.clone(), root.to_path_buf(), state.own_writes.clone()) {
        Ok(w) => {
            if let Ok(mut g) = state.watcher.lock() {
                *g = Some(w);
            }
            state.diag.info("watch", "filesystem watcher started");
        }
        Err(e) => state.diag.warn("watch", &e),
    }
}

fn ensure_log_dir(app: &Engine, state: &AppState) {
    if let Ok(dir) = app.path().app_config_dir() {
        state.diag.set_log_dir(dir.join("logs"));
    }
}

fn note_nwd_write(state: &AppState, rel: &str) {
    state.own_writes.note(rel);
    if let Ok((slug, _)) = universe::parse_book_nwd_rel(rel) {
        state
            .own_writes
            .note(&format!("books/{slug}/nwProject.nwx"));
        state.own_writes.note(&format!("books/{slug}/ToC.txt"));
    } else if rel.replace('\\', "/").starts_with("holdings/content/") {
        state.own_writes.note("holdings/nwProject.nwx");
        state.own_writes.note("holdings/ToC.txt");
    }
}

fn settings_dir(app: &Engine) -> Result<PathBuf, InvokeError> {
    app.path().app_config_dir().map_err(InvokeError::from)
}

/// The app's config, data, local-data, and log folders, canonical where they
/// exist. Same set the MCP host keeps outside paths away from.
pub(crate) fn window_private_dirs(app: &Engine) -> Vec<PathBuf> {
    let paths = app.path();
    [
        paths.app_config_dir(),
        paths.app_data_dir(),
        paths.app_local_data_dir(),
        paths.app_log_dir(),
    ]
    .into_iter()
    .filter_map(Result::ok)
    .map(|dir| fs::canonicalize(&dir).unwrap_or(dir))
    .collect()
}

/// A path the window passes for an import (`src`) or export (`dest`) may not
/// be in the app's own folders (keys, MCP registry, replicas). A script in the
/// webview can send any string; a dialog-picked path lands elsewhere.
pub(crate) fn refuse_window_path(app: &Engine, key: &str, raw: &str) -> Result<(), InvokeError> {
    crate::mcp_host::refuse_app_private(&window_private_dirs(app), key, raw).map_err(|message| {
        InvokeError {
            code: "path".into(),
            message,
        }
    })
}

fn settings_err(message: String) -> InvokeError {
    InvokeError {
        code: "settings".into(),
        message,
    }
}

// A synchronous command runs on the GTK main thread. Disk work on that thread
// stops the window answering, and the desktop offers to force-stop the app.
#[command(background)]
pub fn universe_open(
    app: Engine,
    state: State<AppState>,
    id: String,
    clear_lock: Option<bool>,
) -> Result<UniverseDto, InvokeError> {
    refuse_during_sync(&state)?;
    cancel_job(&state);
    ensure_log_dir(&app, &state);
    // write_mu through the swap, as an MCP switch holds it: a Library delete
    // of this universe cannot run between the open and the swap.
    let _write = state.write_mu.lock().unwrap_or_else(|err| err.into_inner());
    let open = universe::open_id(universes_dir(&app)?, &id, clear_lock.unwrap_or(false))?;
    remember(&app, &open)?;
    let open = swap_open(&state, open)?;
    window_caught_up(&state);
    start_watch(&app, &state, open.root());
    state.diag.info("universe", "opened");
    Ok(open.dto())
}

/// Switch the open universe to an id this install already has.
///
/// MCP calls this. It does not take a path, does not clear a lock, and does
/// not cancel a job or a sync. The same id already open is returned as it is.
#[cfg(not(target_os = "android"))]
pub(crate) fn open_known_universe(
    app: &Engine,
    state: &AppState,
    id: &str,
) -> Result<UniverseDto, InvokeError> {
    {
        let guard = state.open.lock().map_err(|err| InvokeError {
            code: "lock".into(),
            message: err.to_string(),
        })?;
        if let Some(open) = guard.as_ref() {
            if open.universe.id == id {
                return Ok(open.dto());
            }
        }
    }
    // write_mu then run_kind, held through the swap, so a job or a save cannot start in between.
    let dto = {
        let _write = state.write_mu.lock().unwrap_or_else(|err| err.into_inner());
        let kind = state.run_kind.lock().unwrap_or_else(|err| err.into_inner());
        match *kind {
            crate::state::RunKind::Sync => {
                return Err(InvokeError {
                    code: "busy".into(),
                    message: "Sync is running.".into(),
                });
            }
            crate::state::RunKind::Job => {
                return Err(InvokeError {
                    code: "busy".into(),
                    message: "A job is running.".into(),
                });
            }
            crate::state::RunKind::Idle => {}
        }
        let recents = universe::load_recents(recents_path(app)?)?;
        let library = universe::list_library(universes_dir(app)?, &recents)?;
        if !library.iter().any(|case| case.id == id) {
            return Err(InvokeError {
                code: "not_found".into(),
                message: "That universe is not in this app.".into(),
            });
        }
        ensure_log_dir(app, state);
        let open = universe::open_id(universes_dir(app)?, id, false)?;
        remember(app, &open)?;
        // Until the window reloads, its writes are for the old universe. Set
        // before the swap takes the open lock, so a command that checks the
        // flag under that lock never acts on the new universe by mistake.
        state
            .window_behind
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let open = match swap_open(state, open) {
            Ok(open) => open,
            Err(err) => {
                window_caught_up(state);
                return Err(err);
            }
        };
        start_watch(app, state, open.root());
        state.diag.info("universe", "opened");
        open.dto()
    };
    // The window did not ask for this switch; tell it to follow.
    let _ = app.emit(
        "universe:switched",
        UniverseSwitched {
            id: dto.universe.id.clone(),
        },
    );
    Ok(dto)
}

/// Payload of `universe:switched`: an MCP connection opened another universe.
#[cfg(not(target_os = "android"))]
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct UniverseSwitched {
    id: String,
}

#[command(background)]
pub fn universe_create(
    app: Engine,
    state: State<AppState>,
    name: String,
) -> Result<UniverseDto, InvokeError> {
    refuse_during_sync(&state)?;
    cancel_job(&state);
    ensure_log_dir(&app, &state);
    // write_mu through the swap, as `universe_open` holds it: a switch or a
    // Library delete cannot land between the create and the swap.
    let _write = state.write_mu.lock().unwrap_or_else(|err| err.into_inner());
    let open = universe::create(universes_dir(&app)?, &name)?;
    remember(&app, &open)?;
    let open = swap_open(&state, open)?;
    window_caught_up(&state);
    start_watch(&app, &state, open.root());
    state.diag.info("universe", "created");
    Ok(open.dto())
}

/// Bring a universe this app does not have yet down from its Git remote. It
/// keeps its id, so Sync and Restore treat it as the same universe.
///
/// This adds it to the Library and does not switch to it: the window then
/// opens it with `universe_open`, which saves and closes what was open.
#[command(background)]
pub fn universe_open_remote(
    app: Engine,
    state: State<AppState>,
    url: String,
) -> Result<UniverseDto, InvokeError> {
    refuse_during_sync(&state)?;
    let url = url.trim();
    if url.is_empty() {
        return Err(InvokeError {
            code: "need-remote".into(),
            message: "Enter the Git address.".into(),
        });
    }
    ensure_log_dir(&app, &state);
    let data = app.path().app_data_dir().map_err(InvokeError::from)?;
    let universes = universes_dir(&app)?;
    // Removed on every return below, unless it was adopted.
    let staging = crate::scratch::Staging::new(&data).map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })?;
    let staged = staging.path();
    // No lock is held here: this is network I/O.
    download_universe(&app, staged, url).map_err(|e| without_credentials(e.into(), url))?;
    if !staged.join("universe.json").is_file() {
        return Err(InvokeError {
            code: "not-a-universe".into(),
            message: "This remote does not hold an AuthorAssist universe.".into(),
        });
    }
    let name = universe::load_doc(staged)?.name;
    // write_mu from the "already here?" check through the move, so nothing else
    // in this app adds or deletes that universe in between.
    let _write = state.write_mu.lock().unwrap_or_else(|err| err.into_inner());
    let adopted = universe::adopt(staged, &universes).map_err(|err| match err {
        universe::Error::AlreadyExists(_) => InvokeError {
            code: "already-here".into(),
            message: format!(
                "\"{name}\" is already on this computer. Open it from the Library, then use Get latest."
            ),
        },
        err => err.into(),
    })?;
    let dto = adopted.dto();
    let _ = universe::close(&adopted);
    state.diag.info("universe", "added from a remote");
    Ok(dto)
}

/// Bring a universe this app does not have yet in from a folder made by
/// `universe_export`. The folder is only read, and the app keeps its own copy.
///
/// The files go through the same copy and checks as Restore, so the folder
/// cannot bring a `.git` folder, a lock, or a key file with it. Like
/// `universe_open_remote`, it does not switch: the window then opens it.
#[command(background)]
pub fn universe_open_folder(
    app: Engine,
    state: State<AppState>,
    src: String,
) -> Result<UniverseDto, InvokeError> {
    refuse_during_sync(&state)?;
    refuse_window_path(&app, "src", &src)?;
    ensure_log_dir(&app, &state);
    let src = Path::new(&src);
    if !src.join("universe.json").is_file() {
        return Err(InvokeError {
            code: "not-a-universe".into(),
            message: "That folder is not an exported universe. Choose the folder that Export universe made; it is named after the universe.".into(),
        });
    }
    let data = app.path().app_data_dir().map_err(InvokeError::from)?;
    let universes = universes_dir(&app)?;
    let staging = crate::scratch::Staging::new(&data).map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })?;
    // No lock is held here: the folder may be on a slow disk.
    let staged = staging.path();
    universe::restore_replica_files(staged, src)?;
    let name = universe::load_doc(staged)?.name;
    let _write = state.write_mu.lock().unwrap_or_else(|err| err.into_inner());
    let adopted = universe::adopt(staged, &universes).map_err(|err| match err {
        universe::Error::AlreadyExists(_) => InvokeError {
            code: "already-here".into(),
            message: format!(
                "\"{name}\" is already on this computer, so nothing was copied. Open it from the Library."
            ),
        },
        err => err.into(),
    })?;
    let dto = adopted.dto();
    let _ = universe::close(&adopted);
    state.diag.info("universe", "added from a folder");
    Ok(dto)
}

fn download_universe(app: &Engine, root: &Path, url: &str) -> Result<(), git_sync::Error> {
    git_sync::init(root)?;
    git_sync::set_remote(root, url)?;
    git_sync::fetch_with(root, &sync_creds(app, root))?;
    // A new repository has no commit of its own, so this checks out the remote.
    git_sync::integrate(root)?;
    Ok(())
}

/// Keep a password or token typed into the address out of the error text.
fn without_credentials(mut err: InvokeError, url: &str) -> InvokeError {
    let userinfo = url
        .split_once("://")
        .filter(|(scheme, _)| scheme.starts_with("http"))
        .and_then(|(_, rest)| rest.split('/').next())
        .and_then(|authority| authority.rsplit_once('@'))
        .map(|(userinfo, _)| userinfo);
    if let Some(userinfo) = userinfo {
        err.message = err.message.replace(url, "the Git address");
        let password = userinfo.split_once(':').map(|(_, password)| password);
        for secret in [Some(userinfo), password].into_iter().flatten() {
            if secret.len() >= 4 {
                err.message = err.message.replace(secret, "***");
            }
        }
    }
    err
}

#[command(background)]
pub fn universe_list_recents(app: Engine) -> Result<Vec<LibraryCaseDto>, InvokeError> {
    // The Library loads at startup: clear what a crashed download left.
    if let Ok(data) = app.path().app_data_dir() {
        crate::scratch::sweep_staging(&data);
    }
    if let Ok(config) = app.path().app_config_dir() {
        universe::sweep_chat_staging(
            &config.join(crate::jobs::SESSIONS_STAGING),
            &universes_dir(&app)?,
            std::time::SystemTime::now(),
        );
    }
    let recents = universe::load_recents(recents_path(&app)?)?;
    Ok(universe::list_library(universes_dir(&app)?, &recents)?)
}

#[command]
pub fn universe_clear_lock(app: Engine, id: String) -> Result<(), InvokeError> {
    let root = universe::replica_path(universes_dir(&app)?, &id)?;
    universe::UniverseLock::clear(root)?;
    Ok(())
}

/// Rename a universe from the Library. The open universe is renamed in place;
/// another one takes its lock first, so one open elsewhere is refused like
/// opening it.
#[command]
pub fn universe_rename(
    app: Engine,
    state: State<AppState>,
    id: String,
    name: String,
) -> Result<String, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    if let Some(open) = guard.as_mut().filter(|open| open.universe.id == id) {
        let name = universe::rename_open_universe(open, &name)?;
        let _ = universe::touch_recents(recents_path(&app)?, open);
        return Ok(name);
    }
    drop(guard);
    Ok(universe::rename_universe(universes_dir(&app)?, &id, &name)?)
}

/// Copy a whole universe, open or not, to a new folder inside `dest`. Returns
/// that folder. An earlier export there is replaced only with `replace`.
///
/// Attribution records stay in app data (`docs/addressing-ai.md`). `write_mu`
/// covers the copy to scratch, not the copy to the writer's disk.
#[command(background)]
pub fn universe_export(
    app: Engine,
    state: State<AppState>,
    id: String,
    dest: String,
    replace: Option<bool>,
) -> Result<String, InvokeError> {
    refuse_window_path(&app, "dest", &dest)?;
    let scratch = crate::scratch::Scratch::new("universe").map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })?;
    let staged = {
        let _write = state.lock_window_write()?;
        let guard = lock_open(&state)?;
        match guard.as_ref().filter(|open| open.universe.id == id) {
            Some(open) => universe::stage_export(open, scratch.path())?,
            None => {
                drop(guard);
                universe::stage_closed_export(&universes_dir(&app)?, &id, scratch.path())?
            }
        }
    };
    let written = staged
        .place(Path::new(&dest), replace.unwrap_or(false))
        .map_err(|err| match err {
            universe::Error::ExportDestExists(path) => InvokeError {
                code: "export-dest-exists".into(),
                message: format!(
                    "{} already exists and is not an earlier export of this universe. It was left as it is. Choose another folder.",
                    path.display()
                ),
            },
            err => err.into(),
        })?;
    state.diag.info("universe", "exported to a folder");
    Ok(written.display().to_string())
}

/// Delete a universe's local replica. `confirm_name` must be its name. The
/// writer's Git remote, S3 snapshots, and Drive folder stay.
///
/// `run_mu` is held throughout, so no job, story turn, or Sync runs during the
/// delete; one already running refuses it. The open universe is closed first,
/// as `universe_close` does (the lease is released outside `write_mu`). The
/// open check and the removal then share one `write_mu` hold, and
/// `universe_open` takes `write_mu` too, so nothing opens this universe
/// between them.
#[command(background)]
pub fn universe_delete(
    app: Engine,
    state: State<AppState>,
    id: String,
    confirm_name: String,
) -> Result<(), InvokeError> {
    let dir = universes_dir(&app)?;
    let _run = match state.run_mu.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::WouldBlock) => {
            return Err(crate::jobs::run_busy_error(&state));
        }
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
    };
    refuse_during_sync(&state)?;
    let open_root = {
        let _write = state.lock_window_write()?;
        let guard = lock_open(&state)?;
        guard
            .as_ref()
            .filter(|open| open.universe.id == id)
            .map(|open| open.root().to_path_buf())
    };
    if let Some(root) = &open_root {
        // Network I/O: no write_mu.
        release_lease_if_held(&app, root, true);
    }
    {
        let _write = state.lock_window_write()?;
        if open_root.is_some() && repo_root(&state).ok() == open_root {
            close_open_universe(&state);
        }
        let still_open = lock_open(&state)?
            .as_ref()
            .is_some_and(|open| open.universe.id == id);
        if still_open {
            return Err(InvokeError {
                code: "universe-open".into(),
                message: "This universe is open. Close it before deleting it.".into(),
            });
        }
        universe::delete_universe(&dir, &id, &confirm_name)?;
    }
    let _ = universe::forget_recent(recents_path(&app)?, &id);
    if let Ok(config) = app.path().app_config_dir() {
        crate::agent::forget_activity(&config, &id);
    }
    state.diag.info("universe", "deleted");
    Ok(())
}

#[command]
pub fn universe_current(state: State<AppState>) -> Result<UniverseDto, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(open.dto())
}

#[command]
pub fn universe_close(app: Engine, state: State<AppState>) -> Result<(), InvokeError> {
    // Window close treats an error as best effort and still closes; the
    // Library keeps the universe open and shows the message.
    refuse_during_sync(&state)?;
    // write_mu serializes this with an MCP switch. While a switch waits for
    // the window, the open universe is not the one the window means to close:
    // close it, but leave its lease alone.
    let (behind, root) = {
        let _w = state.write_mu.lock().unwrap_or_else(|err| err.into_inner());
        (
            state.refuse_window_behind().is_err(),
            repo_root(&state).ok(),
        )
    };
    if !behind {
        if let Some(root) = &root {
            // Network I/O: no write_mu.
            release_lease_if_held(&app, root, true);
        }
    }
    {
        let _w = state.write_mu.lock().unwrap_or_else(|err| err.into_inner());
        // A switch during the lease release opened another universe; leave it.
        if behind || repo_root(&state).ok() == root {
            close_open_universe(&state);
            window_caught_up(&state);
        }
    }
    Ok(())
}

/// Reading-copy EPUB. `language` is a BCP 47 tag for this export only;
/// empty means `en`, and the book does not store it.
#[command(background)]
pub fn epub_export(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    dest: String,
    language: Option<String>,
) -> Result<aa_ipc::EpubExport, InvokeError> {
    refuse_window_path(&app, "dest", &dest)?;
    export_epub_snapshotted(&state, &book_id, &dest, language.as_deref())
}

/// `epub_export` minus the window checks. The title sync and the read of the book
/// run under `write_mu` (`universe::snapshot_epub`). The lock is dropped before
/// the EPUB is built, which reads only that snapshot (#606).
pub(crate) fn export_epub_snapshotted(
    state: &AppState,
    book_id: &str,
    dest: &str,
    language: Option<&str>,
) -> Result<aa_ipc::EpubExport, InvokeError> {
    let scratch = crate::scratch::Scratch::new("epub").map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })?;
    let snapshot = {
        let _write = lock_write(state)?;
        let mut guard = lock_open(state)?;
        let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
        universe::snapshot_epub(open, book_id, dest, language, scratch.path().join("snap"))?
    };
    #[cfg(test)]
    crate::state::snapshot_gate::run();
    let written = snapshot.write()?;
    Ok(aa_ipc::EpubExport {
        epub: written.epub.display().to_string(),
        warnings: written.warnings,
    })
}

// `app` joined the window's own arguments for the app-folder check.
#[allow(clippy::too_many_arguments)]
#[command(background)]
pub fn interchange_export(
    app: Engine,
    state: State<AppState>,
    format: String,
    dest: String,
    keys: Vec<String>,
    page: Option<universe::PageSize>,
    language: Option<String>,
    subtitle: Option<String>,
    hide_hidden: Option<bool>,
) -> Result<String, InvokeError> {
    refuse_window_path(&app, "dest", &dest)?;
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let fmt = universe::InterchangeFormat::parse(&format)?;
    let options = universe::ExportOptions {
        page,
        language,
        subtitle,
    };
    if hide_hidden.unwrap_or(false) {
        match universe::interchange_export_hiding_hidden(open, fmt, dest, &keys, &options) {
            Ok((path, skipped)) => {
                let mut text = path.display().to_string();
                if skipped {
                    text.push_str(" — left out pages hidden from AI");
                }
                for warning in universe::interchange_export_warnings(open, &keys)? {
                    text.push_str(" — ");
                    text.push_str(&warning);
                }
                return Ok(text);
            }
            Err(universe::Error::EmptySelection) => {
                return Ok("left out pages hidden from AI".into());
            }
            Err(err) => return Err(err.into()),
        }
    }
    let path = universe::interchange_export_with(open, fmt, dest, &keys, &options)?;
    let mut text = path.display().to_string();
    for warning in universe::interchange_export_warnings(open, &keys)? {
        text.push_str(" — ");
        text.push_str(&warning);
    }
    Ok(text)
}

/// Contact details for standard manuscript format, from app-data.
#[command]
pub fn contact_profile_get(app: Engine) -> Result<ContactProfile, InvokeError> {
    Ok(universe::load_contact_profile(&settings_dir(&app)?)?)
}

/// Save contact details to app-data. Never the replica (FDD7).
#[command]
pub fn contact_profile_set(
    app: Engine,
    state: State<AppState>,
    profile: ContactProfile,
) -> Result<(), InvokeError> {
    let replica = repo_root(&state).ok();
    Ok(universe::save_contact_profile(
        &settings_dir(&app)?,
        replica.as_deref(),
        &profile,
    )?)
}

/// App-data record of the last exported release number per universe and work.
fn installment_log(app: &Engine) -> Result<PathBuf, InvokeError> {
    Ok(settings_dir(app)?.join("installment-exports.json"))
}

fn installment_key(state: &State<AppState>, book_id: &str) -> Result<String, InvokeError> {
    let guard = lock_open(state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(format!("{}/{book_id}", open.universe.id))
}

fn read_installment_log(app: &Engine) -> serde_json::Map<String, serde_json::Value> {
    installment_log(app)
        .ok()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Highest release number already exported for this work, or 0.
#[command]
pub fn installment_last(
    app: Engine,
    state: State<AppState>,
    book_id: String,
) -> Result<u32, InvokeError> {
    let key = installment_key(&state, &book_id)?;
    Ok(read_installment_log(&app)
        .get(&key)
        .and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0))
}

/// One file per episode in release order, outside the replica.
#[command(background)]
pub fn installment_export(
    app: Engine,
    state: State<AppState>,
    spec: InstallmentSpec,
    dest: String,
) -> Result<InstallmentWritten, InvokeError> {
    refuse_window_path(&app, "dest", &dest)?;
    let written = {
        let guard = lock_open(&state)?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        universe::export_installments(open, &spec, Path::new(&dest))?
    };
    if let Some(last) = written.last_number {
        let key = installment_key(&state, &spec.book_id)?;
        let mut log = read_installment_log(&app);
        let prev = log.get(&key).and_then(|v| v.as_u64()).unwrap_or(0);
        log.insert(key, serde_json::json!(prev.max(u64::from(last))));
        let path = installment_log(&app)?;
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let text = serde_json::to_string_pretty(&log).unwrap_or_else(|_| "{}".into());
        let _ = fs::write(path, text);
    }
    Ok(written)
}

/// One work in standard manuscript format (DOCX or ODT), outside the replica.
#[command(background)]
pub fn manuscript_export(
    app: Engine,
    state: State<AppState>,
    spec: ManuscriptSpec,
    dest: String,
) -> Result<String, InvokeError> {
    refuse_window_path(&app, "dest", &dest)?;
    let profile = universe::load_contact_profile(&settings_dir(&app)?)?;
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let path = universe::export_manuscript(open, &spec, &profile, Path::new(&dest))?;
    Ok(path.display().to_string())
}

#[command]
pub fn interchange_preview(
    state: State<AppState>,
    format: String,
    src: String,
) -> Result<aa_ipc::InterchangePreview, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let fmt = universe::InterchangeFormat::parse(&format)?;
    Ok(universe::interchange_preview(open, fmt, src)?)
}

#[command(background)]
pub fn interchange_import(
    app: Engine,
    state: State<AppState>,
    format: String,
    src: String,
    spec: aa_ipc::InterchangeImportSpec,
) -> Result<aa_ipc::InterchangeImportResult, InvokeError> {
    refuse_window_path(&app, "src", &src)?;
    let _write = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    let fmt = universe::InterchangeFormat::parse(&format)?;
    let out = universe::interchange_import(open, fmt, src, &spec)?;
    crate::attr::mark_imported(&app, open, &out.rels);
    Ok(out)
}

fn lock_open(
    state: &AppState,
) -> Result<std::sync::MutexGuard<'_, Option<OpenUniverse>>, InvokeError> {
    state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })
}

fn lock_run<'a>(app: &Engine, state: &'a AppState) -> Result<jobs::SyncGuard<'a>, InvokeError> {
    jobs::lock_run(app, state)
}

fn lock_write(state: &AppState) -> Result<std::sync::MutexGuard<'_, ()>, InvokeError> {
    state.lock_window_write()
}

/// The window chose (or reloaded to) the universe that is open now.
fn window_caught_up(state: &AppState) {
    state
        .window_behind
        .store(false, std::sync::atomic::Ordering::SeqCst);
}

/// The window reloaded after `universe:switched`; its writes are allowed again.
#[command]
pub fn universe_follow(state: State<AppState>) {
    window_caught_up(&state);
}

fn repo_root(state: &AppState) -> Result<std::path::PathBuf, InvokeError> {
    let guard = lock_open(state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(open.root().to_path_buf())
}

/// After Sync rewrites the replica, keep the open universe in step with
/// `universe.json`. The next save would otherwise write the copy from before
/// the fetch and drop a book, series, or setting that arrived from the remote.
/// `required` is false while a merge still has conflicts: `universe.json` may
/// hold conflict markers, and the copy from before the merge stays until the
/// writer finishes or aborts.
fn reload_open_doc(state: &AppState, required: bool) -> Result<(), InvokeError> {
    let mut guard = lock_open(state)?;
    let Some(open) = guard.as_mut() else {
        return Ok(());
    };
    match universe::load_doc(open.root()) {
        Ok(doc) => {
            open.universe = doc;
            Ok(())
        }
        Err(_) if !required => Ok(()),
        Err(err) => Err(err.into()),
    }
}

fn device_pair(app: &Engine) -> Result<(String, String), InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    Ok(universe::load_or_create_device(dir)?)
}

fn attach_lease(app: &Engine, root: &Path, mut status: SyncStatus) -> SyncStatus {
    let Ok((id, _)) = device_pair(app) else {
        return status;
    };
    let now = universe::now_rfc3339();
    if let Ok(Some(lease)) = universe::load_lease_optional(root) {
        status.lease = universe::lease_status_for(&lease, &id, &now);
    }
    status
}

fn acquire_lease(
    app: &Engine,
    state: &AppState,
    root: &Path,
    steal: bool,
) -> Result<bool, InvokeError> {
    if git_sync::status(root)?.remote_url.is_none() {
        return Ok(false);
    }
    git_sync::fetch_with(root, &sync_creds(app, root))?;
    // Before `lease.json` is written, and before Sync pushes it: a refusal
    // must change neither this folder nor the other universe's remote.
    git_sync::refuse_other_universe(root)?;
    let (id, name) = device_pair(app)?;
    record_local_lease(state, root, &id, &name, steal)
}

/// Write `lease.json` for this device after the remote lease allows it.
/// Returns whether a holder lease was saved. The file is not the lock until
/// a later push succeeds; [`finish_leased`] drops it if that push never lands.
fn record_local_lease(
    state: &AppState,
    root: &Path,
    id: &str,
    name: &str,
    steal: bool,
) -> Result<bool, InvokeError> {
    if git_sync::status(root)?.remote_url.is_none() {
        return Ok(false);
    }
    let now = universe::now_rfc3339();
    let remote = match git_sync::remote_file(root, universe::LEASE_FILE)? {
        Some(text) => Some(universe::parse_lease(&text)?),
        None => None,
    };
    universe::lease_check_acquire(remote.as_ref(), id, &now, steal)?;
    let lease =
        universe::lease_holder(id.to_string(), name.to_string(), universe::lease_unix_now());
    let _w = lock_write(state)?;
    universe::save_lease(root, &lease)?;
    Ok(true)
}

/// A rejected push, or any error after the local lease was written, means this
/// device does not hold the lock. Clear the claim so status is not "ours".
fn finish_leased(
    state: &AppState,
    armed: bool,
    root: &Path,
    result: Result<(), InvokeError>,
) -> Result<(), InvokeError> {
    if result.is_err() && armed {
        if let Ok(_w) = lock_write(state) {
            let _ = universe::save_empty_lease(root);
        }
    }
    result
}

/// Publish the local lease before Sync snapshots or integrates, so a Sync that
/// ends in conflicts still tells the other devices who holds the universe.
/// The lease commit sits on the fetched remote tip, carries only
/// `lease.json`, and pushes as a fast-forward: no chapter of ours rides along
/// and no local ref moves. Nothing is published to an empty remote, where
/// the first push carries the lease anyway.
fn publish_lease(app: &Engine, state: &AppState, root: &Path) -> Result<(), InvokeError> {
    let creds = sync_creds(app, root);
    git_sync::fetch_with(root, &creds)?;
    let oid = {
        let _w = lock_write(state)?;
        if !git_sync::has_remote_tip(root)? {
            return Ok(());
        }
        git_sync::commit_on_remote_tip(root, &[universe::LEASE_FILE], "AuthorAssist lease")?
    };
    if let Some(oid) = oid {
        git_sync::push_oid(root, &oid, &creds)?;
    }
    Ok(())
}

fn push_or_lease(app: &Engine, root: &Path, our_id: &str) -> Result<(), InvokeError> {
    match git_sync::push_with(root, &sync_creds(app, root)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = git_sync::fetch_with(root, &sync_creds(app, root));
            if let Ok(Some(text)) = git_sync::remote_file(root, universe::LEASE_FILE) {
                if let Ok(lease) = universe::parse_lease(&text) {
                    let now = universe::now_rfc3339();
                    if universe::lease_check_acquire(Some(&lease), our_id, &now, false).is_err() {
                        return Err(universe::Error::LeaseHeld {
                            name: if lease.name.is_empty() {
                                lease.device_id
                            } else {
                                lease.name
                            },
                            until: lease.until,
                        }
                        .into());
                    }
                }
            }
            Err(e.into())
        }
    }
}

/// Best-effort: if we still hold the lease, clear `until` and try to push.
/// Skip the network on window teardown (Destroyed must not wait on git).
fn release_lease_if_held(app: &Engine, root: &Path, push: bool) {
    let Ok((id, _)) = device_pair(app) else {
        return;
    };
    let now = universe::now_rfc3339();
    let Ok(Some(lease)) = universe::load_lease_optional(root) else {
        return;
    };
    if !universe::lease_held_by_us(&lease, &id, &now) {
        return;
    }
    let _ = universe::save_empty_lease(root);
    if !push {
        return;
    }
    let stamp = universe::now_rfc3339();
    let _ = git_sync::snapshot_filtered(root, &stamp, commit_chats_at(root));
    let _ = git_sync::push_with(root, &sync_creds(app, root));
}

fn commit_chats_at(root: &Path) -> CommitChats {
    universe::load_doc(root)
        .ok()
        .map(|u| universe::commit_chats(&u))
        .unwrap_or(CommitChats::Research)
}

fn github_store(app: &Engine) -> Result<github::FileTokenStore, InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    Ok(github::default_store(dir))
}

fn git_auth(app: &Engine, root: &Path) -> Option<git_sync::GitAuth> {
    let url = git_sync::status(root).ok().and_then(|s| s.remote_url);
    if url.as_deref().is_some_and(git_sync::is_github_remote) {
        if let Ok(store) = github_store(app) {
            if let Ok(Some(tok)) = github::load_token(&store) {
                return Some(git_sync::GitAuth {
                    username: tok.login.unwrap_or_else(|| "x-access-token".into()),
                    password: tok.token,
                });
            }
        }
    }
    let dir = app.path().app_config_dir().ok()?;
    let creds = crate::git_creds::load(&dir).ok().flatten()?;
    Some(git_sync::GitAuth {
        username: creds.username,
        password: creds.password,
    })
}

/// HTTPS credentials plus SSH settings (agent, imported key, trusted hosts).
fn sync_creds(app: &Engine, root: &Path) -> git_sync::Credentials {
    let ssh = match app.path().app_config_dir() {
        Ok(dir) => crate::git_ssh::config(&dir),
        Err(_) => git_sync::SshConfig::platform_default(),
    };
    git_sync::Credentials {
        https: git_auth(app, root),
        ssh,
    }
}

#[command]
pub fn book_list_docs(
    state: State<AppState>,
    book_id: String,
) -> Result<Vec<DocStub>, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::list_docs(open, &book_id)?)
}

#[command]
pub fn nwd_read(app: Engine, state: State<AppState>, rel: String) -> Result<NwdRead, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let doc = universe::read_nwd(open, &rel)?;
    // Under the open lock: while an MCP switch waits for the window, this
    // read may be for the old universe, so it records no attribution.
    if state.refuse_window_behind().is_ok() {
        crate::attr::observe_rel(&app, open, &rel, &doc.text, AttributionReason::MissingMap);
    }
    Ok(doc)
}

#[command]
pub fn nwd_write(
    app: Engine,
    state: State<AppState>,
    rel: String,
    contents: String,
    expected_hash: String,
    clear_lock: Option<bool>,
) -> Result<WriteAck, InvokeError> {
    if jobs::is_frozen(&state, &rel) {
        return Err(InvokeError {
            code: "frozen".into(),
            message: "This scene is frozen while a job runs.".into(),
        });
    }
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    note_nwd_write(&state, &rel);
    // The text this save replaces, so the save is journaled as one span edit (engine
    // constraint 4). A document that does not exist yet reads as empty.
    let before = universe::read_nwd(open, &rel)
        .map(|read| read.text)
        .unwrap_or_default();
    let ack = universe::write_nwd(
        open,
        &rel,
        &contents,
        &expected_hash,
        clear_lock.unwrap_or(false),
    )?;
    app.edits().record(&rel, &before, &contents, &ack.hash);
    Ok(ack)
}

#[command]
pub fn book_clear_lock(state: State<AppState>, book_id: String) -> Result<(), InvokeError> {
    let _write = state.lock_window_write()?;
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::clear_book_lock(open, &book_id)?)
}

#[command]
pub fn book_create(
    app: Engine,
    state: State<AppState>,
    title: String,
    slug: String,
    preset: Option<WorkPreset>,
    place: Option<aa_ipc::WorkPlace>,
) -> Result<BookDto, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    let mut book = universe::create_work(open, &title, &slug, preset.unwrap_or_default())?;
    if let Some(place) = place {
        universe::place_work(open, &book.id, &place)?;
        if let Some(placed) = open.universe.books.iter().find(|b| b.id == book.id) {
            book = placed.clone();
        }
    }
    crate::attr::mark_book_docs(
        &app,
        open,
        &book.id,
        AttributionSource::Boilerplate,
        AttributionOp::Create,
        None,
    );
    Ok(book)
}

#[command]
pub fn book_delete(state: State<AppState>, book_id: String) -> Result<(), InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::delete_book(open, &book_id)?)
}

/// Rename a book from the Library. The slug, folder, and handles stay.
#[command]
pub fn book_rename(
    state: State<AppState>,
    book_id: String,
    title: String,
) -> Result<BookDto, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::rename_book(open, &book_id, &title)?)
}

/// Library series shelves. Each returns the universe's shelves after the change.
#[command]
pub fn series_create(state: State<AppState>, name: String) -> Result<Vec<SeriesRef>, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    universe::series_create(open, &name)?;
    Ok(universe::series_list(open))
}

#[command]
pub fn series_rename(
    state: State<AppState>,
    series_id: String,
    name: String,
) -> Result<Vec<SeriesRef>, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    universe::series_rename(open, &series_id, &name)?;
    Ok(universe::series_list(open))
}

#[command]
pub fn series_remove(
    state: State<AppState>,
    series_id: String,
) -> Result<Vec<SeriesRef>, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    universe::series_remove(open, &series_id)?;
    Ok(universe::series_list(open))
}

/// Put a book on a shelf at `index`, or off every shelf when `series_id` is
/// absent. Story order does not change.
#[command]
pub fn series_place_book(
    state: State<AppState>,
    book_id: String,
    series_id: Option<String>,
    index: Option<u32>,
) -> Result<Vec<SeriesRef>, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::series_place_book(
        open,
        &book_id,
        series_id.as_deref(),
        index.map(|i| i as usize),
    )?)
}

#[command(background)]
pub fn book_tree(state: State<AppState>, book_id: String) -> Result<Vec<ItemDto>, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    match universe::book_tree(open, &book_id) {
        Ok(t) => Ok(t),
        Err(e) => {
            state.diag.nwx_error();
            state.diag.warn("nwx", &e.to_string());
            Err(e.into())
        }
    }
}

/// The work record for a book. No `work.json` reports a novel with today's
/// labels and `stored: false`. Reading never writes.
#[command(background)]
pub fn work_get(state: State<AppState>, book_id: String) -> Result<WorkInfo, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let mut info = universe::work_info(open, &book_id)?;
    info.editable = !cfg!(target_os = "android");
    Ok(info)
}

/// Write `work.json`. User IPC only: no `propose_*` tool reaches this.
/// Android shows labels read-only, so the write is refused there.
#[command]
pub fn work_set(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    work: WorkMeta,
) -> Result<WorkInfo, InvokeError> {
    if cfg!(target_os = "android") {
        return Err(InvokeError {
            code: "read-only".into(),
            message: "Work settings are read-only on Android.".into(),
        });
    }
    let saved = {
        let _write = state.lock_window_write()?;
        let mut guard = lock_open(&state)?;
        let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
        universe::save_work(open, &book_id, work)?
    };
    let _ = app.emit("work:changed", &saved.book_id);
    Ok(saved)
}

fn android_read_only() -> Result<(), InvokeError> {
    if cfg!(target_os = "android") {
        return Err(InvokeError {
            code: "read-only".into(),
            message: "Release state is read-only on Android.".into(),
        });
    }
    Ok(())
}

fn work_write<T>(
    app: &Engine,
    state: &State<AppState>,
    f: impl FnOnce(&mut OpenUniverse) -> universe::Result<T>,
) -> Result<T, InvokeError> {
    android_read_only()?;
    let out = {
        let _write = state.lock_window_write()?;
        let mut guard = lock_open(state)?;
        let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
        f(open)?
    };
    let _ = app.emit("work:changed", ());
    Ok(out)
}

/// One release transition on an episode. Records state; posts nothing.
#[command]
pub fn release_set(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    handle: String,
    change: ReleaseChange,
) -> Result<WorkInfo, InvokeError> {
    work_write(&app, &state, |open| {
        universe::release_set(open, &book_id, &handle, &change)
    })
}

/// Rewrite release indexes in this order. The outline is untouched.
#[command]
pub fn release_reorder(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    order: Vec<String>,
) -> Result<WorkInfo, InvokeError> {
    work_write(&app, &state, |open| {
        universe::release_reorder(open, &book_id, &order)
    })
}

/// Work-level release position across works.
#[command]
pub fn publication_set(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    publication: Option<Publication>,
) -> Result<WorkInfo, InvokeError> {
    work_write(&app, &state, |open| {
        universe::publication_set(open, &book_id, publication)
    })
}

/// Episodes in release order with state and the edit warning.
#[command(background)]
pub fn release_rows(
    state: State<AppState>,
    book_id: String,
) -> Result<Vec<ReleaseRow>, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::release_rows(open, &book_id)?)
}

/// Create the recap document for an episode. A writer action: the recap
/// is seeded as boilerplate, and only the Recap job drafts its body.
#[command]
pub fn recap_create(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    episode: String,
) -> Result<String, InvokeError> {
    let rel = work_write(&app, &state, |open| {
        universe::create_recap(open, &book_id, &episode)
    })?;
    let guard = lock_open(&state)?;
    // A switch between the write and here opened another universe: the
    // recap is not there, so mark nothing.
    if let Some(open) = guard
        .as_ref()
        .filter(|_| state.refuse_window_behind().is_ok())
    {
        crate::attr::mark_rels(
            &app,
            open,
            std::slice::from_ref(&rel),
            AttributionSource::Boilerplate,
            AttributionOp::Create,
        );
    }
    Ok(rel)
}

/// Group, unit, and scene starts a progression can apply from.
#[command(background)]
pub fn story_points(
    state: State<AppState>,
    book_id: String,
) -> Result<Vec<aa_ipc::StoryPoint>, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::story_points(open, &book_id)?)
}

/// Works with story order and release order, for the reading-order view.
#[command(background)]
pub fn reading_order(state: State<AppState>) -> Result<Vec<ReadingOrderRow>, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::reading_order(open)?)
}

/// Counted words, length category, target, and "published through".
/// Reads `nwProject.nwx` and `work.json` only.
#[command(background)]
pub fn work_status(state: State<AppState>, book_id: String) -> Result<WorkStatus, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::work_status(open, &book_id)?)
}

#[command(background)]
pub fn book_board(state: State<AppState>, book_id: String) -> Result<BookBoard, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    match universe::book_board(open, &book_id) {
        Ok(board) => Ok(board),
        Err(e) => {
            state.diag.nwx_error();
            state.diag.warn("nwx", &e.to_string());
            Err(e.into())
        }
    }
}

#[command]
pub fn item_create(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    spec: ItemCreate,
    clear_lock: Option<bool>,
) -> Result<ItemDto, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    let item = universe::create_item(open, &book_id, spec, clear_lock.unwrap_or(false))?;
    if let Some(rel) = item.rel.as_deref() {
        if let Ok(doc) = universe::read_nwd(open, rel) {
            crate::attr::mark_boilerplate(&app, open, rel, &doc.text);
        }
    }
    Ok(item)
}

#[command]
pub fn item_split(state: State<AppState>, spec: ItemSplit) -> Result<ItemSplitResult, InvokeError> {
    let _write = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::split_item(open, &spec)?)
}

#[command]
pub fn item_move(
    state: State<AppState>,
    book_id: String,
    handle: String,
    new_parent: String,
    new_order: i32,
    clear_lock: Option<bool>,
) -> Result<(), InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::move_item(
        open,
        &book_id,
        &handle,
        &new_parent,
        new_order,
        clear_lock.unwrap_or(false),
    )?)
}

#[command]
pub fn item_rename(
    state: State<AppState>,
    book_id: String,
    handle: String,
    name: String,
    clear_lock: Option<bool>,
) -> Result<(), InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::rename_item(
        open,
        &book_id,
        &handle,
        &name,
        clear_lock.unwrap_or(false),
    )?)
}

#[command]
pub fn item_delete(
    state: State<AppState>,
    book_id: String,
    handle: String,
    clear_lock: Option<bool>,
) -> Result<(), InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::delete_item(
        open,
        &book_id,
        &handle,
        clear_lock.unwrap_or(false),
    )?)
}

#[command]
pub fn item_empty_trash(
    state: State<AppState>,
    book_id: String,
    clear_lock: Option<bool>,
) -> Result<(), InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::empty_trash(
        open,
        &book_id,
        clear_lock.unwrap_or(false),
    )?)
}

#[command(background)]
pub fn holdings_tree(state: State<AppState>) -> Result<HoldingsTree, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::holdings_tree(open)?)
}

#[command]
pub fn holdings_create_collection(
    state: State<AppState>,
    name: String,
) -> Result<HoldingsItem, InvokeError> {
    let _write = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::holdings_create_collection(open, &name)?)
}

#[command]
pub fn holdings_create_snippet(
    state: State<AppState>,
    parent: String,
    name: String,
) -> Result<HoldingsItem, InvokeError> {
    let _write = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::holdings_create_snippet(open, &parent, &name)?)
}

#[command]
pub fn holdings_departure(
    state: State<AppState>,
    book_id: String,
    handle: String,
) -> Result<Vec<FactRetarget>, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::holdings_departure(open, &book_id, &handle)?)
}

#[command]
pub fn holdings_set_aside(
    state: State<AppState>,
    book_id: String,
    handle: String,
    collection: String,
) -> Result<(), InvokeError> {
    let _write = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::holdings_set_aside(
        open,
        &book_id,
        &handle,
        &collection,
    )?)
}

#[command]
pub fn holdings_move_to_book(
    state: State<AppState>,
    source_book_id: String,
    handle: String,
    dest_book_id: String,
    parent: String,
) -> Result<(), InvokeError> {
    let _write = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::holdings_move_to_book(
        open,
        &source_book_id,
        &handle,
        &dest_book_id,
        &parent,
    )?)
}

#[command]
pub fn holdings_delete(state: State<AppState>, handle: String) -> Result<(), InvokeError> {
    let _write = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::holdings_delete(open, &handle)?)
}

#[command]
pub fn holdings_empty_trash(state: State<AppState>) -> Result<(), InvokeError> {
    let _write = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::holdings_empty_trash(open)?)
}

#[command]
pub fn holdings_book_from_collection(
    app: Engine,
    state: State<AppState>,
    collection: String,
    title: String,
    preset: Option<WorkPreset>,
) -> Result<BookDto, InvokeError> {
    let _write = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    let (book, title_page_rel) = universe::holdings_book_from_collection(
        open,
        &collection,
        &title,
        preset.unwrap_or_default(),
    )?;
    // Only the seeded title page is boilerplate. A Holdings document that was
    // already an H1 keeps non-boilerplate attribution after the move.
    crate::attr::mark_rels(
        &app,
        open,
        &[title_page_rel],
        AttributionSource::Boilerplate,
        AttributionOp::Create,
    );
    Ok(book)
}

#[command]
pub fn book_list_tags(state: State<AppState>, book_id: String) -> Result<Vec<String>, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::list_tags(open, &book_id)?)
}

#[command]
pub fn replica_grep(
    state: State<AppState>,
    pattern: String,
    path: String,
) -> Result<Vec<aa_agent::GrepHit>, InvokeError> {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return Ok(vec![]);
    }
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let mut args = aa_agent::GrepArgs {
        pattern: pattern.to_string(),
        path: Some(path.clone()),
        glob: None,
        ignore_case: Some(true),
        literal: Some(false),
        context: None,
        limit: Some(aa_agent::GREP_LIMIT as u32),
    };
    if path.trim_end_matches('/').ends_with("/content") {
        args.glob = Some("*.nwd".into());
    }
    aa_agent::grep_hits(
        &open.jail,
        &args,
        &std::collections::HashSet::new(),
        &|_| false,
    )
    .map_err(|e| InvokeError {
        code: "path".into(),
        message: e,
    })
}

#[command(background)]
pub fn book_get_index(state: State<AppState>, book_id: String) -> Result<BookIndex, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::get_book_index(open, &book_id)?)
}

#[command]
pub fn compendium_list(state: State<AppState>) -> Result<Vec<CompendiumMeta>, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::list_compendium(open)?)
}

#[command]
pub fn compendium_read(state: State<AppState>, id: String) -> Result<CompendiumRead, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::read_compendium(open, &id)?)
}

#[command]
pub fn compendium_set_image(
    state: State<AppState>,
    id: String,
    source: String,
    expected_entry_hash: String,
) -> Result<CompendiumRead, InvokeError> {
    let _write = state.lock_window_write()?;
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::set_compendium_image(
        open,
        &id,
        Path::new(&source),
        Some(&expected_entry_hash),
    )?)
}

#[command]
pub fn compendium_image_abs(
    state: State<AppState>,
    id: String,
) -> Result<Option<String>, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::compendium_image_abs(open, &id)?.map(|p| p.to_string_lossy().into_owned()))
}

#[command]
pub fn compendium_create(
    app: Engine,
    state: State<AppState>,
    r#type: String,
    name: String,
) -> Result<CompendiumRead, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    let (read, stubs) = universe::create_compendium_with_stubs(open, &r#type, &name)?;
    crate::attr::mark_stubs(&app, open, &stubs);
    Ok(read)
}

/// Save a sheet's fields. The hash is the entry version the writer's copy was
/// loaded from, so a copy that is out of date is refused.
#[command]
pub fn compendium_write(
    app: Engine,
    state: State<AppState>,
    entry: CompendiumEntry,
    expected_entry_hash: String,
) -> Result<WriteAck, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    let (ack, stubs) =
        universe::write_compendium_fields_with_stubs(open, entry, &expected_entry_hash)?;
    crate::attr::mark_stubs(&app, open, &stubs);
    Ok(ack)
}

/// Save a sheet's page text. The fields stay as they are on disk.
#[command]
pub fn compendium_write_text(
    app: Engine,
    state: State<AppState>,
    id: String,
    nwd: String,
    expected_hash: String,
) -> Result<WriteAck, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    let (ack, stubs) = universe::write_compendium_text_with_stubs(open, &id, &nwd, &expected_hash)?;
    crate::attr::mark_stubs(&app, open, &stubs);
    Ok(ack)
}

/// Recreate a page that was deleted while the writer had it open.
#[command]
pub fn compendium_restore(
    app: Engine,
    state: State<AppState>,
    entry: CompendiumEntry,
    nwd: String,
) -> Result<CompendiumRead, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    let (read, stubs) = universe::restore_compendium_with_stubs(open, entry, &nwd)?;
    crate::attr::mark_stubs(&app, open, &stubs);
    Ok(read)
}

#[command]
pub fn compendium_delete(state: State<AppState>, id: String) -> Result<(), InvokeError> {
    let _write = state.lock_window_write()?;
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::delete_compendium(open, &id)?)
}

#[command]
pub fn compendium_as_of(
    state: State<AppState>,
    book_id: String,
    scene_handle: Option<String>,
    as_of: Option<String>,
    at_release: Option<String>,
) -> Result<aa_ipc::StorySlice, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let published = match as_of.as_deref() {
        Some("published") => Some(universe::published_set(
            open,
            at_release.as_deref().map(|e| (book_id.as_str(), e)),
        )?),
        _ => None,
    };
    Ok(universe::compendium_story_slice_as_of(
        open,
        &book_id,
        scene_handle.as_deref(),
        published,
    )?)
}

#[command]
pub fn compendium_resolve(
    state: State<AppState>,
    id: String,
    book_id: String,
) -> Result<CompendiumResolved, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::resolve_compendium(open, &id, &book_id)?)
}

#[command(background)]
pub fn patch_list(state: State<AppState>) -> Result<Vec<PatchRecord>, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::list_patches(open)?)
}

#[command]
pub fn patch_preview(state: State<AppState>, id: String) -> Result<PatchPreview, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::preview_patch(open, &id)?)
}

#[command]
pub fn patch_enqueue(
    state: State<AppState>,
    record: PatchRecord,
) -> Result<PatchRecord, InvokeError> {
    let _write = state.lock_window_write()?;
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::enqueue_patch(open, record)?)
}

#[command]
pub fn patch_apply(
    app: Engine,
    state: State<AppState>,
    id: String,
    resolved_files: Option<Vec<ResolvedFile>>,
) -> Result<WriteAck, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    if let Some(files) = resolved_files.as_ref() {
        for f in files {
            state.own_writes.note(&f.path);
        }
    }
    match universe::apply_patch_detailed(open, &id, resolved_files) {
        Ok(out) => {
            crate::attr::finish_apply(Some(&app), &state.own_writes, open, &out);
            state.diag.apply_ok();
            Ok(out.ack)
        }
        Err(e) => {
            state.diag.apply_fail();
            Err(e.into())
        }
    }
}

#[command]
pub fn patch_apply_remaining(
    app: Engine,
    state: State<AppState>,
    open_id: Option<String>,
    resolved_files: Option<Vec<ResolvedFile>>,
) -> Result<ApplyRemainingReport, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    // A failure partway still leaves the earlier patches on disk: refresh and
    // attribute those, then surface the cause.
    let (result, landed, outcomes) = match universe::apply_remaining_patches_detailed(
        open,
        open_id.as_deref(),
        resolved_files,
    ) {
        Ok((report, outcomes)) => (Ok(report.clone()), Some(report), outcomes),
        Err(universe::Error::PartialApply(p)) => {
            let universe::PartialApply {
                report,
                outcomes,
                cause,
            } = *p;
            (Err(cause), Some(report), outcomes)
        }
        Err(e) => (Err(e), None, Vec::new()),
    };
    if let Some(report) = &landed {
        let mut raw: Vec<&str> = report.paths.iter().map(String::as_str).collect();
        for out in &outcomes {
            raw.extend(out.record.files.iter().map(|f| f.path.as_str()));
            raw.extend(out.touched.iter().map(String::as_str));
            raw.extend(out.stub_rels.iter().map(String::as_str));
        }
        let rels = crate::watch::replaced_paths(raw);
        crate::watch::note_paths(&state.own_writes, &rels);
        for out in &outcomes {
            crate::attr::apply_outcome(&app, open, out);
        }
        if report.accepted > 0 {
            state.diag.apply_ok();
        }
        crate::watch::emit_replaced(&app, &rels);
    }
    match result {
        Ok(report) => Ok(report),
        Err(e) => {
            state.diag.apply_fail();
            Err(e.into())
        }
    }
}

#[command]
pub fn patch_reject(app: Engine, state: State<AppState>, id: String) -> Result<(), InvokeError> {
    let _write = state.lock_window_write()?;
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let rec = universe::preview_patch(open, &id).ok().map(|p| p.record);
    universe::reject_patch(open, &id)?;
    if let Some(rec) = rec {
        crate::attr::reject_record(&app, open, &rec);
    }
    Ok(())
}

#[command(background)]
pub fn sync_status(app: Engine, state: State<AppState>) -> Result<SyncStatus, InvokeError> {
    let root = repo_root(&state)?;
    git_sync::ensure_repo(&root)?;
    Ok(attach_lease(&app, &root, git_sync::status(&root)?))
}

#[command]
pub fn sync_set_identity(
    state: State<AppState>,
    name: String,
    email: String,
) -> Result<(), InvokeError> {
    // Local git config only: hold write_mu so a switch cannot slip in.
    let _w = state.lock_window_write()?;
    let root = repo_root(&state)?;
    git_sync::ensure_repo(&root)?;
    Ok(git_sync::set_identity(&root, &name, &email)?)
}

#[command]
pub fn sync_set_remote(
    app: Engine,
    state: State<AppState>,
    url: String,
) -> Result<(), InvokeError> {
    let _run = lock_run(&app, &state)?;
    let _w = state.lock_window_write()?;
    let root = repo_root(&state)?;
    git_sync::ensure_repo(&root)?;
    Ok(git_sync::set_remote(&root, &url)?)
}

// Async: plan 003's safe fast-forward makes saves during the fetch safe.
#[command(background)]
pub fn sync_run(
    app: Engine,
    state: State<AppState>,
    mode: SyncMode,
    steal: Option<bool>,
    dirty: Option<Vec<DirtyFile>>,
) -> Result<SyncReport, InvokeError> {
    let _run = lock_run(&app, &state)?;
    let dirty_files = dirty.as_deref().unwrap_or(&[]);
    if matches!(mode, SyncMode::GetLatest) && !dirty_files.is_empty() {
        return Err(git_sync::Error::DirtyWorktree.into());
    }
    jobs::flush_dirty(&state, dirty_files)?;
    let root = repo_root(&state)?;
    git_sync::ensure_repo(&root)?;
    universe::upgrade_gitignore(&root)?;
    let pending = git_sync::conflict_files(&root)?;
    if !pending.is_empty() {
        let status = attach_lease(&app, &root, git_sync::status(&root)?);
        return Ok(SyncReport {
            mode,
            committed: false,
            snapshot: None,
            fetched: false,
            pushed: false,
            status,
            conflicts: pending,
            message: "Conflicts — resolve each file, then finish.".into(),
        });
    }
    let stamp = universe::now_rfc3339();
    let steal = steal.unwrap_or(false);
    let our_id = device_pair(&app)?.0;
    let mut committed = false;
    let mut snapshot = None;
    let mut fetched = false;
    let mut pushed = false;
    #[allow(unused_assignments)]
    let mut message = String::new();

    match mode {
        SyncMode::GetLatest => {
            {
                let _w = lock_write(&state)?;
                let st = git_sync::status(&root)?;
                if st.dirty {
                    return Err(git_sync::Error::DirtyWorktree.into());
                }
            }
            let st = git_sync::status(&root)?;
            if st.remote_url.is_none() {
                return Err(git_sync::Error::NeedRemote.into());
            }
            git_sync::fetch_with(&root, &sync_creds(&app, &root))?;
            fetched = true;
            let _w = lock_write(&state)?;
            // A save during the fetch is not in the check above. Refuse it
            // here, under the same lock integrate uses, instead of checking
            // the remote copy out over the chapter.
            if git_sync::status(&root)?.dirty {
                return Err(git_sync::Error::DirtyWorktree.into());
            }
            let before = crate::attr::capture_incoming(&state, &root);
            let integrated = git_sync::integrate(&root)?;
            universe::PathJail::refuse_escaping_symlinks(&root)?;
            match integrated {
                git_sync::Integrate::Conflicts => {
                    message = "Conflicts — resolve each file, then finish.".into();
                }
                git_sync::Integrate::FastForward => message = "Got latest.".into(),
                git_sync::Integrate::Merged => message = "Merged latest.".into(),
                git_sync::Integrate::UpToDate => message = "Already up to date.".into(),
            }
            crate::attr::rebase_incoming(&app, &state, &root, before);
            reload_open_doc(
                &state,
                !matches!(integrated, git_sync::Integrate::Conflicts),
            )?;
        }
        SyncMode::SaveToRemote => {
            let armed = acquire_lease(&app, &state, &root, steal)?;
            let result = (|| -> Result<(), InvokeError> {
                {
                    let _w = lock_write(&state)?;
                    snapshot = git_sync::snapshot_filtered(&root, &stamp, commit_chats_at(&root))?;
                    committed = snapshot.is_some();
                }
                let st = git_sync::status(&root)?;
                if st.remote_url.is_none() {
                    return Err(git_sync::Error::NeedRemote.into());
                }
                push_or_lease(&app, &root, &our_id)?;
                pushed = true;
                message = if committed {
                    "Saved a snapshot to remote.".into()
                } else {
                    "Saved to remote.".into()
                };
                Ok(())
            })();
            finish_leased(&state, armed, &root, result)?;
        }
        SyncMode::Sync => {
            let st = git_sync::status(&root)?;
            let armed = if st.remote_url.is_some() {
                acquire_lease(&app, &state, &root, steal)?
            } else {
                false
            };
            let result = (|| -> Result<(), InvokeError> {
                if armed {
                    publish_lease(&app, &state, &root)?;
                }
                {
                    let _w = lock_write(&state)?;
                    snapshot = git_sync::snapshot_filtered(&root, &stamp, commit_chats_at(&root))?;
                    committed = snapshot.is_some();
                }
                let st = git_sync::status(&root)?;
                if st.remote_url.is_some() {
                    git_sync::fetch_with(&root, &sync_creds(&app, &root))?;
                    fetched = true;
                    let integrate = {
                        let _w = lock_write(&state)?;
                        // Commit a chapter saved while the fetch ran, then
                        // integrate. Chats may stay uncommitted on purpose,
                        // so this is a snapshot, not a dirty refusal.
                        let late =
                            git_sync::snapshot_filtered(&root, &stamp, commit_chats_at(&root))?;
                        if late.is_some() {
                            snapshot = late;
                            committed = true;
                        }
                        let before = crate::attr::capture_incoming(&state, &root);
                        let out = git_sync::integrate(&root)?;
                        universe::PathJail::refuse_escaping_symlinks(&root)?;
                        crate::attr::rebase_incoming(&app, &state, &root, before);
                        reload_open_doc(&state, !matches!(out, git_sync::Integrate::Conflicts))?;
                        out
                    };
                    match integrate {
                        git_sync::Integrate::Conflicts => {
                            message = "Conflicts — resolve each file, then finish.".into();
                        }
                        other => {
                            push_or_lease(&app, &root, &our_id)?;
                            pushed = true;
                            message = match other {
                                git_sync::Integrate::FastForward => "Synced (fast-forward).".into(),
                                git_sync::Integrate::Merged => "Synced (merged).".into(),
                                _ => "Synced.".into(),
                            };
                        }
                    }
                } else {
                    message = if committed {
                        "Snapshot saved. Paste a remote URL to Save to remote.".into()
                    } else {
                        "Nothing to snapshot. Paste a remote URL to Save to remote.".into()
                    };
                }
                Ok(())
            })();
            finish_leased(&state, armed, &root, result)?;
        }
    }

    let status = attach_lease(&app, &root, git_sync::status(&root)?);
    let conflicts = if status.chip == SyncChip::Conflict {
        git_sync::conflict_files(&root)?
    } else {
        vec![]
    };
    if !conflicts.is_empty() && message.is_empty() {
        message = "Conflicts — resolve each file, then finish.".into();
    }
    if !conflicts.is_empty() {
        state.diag.sync_conflicts(conflicts.len() as u64);
    }
    Ok(SyncReport {
        mode,
        committed,
        snapshot,
        fetched,
        pushed,
        status,
        conflicts,
        message,
    })
}

#[command]
pub fn sync_conflict_files(state: State<AppState>) -> Result<Vec<ConflictedPath>, InvokeError> {
    let _w = lock_write(&state)?;
    let root = repo_root(&state)?;
    git_sync::settle_outline_conflicts(&root)?;
    git_sync::commit_settled_merge(&root)?;
    let files = git_sync::conflict_files(&root)?;
    reload_open_doc(&state, files.is_empty())?;
    Ok(files)
}

#[command]
pub fn sync_resolve_file(
    app: Engine,
    state: State<AppState>,
    path: String,
    text: Option<String>,
    side: Option<String>,
) -> Result<(), InvokeError> {
    let _run = lock_run(&app, &state)?;
    let _w = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    let _ = open.jail.resolve(&path)?;
    if let Some(side) = side.as_deref() {
        git_sync::resolve_side(open.root(), &path, side)?;
        if path == "universe.json" || path.ends_with("/universe.json") {
            open.universe = universe::load_doc(open.root())?;
        }
        return Ok(());
    }
    let Some(text) = text else {
        return Err(InvokeError {
            code: "git".into(),
            message: "pass the resolved text, or ours or theirs for a file that is not text".into(),
        });
    };
    if path == "universe.json" || path.ends_with("/universe.json") {
        let parsed: Universe =
            serde_json::from_str(&text).map_err(|e| universe::Error::Json(e.to_string()))?;
        universe::save_doc(open.root(), &parsed)?;
        git_sync::resolve_file(open.root(), "universe.json", &{
            universe::universe_to_canonical_json(&parsed)?
        })?;
        open.universe = parsed;
        return Ok(());
    }
    Ok(git_sync::resolve_file(open.root(), &path, &text)?)
}

#[command(background)]
pub fn sync_commit_merge(app: Engine, state: State<AppState>) -> Result<SyncReport, InvokeError> {
    let _run = lock_run(&app, &state)?;
    let _w = lock_write(&state)?;
    let root = repo_root(&state)?;
    let _ = git_sync::commit_merge(&root)?;
    reload_open_doc(&state, true)?;
    drop(_w);
    let mut pushed = false;
    if git_sync::status(&root)?.remote_url.is_some() {
        git_sync::push_with(&root, &sync_creds(&app, &root))?;
        pushed = true;
    }
    let status = attach_lease(&app, &root, git_sync::status(&root)?);
    Ok(SyncReport {
        mode: SyncMode::Sync,
        committed: true,
        snapshot: status.last_snapshot.clone(),
        fetched: false,
        pushed,
        conflicts: vec![],
        message: "Merge finished.".into(),
        status,
    })
}

#[command]
pub fn sync_abort_merge(app: Engine, state: State<AppState>) -> Result<(), InvokeError> {
    let _run = lock_run(&app, &state)?;
    let _w = lock_write(&state)?;
    let root = repo_root(&state)?;
    git_sync::abort_merge(&root)?;
    reload_open_doc(&state, true)?;
    Ok(())
}

#[command]
pub fn github_status(app: Engine) -> Result<github::GithubStatus, InvokeError> {
    let store = github_store(&app)?;
    let tok = github::load_token(&store)?;
    Ok(github::GithubStatus {
        signed_in: tok.is_some(),
        login: tok.and_then(|t| t.login),
        device_flow_available: github::client_id().is_some(),
    })
}

#[command(background)]
pub fn github_sign_in_pat(app: Engine, token: String) -> Result<github::GithubUser, InvokeError> {
    require_github_easy(&app)?;
    let store = github_store(&app)?;
    Ok(github::sign_in_pat(&store, &token)?)
}

#[command]
pub fn github_sign_out(app: Engine, state: State<AppState>) -> Result<(), InvokeError> {
    let store = github_store(&app)?;
    // Under the device-flow lock, so a poll that is finishing cannot save its
    // token after this clears it.
    let mut g = state
        .github_device
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    *g = None;
    github::clear_token(&store)?;
    Ok(())
}

#[command]
pub fn git_https_status(app: Engine) -> Result<crate::git_creds::GitHttpsStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    crate::git_creds::status(&dir).map_err(settings_err)
}

#[command]
pub fn git_https_set(
    app: Engine,
    username: String,
    password: String,
) -> Result<crate::git_creds::GitHttpsStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    crate::git_creds::save(&dir, &username, &password).map_err(settings_err)
}

#[command]
pub fn git_https_clear(app: Engine) -> Result<crate::git_creds::GitHttpsStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    crate::git_creds::clear(&dir).map_err(settings_err)
}

#[command]
pub fn git_ssh_status(app: Engine) -> Result<crate::git_ssh::GitSshStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    Ok(crate::git_ssh::status(&dir))
}

/// Import a private key from a picked file or pasted text. An empty
/// `passphrase` clears it; `None` leaves it as it is.
#[command]
pub fn git_ssh_set_key(
    app: Engine,
    source: Option<String>,
    text: Option<String>,
    passphrase: Option<String>,
) -> Result<crate::git_ssh::GitSshStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    crate::git_ssh::set_key(
        &dir,
        source.as_deref(),
        text.as_deref(),
        passphrase.as_deref(),
    )
    .map_err(settings_err)
}

#[command]
pub fn git_ssh_clear(app: Engine) -> Result<crate::git_ssh::GitSshStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    crate::git_ssh::clear(&dir).map_err(settings_err)
}

#[command]
pub fn git_ssh_pending_host() -> Option<crate::git_ssh::PendingHostView> {
    crate::git_ssh::pending()
}

#[command]
pub fn git_ssh_trust_host(
    app: Engine,
    fingerprint: String,
) -> Result<crate::git_ssh::GitSshStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    crate::git_ssh::trust(&dir, &fingerprint).map_err(settings_err)
}

#[command]
pub fn git_ssh_forget_host(
    app: Engine,
    host: String,
) -> Result<crate::git_ssh::GitSshStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    crate::git_ssh::forget(&dir, &host).map_err(settings_err)
}

fn require_github_easy(app: &Engine) -> Result<(), InvokeError> {
    let dir = settings_dir(app)?;
    if crate::flags::load(&dir).github_easy_button {
        Ok(())
    } else {
        Err(InvokeError {
            code: "github-disabled".into(),
            message: "GitHub easy button is disabled in Settings.".into(),
        })
    }
}

#[command(background)]
pub fn github_device_start(
    app: Engine,
    state: State<AppState>,
) -> Result<github::DeviceStart, InvokeError> {
    require_github_easy(&app)?;
    let (start, session) = github::start_device_flow()?;
    let mut g = state.github_device.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    *g = Some(session);
    let uri = start
        .verification_uri_complete
        .as_deref()
        .unwrap_or(start.verification_uri.as_str());
    let _ = crate::links::open_https(&app, uri);
    Ok(start)
}

/// Open an https URL in the OS browser. Used for GitHub device-flow fallback
/// when `target="_blank"` must not load in the writing webview (CSP).
#[command]
pub fn open_url(app: Engine, url: String) -> Result<(), InvokeError> {
    crate::links::open_https(&app, &url).map_err(|message| InvokeError {
        code: "open-url".into(),
        message,
    })
}

/// Clear the device-flow slot only if it still holds the session this poll
/// used. A newer Sign in may have replaced it while the request was out.
fn clear_device_session(state: &AppState, device_code: &str) {
    if let Ok(mut g) = state.github_device.lock() {
        if g.as_ref().is_some_and(|s| s.device_code == device_code) {
            *g = None;
        }
    }
}

#[command(background)]
pub fn github_device_poll(
    app: Engine,
    state: State<AppState>,
) -> Result<github::GithubPoll, InvokeError> {
    let session = {
        let g = state.github_device.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        g.clone().ok_or(github::Error::NoDeviceSession)?
    };
    match github::poll_device_once(&session)? {
        github::DevicePoll::Pending => Ok(github::GithubPoll {
            status: "pending".into(),
            login: None,
        }),
        github::DevicePoll::SlowDown => Ok(github::GithubPoll {
            status: "slow_down".into(),
            login: None,
        }),
        github::DevicePoll::Denied => {
            clear_device_session(&state, &session.device_code);
            Err(github::Error::DeviceDenied.into())
        }
        github::DevicePoll::Expired => {
            clear_device_session(&state, &session.device_code);
            Err(github::Error::DeviceExpired.into())
        }
        github::DevicePoll::SignedIn(mut tok) => {
            let user = github::fetch_user(&tok.token)?;
            tok.login = Some(user.login.clone());
            let store = github_store(&app)?;
            // Save only if this flow is still the current one: a Sign out or a
            // newer Sign in while fetch_user ran abandons it.
            let mut g = state
                .github_device
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if g.as_ref().map(|s| s.device_code.as_str()) != Some(session.device_code.as_str()) {
                return Err(github::Error::NoDeviceSession.into());
            }
            github::save_token(&store, &tok)?;
            *g = None;
            drop(g);
            Ok(github::GithubPoll {
                status: "signed_in".into(),
                login: Some(user.login),
            })
        }
    }
}

#[command(background)]
pub fn github_create_private_repo(
    app: Engine,
    state: State<AppState>,
    name: Option<String>,
) -> Result<github::CreatedRepo, InvokeError> {
    let asked_for = {
        let _w = state.lock_window_write()?;
        repo_root(&state)?
    };
    require_github_easy(&app)?;
    let store = github_store(&app)?;
    let tok = github::load_token(&store)?.ok_or(github::Error::NotSignedIn)?;
    let slug = if let Some(n) = name.filter(|s| !s.trim().is_empty()) {
        universe::slugify(&n).map_err(InvokeError::from)?
    } else {
        let guard = lock_open(&state)?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        universe::slugify(&open.universe.name).map_err(InvokeError::from)?
    };
    let repo = github::create_private_repo(&tok.token, &slug)?;
    if !repo.private {
        return Err(github::Error::PublicForbidden.into());
    }
    // The GitHub call is network I/O. Point only the universe it was made for
    // at the new repository.
    let _w = state.lock_window_write()?;
    let root = repo_root(&state)?;
    if root != asked_for {
        return Err(InvokeError {
            code: "universe-switched".into(),
            message: format!(
                "Another universe was opened while {} was created. Set its remote in Sync.",
                repo.name
            ),
        });
    }
    git_sync::ensure_repo(&root)?;
    git_sync::set_remote(&root, &repo.clone_url)?;
    Ok(repo)
}

#[command]
pub fn settings_provider_status(app: Engine) -> Result<ProviderStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    llm::status(dir).map_err(settings_err)
}

#[command]
pub fn settings_provider_set(
    app: Engine,
    _state: State<AppState>,
    config: ProviderConfig,
) -> Result<ProviderStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    llm::apply_config(&dir, &config).map_err(settings_err)?;
    llm::status(dir).map_err(settings_err)
}

/// Send one short tool-calling request to the saved provider (#325). No
/// manuscript or Compendium text; nothing is written to the replica. The
/// result is kept with the provider settings so Settings can warn later.
#[command]
pub async fn settings_provider_test(app: Engine) -> Result<ProviderStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    let prefs = llm::load_prefs(&dir);
    let runtime = llm::runtime(&dir, &prefs).map_err(settings_err)?;
    let outcome = app
        .spawn_blocking(move || aa_agent::probe_tools_blocking(&runtime))
        .await
        .map_err(|e| settings_err(e.to_string()))?;
    llm::save_tool_check(&dir, &outcome).map_err(settings_err)?;
    llm::status(dir).map_err(settings_err)
}

#[command]
pub fn settings_provider_clear_key(
    app: Engine,
    _state: State<AppState>,
    provider: Option<String>,
) -> Result<ProviderStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    match provider {
        Some(p) => llm::clear_provider_secrets(&dir, &p).map_err(settings_err)?,
        None => llm::clear_current_secrets(&dir).map_err(settings_err)?,
    }
    llm::status(dir).map_err(settings_err)
}

/// Every saved provider, the default first (design § In-panel configuration).
#[command]
pub fn settings_providers_list(app: Engine) -> Result<Vec<ProviderStatus>, InvokeError> {
    let dir = settings_dir(&app)?;
    llm::statuses(&dir).map_err(settings_err)
}

/// Save a provider without changing the default.
#[command]
pub fn settings_provider_save(
    app: Engine,
    config: ProviderConfig,
) -> Result<Vec<ProviderStatus>, InvokeError> {
    let dir = settings_dir(&app)?;
    llm::save_provider(&dir, &config).map_err(settings_err)?;
    llm::statuses(&dir).map_err(settings_err)
}

#[command]
pub fn settings_provider_make_default(
    app: Engine,
    provider: String,
) -> Result<Vec<ProviderStatus>, InvokeError> {
    let dir = settings_dir(&app)?;
    llm::make_default(&dir, &provider).map_err(settings_err)?;
    llm::statuses(&dir).map_err(settings_err)
}

/// Remove a saved provider that is not the default, and its keychain entries.
#[command]
pub fn settings_provider_remove(
    app: Engine,
    provider: String,
) -> Result<Vec<ProviderStatus>, InvokeError> {
    let dir = settings_dir(&app)?;
    llm::remove_provider(&dir, &provider).map_err(settings_err)?;
    llm::statuses(&dir).map_err(settings_err)
}

#[command]
pub fn settings_flags_get(app: Engine) -> Result<FeatureFlags, InvokeError> {
    let dir = settings_dir(&app)?;
    Ok(crate::flags::load(&dir))
}

#[command]
pub fn settings_flags_set(
    app: Engine,
    state: State<AppState>,
    flags: FeatureFlags,
) -> Result<FeatureFlags, InvokeError> {
    let dir = settings_dir(&app)?;
    let saved = crate::flags::save(&dir, &flags).map_err(settings_err)?;
    crate::mcp_host::apply(&state, &dir, Some(&app)).map_err(settings_err)?;
    Ok(saved)
}

#[command]
pub fn universe_settings_get(state: State<AppState>) -> Result<UniverseSettings, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::effective_settings(&open.universe))
}

#[command]
pub fn universe_settings_set(
    state: State<AppState>,
    settings: UniverseSettings,
) -> Result<UniverseSettings, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::set_settings(open, settings)?)
}

struct SpellJob {
    enabled: bool,
    dialect: aa_spell::Dialect,
    text: String,
    words: Vec<String>,
}

fn map_dialect(dialect: SpellDialect) -> aa_spell::Dialect {
    match dialect {
        SpellDialect::American => aa_spell::Dialect::American,
        SpellDialect::British => aa_spell::Dialect::British,
        SpellDialect::Canadian => aa_spell::Dialect::Canadian,
        SpellDialect::Australian => aa_spell::Dialect::Australian,
        SpellDialect::Indian => aa_spell::Dialect::Indian,
    }
}

fn prepare_spell(
    state: &AppState,
    text: String,
    extra: Vec<String>,
) -> Result<SpellJob, InvokeError> {
    let guard = lock_open(state)?;
    let Some(open) = guard.as_ref() else {
        return Ok(SpellJob {
            enabled: true,
            dialect: aa_spell::Dialect::American,
            text,
            words: extra,
        });
    };
    let settings = universe::effective_settings(&open.universe);
    let mut words = settings.spell_words.clone().unwrap_or_default();
    words.extend(universe::spell_lexicon(open));
    words.extend(extra);
    Ok(SpellJob {
        enabled: settings.spell_enabled.unwrap_or(true),
        dialect: map_dialect(settings.spell_dialect.unwrap_or_default()),
        text,
        words,
    })
}

fn to_spell_hit(hit: aa_spell::Hit) -> SpellHit {
    SpellHit {
        from: hit.from,
        to: hit.to,
        word: hit.word,
        suggestions: hit.suggestions,
    }
}

/// Underlines for the open buffer. The webview sends the unsaved text; Rust adds
/// the universe's names. Prose is not logged and is not sent anywhere.
#[command(background)]
pub fn spell_lint(
    state: State<'_, AppState>,
    text: String,
    extra_words: Option<Vec<String>>,
) -> Result<Vec<SpellHit>, InvokeError> {
    let job = prepare_spell(&state, text, extra_words.unwrap_or_default())?;
    if !job.enabled {
        return Ok(Vec::new());
    }
    let hits = aa_spell::lint_nwd(&job.text, &job.words, job.dialect);
    Ok(hits.into_iter().map(to_spell_hit).collect())
}

#[command]
pub fn spell_add_word(
    state: State<AppState>,
    word: String,
) -> Result<UniverseSettings, InvokeError> {
    let _write = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::add_spell_word(open, &word)?)
}

#[command]
pub fn spell_remove_word(
    state: State<AppState>,
    word: String,
) -> Result<UniverseSettings, InvokeError> {
    let _write = lock_write(&state)?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::remove_spell_word(open, &word)?)
}

#[command(background)]
pub fn orphans_list(state: State<AppState>) -> Result<Vec<OrphanNwd>, InvokeError> {
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::list_orphans(open)?)
}

#[command]
pub fn orphan_delete(state: State<AppState>, rel: String) -> Result<(), InvokeError> {
    let _write = state.lock_window_write()?;
    let guard = lock_open(&state)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    state.own_writes.note(&rel);
    Ok(universe::delete_orphan(open, &rel)?)
}

#[command]
pub fn orphan_restore(
    state: State<AppState>,
    book_id: String,
    handle: String,
    clear_lock: Option<bool>,
) -> Result<ItemDto, InvokeError> {
    let _write = state.lock_window_write()?;
    let mut guard = lock_open(&state)?;
    let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
    let item = universe::restore_orphan(open, &book_id, &handle, clear_lock.unwrap_or(false))?;
    if let Some(rel) = item.rel.as_deref() {
        note_nwd_write(&state, rel);
    }
    Ok(item)
}

#[command]
pub fn diag_snapshot(app: Engine, state: State<AppState>) -> Result<DiagSnapshot, InvokeError> {
    ensure_log_dir(&app, &state);
    Ok(state.diag.snapshot())
}

#[cfg(test)]
mod lease_sync_tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-lease-sync-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn ident(path: &Path) {
        git_sync::set_identity(path, "Ada", "ada@example.com").unwrap();
    }

    fn write(root: &Path, rel: &str, body: &str) {
        let p = root.join(rel);
        if let Some(d) = p.parent() {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(p, body).unwrap();
    }

    fn status_ours(root: &Path, id: &str) -> bool {
        let now = universe::now_rfc3339();
        let mut status = git_sync::status(root).unwrap();
        if let Ok(Some(lease)) = universe::load_lease_optional(root) {
            status.lease = universe::lease_status_for(&lease, id, &now);
        }
        status.lease.is_some_and(|lease| lease.ours)
    }

    #[test]
    fn rejected_push_drops_the_local_lease() {
        let root = tmp();
        let origin = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        fs::create_dir_all(&origin).unwrap();
        let status = std::process::Command::new("git")
            .args(["-c", "init.defaultBranch=main", "init", "--bare"])
            .arg(&origin)
            .status()
            .unwrap();
        assert!(status.success());
        let url = format!("file://{}", origin.display());
        let state = AppState::default();

        git_sync::init(&a).unwrap();
        ident(&a);
        write(&a, "universe.json", "{\"books\":[]}\n");
        git_sync::snapshot(&a, "t0").unwrap();
        git_sync::set_remote(&a, &url).unwrap();
        git_sync::push(&a, None).unwrap();

        git_sync::init(&b).unwrap();
        ident(&b);
        git_sync::set_remote(&b, &url).unwrap();
        git_sync::fetch(&b, None).unwrap();
        git_sync::integrate(&b).unwrap();

        write(&a, "note.txt", "ahead\n");
        git_sync::snapshot(&a, "t1").unwrap();
        git_sync::push(&a, None).unwrap();

        let armed = record_local_lease(&state, &b, "dev-b", "box-b", false).unwrap();
        assert!(armed);
        let now = universe::now_rfc3339();
        let held = universe::load_lease(&b).unwrap();
        assert!(universe::lease_held_by_us(&held, "dev-b", &now));

        git_sync::snapshot_filtered(&b, "t2", CommitChats::None).unwrap();
        let push_err = git_sync::push(&b, None).unwrap_err();
        let err = finish_leased(&state, armed, &b, Err(push_err.into())).unwrap_err();
        assert!(!err.code.is_empty());

        let local = universe::load_lease_optional(&b).unwrap();
        assert!(
            local
                .as_ref()
                .is_none_or(|lease| !universe::lease_held_by_us(lease, "dev-b", &now)),
            "local lease must not claim this device after a rejected push"
        );
        assert!(!status_ours(&b, "dev-b"));

        let remote = git_sync::remote_file(&b, universe::LEASE_FILE)
            .unwrap()
            .map(|text| universe::parse_lease(&text).unwrap());
        universe::lease_check_acquire(remote.as_ref(), "dev-c", &now, false).unwrap();
        universe::lease_check_acquire(remote.as_ref(), "dev-b", &now, false).unwrap();
        assert!(record_local_lease(&state, &b, "dev-b", "box-b", false).unwrap());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn conflicts_publish_the_lease() {
        let root = tmp();
        let origin = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        fs::create_dir_all(&origin).unwrap();
        let status = std::process::Command::new("git")
            .args(["-c", "init.defaultBranch=main", "init", "--bare"])
            .arg(&origin)
            .status()
            .unwrap();
        assert!(status.success());
        let url = format!("file://{}", origin.display());
        let state = AppState::default();
        let creds = git_sync::Credentials::default();
        let chapter = "books/one/chapter.nwd";

        git_sync::init(&a).unwrap();
        ident(&a);
        write(&a, "universe.json", "{\"books\":[]}\n");
        write(&a, chapter, "base\n");
        git_sync::snapshot(&a, "t0").unwrap();
        git_sync::set_remote(&a, &url).unwrap();
        git_sync::push(&a, None).unwrap();

        git_sync::init(&b).unwrap();
        ident(&b);
        git_sync::set_remote(&b, &url).unwrap();
        git_sync::fetch(&b, None).unwrap();
        git_sync::integrate(&b).unwrap();

        // A pushed a chapter. B is behind, with its own unsaved chapter body.
        write(&a, chapter, "from A\n");
        git_sync::snapshot(&a, "t1").unwrap();
        git_sync::push(&a, None).unwrap();
        write(&b, chapter, "from B\n");
        let armed = record_local_lease(&state, &b, "dev-b", "box-b", false).unwrap();
        assert!(armed);

        // The lease publish Sync runs first: fetch, one commit on the remote
        // tip with only lease.json, push that commit (not HEAD).
        git_sync::fetch_with(&b, &creds).unwrap();
        let head_before = git_sync::status(&b).unwrap().last_snapshot;
        let oid = {
            let _w = lock_write(&state).unwrap();
            git_sync::commit_on_remote_tip(&b, &[universe::LEASE_FILE], "AuthorAssist lease")
                .unwrap()
                .expect("a lease to publish")
        };
        git_sync::push_oid(&b, &oid, &creds).unwrap();
        assert_eq!(git_sync::status(&b).unwrap().last_snapshot, head_before);

        // The remote now names dev-b, and dev-a is held out.
        git_sync::fetch_with(&a, &creds).unwrap();
        let remote = universe::parse_lease(
            &git_sync::remote_file(&a, universe::LEASE_FILE)
                .unwrap()
                .expect("published lease"),
        )
        .unwrap();
        assert_eq!(remote.device_id, "dev-b");
        let now = universe::now_rfc3339();
        let held = universe::lease_check_acquire(Some(&remote), "dev-a", &now, false).unwrap_err();
        assert!(
            matches!(held, universe::Error::LeaseHeld { .. }),
            "{held:?}"
        );

        // The commit that carried it still has A's chapter, not B's.
        assert_eq!(
            git_sync::remote_file(&a, chapter).unwrap().as_deref(),
            Some("from A\n")
        );
        // B's chapter was never committed.
        assert_eq!(fs::read_to_string(b.join(chapter)).unwrap(), "from B\n");
        assert!(git_sync::status(&b).unwrap().dirty);

        // Sync then snapshots B and integrates: the chapter conflicts, and
        // the published lease is already on the remote.
        git_sync::snapshot_filtered(&b, "t2", CommitChats::None).unwrap();
        git_sync::fetch_with(&b, &creds).unwrap();
        assert_eq!(
            git_sync::integrate(&b).unwrap(),
            git_sync::Integrate::Conflicts
        );
        let conflicts = git_sync::conflict_files(&b).unwrap();
        assert!(conflicts.iter().any(|c| c.path == chapter), "{conflicts:?}");
        assert!(conflicts.iter().all(|c| c.path != universe::LEASE_FILE));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn successful_push_keeps_the_holder() {
        let root = tmp();
        let origin = root.join("origin.git");
        let a = root.join("a");
        fs::create_dir_all(&origin).unwrap();
        let status = std::process::Command::new("git")
            .args(["-c", "init.defaultBranch=main", "init", "--bare"])
            .arg(&origin)
            .status()
            .unwrap();
        assert!(status.success());
        let url = format!("file://{}", origin.display());
        let state = AppState::default();

        git_sync::init(&a).unwrap();
        ident(&a);
        write(&a, "universe.json", "{\"books\":[]}\n");
        git_sync::snapshot(&a, "t0").unwrap();
        git_sync::set_remote(&a, &url).unwrap();
        git_sync::push(&a, None).unwrap();

        let armed = record_local_lease(&state, &a, "dev-a", "box-a", false).unwrap();
        git_sync::snapshot_filtered(&a, "t1", CommitChats::None).unwrap();
        git_sync::push(&a, None).unwrap();
        finish_leased(&state, armed, &a, Ok(())).unwrap();

        let now = universe::now_rfc3339();
        let held = universe::load_lease(&a).unwrap();
        assert!(universe::lease_held_by_us(&held, "dev-a", &now));
        assert!(status_ours(&a, "dev-a"));
        let remote = universe::parse_lease(
            &git_sync::remote_file(&a, universe::LEASE_FILE)
                .unwrap()
                .expect("pushed lease"),
        )
        .unwrap();
        assert!(universe::lease_held_by_us(&remote, "dev-a", &now));
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod window_fence_tests {
    use super::*;

    #[test]
    fn window_writes_wait_for_universe_follow_after_an_mcp_switch() {
        let state = AppState::default();
        assert!(lock_write(&state).is_ok());
        state
            .window_behind
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let err = lock_write(&state).unwrap_err();
        assert_eq!(err.code, "universe-switched");
        window_caught_up(&state);
        assert!(lock_write(&state).is_ok());
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod refuse_private_path_window_tests {
    use super::*;
    use crate::host::{NoUi, Paths, Runtime};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// An engine whose app folders are all inside a fresh temp dir.
    fn engine() -> (Scratch, Engine) {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("aa-window-private-{}-{n}", std::process::id()));
        for dir in ["config", "data", "local", "logs", "exports"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let engine = Engine::new(
            Paths::new(
                root.join("config"),
                root.join("data"),
                root.join("local"),
                root.join("logs"),
            ),
            NoUi,
            Runtime::Own,
        )
        .unwrap();
        (Scratch(fs::canonicalize(&root).unwrap()), engine)
    }

    fn spec() -> aa_ipc::InterchangeImportSpec {
        serde_json::from_value(serde_json::json!({ "place": "new-book" })).unwrap()
    }

    #[test]
    fn refuse_private_path_window_import_src_in_config_dir() {
        let (root, engine) = engine();
        let src = root.0.join("config").join("mcp-policy.json");
        let err = interchange_import(
            engine.clone(),
            engine.state(),
            "md".into(),
            src.display().to_string(),
            spec(),
        )
        .unwrap_err();
        assert_eq!(err.code, "path", "{}", err.message);
        assert!(err.message.contains("src"), "{}", err.message);
    }

    #[test]
    fn refuse_private_path_window_exports_dest_in_config_dir() {
        let (root, engine) = engine();
        let dest = root.0.join("config").join("new").join("out.epub");
        let dest = dest.display().to_string();
        let epub = epub_export(
            engine.clone(),
            engine.state(),
            "b".into(),
            dest.clone(),
            None,
        );
        let interchange = interchange_export(
            engine.clone(),
            engine.state(),
            "md".into(),
            dest.clone(),
            Vec::new(),
            None,
            None,
            None,
            None,
        );
        let installment = installment_export(
            engine.clone(),
            engine.state(),
            serde_json::from_value(serde_json::json!({
                "bookId": "b",
                "select": { "kind": "scheduled" }
            }))
            .unwrap(),
            dest.clone(),
        );
        let manuscript = manuscript_export(
            engine.clone(),
            engine.state(),
            serde_json::from_value(serde_json::json!({ "bookId": "b" })).unwrap(),
            dest.clone(),
        );
        let attribution = crate::attr::attribution_export(engine.clone(), engine.state(), dest);
        for err in [
            epub.unwrap_err(),
            interchange.unwrap_err(),
            installment.map(|_| ()).unwrap_err(),
            manuscript.map(|_| ()).unwrap_err(),
            attribution.map(|_| ()).unwrap_err(),
        ] {
            assert_eq!(err.code, "path", "{}", err.message);
            assert!(err.message.contains("dest"), "{}", err.message);
        }
        // A relative path is refused the same way.
        let err = refuse_window_path(&engine, "dest", "out.epub").unwrap_err();
        assert_eq!(err.code, "path");
    }

    #[test]
    fn refuse_private_path_window_attribution_dest_in_replica() {
        let (root, engine) = engine();
        let uni = universe::create(root.0.join("exports"), "Ember").unwrap();
        let replica = fs::canonicalize(uni.root()).unwrap();
        *engine.state::<AppState>().open.lock().unwrap() = Some(uni);
        // The final path does not exist; its parent is the replica root.
        let inside = replica.join("attribution.json");
        let err = crate::attr::attribution_export(
            engine.clone(),
            engine.state(),
            inside.display().to_string(),
        )
        .unwrap_err();
        assert_eq!(err.code, "path-escape", "{}", err.message);
        assert!(!inside.exists());
        // Folders that do not exist yet under the replica are inside too.
        let deeper = replica.join("new").join("sub").join("a.json");
        let err = crate::attr::attribution_export(
            engine.clone(),
            engine.state(),
            deeper.display().to_string(),
        )
        .unwrap_err();
        assert_eq!(err.code, "path-escape", "{}", err.message);
        // Outside both the replica and the app folders, the export runs.
        let outside = root.0.join("exports").join("attribution.json");
        let written = crate::attr::attribution_export(
            engine.clone(),
            engine.state(),
            outside.display().to_string(),
        )
        .unwrap();
        assert!(Path::new(&written).exists(), "{written}");
    }

    #[test]
    fn refuse_private_path_window_accepts_a_path_outside_app_folders() {
        let (_root, engine) = engine();
        let outside = std::env::temp_dir().join("aa-window-private-elsewhere.epub");
        let outside = outside.display().to_string();
        // No universe is open, so each command stops at its own body.
        let err = interchange_import(
            engine.clone(),
            engine.state(),
            "md".into(),
            outside.clone(),
            spec(),
        )
        .unwrap_err();
        assert_ne!(err.code, "path", "{}", err.message);
        let err =
            epub_export(engine.clone(), engine.state(), "b".into(), outside, None).unwrap_err();
        assert_ne!(err.code, "path", "{}", err.message);
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod universe_create_lock_tests {
    use super::*;
    use crate::host::{NoUi, Paths, Runtime};
    use std::sync::mpsc;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn engine() -> (Scratch, Engine) {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("aa-create-lock-{}-{n}", std::process::id()));
        for dir in ["config", "data", "local", "logs", "exports"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let engine = Engine::new(
            Paths::new(
                root.join("config"),
                root.join("data"),
                root.join("local"),
                root.join("logs"),
            ),
            NoUi,
            Runtime::Own,
        )
        .unwrap();
        (Scratch(fs::canonicalize(&root).unwrap()), engine)
    }

    /// `universe_create` holds `write_mu` across the create and the swap, as
    /// `universe_open` does, so another writer holding it makes the create wait.
    #[test]
    fn universe_create_waits_for_write_mu() {
        let (_root, engine) = engine();
        let hold = Duration::from_millis(300);
        let (held_tx, held_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            let holder = scope.spawn(|| {
                let state = engine.state::<AppState>();
                let guard = state.write_mu.lock().unwrap_or_else(|err| err.into_inner());
                held_tx.send(()).unwrap();
                std::thread::sleep(hold);
                // Stamp before the drop: a create that waited for the lock
                // cannot return earlier than this.
                done_tx.send(Instant::now()).unwrap();
                drop(guard);
            });
            // The holder always releases on its own, so a missing lock fails
            // the assertions below instead of hanging.
            held_rx.recv_timeout(Duration::from_secs(10)).unwrap();
            let started = Instant::now();
            let result = universe_create(engine.clone(), engine.state(), "Ember Sea".into());
            let returned = Instant::now();
            let released = done_rx.recv_timeout(Duration::from_secs(10)).unwrap();
            holder.join().unwrap();
            result.expect("universe_create succeeds once the lock is free");
            assert!(
                returned - started >= Duration::from_millis(100),
                "universe_create returned in {:?} while write_mu was held",
                returned - started
            );
            // `universe::create` alone can take over 100ms, so the elapsed
            // check is not enough; the return must follow the release stamp.
            assert!(
                returned >= released,
                "universe_create returned before write_mu was released"
            );
        });
    }
}

/// `universe_delete` and `sync_run` called through the registry, as the desktop calls
/// them (#603). Everything lives in a temp dir; the remote is a `file://` bare repo.
/// Nothing here holds a lock across a wait: the one `run_mu` guard is dropped before the
/// next call.
#[cfg(all(test, not(target_os = "android")))]
mod command_flow_tests {
    use super::*;
    use crate::host::{NoUi, Paths, Runtime};
    use serde_json::{json, Value};
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct Rig {
        scratch: Scratch,
        engine: Engine,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = self.call("universe_close", Value::Null);
        }
    }

    impl Rig {
        fn new() -> Rig {
            let n = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root =
                std::env::temp_dir().join(format!("aa-command-flow-{}-{n}", std::process::id()));
            fs::create_dir_all(&root).unwrap();
            let engine = Engine::new(
                Paths::new(
                    root.join("config"),
                    root.join("data"),
                    root.join("local"),
                    root.join("logs"),
                ),
                NoUi,
                Runtime::Own,
            )
            .unwrap();
            Rig {
                scratch: Scratch(root),
                engine,
            }
        }

        fn root(&self) -> &Path {
            &self.scratch.0
        }

        fn call(&self, id: &str, args: Value) -> Result<Value, InvokeError> {
            crate::registry().invoke(&self.engine, id, args)
        }

        fn ok(&self, id: &str, args: Value) -> Value {
            self.call(id, args)
                .unwrap_or_else(|e| panic!("{id}: {} ({})", e.message, e.code))
        }

        fn code(&self, id: &str, args: Value) -> String {
            match self.call(id, args) {
                Ok(v) => panic!("{id} should have failed, got {v}"),
                Err(e) => e.code,
            }
        }

        /// A new universe, left open. Returns its id.
        fn create(&self, name: &str) -> String {
            let dto = self.ok("universe_create", json!({ "name": name }));
            dto["universe"]["id"].as_str().unwrap().to_owned()
        }

        fn replica(&self, id: &str) -> PathBuf {
            universe::replica_path(universes_dir(&self.engine).unwrap(), id).unwrap()
        }

        fn in_library(&self, id: &str) -> bool {
            self.ok("universe_list_recents", Value::Null)
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["id"] == id)
        }

        fn device_id(&self) -> String {
            device_pair(&self.engine).unwrap().0
        }

        /// Names a bare `file://` origin as this universe's remote.
        fn with_remote(&self) -> PathBuf {
            let origin = self.root().join("origin.git");
            fs::create_dir_all(&origin).unwrap();
            git(
                &origin,
                &["-c", "init.defaultBranch=main", "init", "--bare", "-q"],
            );
            self.ok(
                "sync_set_identity",
                json!({"name": "Test Writer", "email": "writer@example.invalid"}),
            );
            self.ok(
                "sync_set_remote",
                json!({"url": format!("file://{}", origin.display())}),
            );
            origin
        }
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// `lease.json` on the origin's `main`, parsed.
    fn remote_lease(origin: &Path) -> aa_ipc::Lease {
        universe::parse_lease(&git(origin, &["show", "main:lease.json"])).unwrap()
    }

    fn remote_head(origin: &Path) -> String {
        git(origin, &["rev-parse", "main"])
    }

    /// Another device takes the lease: a second clone of the origin commits its own
    /// `lease.json` and pushes it as a fast-forward.
    fn other_device_takes_the_lease(rig: &Rig, origin: &Path) {
        let clone = rig.root().join("other");
        let url = format!("file://{}", origin.display());
        git(rig.root(), &["clone", "-q", &url, clone.to_str().unwrap()]);
        let lease = universe::lease_holder(
            "dev-other".into(),
            "Other laptop".into(),
            universe::lease_unix_now(),
        );
        universe::save_lease(&clone, &lease).unwrap();
        git(&clone, &["add", "lease.json"]);
        git(
            &clone,
            &[
                "-c",
                "user.name=Other",
                "-c",
                "user.email=other@example.invalid",
                "commit",
                "-q",
                "-m",
                "other device lease",
            ],
        );
        git(&clone, &["push", "-q", "origin", "HEAD:main"]);
    }

    #[test]
    fn sync_refuses_another_universe_and_leaves_its_remote_alone() {
        for mode in ["sync", "save-to-remote", "get-latest"] {
            let rig = Rig::new();
            let id = rig.create("Ember Sea");
            let origin = rig.with_remote();
            let replica = rig.replica(&id);
            // As after an earlier Sync: the committed lease names a holder.
            let lease = universe::lease_holder(
                "dev-old".into(),
                "Old laptop".into(),
                universe::lease_unix_now() - 100_000,
            );
            universe::save_lease(&replica, &lease).unwrap();
            git_sync::snapshot(&replica, "t0").unwrap();

            let other = rig.root().join("other");
            let url = format!("file://{}", origin.display());
            git(rig.root(), &["clone", "-q", &url, other.to_str().unwrap()]);
            fs::write(other.join("universe.json"), "{\"id\":\"other\"}\n").unwrap();
            git(&other, &["add", "universe.json"]);
            git(
                &other,
                &[
                    "-c",
                    "user.name=Other",
                    "-c",
                    "user.email=other@example.invalid",
                    "commit",
                    "-q",
                    "-m",
                    "another universe",
                ],
            );
            git(&other, &["push", "-q", "origin", "HEAD:main"]);

            let tip = remote_head(&origin);
            let head = git(&replica, &["rev-parse", "HEAD"]);
            let doc = fs::read_to_string(replica.join("universe.json")).unwrap();

            let code = rig.code("sync_run", json!({ "mode": mode }));

            assert_eq!(code, "wrong-universe", "{mode}");
            assert_eq!(remote_head(&origin), tip, "{mode}");
            assert_eq!(git(&replica, &["rev-parse", "HEAD"]), head, "{mode}");
            assert_eq!(git(&replica, &["status", "--porcelain"]), "", "{mode}");
            assert_eq!(
                fs::read_to_string(replica.join("universe.json")).unwrap(),
                doc
            );
        }
    }

    // ---- universe_delete ----

    #[test]
    fn universe_delete_refuses_a_wrong_confirm_name() {
        let rig = Rig::new();
        let id = rig.create("Ember Sea");
        rig.ok("universe_close", Value::Null);

        let code = rig.code(
            "universe_delete",
            json!({"id": id, "confirmName": "Ember Seas"}),
        );
        assert_eq!(code, "confirm-name");
        assert!(rig.replica(&id).join("universe.json").is_file());
        assert!(rig.in_library(&id));
    }

    #[test]
    fn universe_delete_is_refused_while_run_mu_is_held() {
        let rig = Rig::new();
        let id = rig.create("Ember Sea");
        rig.ok("universe_close", Value::Null);

        {
            // A Sync (or a job) owns `run_mu`. The delete only try-locks, so it
            // answers at once; the guard goes out of scope before the next call.
            let state = rig.engine.state::<AppState>();
            let _run = state.inner().run_mu.lock().unwrap();
            let code = rig.code(
                "universe_delete",
                json!({"id": id, "confirmName": "Ember Sea"}),
            );
            assert_eq!(code, "sync-running");
        }
        assert!(rig.replica(&id).join("universe.json").is_file());
        assert!(rig.in_library(&id));

        // With the lock free the same call goes through.
        rig.ok(
            "universe_delete",
            json!({"id": id, "confirmName": "Ember Sea"}),
        );
        assert!(!rig.replica(&id).exists());
    }

    #[test]
    fn universe_delete_removes_a_closed_universe_and_leaves_the_others() {
        let rig = Rig::new();
        let doomed = rig.create("Ember Sea");
        rig.ok("universe_close", Value::Null);
        let kept = rig.create("Salt Road");
        rig.ok("universe_close", Value::Null);

        // The confirm name is trimmed, as `universe::delete_universe` does.
        rig.ok(
            "universe_delete",
            json!({"id": doomed, "confirmName": " Ember Sea "}),
        );
        assert!(!rig.replica(&doomed).exists());
        assert!(!rig.in_library(&doomed));
        assert!(rig.replica(&kept).join("universe.json").is_file());
        assert!(rig.in_library(&kept));
        // Nothing was open, and nothing is now.
        assert_eq!(
            rig.code("universe_current", Value::Null),
            "no-universe-open"
        );
    }

    #[test]
    fn universe_delete_of_the_open_universe_releases_its_lease() {
        let rig = Rig::new();
        let id = rig.create("Ember Sea");
        let origin = rig.with_remote();
        let report = rig.ok("sync_run", json!({"mode": "sync"}));
        assert_eq!(report["pushed"], true, "{report}");
        let ours = rig.device_id();
        let held = remote_lease(&origin);
        assert_eq!(held.device_id, ours, "Sync took the lease");
        assert!(universe::lease_held_by_us(
            &held,
            &ours,
            &universe::now_rfc3339()
        ));

        // The universe is still open; the delete closes it.
        rig.ok(
            "universe_delete",
            json!({"id": id, "confirmName": "Ember Sea"}),
        );
        assert!(!rig.replica(&id).exists());
        assert!(!rig.in_library(&id));
        assert_eq!(
            rig.code("universe_current", Value::Null),
            "no-universe-open"
        );

        // The release was pushed: nobody holds the lease on the remote now.
        let after = remote_lease(&origin);
        assert!(
            universe::lease_status_for(&after, "", &universe::now_rfc3339()).is_none(),
            "{after:?}"
        );
        // The writer's remote itself stays.
        assert!(!remote_head(&origin).is_empty());
    }

    // ---- sync_run ----

    #[test]
    fn sync_and_save_to_remote_are_refused_while_another_device_holds_the_lease() {
        let rig = Rig::new();
        rig.create("Ember Sea");
        let origin = rig.with_remote();
        rig.ok("sync_run", json!({"mode": "sync"}));
        other_device_takes_the_lease(&rig, &origin);
        let head = remote_head(&origin);
        assert_eq!(remote_lease(&origin).device_id, "dev-other");

        for mode in ["sync", "save-to-remote"] {
            let err = rig.call("sync_run", json!({"mode": mode})).expect_err(mode);
            assert_eq!(err.code, "lease-held", "{mode}: {}", err.message);
            assert!(err.message.contains("Other laptop"), "{}", err.message);
        }
        // Nothing reached the remote, and the lock was released for the next call.
        assert_eq!(remote_head(&origin), head);
        assert_eq!(remote_lease(&origin).device_id, "dev-other");
    }

    #[test]
    fn steal_takes_the_lease_from_another_device() {
        let rig = Rig::new();
        rig.create("Ember Sea");
        let origin = rig.with_remote();
        rig.ok("sync_run", json!({"mode": "sync"}));
        other_device_takes_the_lease(&rig, &origin);
        assert_eq!(
            rig.code("sync_run", json!({"mode": "save-to-remote"})),
            "lease-held"
        );

        // Steal goes through Sync: it publishes the lease on the remote tip first, then
        // integrates the other device's commit and pushes.
        let report = rig.ok("sync_run", json!({"mode": "sync", "steal": true}));
        assert_eq!(report["pushed"], true, "{report}");
        assert_eq!(report["status"]["lease"]["ours"], true, "{report}");
        assert_eq!(remote_lease(&origin).device_id, rig.device_id());

        // The lease is ours now, so the plain modes go through without a steal.
        let report = rig.ok("sync_run", json!({"mode": "save-to-remote"}));
        assert_eq!(report["pushed"], true, "{report}");
        let report = rig.ok("sync_run", json!({"mode": "sync"}));
        assert_eq!(report["pushed"], true, "{report}");
    }

    #[test]
    fn get_latest_refuses_unsaved_buffers_and_a_dirty_tree() {
        let rig = Rig::new();
        let id = rig.create("Ember Sea");
        let origin = rig.with_remote();
        rig.ok("sync_run", json!({"mode": "sync"}));
        other_device_takes_the_lease(&rig, &origin);
        let head = remote_head(&origin);

        // An unsaved editor buffer is refused before anything is flushed or fetched.
        let code = rig.code(
            "sync_run",
            json!({"mode": "get-latest", "dirty": [{
                "rel": "books/none/content/x.nwd", "text": "typed", "expectedHash": ""
            }]}),
        );
        assert_eq!(code, "dirty-worktree");

        // So is a changed file on disk.
        let note = rig.replica(&id).join("scratch-note.txt");
        fs::write(&note, "unsaved\n").unwrap();
        assert_eq!(
            rig.code("sync_run", json!({"mode": "get-latest"})),
            "dirty-worktree"
        );
        assert_eq!(remote_head(&origin), head);

        // A clean tree gets the other device's commit, and with it the lease it holds:
        // Get latest never takes the lease, and it pushes nothing.
        fs::remove_file(&note).unwrap();
        let report = rig.ok("sync_run", json!({"mode": "get-latest"}));
        assert_eq!(report["fetched"], true, "{report}");
        assert_eq!(report["pushed"], false, "{report}");
        assert_eq!(report["status"]["lease"]["ours"], false, "{report}");
        assert_eq!(remote_head(&origin), head);
    }
}

#[cfg(test)]
mod open_remote_tests {
    use super::*;

    #[test]
    fn an_address_password_never_reaches_the_error_text() {
        let url = "https://ada:s3cret-token@git.example/novel.git";
        let err = without_credentials(
            InvokeError {
                code: "git".into(),
                message: format!("cannot reach {url} as ada:s3cret-token (s3cret-token)"),
            },
            url,
        );
        assert_eq!(err.message, "cannot reach the Git address as *** (***)");
    }
}
