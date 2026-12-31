//! Git, GitHub, S3, and Drive.
//!
//! Status carries no token, password, or key. The desktop host calls the app
//! commands, which release the write lock before network I/O. This host runs
//! local git only. A network remote, GitHub, S3, and Drive stay in the app.

use std::path::Path;

use aa_ipc::{ConflictedPath, SyncChip, SyncMode, SyncReport, SyncStatus};
use rmcp::schemars::JsonSchema;
use serde::Deserialize;
use universe::OpenUniverse;

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoteEmptyParams {}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename_all = "camelCase")]
pub(crate) struct IdentityParams {
    name: String,
    email: String,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename_all = "camelCase")]
pub(crate) struct RemoteUrlParams {
    url: String,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename_all = "camelCase")]
pub(crate) struct SyncRunParams {
    /// `sync`, `get-latest`, or `save-to-remote`.
    mode: String,
    #[serde(default)]
    steal: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename_all = "camelCase")]
pub(crate) struct ResolveParams {
    path: String,
    #[serde(default)]
    text: Option<String>,
    /// `ours` or `theirs` for a file that is not text.
    #[serde(default)]
    side: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename_all = "camelCase")]
pub(crate) struct GithubRepoParams {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename_all = "camelCase")]
pub(crate) struct S3BackupParams {
    #[serde(default)]
    steal: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename_all = "camelCase")]
pub(crate) struct S3RestoreParams {
    confirm: bool,
    #[serde(default)]
    steal: Option<bool>,
    #[serde(default)]
    force: Option<bool>,
    #[serde(default)]
    snapshot_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename_all = "camelCase")]
pub(crate) struct DriveRestoreParams {
    confirm: bool,
    #[serde(default)]
    force: Option<bool>,
    #[serde(default)]
    snapshot_id: Option<String>,
}

/// One remote call after unknown fields have been refused.
#[derive(Debug)]
pub enum RemoteRequest {
    Status,
    GithubStatus,
    GitHttpsStatus,
    S3Status,
    S3List,
    DriveStatus,
    DriveList,
    ConflictFiles,
    SetIdentity {
        name: String,
        email: String,
    },
    SetRemote {
        url: String,
    },
    Run {
        mode: SyncMode,
        steal: Option<bool>,
    },
    Resolve {
        path: String,
        text: Option<String>,
        side: Option<String>,
    },
    CommitMerge,
    AbortMerge,
    GithubRepo {
        name: Option<String>,
    },
    S3Backup {
        steal: Option<bool>,
    },
    S3Restore {
        confirm: bool,
        steal: Option<bool>,
        force: Option<bool>,
        snapshot_id: Option<String>,
    },
    DriveBackup,
    DriveRestore {
        confirm: bool,
        force: Option<bool>,
        snapshot_id: Option<String>,
    },
}

impl RemoteRequest {
    /// The engine command this request runs and its JSON arguments (the same names the
    /// window sends). The desktop runs it through the engine registry.
    pub fn command_args(&self) -> (&'static str, serde_json::Value) {
        use serde_json::json;
        match self {
            Self::Status => ("sync_status", json!({})),
            Self::GithubStatus => ("github_status", json!({})),
            Self::GitHttpsStatus => ("git_https_status", json!({})),
            Self::S3Status => ("s3_status", json!({})),
            Self::S3List => ("s3_list", json!({})),
            Self::DriveStatus => ("drive_status", json!({})),
            Self::DriveList => ("drive_list", json!({})),
            Self::ConflictFiles => ("sync_conflict_files", json!({})),
            Self::SetIdentity { name, email } => {
                ("sync_set_identity", json!({ "name": name, "email": email }))
            }
            Self::SetRemote { url } => ("sync_set_remote", json!({ "url": url })),
            Self::Run { mode, steal } => ("sync_run", json!({ "mode": mode, "steal": steal })),
            Self::Resolve { path, text, side } => (
                "sync_resolve_file",
                json!({ "path": path, "text": text, "side": side }),
            ),
            Self::CommitMerge => ("sync_commit_merge", json!({})),
            Self::AbortMerge => ("sync_abort_merge", json!({})),
            Self::GithubRepo { name } => ("github_create_private_repo", json!({ "name": name })),
            Self::S3Backup { steal } => ("s3_backup", json!({ "steal": steal })),
            Self::S3Restore {
                confirm,
                steal,
                force,
                snapshot_id,
            } => (
                "s3_restore",
                json!({
                    "confirm": confirm,
                    "steal": steal,
                    "force": force,
                    "snapshotId": snapshot_id,
                }),
            ),
            Self::DriveBackup => ("drive_backup", json!({})),
            Self::DriveRestore {
                confirm,
                force,
                snapshot_id,
            } => (
                "drive_restore",
                json!({ "confirm": confirm, "force": force, "snapshotId": snapshot_id }),
            ),
        }
    }

    /// These commands take the run lock for the whole call.
    pub fn holds_run_lock(&self) -> bool {
        matches!(
            self,
            Self::SetRemote { .. }
                | Self::Run { .. }
                | Self::Resolve { .. }
                | Self::CommitMerge
                | Self::AbortMerge
                | Self::S3Backup { .. }
                | Self::S3Restore { .. }
                | Self::DriveBackup
                | Self::DriveRestore { .. }
        )
    }
}

pub fn request(tool: &str, args: &str) -> Result<RemoteRequest, String> {
    match tool {
        "sync_status" => {
            let _: RemoteEmptyParams = parse(args)?;
            Ok(RemoteRequest::Status)
        }
        "github_status" => {
            let _: RemoteEmptyParams = parse(args)?;
            Ok(RemoteRequest::GithubStatus)
        }
        "git_https_status" => {
            let _: RemoteEmptyParams = parse(args)?;
            Ok(RemoteRequest::GitHttpsStatus)
        }
        "s3_status" => {
            let _: RemoteEmptyParams = parse(args)?;
            Ok(RemoteRequest::S3Status)
        }
        "s3_list" => {
            let _: RemoteEmptyParams = parse(args)?;
            Ok(RemoteRequest::S3List)
        }
        "drive_status" => {
            let _: RemoteEmptyParams = parse(args)?;
            Ok(RemoteRequest::DriveStatus)
        }
        "drive_list" => {
            let _: RemoteEmptyParams = parse(args)?;
            Ok(RemoteRequest::DriveList)
        }
        "sync_conflict_files" => {
            let _: RemoteEmptyParams = parse(args)?;
            Ok(RemoteRequest::ConflictFiles)
        }
        "sync_set_identity" => {
            let body: IdentityParams = parse(args)?;
            Ok(RemoteRequest::SetIdentity {
                name: body.name,
                email: body.email,
            })
        }
        "sync_set_remote" => {
            let body: RemoteUrlParams = parse(args)?;
            Ok(RemoteRequest::SetRemote { url: body.url })
        }
        "sync_run" => {
            let body: SyncRunParams = parse(args)?;
            Ok(RemoteRequest::Run {
                mode: parse_mode(&body.mode)?,
                steal: body.steal,
            })
        }
        "sync_resolve_file" => {
            let body: ResolveParams = parse(args)?;
            Ok(RemoteRequest::Resolve {
                path: body.path,
                text: body.text,
                side: body.side,
            })
        }
        "sync_commit_merge" => {
            let _: RemoteEmptyParams = parse(args)?;
            Ok(RemoteRequest::CommitMerge)
        }
        "sync_abort_merge" => {
            let _: RemoteEmptyParams = parse(args)?;
            Ok(RemoteRequest::AbortMerge)
        }
        "github_create_private_repo" => {
            let body: GithubRepoParams = parse(args)?;
            Ok(RemoteRequest::GithubRepo { name: body.name })
        }
        "s3_backup" => {
            let body: S3BackupParams = parse(args)?;
            Ok(RemoteRequest::S3Backup { steal: body.steal })
        }
        "s3_restore" => {
            let body: S3RestoreParams = parse(args)?;
            Ok(RemoteRequest::S3Restore {
                confirm: body.confirm,
                steal: body.steal,
                force: body.force,
                snapshot_id: body.snapshot_id,
            })
        }
        "drive_backup" => {
            let _: RemoteEmptyParams = parse(args)?;
            Ok(RemoteRequest::DriveBackup)
        }
        "drive_restore" => {
            let body: DriveRestoreParams = parse(args)?;
            Ok(RemoteRequest::DriveRestore {
                confirm: body.confirm,
                force: body.force,
                snapshot_id: body.snapshot_id,
            })
        }
        _ => Err(format!("{tool} is not available")),
    }
}

/// Drop a password embedded in a remote URL. `git@host:path` stays.
pub fn redact_userinfo(url: &str) -> String {
    let Some(scheme) = url.find("://") else {
        return url.to_string();
    };
    let rest = &url[scheme + 3..];
    let Some(at) = rest.find('@') else {
        return url.to_string();
    };
    if rest[..at].contains(':') {
        format!("{}{}", &url[..scheme + 3], &rest[at + 1..])
    } else {
        url.to_string()
    }
}

/// Scrub one engine command's JSON result for an outside client: no remote userinfo and no
/// secret file paths. Other results pass through.
pub fn scrub_command_result(
    command: &str,
    value: serde_json::Value,
) -> Result<serde_json::Value, String> {
    fn again<T: serde::de::DeserializeOwned + serde::Serialize>(
        value: serde_json::Value,
        scrub: impl FnOnce(T) -> T,
    ) -> Result<serde_json::Value, String> {
        let typed: T = serde_json::from_value(value).map_err(|err| err.to_string())?;
        serde_json::to_value(scrub(typed)).map_err(|err| err.to_string())
    }
    match command {
        "sync_status" => again(value, scrub_status),
        "sync_conflict_files" => again(value, scrub_conflicts),
        "sync_run" | "sync_commit_merge" => again(value, scrub_report),
        "github_create_private_repo" => {
            let mut value = value;
            for key in ["cloneUrl", "htmlUrl"] {
                if let Some(slot) = value.get_mut(key) {
                    if let Some(url) = slot.as_str() {
                        *slot = serde_json::Value::String(redact_userinfo(url));
                    }
                }
            }
            Ok(value)
        }
        _ => Ok(value),
    }
}

pub fn scrub_status(mut status: SyncStatus) -> SyncStatus {
    status.remote_url = status.remote_url.as_deref().map(redact_userinfo);
    status
        .conflicts
        .retain(|path| !git_sync::is_secret_path(path));
    status
}

pub fn scrub_report(mut report: SyncReport) -> SyncReport {
    report.status = scrub_status(report.status);
    report.conflicts = scrub_conflicts(report.conflicts);
    report
}

pub fn scrub_conflicts(files: Vec<ConflictedPath>) -> Vec<ConflictedPath> {
    files
        .into_iter()
        .filter(|file| !git_sync::is_secret_path(&file.path))
        .collect()
}

pub(crate) fn call(open: &OpenUniverse, tool: &str, args: &str) -> Result<String, String> {
    execute(open, request(tool, args)?)
}

fn execute(open: &OpenUniverse, request: RemoteRequest) -> Result<String, String> {
    let root = open.root();
    match request {
        RemoteRequest::Status => json(&scrub_status(status(root)?)),
        RemoteRequest::GithubStatus => json(&serde_json::json!({
            "signedIn": false,
            "login": null,
            "deviceFlowAvailable": false
        })),
        RemoteRequest::GitHttpsStatus => json(&serde_json::json!({ "hasCreds": false })),
        RemoteRequest::S3Status => json(&aa_ipc::S3BackupStatus {
            configured: false,
            has_keys: false,
            endpoint: String::new(),
            bucket: String::new(),
            prefix: String::new(),
            region: String::new(),
        }),
        RemoteRequest::S3List => json(&Vec::<String>::new()),
        RemoteRequest::DriveStatus => json(&aa_ipc::DriveStatus {
            signed_in: false,
            pkce_available: false,
            email: None,
        }),
        RemoteRequest::DriveList => json(&Vec::<String>::new()),
        RemoteRequest::ConflictFiles => json(&scrub_conflicts(conflict_files(root)?)),
        RemoteRequest::SetIdentity { name, email } => {
            git_sync::ensure_repo(root).map_err(|err| err.to_string())?;
            git_sync::set_identity(root, &name, &email).map_err(|err| err.to_string())?;
            Ok("{}".into())
        }
        RemoteRequest::SetRemote { url } => {
            if !is_local_remote(&url) {
                return Err("that remote is not a local path".into());
            }
            git_sync::ensure_repo(root).map_err(|err| err.to_string())?;
            git_sync::set_remote(root, &url).map_err(|err| err.to_string())?;
            Ok("{}".into())
        }
        RemoteRequest::Run { mode, steal: _ } => json(&scrub_report(local_sync(open, mode)?)),
        RemoteRequest::Resolve { path, text, side } => {
            resolve_one(open, &path, text.as_deref(), side.as_deref())?;
            Ok("{}".into())
        }
        RemoteRequest::CommitMerge => json(&scrub_report(commit_merge(root)?)),
        RemoteRequest::AbortMerge => {
            git_sync::ensure_repo(root).map_err(|err| err.to_string())?;
            refuse_network_remote(root)?;
            git_sync::abort_merge(root).map_err(|err| err.to_string())?;
            Ok("{}".into())
        }
        RemoteRequest::GithubRepo { .. }
        | RemoteRequest::S3Backup { .. }
        | RemoteRequest::S3Restore { .. }
        | RemoteRequest::DriveBackup
        | RemoteRequest::DriveRestore { .. } => Err("that remote stays in the desktop app".into()),
    }
}

fn status(root: &Path) -> Result<SyncStatus, String> {
    git_sync::ensure_repo(root).map_err(|err| err.to_string())?;
    git_sync::status(root).map_err(|err| err.to_string())
}

fn conflict_files(root: &Path) -> Result<Vec<ConflictedPath>, String> {
    git_sync::ensure_repo(root).map_err(|err| err.to_string())?;
    git_sync::settle_outline_conflicts(root).map_err(|err| err.to_string())?;
    git_sync::commit_settled_merge(root).map_err(|err| err.to_string())?;
    git_sync::conflict_files(root).map_err(|err| err.to_string())
}

fn local_sync(open: &OpenUniverse, mode: SyncMode) -> Result<SyncReport, String> {
    let root = open.root();
    git_sync::ensure_repo(root).map_err(|err| err.to_string())?;
    universe::upgrade_gitignore(root).map_err(|err| err.to_string())?;
    refuse_network_remote(root)?;
    let pending = git_sync::conflict_files(root).map_err(|err| err.to_string())?;
    if !pending.is_empty() {
        let current = git_sync::status(root).map_err(|err| err.to_string())?;
        return Ok(SyncReport {
            mode,
            committed: false,
            snapshot: None,
            fetched: false,
            pushed: false,
            status: current,
            conflicts: pending,
            message: "Conflicts — resolve each file, then finish.".into(),
        });
    }
    let stamp = universe::now_rfc3339();
    let chats = universe::commit_chats(&open.universe);
    let mut committed = false;
    let mut snapshot = None;
    let mut fetched = false;
    let mut pushed = false;
    let message = match mode {
        SyncMode::GetLatest => {
            let current = git_sync::status(root).map_err(|err| err.to_string())?;
            if current.dirty {
                return Err(git_sync::Error::DirtyWorktree.to_string());
            }
            if current.remote_url.is_none() {
                return Err(git_sync::Error::NeedRemote.to_string());
            }
            git_sync::fetch(root, None).map_err(|err| err.to_string())?;
            fetched = true;
            integrate_message(root)?
        }
        SyncMode::SaveToRemote => {
            snapshot =
                git_sync::snapshot_filtered(root, &stamp, chats).map_err(|err| err.to_string())?;
            committed = snapshot.is_some();
            let current = git_sync::status(root).map_err(|err| err.to_string())?;
            if current.remote_url.is_none() {
                return Err(git_sync::Error::NeedRemote.to_string());
            }
            git_sync::push(root, None).map_err(|err| err.to_string())?;
            pushed = true;
            if committed {
                "Saved a snapshot to remote.".into()
            } else {
                "Saved to remote.".into()
            }
        }
        SyncMode::Sync => {
            snapshot =
                git_sync::snapshot_filtered(root, &stamp, chats).map_err(|err| err.to_string())?;
            committed = snapshot.is_some();
            let current = git_sync::status(root).map_err(|err| err.to_string())?;
            if current.remote_url.is_some() {
                git_sync::fetch(root, None).map_err(|err| err.to_string())?;
                fetched = true;
                match git_sync::integrate(root).map_err(|err| err.to_string())? {
                    git_sync::Integrate::Conflicts => {
                        "Conflicts — resolve each file, then finish.".into()
                    }
                    other => {
                        universe::PathJail::refuse_escaping_symlinks(root)
                            .map_err(|err| err.to_string())?;
                        git_sync::push(root, None).map_err(|err| err.to_string())?;
                        pushed = true;
                        match other {
                            git_sync::Integrate::FastForward => "Synced (fast-forward).".into(),
                            git_sync::Integrate::Merged => "Synced (merged).".into(),
                            _ => "Synced.".into(),
                        }
                    }
                }
            } else if committed {
                "Snapshot saved. Paste a remote URL to Save to remote.".into()
            } else {
                "Nothing to snapshot. Paste a remote URL to Save to remote.".into()
            }
        }
    };
    let current = git_sync::status(root).map_err(|err| err.to_string())?;
    let conflicts = if current.chip == SyncChip::Conflict {
        git_sync::conflict_files(root).map_err(|err| err.to_string())?
    } else {
        Vec::new()
    };
    Ok(SyncReport {
        mode,
        committed,
        snapshot,
        fetched,
        pushed,
        status: current,
        conflicts,
        message,
    })
}

fn integrate_message(root: &Path) -> Result<String, String> {
    let message = match git_sync::integrate(root).map_err(|err| err.to_string())? {
        git_sync::Integrate::Conflicts => "Conflicts — resolve each file, then finish.".into(),
        git_sync::Integrate::FastForward => "Got latest.".into(),
        git_sync::Integrate::Merged => "Merged latest.".into(),
        git_sync::Integrate::UpToDate => "Already up to date.".into(),
    };
    universe::PathJail::refuse_escaping_symlinks(root).map_err(|err| err.to_string())?;
    Ok(message)
}

fn commit_merge(root: &Path) -> Result<SyncReport, String> {
    git_sync::ensure_repo(root).map_err(|err| err.to_string())?;
    refuse_network_remote(root)?;
    git_sync::commit_merge(root).map_err(|err| err.to_string())?;
    let current = git_sync::status(root).map_err(|err| err.to_string())?;
    let pushed = if current.remote_url.is_some() {
        git_sync::push(root, None).map_err(|err| err.to_string())?;
        true
    } else {
        false
    };
    let status = git_sync::status(root).map_err(|err| err.to_string())?;
    Ok(SyncReport {
        mode: SyncMode::Sync,
        committed: true,
        snapshot: status.last_snapshot.clone(),
        fetched: false,
        pushed,
        conflicts: Vec::new(),
        message: "Merge finished.".into(),
        status,
    })
}

fn resolve_one(
    open: &OpenUniverse,
    path: &str,
    text: Option<&str>,
    side: Option<&str>,
) -> Result<(), String> {
    if git_sync::is_secret_path(path) {
        return Err("that file stays in the app".into());
    }
    let _ = open.jail.resolve(path).map_err(|err| err.to_string())?;
    let root = open.root();
    git_sync::ensure_repo(root).map_err(|err| err.to_string())?;
    if let Some(side) = side {
        return git_sync::resolve_side(root, path, side).map_err(|err| err.to_string());
    }
    let Some(text) = text else {
        return Err("pass the resolved text, or ours or theirs for a file that is not text".into());
    };
    if path == "universe.json" || path.ends_with("/universe.json") {
        let parsed: aa_ipc::Universe = serde_json::from_str(text).map_err(|err| err.to_string())?;
        universe::save_doc(root, &parsed).map_err(|err| err.to_string())?;
        let canonical =
            universe::universe_to_canonical_json(&parsed).map_err(|err| err.to_string())?;
        return git_sync::resolve_file(root, "universe.json", &canonical)
            .map_err(|err| err.to_string());
    }
    git_sync::resolve_file(root, path, text).map_err(|err| err.to_string())
}

fn refuse_network_remote(root: &Path) -> Result<(), String> {
    let current = git_sync::status(root).map_err(|err| err.to_string())?;
    if current
        .remote_url
        .as_deref()
        .is_some_and(|url| !is_local_remote(url))
    {
        return Err("that remote is not a local path".into());
    }
    Ok(())
}

fn is_local_remote(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || url.contains('@') {
        return false;
    }
    if let Some(rest) = url.strip_prefix("file://") {
        return rest.starts_with('/') || rest.starts_with("localhost/");
    }
    !url.contains("://") && Path::new(url).is_absolute()
}

fn parse_mode(raw: &str) -> Result<SyncMode, String> {
    match raw.trim() {
        "sync" => Ok(SyncMode::Sync),
        "get-latest" => Ok(SyncMode::GetLatest),
        "save-to-remote" => Ok(SyncMode::SaveToRemote),
        _ => Err("mode must be sync, get-latest, or save-to-remote".into()),
    }
}

fn parse<T: for<'de> Deserialize<'de>>(args: &str) -> Result<T, String> {
    serde_json::from_str(args).map_err(|err| err.to_string())
}

fn json<T: serde::Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|err| err.to_string())
}
