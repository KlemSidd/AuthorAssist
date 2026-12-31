//! S3-compatible snapshot backup settings and commands.
//!
//! Git remains the live cross-device lock. S3 `lease.json` in the user's
//! bucket serializes backup/restore only.

use aa_engine_macros::command;
use std::fs;
use std::path::{Path, PathBuf};

use crate::host::{Engine, State};
use aa_ipc::{
    DirtyFile, RemoteUniverse, S3BackupPrefs, S3BackupStatus, S3SnapshotInfo, UniverseDto,
};
use s3_backup::{pack_zip, ObjectStore, S3Config, S3Http, SnapshotInfo, DEFAULT_ROOT};
use serde::{Deserialize, Serialize};

use crate::error::InvokeError;
use crate::jobs;
use crate::scratch::{Scratch, Staging};
use crate::state::{AppState, RunKind};

const SLOT: &str = "s3-backup";
const PREFS_FILE: &str = "s3-backup.json";
const KEYS_FILE: &str = "s3-keys.json";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct S3Keys {
    pub access_key: String,
    pub secret_key: String,
}

impl std::fmt::Debug for S3Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Keys")
            .field("access_key", &"[redacted]")
            .field("secret_key", &"[redacted]")
            .finish()
    }
}

fn prefs_path(dir: &Path) -> PathBuf {
    dir.join(PREFS_FILE)
}

fn keys_path(dir: &Path) -> PathBuf {
    dir.join(KEYS_FILE)
}

fn settings_dir(app: &Engine) -> Result<PathBuf, InvokeError> {
    app.path().app_config_dir().map_err(InvokeError::from)
}

fn settings_err(message: String) -> InvokeError {
    InvokeError {
        code: "settings".into(),
        message,
    }
}

pub fn load_prefs(dir: &Path) -> S3BackupPrefs {
    let Ok(text) = fs::read_to_string(prefs_path(dir)) else {
        return S3BackupPrefs::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub(crate) fn save_prefs(dir: &Path, prefs: &S3BackupPrefs) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(prefs).map_err(|e| e.to_string())? + "\n";
    fs::write(prefs_path(dir), text).map_err(|e| e.to_string())
}

fn unpack_keys(blob: &str) -> Option<S3Keys> {
    let keys: S3Keys = serde_json::from_str(blob).ok()?;
    if keys.access_key.is_empty() || keys.secret_key.is_empty() {
        None
    } else {
        Some(keys)
    }
}

fn load_keys(dir: &Path) -> Option<S3Keys> {
    aa_secrets::load(SLOT, &keys_path(dir))
        .ok()
        .flatten()
        .and_then(|blob| unpack_keys(&blob))
}

/// The stored access key and secret, for checks that must never print them.
pub(crate) fn stored_secrets(dir: &Path) -> Vec<String> {
    load_keys(dir)
        .map(|k| vec![k.access_key, k.secret_key])
        .unwrap_or_default()
}

fn save_keys(dir: &Path, access_key: &str, secret_key: &str) -> Result<(), String> {
    let access_key = access_key.trim();
    let secret_key = secret_key.trim();
    if access_key.is_empty() || secret_key.is_empty() {
        return Err("access key and secret are required".into());
    }
    if access_key == "$KEYCHAIN" || secret_key == "$KEYCHAIN" {
        return Err("do not store $KEYCHAIN; paste the real credential".into());
    }
    let keys = S3Keys {
        access_key: access_key.to_string(),
        secret_key: secret_key.to_string(),
    };
    let packed = serde_json::to_string(&keys).map_err(|e| e.to_string())?;
    aa_secrets::save(SLOT, &packed, &keys_path(dir)).map_err(|e| e.to_string())
}

fn clear_keys(dir: &Path) -> Result<(), String> {
    aa_secrets::clear(SLOT, &keys_path(dir)).map_err(|e| e.to_string())
}

fn status_from(prefs: &S3BackupPrefs, keys: Option<&S3Keys>) -> S3BackupStatus {
    let configured = !prefs.endpoint.trim().is_empty() && !prefs.bucket.trim().is_empty();
    S3BackupStatus {
        configured,
        has_keys: keys.is_some(),
        endpoint: prefs.endpoint.clone(),
        bucket: prefs.bucket.clone(),
        prefix: prefs.prefix.clone(),
        region: if prefs.region.is_empty() {
            "us-east-1".into()
        } else {
            prefs.region.clone()
        },
    }
}

fn client(dir: &Path, prefs: &S3BackupPrefs) -> Result<S3Http, InvokeError> {
    let keys = load_keys(dir).ok_or_else(|| InvokeError {
        code: "need-auth".into(),
        message: "Save S3 access key and secret in Backup settings.".into(),
    })?;
    if prefs.endpoint.trim().is_empty() || prefs.bucket.trim().is_empty() {
        return Err(s3_backup::Error::NeedConfig.into());
    }
    Ok(S3Http {
        config: S3Config {
            endpoint: prefs.endpoint.trim().to_string(),
            bucket: prefs.bucket.trim().to_string(),
            region: if prefs.region.trim().is_empty() {
                "us-east-1".into()
            } else {
                prefs.region.trim().to_string()
            },
            access_key: keys.access_key,
            secret_key: keys.secret_key,
        },
    })
}

fn prefix_for(prefs: &S3BackupPrefs, universe_id: &str) -> Result<String, InvokeError> {
    let raw = if prefs.prefix.trim().is_empty() {
        format!("authorassist/{universe_id}")
    } else {
        prefs.prefix.trim().to_string()
    };
    Ok(s3_backup::sanitize_prefix(&raw)?)
}

fn snapshot_id(now: &str) -> String {
    now.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// A packed backup: the zip on disk and its manifest.
pub(crate) struct BackupSnapshot {
    pub zip_path: PathBuf,
    pub manifest: s3_backup::Manifest,
}

/// The local half of an S3 or Drive backup, shared so the two cannot drift.
///
/// Under `write_mu` it copies the replica to `tmp/exp` (`export_universe`: no
/// locks, secrets, caches, or `.git`) and copies out the manifest fields. The
/// guard is dropped before any zip byte is written, so autosave waits only
/// for the file copy. The zip is then packed from that copy, never from the
/// live replica. The caller uploads it with no lock held.
pub(crate) fn pack_backup_snapshot(
    state: &AppState,
    settings: &Path,
    tmp: &Path,
) -> Result<BackupSnapshot, InvokeError> {
    let (exported, manifest, attr_dir) = {
        let _w = state.lock_window_write()?;
        let mut guard = state.open.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
        let exported = universe::export_universe(open, tmp.join("exp"))?;
        let now = universe::now_rfc3339();
        let attr_store = attribution::Store::open(settings, &open.universe.id, "backup").ok();
        let attr_dir = attr_store.as_ref().map(|s| s.dir()).filter(|p| p.is_dir());
        let manifest = s3_backup::Manifest {
            schema_version: 1,
            id: snapshot_id(&now),
            created_at: now,
            universe_id: open.universe.id.clone(),
            universe_name: open.universe.name.clone(),
            device_id: universe::load_or_create_device(settings)?.0,
            has_attribution: attr_dir.is_some(),
        };
        (exported, manifest, attr_dir)
    };
    #[cfg(test)]
    crate::state::snapshot_gate::run();
    let zip_path = tmp.join("snapshot.zip");
    pack_zip(&zip_path, &exported, attr_dir.as_deref(), &manifest)?;
    Ok(BackupSnapshot { zip_path, manifest })
}

fn our_lease(app: &Engine) -> Result<aa_ipc::Lease, InvokeError> {
    let dir = settings_dir(app)?;
    let (id, name) = universe::load_or_create_device(dir)?;
    Ok(universe::lease_holder(id, name, universe::lease_unix_now()))
}

#[command]
pub fn s3_status(app: Engine) -> Result<S3BackupStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    Ok(status_from(&load_prefs(&dir), load_keys(&dir).as_ref()))
}

#[command]
pub fn s3_set(
    app: Engine,
    prefs: S3BackupPrefs,
    access_key: Option<String>,
    secret_key: Option<String>,
) -> Result<S3BackupStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    save_prefs(&dir, &prefs).map_err(settings_err)?;
    if let (Some(ak), Some(sk)) = (access_key.as_deref(), secret_key.as_deref()) {
        if !ak.trim().is_empty() || !sk.trim().is_empty() {
            save_keys(&dir, ak, sk).map_err(settings_err)?;
        }
    }
    Ok(status_from(&load_prefs(&dir), load_keys(&dir).as_ref()))
}

#[command]
pub fn s3_clear_keys(app: Engine) -> Result<S3BackupStatus, InvokeError> {
    let dir = settings_dir(&app)?;
    clear_keys(&dir).map_err(settings_err)?;
    Ok(status_from(&load_prefs(&dir), None))
}

#[command(background)]
pub fn s3_backup(
    app: Engine,
    state: State<AppState>,
    steal: Option<bool>,
    dirty: Option<Vec<DirtyFile>>,
) -> Result<S3SnapshotInfo, InvokeError> {
    let _run = jobs::lock_run(&app, &state)?;
    jobs::flush_dirty(&state, dirty.as_deref().unwrap_or(&[]))?;
    let dir = settings_dir(&app)?;
    let prefs = load_prefs(&dir);
    let client = client(&dir, &prefs)?;
    let scratch = Scratch::new("s3").map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })?;
    let tmp = scratch.path();
    let BackupSnapshot { zip_path, manifest } = pack_backup_snapshot(&state, &dir, tmp)?;
    let prefix = prefix_for(&prefs, &manifest.universe_id)?;
    let our_id = manifest.device_id.clone();
    let now = manifest.created_at.clone();
    let lease = our_lease(&app)?;
    let info = s3_backup::backup(
        &client,
        &prefix,
        &zip_path,
        &manifest,
        &lease,
        &our_id,
        &now,
        steal.unwrap_or(false),
    )?;
    Ok(to_info(info))
}

#[command(background)]
pub fn s3_list(app: Engine, state: State<AppState>) -> Result<Vec<String>, InvokeError> {
    let dir = settings_dir(&app)?;
    let prefs = load_prefs(&dir);
    let client = client(&dir, &prefs)?;
    // Copy the prefix out and drop the lock before the network call.
    let prefix = {
        let guard = state.open.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        prefix_for(&prefs, &open.universe.id)?
    };
    Ok(s3_backup::list_snapshots(&client, &prefix)?)
}

#[command(background)]
pub fn s3_list_universes(app: Engine) -> Result<Vec<RemoteUniverse>, InvokeError> {
    let dir = settings_dir(&app)?;
    let prefs = load_prefs(&dir);
    let client = client(&dir, &prefs)?;
    list_from(&client, &prefs.prefix)
}

fn list_from(store: &impl ObjectStore, prefix: &str) -> Result<Vec<RemoteUniverse>, InvokeError> {
    Ok(s3_backup::list_universes(store, prefix)?
        .into_iter()
        .map(|u| RemoteUniverse {
            key: u.prefix,
            universe_id: u.universe_id,
            name: u.name,
            latest_snapshot_id: u.latest_id,
            latest_at: u.latest_at,
        })
        .collect())
}

/// Add a universe this app does not have from its newest S3 snapshot. Nothing
/// in the bucket changes, so no lease is taken. Like `universe_open_remote`, it
/// adds to the Library and does not switch: the window then opens it.
#[command(background)]
pub fn s3_open_universe(
    app: Engine,
    state: State<AppState>,
    key: String,
    universe_id: Option<String>,
) -> Result<UniverseDto, InvokeError> {
    let dirs = add_dirs(&app, &state)?;
    let prefs = load_prefs(&dirs.settings);
    let client = client(&dirs.settings, &prefs)?;
    open_from_store(
        &state,
        &client,
        &prefs.prefix,
        &key,
        universe_id.as_deref(),
        &dirs,
    )
}

fn open_from_store(
    state: &AppState,
    store: &impl ObjectStore,
    custom_prefix: &str,
    key: &str,
    listed_id: Option<&str>,
    dirs: &AddDirs,
) -> Result<UniverseDto, InvokeError> {
    let listed_id = listed_id.filter(|id| !id.is_empty());
    // The key comes from the window: it must be one a list could have given.
    let folder_id = if custom_prefix.trim().is_empty() {
        let id = key
            .strip_prefix(DEFAULT_ROOT)
            .filter(|id| !id.is_empty() && !id.contains('/'))
            .ok_or(s3_backup::Error::InvalidPrefix)?;
        if listed_id.is_some_and(|listed| listed != id) {
            return Err(not_the_listed_universe());
        }
        Some(id)
    } else {
        if key != s3_backup::sanitize_prefix(custom_prefix)? {
            return Err(s3_backup::Error::InvalidPrefix.into());
        }
        None
    };
    // Removed on every return below, with whatever was downloaded into it.
    let staging = Staging::new(&dirs.data).map_err(io_err)?;
    let zip = staging.path().join("snapshot.zip");
    // Network, with no lock held.
    let latest = s3_backup::latest_snapshot(store, key)?;
    s3_backup::download(store, key, Some(&latest.id), &zip)?;
    add_from_zip(state, &zip, staging.path(), folder_id.or(listed_id), dirs)
}

/// The app folders that adding a universe writes to.
pub(crate) struct AddDirs {
    pub data: PathBuf,
    pub universes: PathBuf,
    pub settings: PathBuf,
}

pub(crate) fn add_dirs(app: &Engine, state: &AppState) -> Result<AddDirs, InvokeError> {
    if *state.run_kind.lock().unwrap_or_else(|err| err.into_inner()) == RunKind::Sync {
        // The code `jobs::lock_run` uses, which the window reads as "syncing".
        return Err(InvokeError {
            code: "sync-running".into(),
            message: "Sync is running.".into(),
        });
    }
    let settings = settings_dir(app)?;
    state.diag.set_log_dir(settings.join("logs"));
    let data = app.path().app_data_dir().map_err(InvokeError::from)?;
    let universes = data.join("universes");
    fs::create_dir_all(&universes).map_err(io_err)?;
    Ok(AddDirs {
        data,
        universes,
        settings,
    })
}

fn io_err(err: std::io::Error) -> InvokeError {
    InvokeError {
        code: "io".into(),
        message: err.to_string(),
    }
}

fn not_the_listed_universe() -> InvokeError {
    InvokeError {
        code: git_sync::Error::WrongUniverse.code().into(),
        message: "That backup holds a different universe from the one listed. Nothing was added."
            .into(),
    }
}

/// Add the universe in a downloaded snapshot zip to the app. `work` is a
/// private staging folder on the same disk as the universes; the caller removes
/// it. `listed_id` is the universe the writer picked, when the list knew it.
///
/// The snapshot goes through the same copy and checks as Restore, so it cannot
/// bring a `.git` folder, a lock, or a key file with it.
pub(crate) fn add_from_zip(
    state: &AppState,
    zip: &Path,
    work: &Path,
    listed_id: Option<&str>,
    dirs: &AddDirs,
) -> Result<UniverseDto, InvokeError> {
    let extracted = work.join("extracted");
    let man = s3_backup::extract_zip(zip, &extracted)?;
    let packed = universe::load_doc(extracted.join("replica"))?;
    if packed.id != man.universe_id || listed_id.is_some_and(|listed| listed != packed.id) {
        return Err(not_the_listed_universe());
    }
    let tree = work.join("universe");
    fs::create_dir_all(&tree).map_err(io_err)?;
    universe::restore_replica_files(&tree, extracted.join("replica"))?;
    let doc = universe::load_doc(&tree)?;

    // write_mu from the "already here?" check through the move, so nothing else
    // in this app adds or deletes that universe in between.
    let _write = state.write_mu.lock().unwrap_or_else(|err| err.into_inner());
    let already_here = || InvokeError {
        code: "already-here".into(),
        message: format!(
            "\"{}\" is already on this computer. Open it from the Library.",
            doc.name
        ),
    };
    let dest = universe::replica_path(&dirs.universes, &doc.id)?;
    if fs::symlink_metadata(dest).is_ok() {
        return Err(already_here());
    }
    // Attribution first, the universe last: the move into the Library is the
    // one step that makes it exist, and nothing can fail after it.
    let records = install_attribution(&extracted.join("attribution"), &doc.id, &dirs.settings)?;
    let adopted = universe::adopt(&tree, &dirs.universes).map_err(|err| {
        if let Some(installed) = &records {
            let _ = fs::remove_dir_all(installed);
        }
        match err {
            universe::Error::AlreadyExists(_) => already_here(),
            err => err.into(),
        }
    })?;
    let dto = adopted.dto();
    let _ = universe::close(&adopted);
    state.diag.info("universe", "added from a backup");
    Ok(dto)
}

/// Put the snapshot's attribution records in app data, all or nothing. Records
/// already on this computer (a universe deleted earlier keeps them) are left as
/// they are. Returns the folder this call made.
fn install_attribution(
    from: &Path,
    universe_id: &str,
    settings: &Path,
) -> Result<Option<PathBuf>, InvokeError> {
    if !from.is_dir() {
        return Ok(None);
    }
    let dest = attribution::Store::open(settings, universe_id, "open")?.dir();
    if fs::symlink_metadata(&dest).is_ok() {
        return Ok(None);
    }
    let Some(parent) = dest.parent() else {
        return Ok(None);
    };
    // Copied beside the destination, so it appears there whole or not at all.
    let incoming = parent.join(format!(".incoming-{}", std::process::id()));
    let _ = fs::remove_dir_all(&incoming);
    let copied =
        copy_dir(from, &incoming).and_then(|()| fs::rename(&incoming, &dest).map_err(io_err));
    if let Err(err) = copied {
        let _ = fs::remove_dir_all(&incoming);
        return Err(InvokeError {
            code: err.code,
            message: format!(
                "Could not copy the writing records from the backup, so nothing was added. ({})",
                err.message
            ),
        });
    }
    Ok(Some(dest))
}

/// Restore refuses when the worktree differs from what it was before the
/// download: a chapter saved meanwhile would be overwritten, and the editor
/// already counts that save as done (#591). Both `s3_restore` and
/// `drive_restore` call this under `write_mu`.
pub(crate) fn refuse_if_worktree_changed(before: &str, after: &str) -> Result<(), InvokeError> {
    if before == after {
        Ok(())
    } else {
        Err(git_sync::Error::DirtyWorktree.into())
    }
}

/// Restore refuses another universe's snapshot, which a shared S3 prefix can
/// hand back. The manifest and the packed `universe.json` must both name the
/// open universe; `force` and `steal` do not apply.
pub(crate) fn refuse_other_snapshot(
    open_id: &str,
    manifest: &s3_backup::Manifest,
    extracted: &Path,
) -> Result<(), InvokeError> {
    let packed = fs::read_to_string(extracted.join("replica").join("universe.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let packed_id = packed.as_ref().and_then(|doc| doc.get("id")?.as_str());
    if manifest.universe_id == open_id && packed_id == Some(open_id) {
        Ok(())
    } else {
        Err(InvokeError {
            code: git_sync::Error::WrongUniverse.code().into(),
            message: format!(
                "That snapshot is from \"{}\", not the open universe. Nothing was changed.",
                manifest.universe_name
            ),
        })
    }
}

#[command(background)]
pub fn s3_restore(
    app: Engine,
    state: State<AppState>,
    confirm: bool,
    steal: Option<bool>,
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
    let prefs = load_prefs(&dir);
    let client = client(&dir, &prefs)?;
    let scratch = Scratch::new("s3").map_err(|e| InvokeError {
        code: "io".into(),
        message: e.to_string(),
    })?;
    let tmp = scratch.path();
    let (prefix, our_id, now, lease) = {
        let guard = state.open.lock().map_err(|e| InvokeError {
            code: "lock".into(),
            message: e.to_string(),
        })?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        let prefix = prefix_for(&prefs, &open.universe.id)?;
        let our_id = universe::load_or_create_device(&dir)?.0;
        let now = universe::now_rfc3339();
        let lease = our_lease(&app)?;
        (prefix, our_id, now, lease)
    };
    s3_backup::acquire_lease(
        &client,
        &prefix,
        &lease,
        &our_id,
        &now,
        steal.unwrap_or(false),
    )?;
    // Release whatever the restore returns, or the other device waits out the lease.
    let restored = (|| -> Result<_, InvokeError> {
        let zip_path = tmp.join("snapshot.zip");
        let extracted = tmp.join("extracted");
        let man = {
            // network — no write_mu
            s3_backup::download(&client, &prefix, snapshot_id.as_deref(), &zip_path)?
        };
        s3_backup::extract_zip(&zip_path, &extracted)?;
        {
            let _w = state.lock_window_write()?;
            let mut guard = state.open.lock().map_err(|e| InvokeError {
                code: "lock".into(),
                message: e.to_string(),
            })?;
            let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
            let fingerprint_after = git_sync::worktree_fingerprint(open.root())?;
            refuse_if_worktree_changed(&fingerprint_before, &fingerprint_after)?;
            refuse_other_snapshot(&open.universe.id, &man, &extracted)?;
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
        Ok(man)
    })();
    let _ = s3_backup::release_lease(&client, &prefix, &our_id, &now);
    let man = restored?;
    Ok(S3SnapshotInfo {
        id: man.id,
        created_at: man.created_at,
        universe_id: man.universe_id,
        universe_name: man.universe_name,
        has_attribution: man.has_attribution,
    })
}

fn to_info(info: SnapshotInfo) -> S3SnapshotInfo {
    S3SnapshotInfo {
        id: info.id,
        created_at: info.created_at,
        universe_id: info.universe_id,
        universe_name: info.universe_name,
        has_attribution: info.has_attribution,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts_secret() {
        let k = S3Keys {
            access_key: "AKIATEST".into(),
            secret_key: "secret-value".into(),
        };
        let s = format!("{k:?}");
        assert!(!s.contains("AKIATEST"));
        assert!(!s.contains("secret-value"));
        assert!(s.contains("[redacted]"));
    }

    #[test]
    fn restore_refuses_a_worktree_that_changed_during_the_download() {
        assert!(refuse_if_worktree_changed("a\tb", "a\tb").is_ok());
        let err = refuse_if_worktree_changed("a\tb", "a\tc").unwrap_err();
        assert_eq!(err.code, git_sync::Error::DirtyWorktree.code());
    }

    fn snapshot_of(manifest_id: &str, doc_id: &str) -> (s3_backup::Manifest, Scratch) {
        let extracted = Scratch::new("test").unwrap();
        let replica = extracted.path().join("replica");
        fs::create_dir_all(&replica).unwrap();
        fs::write(
            replica.join("universe.json"),
            format!("{{\"id\":\"{doc_id}\"}}"),
        )
        .unwrap();
        let manifest = s3_backup::Manifest {
            schema_version: 1,
            id: "20260910T120000Z".into(),
            created_at: "2026-09-10T12:00:00Z".into(),
            universe_id: manifest_id.into(),
            universe_name: "Ember Sea".into(),
            device_id: "dev-a".into(),
            has_attribution: false,
        };
        (manifest, extracted)
    }

    #[test]
    fn restore_takes_a_snapshot_of_the_open_universe() {
        let (manifest, extracted) = snapshot_of("aaa", "aaa");
        assert!(refuse_other_snapshot("aaa", &manifest, extracted.path()).is_ok());
    }

    #[test]
    fn restore_refuses_another_universes_snapshot() {
        let (manifest, extracted) = snapshot_of("bbb", "bbb");
        let err = refuse_other_snapshot("aaa", &manifest, extracted.path()).unwrap_err();
        assert_eq!(err.code, "wrong-universe");
        assert_eq!(
            err.message,
            "That snapshot is from \"Ember Sea\", not the open universe. Nothing was changed."
        );
        // The manifest alone is enough to refuse.
        let (manifest, extracted) = snapshot_of("bbb", "aaa");
        assert!(refuse_other_snapshot("aaa", &manifest, extracted.path()).is_err());
    }

    #[test]
    fn restore_refuses_another_universe_under_a_matching_manifest() {
        let (manifest, extracted) = snapshot_of("aaa", "bbb");
        let err = refuse_other_snapshot("aaa", &manifest, extracted.path()).unwrap_err();
        assert_eq!(err.code, "wrong-universe");
        fs::remove_file(extracted.path().join("replica/universe.json")).unwrap();
        assert!(refuse_other_snapshot("aaa", &manifest, extracted.path()).is_err());
    }

    #[test]
    fn snapshot_id_strips_punct() {
        assert_eq!(snapshot_id("2026-09-10T12:00:00Z"), "20260910T120000Z");
    }

    use s3_backup::{MemoryStore, PutCond};

    const CHAPTER: &str = "content/bbbbbbbbbbbbb.nwd";

    /// A universe on "the other computer", and a new computer with no app data.
    struct Two {
        root: Scratch,
        dirs: AddDirs,
        state: AppState,
        store: MemoryStore,
        id: String,
        chapter: String,
    }

    fn two() -> Two {
        let root = Scratch::new("test").unwrap();
        let other = root.path().join("other");
        fs::create_dir_all(&other).unwrap();
        let mut open = universe::create(&other, "Ember Sea").unwrap();
        universe::import_nw(
            &mut open,
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nw-1.5/tiny"),
            "",
        )
        .unwrap();
        let id = open.universe.id.clone();
        let slug = open.universe.books[0].slug.clone();
        let chapter =
            fs::read_to_string(open.root().join("books").join(&slug).join(CHAPTER)).unwrap();
        let data = root.path().join("new");
        let dirs = AddDirs {
            universes: data.join("universes"),
            settings: root.path().join("config"),
            data,
        };
        fs::create_dir_all(&dirs.universes).unwrap();
        Two {
            state: AppState::default(),
            store: MemoryStore::new(),
            dirs,
            id,
            chapter: format!("books/{slug}/{CHAPTER}\n{chapter}"),
            root,
        }
    }

    impl Two {
        fn chapter(&self) -> (&str, &str) {
            self.chapter.split_once('\n').unwrap()
        }

        /// A snapshot zip as `pack_zip` writes it, from the other computer's copy.
        fn zip(&self, manifest_id: &str, extra: &[(&str, &str)]) -> (PathBuf, s3_backup::Manifest) {
            let made = self
                .root
                .path()
                .join(format!("pack-{manifest_id}-{}", extra.len()));
            let replica = made.join("replica");
            let source = self.root.path().join("other").join(&self.id);
            copy_dir(&source, &replica).unwrap();
            for (rel, text) in extra {
                let file = made.join(rel);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, text).unwrap();
            }
            let attr = made.join("attribution");
            let manifest = s3_backup::Manifest {
                schema_version: 1,
                id: "20260910T120000Z".into(),
                created_at: "2026-09-10T12:00:00Z".into(),
                universe_id: manifest_id.into(),
                universe_name: "Ember Sea".into(),
                device_id: "dev-a".into(),
                has_attribution: attr.is_dir(),
            };
            let zip = made.join("snapshot.zip");
            pack_zip(
                &zip,
                &replica,
                attr.is_dir().then_some(attr.as_path()),
                &manifest,
            )
            .unwrap();
            (zip, manifest)
        }

        fn upload(&self, prefix: &str, manifest_id: &str, extra: &[(&str, &str)]) {
            let (zip, manifest) = self.zip(manifest_id, extra);
            let lease = aa_ipc::Lease {
                schema_version: 1,
                device_id: "dev-a".into(),
                name: "box".into(),
                until: "2026-09-10T13:00:00Z".into(),
            };
            let now = "2026-09-10T12:00:00Z";
            s3_backup::backup(
                &self.store,
                prefix,
                &zip,
                &manifest,
                &lease,
                "dev-a",
                now,
                false,
            )
            .unwrap();
        }

        fn open(
            &self,
            custom: &str,
            key: &str,
            listed: Option<&str>,
        ) -> Result<UniverseDto, InvokeError> {
            open_from_store(&self.state, &self.store, custom, key, listed, &self.dirs)
        }

        fn assert_nothing_added(&self) {
            assert_eq!(fs::read_dir(&self.dirs.universes).unwrap().count(), 0);
            let attribution = self.dirs.settings.join("attribution");
            let left = fs::read_dir(attribution).map_or(0, Iterator::count);
            assert_eq!(left, 0, "attribution was left behind");
            self.assert_staging_empty();
        }

        fn assert_staging_empty(&self) {
            let staging = self.dirs.data.join("universe-staging");
            let left = fs::read_dir(staging).map_or(0, Iterator::count);
            assert_eq!(left, 0, "staging was not cleaned");
        }
    }

    const RECORD: (&str, &str) = ("attribution/events-dev-a.jsonl", "from the backup\n");

    #[test]
    fn a_snapshot_opens_on_a_computer_that_has_nothing() {
        let t = two();
        let prefix = format!("authorassist/{}", t.id);
        t.upload(
            &prefix,
            &t.id,
            &[RECORD, ("replica/.git/config", "[core]\n")],
        );
        let listed = list_from(&t.store, "").unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name.as_deref(), Some("Ember Sea"));
        assert_eq!(listed[0].universe_id.as_deref(), Some(t.id.as_str()));

        let lease = format!("{prefix}/lease.json");
        let before = t.store.get(&lease).unwrap().map(|o| o.body);
        let added = t
            .open("", &listed[0].key, listed[0].universe_id.as_deref())
            .unwrap();
        assert_eq!(added.universe.id, t.id);
        assert_eq!(added.universe.name, "Ember Sea");
        let root = t.dirs.universes.join(&t.id);
        let (rel, text) = t.chapter();
        assert_eq!(fs::read_to_string(root.join(rel)).unwrap(), text);
        // The archive's own `.git` never arrives; the app makes its own.
        let config = fs::read_to_string(root.join(".git/config")).unwrap();
        assert_ne!(config, "[core]\n");
        assert_eq!(
            fs::read_to_string(
                t.dirs
                    .settings
                    .join("attribution")
                    .join(&t.id)
                    .join("events-dev-a.jsonl")
            )
            .unwrap(),
            RECORD.1
        );
        // It opens normally, so no lock was left, and nothing remote changed.
        universe::close(&universe::open(&root, false).unwrap()).unwrap();
        assert_eq!(t.store.get(&lease).unwrap().map(|o| o.body), before);
        t.assert_staging_empty();
    }

    #[test]
    fn an_old_pointer_with_no_name_still_opens() {
        let t = two();
        let prefix = format!("authorassist/{}", t.id);
        t.upload(&prefix, &t.id, &[]);
        t.store
            .put(
                &format!("{prefix}/latest.json"),
                br#"{"schemaVersion":1,"id":"20260910T120000Z","createdAt":"2026-09-10T12:00:00Z"}"#,
                PutCond::Unconditional,
            )
            .unwrap();
        let listed = list_from(&t.store, "").unwrap();
        assert_eq!(listed[0].name, None);
        t.open("", &prefix, Some(&t.id)).unwrap();
    }

    #[test]
    fn ids_that_do_not_match_add_nothing() {
        let t = two();
        // The manifest names another universe than the packed one.
        t.upload("shared", "someone-else", &[RECORD]);
        for listed in [None, Some("someone-else"), Some(t.id.as_str())] {
            let err = t.open("shared", "shared", listed).unwrap_err();
            assert_eq!(err.code, "wrong-universe");
        }
        // The zip is consistent, but not the universe that was listed.
        t.upload("shared", &t.id, &[RECORD, ("replica/note.md", "x")]);
        let err = t
            .open("shared", "shared", Some("someone-else"))
            .unwrap_err();
        assert_eq!(err.code, "wrong-universe");
        // Under the default layout the folder names the universe.
        t.upload("authorassist/someone-else", &t.id, &[]);
        let err = t.open("", "authorassist/someone-else", None).unwrap_err();
        assert_eq!(err.code, "wrong-universe");
        t.assert_nothing_added();
    }

    #[test]
    fn a_key_no_list_would_give_is_refused() {
        let t = two();
        for (custom, key) in [
            ("", "elsewhere/x"),
            ("", "authorassist/a/b"),
            ("", "authorassist/"),
            ("novels", "authorassist/a"),
        ] {
            assert_eq!(
                t.open(custom, key, None).unwrap_err().code,
                "invalid-prefix"
            );
        }
        t.assert_nothing_added();
    }

    #[test]
    fn a_universe_already_here_is_left_alone() {
        let t = two();
        let prefix = format!("authorassist/{}", t.id);
        t.upload(&prefix, &t.id, &[RECORD]);
        t.open("", &prefix, None).unwrap();
        let (rel, _) = t.chapter();
        let file = t.dirs.universes.join(&t.id).join(rel);
        fs::write(&file, "newer words").unwrap();
        let record = t
            .dirs
            .settings
            .join("attribution")
            .join(&t.id)
            .join("events-dev-a.jsonl");
        fs::write(&record, "this computer").unwrap();

        let err = t.open("", &prefix, None).unwrap_err();
        assert_eq!(err.code, "already-here");
        assert_eq!(
            err.message,
            "\"Ember Sea\" is already on this computer. Open it from the Library."
        );
        assert_eq!(fs::read_to_string(file).unwrap(), "newer words");
        assert_eq!(fs::read_to_string(record).unwrap(), "this computer");
        t.assert_staging_empty();
    }

    #[test]
    fn records_already_on_this_computer_are_not_overwritten() {
        let t = two();
        // A universe deleted from the Library keeps its records.
        let kept = t.dirs.settings.join("attribution").join(&t.id);
        fs::create_dir_all(&kept).unwrap();
        fs::write(kept.join("events-dev-a.jsonl"), "this computer").unwrap();
        let prefix = format!("authorassist/{}", t.id);
        t.upload(&prefix, &t.id, &[RECORD]);
        t.open("", &prefix, None).unwrap();
        assert_eq!(
            fs::read_to_string(kept.join("events-dev-a.jsonl")).unwrap(),
            "this computer"
        );
    }

    #[test]
    fn records_that_cannot_be_copied_add_no_universe() {
        let t = two();
        fs::create_dir_all(&t.dirs.settings).unwrap();
        // A file where the records folder belongs.
        fs::write(t.dirs.settings.join("attribution"), "in the way").unwrap();
        let prefix = format!("authorassist/{}", t.id);
        t.upload(&prefix, &t.id, &[RECORD]);
        let err = t.open("", &prefix, None).unwrap_err();
        assert!(
            err.message
                .starts_with("Could not copy the writing records"),
            "{}",
            err.message
        );
        assert_eq!(fs::read_dir(&t.dirs.universes).unwrap().count(), 0);
        t.assert_staging_empty();
    }

    #[test]
    fn a_universe_that_fails_to_move_in_takes_its_records_back_out() {
        let t = two();
        let source = t
            .root
            .path()
            .join("other")
            .join(&t.id)
            .join("universe.json");
        let mut doc: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&source).unwrap()).unwrap();
        doc["books"][0]["path"] = "../outside".into();
        fs::write(&source, doc.to_string()).unwrap();
        let prefix = format!("authorassist/{}", t.id);
        t.upload(&prefix, &t.id, &[RECORD]);
        t.open("", &prefix, None).unwrap_err();
        t.assert_nothing_added();
    }

    #[test]
    fn a_zip_that_will_not_extract_adds_nothing() {
        let t = two();
        let zip = t.root.path().join("broken.zip");
        fs::write(&zip, "not a zip").unwrap();
        let staging = Staging::new(&t.dirs.data).unwrap();
        let err = add_from_zip(&t.state, &zip, staging.path(), None, &t.dirs).unwrap_err();
        assert_eq!(err.code, "zip");
        drop(staging);
        // The same through the download.
        let prefix = format!("authorassist/{}", t.id);
        t.upload(&prefix, &t.id, &[]);
        t.store
            .put(
                &format!("{prefix}/snapshots/20260910T120000Z/snapshot.zip"),
                b"not a zip",
                PutCond::Unconditional,
            )
            .unwrap();
        t.open("", &prefix, None).unwrap_err();
        t.assert_nothing_added();
    }
}
