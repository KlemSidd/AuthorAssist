//! Google Drive snapshot backup commands. Not Docs. Git remains Sync.

use aa_engine_macros::command;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::host::{Engine, State};
use aa_ipc::{DirtyFile, DriveStatus, RemoteUniverse, S3SnapshotInfo, UniverseDto};
use drive_backup::DriveToken;

use crate::error::InvokeError;
use crate::jobs;
use crate::scratch::{Scratch, Staging};
use crate::state::AppState;

const SLOT: &str = "google-drive";
const TOKEN_FILE: &str = "drive-token.json";

fn settings_dir(app: &Engine) -> Result<PathBuf, InvokeError> {
    app.path().app_config_dir().map_err(InvokeError::from)
}

fn unpack_token(blob: &str) -> Option<DriveToken> {
    let tok: DriveToken = serde_json::from_str(blob).ok()?;
    if tok.access_token.is_empty() && tok.refresh_token.is_none() {
        None
    } else {
        Some(tok)
    }
}

fn load_token(dir: &Path) -> Option<DriveToken> {
    aa_secrets::load(SLOT, &dir.join(TOKEN_FILE))
        .ok()
        .flatten()
        .and_then(|blob| unpack_token(&blob))
}

fn save_token(dir: &Path, token: &DriveToken) -> Result<(), InvokeError> {
    let packed = serde_json::to_string(token).unwrap_or_default();
    aa_secrets::save(SLOT, &packed, &dir.join(TOKEN_FILE))?;
    Ok(())
}

fn clear_token(dir: &Path) -> Result<(), InvokeError> {
    aa_secrets::clear(SLOT, &dir.join(TOKEN_FILE))?;
    Ok(())
}

fn status_from(dir: &Path) -> DriveStatus {
    let tok = load_token(dir);
    DriveStatus {
        signed_in: tok.is_some(),
        pkce_available: drive_backup::client_id().is_some(),
        email: tok.and_then(|t| t.email),
    }
}

/// Serializes every read-refresh-save of the Drive token against sign-in and
/// sign-out, so a refresh that started on the old token never writes it back.
static TOKEN_MU: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn token_lock() -> std::sync::MutexGuard<'static, ()> {
    TOKEN_MU.lock().unwrap_or_else(|err| err.into_inner())
}

/// A fresh access token. Load, refresh, and save happen under one lock.
fn live_access(dir: &Path) -> Result<String, InvokeError> {
    let _token = token_lock();
    let mut tok = load_token(dir).ok_or(drive_backup::Error::NeedAuth)?;
    let access = drive_backup::ensure_access(&mut tok)?;
    let _ = save_token(dir, &tok);
    Ok(access)
}

#[command]
pub fn drive_status(app: Engine) -> Result<DriveStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    Ok(status_from(&dir))
}

#[command(background)]
pub fn drive_connect(app: Engine) -> Result<DriveStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    let (listener, url, verifier, redirect) = drive_backup::start_auth()?;
    crate::links::open_https(&app, &url).map_err(|message| InvokeError {
        code: "open-url".into(),
        message,
    })?;
    let code = drive_backup::wait_for_code(&listener, Duration::from_secs(180))?;
    let tok = drive_backup::exchange_code(&code, &redirect, &verifier)?;
    {
        let _token = token_lock();
        save_token(&dir, &tok)?;
    }
    Ok(status_from(&dir))
}

// Async: it may wait for a token refresh that is on the network.
#[command(background)]
pub fn drive_sign_out(app: Engine) -> Result<DriveStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    {
        let _token = token_lock();
        clear_token(&dir)?;
    }
    Ok(status_from(&dir))
}

#[command(background)]
pub fn drive_backup(
    app: Engine,
    state: State<AppState>,
    dirty: Option<Vec<DirtyFile>>,
) -> Result<S3SnapshotInfo, InvokeError> {
    let _run = jobs::lock_run(&app, &state)?;
    jobs::flush_dirty(&state, dirty.as_deref().unwrap_or(&[]))?;
    let dir = settings_dir(&app)?;
    let scratch = Scratch::new("drive").map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })?;
    let tmp = scratch.path();
    let crate::s3::BackupSnapshot { zip_path, manifest } =
        crate::s3::pack_backup_snapshot(&state, &dir, tmp)?;
    let universe_id = manifest.universe_id.clone();
    let access = live_access(&dir)?;
    let folder = drive_backup::ensure_folder(&access)?;
    let name = drive_backup::snapshot_name(&universe_id, &manifest.id);
    drive_backup::upload_zip(&access, &folder, &name, &manifest.universe_name, &zip_path)?;
    Ok(S3SnapshotInfo {
        id: manifest.id,
        created_at: manifest.created_at,
        universe_id: manifest.universe_id,
        universe_name: manifest.universe_name,
        has_attribution: manifest.has_attribution,
    })
}

#[command(background)]
pub fn drive_list(app: Engine, state: State<AppState>) -> Result<Vec<String>, InvokeError> {
    let dir = settings_dir(&app)?;
    let access = live_access(&dir)?;
    // Copy the id out and drop the lock before the network calls.
    let universe_id = {
        let guard = state.open.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        open.universe.id.clone()
    };
    let folder = drive_backup::ensure_folder(&access)?;
    let files = drive_backup::list_zips(&access, &folder, &universe_id)?;
    Ok(files
        .into_iter()
        .filter_map(|f| drive_backup::parse_snapshot_id(&f.name, &universe_id))
        .collect())
}

/// Every universe with a snapshot in Drive. Needs no open universe.
#[command(background)]
pub fn drive_list_universes(app: Engine) -> Result<Vec<RemoteUniverse>, InvokeError> {
    let dir = settings_dir(&app)?;
    let access = live_access(&dir)?;
    let folder = drive_backup::ensure_folder(&access)?;
    let files = drive_backup::list_all_zips(&access, &folder)?;
    Ok(drive_backup::group_universes(&files)
        .into_iter()
        .map(|u| RemoteUniverse {
            key: u.file_id,
            universe_id: Some(u.universe_id),
            name: u.name,
            latest_snapshot_id: u.latest_id,
            latest_at: u.latest_at,
        })
        .collect())
}

/// Add a universe this app does not have from a Drive snapshot. Like
/// `universe_open_remote`, it does not switch: the window then opens it.
#[command(background)]
pub fn drive_open_universe(
    app: Engine,
    state: State<AppState>,
    key: String,
) -> Result<UniverseDto, InvokeError> {
    let dirs = crate::s3::add_dirs(&app, &state)?;
    let access = live_access(&dirs.settings)?;
    let folder = drive_backup::ensure_folder(&access)?;
    // The key comes from the window: only a file the list holds is fetched.
    let files = drive_backup::list_all_zips(&access, &folder)?;
    let file = files
        .iter()
        .find(|f| f.id == key)
        .ok_or(drive_backup::Error::Drive("snapshot not found".into()))?;
    let listed = drive_backup::group_universes(std::slice::from_ref(file))
        .pop()
        .ok_or(drive_backup::Error::Drive("snapshot not found".into()))?;
    let staging = Staging::new(&dirs.data).map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })?;
    let zip = staging.path().join("snapshot.zip");
    drive_backup::download_zip(&access, &file.id, &zip)?;
    crate::s3::add_from_zip(
        &state,
        &zip,
        staging.path(),
        Some(&listed.universe_id),
        &dirs,
    )
}

#[command(background)]
pub fn drive_restore(
    app: Engine,
    state: State<AppState>,
    confirm: bool,
    force: Option<bool>,
    snapshot_id: Option<String>,
    dirty: Option<Vec<DirtyFile>>,
) -> Result<S3SnapshotInfo, InvokeError> {
    if !confirm {
        return Err(InvokeError {
            code: "confirm".into(),
            message: "Restore replaces the live universe. Confirm in the UI first.".into(),
        });
    }
    let _run = jobs::lock_run(&app, &state)?;
    let dirty_files = dirty.as_deref().unwrap_or(&[]);
    if !dirty_files.is_empty() {
        return Err(git_sync::Error::DirtyWorktree.into());
    }
    let fingerprint_before = {
        let guard = state.open.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        let pending = universe::list_patches(open)?;
        let has_pending = pending.iter().any(|p| {
            matches!(
                p.status,
                aa_ipc::PatchStatus::Pending | aa_ipc::PatchStatus::Stale
            )
        });
        if has_pending && !force.unwrap_or(false) {
            return Err(InvokeError {
                code: "pending-patches".into(),
                message: "Pending patches would be replaced. Confirm restore.".into(),
            });
        }
        // The download below holds no write_mu, so autosave can land during
        // it. Compare against this under write_mu before replacing (#591).
        git_sync::worktree_fingerprint(open.root())?
    };
    let dir = settings_dir(&app)?;
    let scratch = Scratch::new("drive").map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })?;
    let tmp = scratch.path();
    let universe_id = {
        let guard = state.open.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        open.universe.id.clone()
    };
    let access = live_access(&dir)?;
    let folder = drive_backup::ensure_folder(&access)?;
    let files = drive_backup::list_zips(&access, &folder, &universe_id)?;
    let file = if let Some(id) = snapshot_id.as_deref().filter(|s| !s.is_empty()) {
        files
            .into_iter()
            .find(|f| drive_backup::parse_snapshot_id(&f.name, &universe_id).as_deref() == Some(id))
            .ok_or(drive_backup::Error::Drive("snapshot not found".into()))?
    } else {
        files
            .into_iter()
            .next()
            .ok_or(drive_backup::Error::Drive("snapshot not found".into()))?
    };
    let zip_path = tmp.join("snapshot.zip");
    drive_backup::download_zip(&access, &file.id, &zip_path)?;
    let extracted = tmp.join("extracted");
    let man = s3_backup::extract_zip(&zip_path, &extracted)?;
    let our_id = universe::load_or_create_device(&dir)?.0;
    {
        let _w = state.lock_window_write()?;
        let mut guard = state.open.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
        let fingerprint_after = git_sync::worktree_fingerprint(open.root())?;
        crate::s3::refuse_if_worktree_changed(&fingerprint_before, &fingerprint_after)?;
        crate::s3::refuse_other_snapshot(&open.universe.id, &man, &extracted)?;
        universe::restore_replica_files(open.root(), extracted.join("replica"))?;
        open.universe = universe::load_doc(open.root())?;
        open.book_locks.clear();
        let attr_src = extracted.join("attribution");
        let attr_store = attribution::Store::open(&dir, &open.universe.id, &our_id)?;
        let dest = attr_store.dir();
        if dest.exists() {
            let _ = fs::remove_dir_all(&dest);
        }
        if attr_src.is_dir() {
            copy_dir(&attr_src, &dest)?;
        }
    }
    Ok(S3SnapshotInfo {
        id: man.id,
        created_at: man.created_at,
        universe_id: man.universe_id,
        universe_name: man.universe_name,
        has_attribution: man.has_attribution,
    })
}

fn copy_dir(src: &Path, dest: &Path) -> Result<(), InvokeError> {
    fs::create_dir_all(dest).map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })?;
    for entry in fs::read_dir(src).map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })? {
        let entry = entry.map_err(|e| InvokeError {
            code: "io".into(),
            message: e.to_string(),
        })?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if from.is_dir() {
            copy_dir(&from, &to)?;
        } else if from.is_file() {
            fs::copy(&from, &to).map_err(|e| InvokeError {
                code: "io".into(),
                message: e.to_string(),
            })?;
        }
    }
    Ok(())
}
