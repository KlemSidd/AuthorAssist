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

//! Git Sync for one universe repo.
//!
//! `git2` owns index/commit/merge. Fetch/push support HTTPS and SSH remotes on
//! every platform through `git2` (#335). SSH tries the ssh-agent (desktop),
//! then the key file imported in Settings, and refuses a host key that is not
//! in a known-hosts file (see [`ssh`]). On desktop, a failed `git2` transfer
//! falls back to the system `git` binary, which uses the writer's own OpenSSH
//! setup. Android has no system git — no `Command::new("git")`. `write_mu` is
//! the caller's job: this crate never talks to the network while holding it —
//! callers release `write_mu` before [`fetch`] / [`push`].

mod error;
pub mod ssh;

pub use error::{Error, Result};
pub use ssh::{is_ssh_remote, SeenHostKey, SshConfig};

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "android"))]
use std::process::Command;

use aa_ipc::{ChatIndex, CommitChats, ConflictKind, ConflictedPath, SyncChip, SyncStatus};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use git2::{
    AnnotatedCommit, BranchType, CertificateCheckStatus, Cred, CredentialType, FetchOptions,
    IndexAddOption, MergeOptions, PushOptions, RemoteCallbacks, Repository, Signature,
    StatusOptions,
};

const MAIN: &str = "main";
const ORIGIN: &str = "origin";

#[derive(Clone)]
pub struct GitAuth {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for GitAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitAuth")
            .field("username", &self.username)
            .field("password", &"[redacted]")
            .finish()
    }
}

/// Everything a fetch or push may authenticate with.
#[derive(Debug, Clone, Default)]
pub struct Credentials {
    /// HTTPS username + password/token (GitHub session or Sync settings).
    pub https: Option<GitAuth>,
    /// ssh-agent, imported key, and known-hosts files.
    pub ssh: SshConfig,
}

impl Credentials {
    /// HTTPS credentials (if any) plus the platform's default SSH setup.
    pub fn from_https(auth: Option<&GitAuth>) -> Self {
        Self {
            https: auth.cloned(),
            ssh: SshConfig::platform_default(),
        }
    }
}

pub fn is_https_remote(url: &str) -> bool {
    let u = url.trim();
    u.starts_with("https://") || u.starts_with("http://")
}

pub fn is_github_remote(url: &str) -> bool {
    let u = url.trim();
    if let Some(rest) = u
        .strip_prefix("https://")
        .or_else(|| u.strip_prefix("http://"))
    {
        let host = rest
            .split('/')
            .next()
            .unwrap_or("")
            .rsplit('@')
            .next()
            .unwrap_or("")
            .split(':')
            .next()
            .unwrap_or("");
        host.eq_ignore_ascii_case("github.com")
            || host.to_ascii_lowercase().ends_with(".github.com")
    } else {
        let lower = u.to_ascii_lowercase();
        lower.contains("@github.com:")
            || lower.contains("@github.com/")
            || lower.starts_with("ssh://git@github.com/")
            || lower.starts_with("git@github.com:")
    }
}

/// GIT_ASKPASS prints username or password depending on the prompt.
pub fn askpass_reply(prompt: &str, username: &str, password: &str) -> String {
    if prompt.to_ascii_lowercase().contains("username") {
        username.to_string()
    } else {
        password.to_string()
    }
}

/// Names the private credentials file the `git-askpass` helper reads. The
/// variable carries a path only; the username and password stay in the file.
pub const ASKPASS_CRED_ENV: &str = "AA_GIT_ASKPASS_CRED";

/// `git-askpass` entry point: answer `prompt` from the credentials file named
/// by [`ASKPASS_CRED_ENV`]. Empty when the variable or file is missing.
pub fn askpass_from_env(prompt: &str) -> String {
    match std::env::var_os(ASKPASS_CRED_ENV) {
        Some(path) => askpass_from_file(prompt, Path::new(&path)),
        None => String::new(),
    }
}

fn askpass_from_file(prompt: &str, path: &Path) -> String {
    let Ok(body) = fs::read_to_string(path) else {
        return String::new();
    };
    let (user, pass) = body.split_once('\n').unwrap_or((body.as_str(), ""));
    askpass_reply(prompt, user, pass)
}

fn looks_like_auth(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("auth")
        || m.contains("401")
        || m.contains("403")
        || m.contains("credential")
        || m.contains("denied")
        || m.contains("permission")
}

/// `msg` without the address. Errors quote it, and an address may hold "auth"
/// or "401" itself (`authors-novel.git`), which says nothing about signing in.
fn without_address(msg: &str, url: &str) -> String {
    let path = match url.split_once("://") {
        Some((_, rest)) => rest.find('/').map(|at| &rest[at..]),
        None => url.split_once(':').map(|(_, path)| path),
    };
    let mut out = msg.replace(url, "");
    if let Some(path) = path.filter(|path| path.len() > 1) {
        out = out.replace(path, "");
    }
    out
}

fn map_network_err(err: Error, had_auth: bool, url: &str) -> Error {
    let msg = without_address(&err.to_string(), url);
    if is_ssh_remote(url) {
        let m = msg.to_ascii_lowercase();
        if looks_like_auth(&msg) || m.contains("no ssh key") || m.contains("publickey") {
            return Error::NeedSshKey;
        }
        return err;
    }
    if !had_auth && looks_like_auth(&msg) {
        Error::NeedAuth
    } else {
        err
    }
}

pub fn init(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();
    let repo = Repository::init(path)?;
    {
        let mut cfg = repo.config()?;
        let _ = cfg.set_str("init.defaultBranch", MAIN);
    }
    let _ = repo.set_head(&format!("refs/heads/{MAIN}"));
    Ok(())
}

pub fn is_repo(path: impl AsRef<Path>) -> bool {
    path.as_ref().join(".git").exists() || Repository::open(path).is_ok()
}

pub fn ensure_repo(path: impl AsRef<Path>) -> Result<()> {
    if is_repo(path.as_ref()) {
        return Ok(());
    }
    init(path)
}

fn open(path: impl AsRef<Path>) -> Result<Repository> {
    Ok(Repository::open(path)?)
}

pub fn identity(path: impl AsRef<Path>) -> Result<Option<(String, String)>> {
    let repo = open(path)?;
    let cfg = repo.config()?;
    let name = cfg.get_string("user.name").ok();
    let email = cfg.get_string("user.email").ok();
    match (name, email) {
        (Some(n), Some(e)) if !n.trim().is_empty() && !e.trim().is_empty() => Ok(Some((n, e))),
        _ => Ok(None),
    }
}

pub fn set_identity(path: impl AsRef<Path>, name: &str, email: &str) -> Result<()> {
    let name = name.trim();
    let email = email.trim();
    if name.is_empty() || email.is_empty() || !email.contains('@') {
        return Err(Error::IdentityRequired);
    }
    let repo = open(path)?;
    let mut cfg = repo.config()?;
    cfg.set_str("user.name", name)?;
    cfg.set_str("user.email", email)?;
    Ok(())
}

fn signature(repo: &Repository) -> Result<Signature<'static>> {
    let cfg = repo.config()?;
    let name = cfg.get_string("user.name").unwrap_or_default();
    let email = cfg.get_string("user.email").unwrap_or_default();
    if name.trim().is_empty() || email.trim().is_empty() {
        return Err(Error::IdentityRequired);
    }
    Ok(Signature::now(&name, &email)?)
}

pub fn status(path: impl AsRef<Path>) -> Result<SyncStatus> {
    let path = path.as_ref();
    let repo = open(path)?;
    let identity_needed = signature(&repo).is_err();
    let dirty = is_dirty(&repo, path)?;
    let conflicts = conflict_paths(&repo)?;
    let remote_url = remote_url(&repo);
    let last_snapshot = head_id(&repo);
    let chip = if !conflicts.is_empty() {
        SyncChip::Conflict
    } else if remote_url.is_none() {
        SyncChip::Off
    } else {
        match ahead_behind(&repo) {
            Some((0, 0)) => SyncChip::Synced,
            Some((_, b)) if b > 0 => SyncChip::Behind,
            Some((a, 0)) if a > 0 => SyncChip::Ahead,
            _ => SyncChip::Off,
        }
    };
    Ok(SyncStatus {
        chip,
        remote_url,
        last_snapshot,
        identity_needed,
        dirty,
        conflicts,
        lease: None,
    })
}

/// Changed and untracked files. Status is read without `write_mu`, so it must
/// not refresh the index file: that takes `index.lock` and could fail a commit
/// running at the same time.
fn worktree_status() -> StatusOptions {
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .update_index(false);
    opts
}

fn is_dirty(repo: &Repository, root: &Path) -> Result<bool> {
    let policy = chat_policy(root);
    let allow = chat_allowlist(root);
    let st = repo.statuses(Some(&mut worktree_status()))?;
    Ok(st.iter().any(|e| {
        let s = e.status();
        if s.is_ignored() || s.is_empty() {
            return false;
        }
        let rel = String::from_utf8_lossy(e.path_bytes()).replace('\\', "/");
        !omit_chat(&rel, policy, &allow)
    }))
}

fn chat_policy(root: &Path) -> CommitChats {
    let Ok(text) = fs::read_to_string(root.join("universe.json")) else {
        return CommitChats::Research;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return CommitChats::Research;
    };
    match value
        .pointer("/settings/commitChats")
        .and_then(serde_json::Value::as_str)
    {
        Some("none") => CommitChats::None,
        Some("all") => CommitChats::All,
        _ => CommitChats::Research,
    }
}

/// A fingerprint of what is dirty in the worktree right now: one line per
/// non-ignored changed path, with its status bits and a hash of the file's
/// bytes. Restore reads it before a download and again under `write_mu`; a
/// difference means a save landed in between. Ignored paths are left out on
/// purpose, matching [`is_dirty`].
pub fn worktree_fingerprint(path: impl AsRef<Path>) -> Result<String> {
    use sha2::{Digest, Sha256};
    let repo = open(path)?;
    let workdir = repo.workdir().map(Path::to_path_buf);
    let st = repo.statuses(Some(&mut worktree_status()))?;
    let mut lines: Vec<(String, String)> = Vec::new();
    for e in st.iter() {
        let s = e.status();
        if s.is_ignored() || s.is_empty() {
            continue;
        }
        let rel = String::from_utf8_lossy(e.path_bytes()).into_owned();
        let digest = workdir
            .as_ref()
            .and_then(|w| fs::read(w.join(&rel)).ok())
            .map(|bytes| {
                Sha256::digest(&bytes)
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            })
            .unwrap_or_else(|| "-".to_string());
        let line = format!("{rel}\t{:08x}\t{digest}", s.bits());
        lines.push((rel, line));
    }
    lines.sort();
    Ok(lines
        .into_iter()
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join("\n"))
}

fn head_id(repo: &Repository) -> Option<String> {
    repo.head()
        .ok()
        .and_then(|h| h.target())
        .map(|id| id.to_string()[..12.min(id.to_string().len())].to_string())
}

fn remote_url(repo: &Repository) -> Option<String> {
    repo.find_remote(ORIGIN)
        .ok()
        .and_then(|r| r.url().ok().map(str::to_string))
}

fn ahead_behind(repo: &Repository) -> Option<(usize, usize)> {
    let local = repo.head().ok()?.target()?;
    let remote = repo
        .find_reference(&format!("refs/remotes/{ORIGIN}/{MAIN}"))
        .ok()
        .or_else(|| {
            repo.find_reference(&format!("refs/remotes/{ORIGIN}/master"))
                .ok()
        })?
        .target()?;
    repo.graph_ahead_behind(local, remote).ok()
}

pub fn snapshot(path: impl AsRef<Path>, timestamp: &str) -> Result<Option<String>> {
    snapshot_filtered(path, timestamp, CommitChats::All)
}

pub fn snapshot_filtered(
    path: impl AsRef<Path>,
    timestamp: &str,
    chats: CommitChats,
) -> Result<Option<String>> {
    let path = path.as_ref();
    let allow = chat_allowlist(path);
    let repo = open(path)?;
    // Staging a conflicted file marks it resolved and would commit the markers.
    if repo.state() == git2::RepositoryState::Merge || !conflict_paths(&repo)?.is_empty() {
        return Err(Error::ConflictsRemain);
    }
    let sig = signature(&repo)?;
    {
        let mut index = repo.index()?;
        {
            let mut skip = |p: &Path, _: &[u8]| -> i32 {
                let rel = p.to_string_lossy().replace('\\', "/");
                if omit_chat(&rel, chats, &allow) {
                    1
                } else {
                    0
                }
            };
            index.add_all(["."], IndexAddOption::DEFAULT, Some(&mut skip))?;
        }
        omit_indexed_chats(&mut index, chats, &allow)?;
        // Scan before writing: a refused secret never reaches the on-disk index.
        // One staged before (by an older build or another client) is taken out
        // of the index, so it cannot ride along in a later merge commit.
        if let Err(err) = scan_index_secrets(&index) {
            // Drop this call's add_all from memory first: writing it would
            // also resolve merge conflicts and stage omitted chats. Only the
            // secret entries already on disk come out.
            index.read(true)?;
            unstage_secrets(&mut index)?;
            index.write()?;
            return Err(err);
        }
        index.write()?;
        let tree_id = index.write_tree()?;
        let tree = repo.find_tree(tree_id)?;
        let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
        if let Some(ref p) = parent {
            if p.tree_id() == tree_id {
                return Ok(None);
            }
        }
        let parents: Vec<&git2::Commit> = parent.as_ref().into_iter().collect();
        let msg = format!("AuthorAssist snapshot {timestamp}");
        let born = repo.head().ok().and_then(|h| h.target()).is_some();
        let update_ref = if born { "HEAD" } else { "refs/heads/main" };
        let oid = repo.commit(Some(update_ref), &sig, &sig, &msg, &tree, &parents)?;
        ensure_main_branch(&repo)?;
        Ok(Some(oid.to_string()))
    }
}

/// Commit only the given relative paths on top of `HEAD`. Every other dirty
/// path stays in the worktree and out of the commit. A path missing from the
/// worktree is committed as a deletion. Returns `None`, with no empty commit,
/// when the paths already match `HEAD`.
pub fn commit_paths(
    path: impl AsRef<Path>,
    rels: &[&str],
    message: &str,
) -> Result<Option<String>> {
    let path = path.as_ref();
    let repo = open(path)?;
    let sig = signature(&repo)?;
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let mut index = repo.index()?;
    // Start from HEAD, not the on-disk index, so nothing staged elsewhere
    // rides along in this commit.
    match parent {
        Some(ref p) => index.read_tree(&p.tree()?)?,
        None => index.clear()?,
    }
    for rel in rels {
        let rel_path = Path::new(rel);
        if repo
            .workdir()
            .is_some_and(|w| w.join(rel_path).symlink_metadata().is_ok())
        {
            index.add_path(rel_path)?;
        } else if index.get_path(rel_path, 0).is_some() {
            index.remove_path(rel_path)?;
        }
    }
    let tree_id = index.write_tree()?;
    if let Some(ref p) = parent {
        if p.tree_id() == tree_id {
            index.write()?;
            return Ok(None);
        }
    }
    index.write()?;
    let tree = repo.find_tree(tree_id)?;
    let parents: Vec<&git2::Commit> = parent.as_ref().into_iter().collect();
    let born = parent.is_some();
    let update_ref = if born { "HEAD" } else { "refs/heads/main" };
    let oid = repo.commit(Some(update_ref), &sig, &sig, message, &tree, &parents)?;
    ensure_main_branch(&repo)?;
    Ok(Some(oid.to_string()))
}

/// The remote-tracking tip (`origin/main`, else `origin/master`), if fetched.
fn remote_tip(repo: &Repository) -> Option<git2::Commit<'_>> {
    [
        format!("refs/remotes/{ORIGIN}/{MAIN}"),
        format!("refs/remotes/{ORIGIN}/master"),
    ]
    .iter()
    .find_map(|name| repo.find_reference(name).ok())
    .and_then(|r| r.peel_to_commit().ok())
}

/// Whether a fetch has left a remote-tracking branch. An empty remote has
/// none, and then there is nothing for a lease commit to sit on.
pub fn has_remote_tip(path: impl AsRef<Path>) -> Result<bool> {
    let repo = open(path)?;
    let present = remote_tip(&repo).is_some();
    Ok(present)
}

/// A commit whose parent is the fetched remote tip and whose tree is that
/// tip's tree with only the given relative paths replaced by the worktree
/// bytes (a path missing from the worktree is deleted). It moves no ref, does
/// not touch `HEAD` or the on-disk index, and leaves every dirty file as it
/// was. Returns `None`, with no commit, when the tree would equal the tip's.
/// Push it with [`push_oid`]: unlike [`commit_paths`], its parent is the
/// remote, so the push is a fast-forward even when local history diverged.
/// `NeedRemote` when no remote-tracking branch has been fetched.
pub fn commit_on_remote_tip(
    path: impl AsRef<Path>,
    rels: &[&str],
    message: &str,
) -> Result<Option<String>> {
    let repo = open(path)?;
    let sig = signature(&repo)?;
    let parent = remote_tip(&repo).ok_or(Error::NeedRemote)?;
    let workdir = repo
        .workdir()
        .ok_or_else(|| Error::Git("bare repository".into()))?
        .to_path_buf();
    // An in-memory index: never the repository's own.
    let mut index = git2::Index::new()?;
    index.read_tree(&parent.tree()?)?;
    for rel in rels {
        let rel = normalize_rel(rel);
        let file = workdir.join(&rel);
        match fs::read(&file) {
            Ok(bytes) if file.is_file() => {
                let mode = index
                    .get_path(Path::new(&rel), 0)
                    .map_or(0o100644, |e| e.mode);
                let entry = git2::IndexEntry {
                    ctime: git2::IndexTime::new(0, 0),
                    mtime: git2::IndexTime::new(0, 0),
                    dev: 0,
                    ino: 0,
                    mode,
                    uid: 0,
                    gid: 0,
                    file_size: bytes.len() as u32,
                    id: repo.blob(&bytes)?,
                    flags: 0,
                    flags_extended: 0,
                    path: rel.clone().into_bytes(),
                };
                index.add(&entry)?;
            }
            _ => {
                if index.get_path(Path::new(&rel), 0).is_some() {
                    index.remove_path(Path::new(&rel))?;
                }
            }
        }
    }
    let tree_id = index.write_tree_to(&repo)?;
    if parent.tree_id() == tree_id {
        return Ok(None);
    }
    let tree = repo.find_tree(tree_id)?;
    let oid = repo.commit(None, &sig, &sig, message, &tree, &[&parent])?;
    Ok(Some(oid.to_string()))
}

fn ensure_main_branch(repo: &Repository) -> Result<()> {
    let main_ref = format!("refs/heads/{MAIN}");
    if repo.find_reference(&main_ref).is_err() {
        if let Ok(mut master) = repo.find_reference("refs/heads/master") {
            master.rename(&main_ref, false, "AuthorAssist main")?;
        }
    }
    let _ = repo.set_head(&main_ref);
    Ok(())
}

fn normalize_rel(path: &str) -> String {
    let path = path.replace('\\', "/");
    path.strip_prefix("./").unwrap_or(&path).to_string()
}

fn chat_allowlist(root: &Path) -> HashSet<String> {
    let path = root.join("chats/index.json");
    let Ok(text) = fs::read_to_string(path) else {
        return HashSet::new();
    };
    let Ok(idx) = serde_json::from_str::<ChatIndex>(&text) else {
        return HashSet::new();
    };
    idx.sessions
        .into_iter()
        .filter(|s| s.tag == "research" || s.produced_accepted_canon)
        .map(|s| {
            let p = normalize_rel(&s.file);
            if p.starts_with("chats/") {
                p
            } else {
                format!("chats/{p}")
            }
        })
        .collect()
}

fn omit_chat(rel: &str, policy: CommitChats, allow: &HashSet<String>) -> bool {
    let rel = normalize_rel(rel);
    let rel = rel.trim_end_matches('/');
    if rel == "chats" {
        return false;
    }
    if !rel.starts_with("chats/") {
        return false;
    }
    if rel.ends_with(".gitkeep") {
        return false;
    }
    if rel == "chats/scratch"
        || rel.starts_with("chats/scratch/")
        || rel == "chats/imported/raw"
        || rel.starts_with("chats/imported/raw/")
    {
        return true;
    }
    match policy {
        CommitChats::None => true,
        CommitChats::All => false,
        CommitChats::Research => rel != "chats/index.json" && !allow.contains(rel),
    }
}

fn omit_indexed_chats(
    index: &mut git2::Index,
    policy: CommitChats,
    allow: &HashSet<String>,
) -> Result<()> {
    let mut drop: Vec<PathBuf> = Vec::new();
    for i in 0..index.len() {
        let Some(entry) = index.get(i) else {
            continue;
        };
        let path = String::from_utf8_lossy(&entry.path).replace('\\', "/");
        if omit_chat(&path, policy, allow) {
            drop.push(PathBuf::from(path));
        }
    }
    for p in drop {
        let _ = index.remove_path(&p);
    }
    Ok(())
}

fn scan_index_secrets(index: &git2::Index) -> Result<()> {
    for i in 0..index.len() {
        let Some(entry) = index.get(i) else {
            continue;
        };
        let path = String::from_utf8_lossy(&entry.path);
        if is_secret_path(&path) {
            return Err(Error::SecretStaged(path.into_owned()));
        }
    }
    Ok(())
}

/// Remove every secret-named entry from `index` (all stages). The file stays
/// on disk, untracked.
fn unstage_secrets(index: &mut git2::Index) -> Result<()> {
    let secrets: Vec<String> = (0..index.len())
        .filter_map(|i| index.get(i))
        .map(|entry| String::from_utf8_lossy(&entry.path).into_owned())
        .filter(|path| is_secret_path(path))
        .collect();
    for path in secrets {
        index.remove_path(Path::new(&path))?;
    }
    Ok(())
}

pub fn is_secret_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == "auth.json"
        || name == "models.json"
        || name == "git-https.json"
        || name == "github-token.json"
        || name == "s3-keys.json"
        || name == "drive-token.json"
        || name.ends_with("-api-key.json")
        || name == "bedrock-access-key-id.json"
        || name == "bedrock-secret-access-key.json"
        || name == "bedrock-bearer.json"
        || name == "git-ssh-key"
        || name == "git-ssh-passphrase.json"
        || name == "ssh-known-hosts"
        || is_private_key_name(name)
        || name == ".env"
        || name.starts_with(".env.")
}

/// OpenSSH's default private key names (`id_rsa`, `id_ed25519`, ...), not
/// their `.pub` halves.
fn is_private_key_name(name: &str) -> bool {
    name.starts_with("id_")
        && !name.ends_with(".pub")
        && ["rsa", "dsa", "ecdsa", "ed25519", "ecdsa_sk", "ed25519_sk"]
            .iter()
            .any(|kind| name == format!("id_{kind}"))
}

pub fn set_remote(path: impl AsRef<Path>, url: &str) -> Result<()> {
    let url = url.trim();
    if url.is_empty() {
        return Err(Error::NeedRemote);
    }
    let repo = open(path)?;
    match repo.find_remote(ORIGIN) {
        Ok(_) => {
            repo.remote_set_url(ORIGIN, url)?;
        }
        Err(_) => {
            repo.remote(ORIGIN, url)?;
        }
    }
    Ok(())
}

/// `lease.json` (or any path) on `origin/main` without merging. `None` if
/// there is no remote-tracking branch or the file is missing.
/// Past contents of `rel` in the local history, newest first, one entry per
/// commit that changed it, at most `max`. Empty outside a repository.
pub fn file_history(path: impl AsRef<Path>, rel: &str, max: usize) -> Result<Vec<String>> {
    let Ok(repo) = open(path) else {
        return Ok(Vec::new());
    };
    let mut walk = match repo.revwalk() {
        Ok(w) => w,
        Err(_) => return Ok(Vec::new()),
    };
    if walk.push_head().is_err() {
        return Ok(Vec::new());
    }
    let mut out: Vec<String> = Vec::new();
    let mut last: Option<git2::Oid> = None;
    for oid in walk.flatten() {
        if out.len() >= max {
            break;
        }
        let Ok(commit) = repo.find_commit(oid) else {
            continue;
        };
        let Ok(tree) = commit.tree() else {
            continue;
        };
        let Ok(entry) = tree.get_path(Path::new(rel)) else {
            continue;
        };
        if last == Some(entry.id()) {
            continue;
        }
        last = Some(entry.id());
        if let Ok(blob) = repo.find_blob(entry.id()) {
            out.push(String::from_utf8_lossy(blob.content()).into_owned());
        }
    }
    Ok(out)
}

pub fn remote_file(path: impl AsRef<Path>, rel: &str) -> Result<Option<String>> {
    let repo = open(path)?;
    let reference = match repo
        .find_reference(&format!("refs/remotes/{ORIGIN}/{MAIN}"))
        .or_else(|_| repo.find_reference(&format!("refs/remotes/{ORIGIN}/master")))
    {
        Ok(r) => r,
        Err(_) => return Ok(None),
    };
    let commit = reference.peel_to_commit()?;
    let tree = commit.tree()?;
    match tree.get_path(Path::new(rel)) {
        Ok(entry) => {
            let obj = entry.to_object(&repo)?;
            let Some(blob) = obj.as_blob() else {
                return Ok(None);
            };
            Ok(Some(String::from_utf8_lossy(blob.content()).into_owned()))
        }
        Err(_) => Ok(None),
    }
}

pub fn fetch(path: impl AsRef<Path>, auth: Option<&GitAuth>) -> Result<()> {
    fetch_with(path, &Credentials::from_https(auth))
}

pub fn push(path: impl AsRef<Path>, auth: Option<&GitAuth>) -> Result<()> {
    push_with(path, &Credentials::from_https(auth))
}

pub fn fetch_with(path: impl AsRef<Path>, creds: &Credentials) -> Result<()> {
    let path = path.as_ref();
    let repo = open(path)?;
    let Some(url) = remote_url(&repo) else {
        return Err(Error::NeedRemote);
    };
    let had = creds.https.is_some();
    match git2_fetch(&repo, &url, creds) {
        Ok(()) => Ok(()),
        // A refused host key is final. Never retry it through another client.
        Err(e @ (Error::HostKeyUnknown { .. } | Error::HostKeyChanged { .. })) => Err(e),
        Err(e) => system_git(path, &["fetch", ORIGIN], creds)
            .map_err(|_| e)
            .map_err(|e| map_network_err(e, had, &url)),
    }
}

pub fn push_with(path: impl AsRef<Path>, creds: &Credentials) -> Result<()> {
    let path = path.as_ref();
    let repo = open(path)?;
    let Some(url) = remote_url(&repo) else {
        return Err(Error::NeedRemote);
    };
    let had = creds.https.is_some();
    match git2_push(&repo, &url, creds) {
        Ok(()) => Ok(()),
        Err(e @ (Error::HostKeyUnknown { .. } | Error::HostKeyChanged { .. })) => Err(e),
        Err(e) => system_git(path, &["push", "-u", ORIGIN, "HEAD"], creds)
            .map_err(|_| e)
            .map_err(|e| map_network_err(e, had, &url)),
    }
}

fn git2_fetch(repo: &Repository, url: &str, creds: &Credentials) -> Result<()> {
    let mut remote = repo.find_remote(ORIGIN)?;
    let mut cbs = RemoteCallbacks::new();
    let host_problem = attach_auth(&mut cbs, url, creds);
    let mut opts = FetchOptions::new();
    opts.remote_callbacks(cbs);
    let out = remote.fetch(
        &["+refs/heads/*:refs/remotes/origin/*"],
        Some(&mut opts),
        None,
    );
    drop(opts);
    finish_transfer(out, &host_problem)
}

/// Push one commit to `refs/heads/main` on the remote, without a `+`. The
/// commit need not be on any local branch. A non-fast-forward is an error,
/// so a lease commit built on a stale tip can never overwrite the remote.
pub fn push_oid(path: impl AsRef<Path>, oid: &str, creds: &Credentials) -> Result<()> {
    let path = path.as_ref();
    let repo = open(path)?;
    let Some(url) = remote_url(&repo) else {
        return Err(Error::NeedRemote);
    };
    let oid = git2::Oid::from_str(oid)?;
    repo.find_commit(oid)?;
    let spec = format!("{oid}:refs/heads/{MAIN}");
    let had = creds.https.is_some();
    match git2_push_spec(&repo, &url, creds, &spec, true) {
        Ok(()) => Ok(()),
        Err(e @ (Error::HostKeyUnknown { .. } | Error::HostKeyChanged { .. })) => Err(e),
        Err(e) => system_git(path, &["push", ORIGIN, &spec], creds)
            .map_err(|_| e)
            .map_err(|e| map_network_err(e, had, &url)),
    }
}

fn git2_push(repo: &Repository, url: &str, creds: &Credentials) -> Result<()> {
    let branch = current_branch(repo);
    let spec = format!("refs/heads/{branch}:refs/heads/{branch}");
    git2_push_spec(repo, url, creds, &spec, true)?;
    if let Ok(mut b) = repo.find_branch(&branch, BranchType::Local) {
        let _ = b.set_upstream(Some(&format!("{ORIGIN}/{branch}")));
    }
    Ok(())
}

/// One git2 push of `spec`. With `strict`, a ref the server refuses (for
/// example a non-fast-forward) is an error: libgit2 reports it only through a
/// per-ref callback, and a plain `Ok` would read as a landed push.
fn git2_push_spec(
    repo: &Repository,
    url: &str,
    creds: &Credentials,
    spec: &str,
    strict: bool,
) -> Result<()> {
    let mut remote = repo.find_remote(ORIGIN)?;
    let mut cbs = RemoteCallbacks::new();
    let host_problem = attach_auth(&mut cbs, url, creds);
    let refused: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    if strict {
        let refused = Rc::clone(&refused);
        cbs.push_update_reference(move |name, status| {
            if let Some(why) = status {
                *refused.borrow_mut() = Some(format!("{name}: {why}"));
            }
            Ok(())
        });
    }
    let mut opts = PushOptions::new();
    opts.remote_callbacks(cbs);
    let out = remote.push(&[spec], Some(&mut opts));
    drop(opts);
    finish_transfer(out, &host_problem)?;
    if let Some(why) = refused.borrow_mut().take() {
        return Err(Error::Git(format!("push refused: {why}")));
    }
    Ok(())
}

/// A host key the certificate callback refused, and why.
type HostProblem = Rc<RefCell<Option<(ssh::HostKeyDecision, SeenHostKey)>>>;

fn finish_transfer(out: std::result::Result<(), git2::Error>, problem: &HostProblem) -> Result<()> {
    if let Some((decision, seen)) = problem.borrow_mut().take() {
        let host = seen.display_host();
        let key_type = seen.key_type.clone();
        let fingerprint = seen.fingerprint.clone();
        return Err(match decision {
            ssh::HostKeyDecision::Changed => Error::HostKeyChanged {
                host,
                key_type,
                fingerprint,
            },
            _ => {
                ssh::set_pending_host_key(Some(seen));
                Error::HostKeyUnknown {
                    host,
                    key_type,
                    fingerprint,
                }
            }
        });
    }
    out.map_err(Error::from)
}

/// Credentials and host-key checks for one transfer. Returns where a refused
/// host key is recorded, so the caller can report it instead of libgit2's
/// generic error.
fn attach_auth(cbs: &mut RemoteCallbacks<'_>, url: &str, creds: &Credentials) -> HostProblem {
    let https = creds.https.clone();
    let ssh_cfg = creds.ssh.clone();
    let ssh_attempt = Cell::new(0usize);
    cbs.credentials(move |_url, username_from_url, allowed| {
        if allowed.contains(CredentialType::SSH_KEY) {
            let user = username_from_url.unwrap_or("git");
            let attempt = ssh_attempt.get();
            ssh_attempt.set(attempt + 1);
            return match ssh::ssh_step(&ssh_cfg, attempt) {
                Some(ssh::SshStep::Agent) => Cred::ssh_key_from_agent(user),
                Some(ssh::SshStep::KeyFile) => match &ssh_cfg.key_file {
                    Some(key) => Cred::ssh_key(user, None, key, ssh_cfg.passphrase.as_deref()),
                    None => Err(git2::Error::from_str("no SSH key")),
                },
                None => Err(git2::Error::from_str("no SSH key left to try")),
            };
        }
        if allowed.contains(CredentialType::USER_PASS_PLAINTEXT) {
            if let Some(a) = &https {
                let u = username_from_url.unwrap_or(a.username.as_str());
                return Cred::userpass_plaintext(u, &a.password);
            }
            return Cred::default();
        }
        if allowed.contains(CredentialType::USERNAME) {
            let u = username_from_url
                .map(str::to_string)
                .or_else(|| https.as_ref().map(|a| a.username.clone()))
                .unwrap_or_else(|| "git".into());
            return Cred::username(&u);
        }
        Err(git2::Error::from_str("no matching credential type"))
    });

    let problem: HostProblem = Rc::new(RefCell::new(None));
    let record = Rc::clone(&problem);
    let port = ssh::ssh_host_port(url).and_then(|(_, port)| port);
    let mut files = creds.ssh.system_known_hosts.clone();
    files.extend(creds.ssh.app_known_hosts.clone());
    cbs.certificate_check(move |cert, host| {
        let Some(hostkey) = cert.as_hostkey() else {
            // HTTPS: keep libgit2's own TLS verification.
            return Ok(CertificateCheckStatus::CertificatePassthrough);
        };
        let Some(blob) = hostkey.hostkey() else {
            return Err(git2::Error::from_str("SSH server sent no host key"));
        };
        let seen = SeenHostKey::new(host, port, blob);
        match ssh::decide(&seen, &files) {
            ssh::HostKeyDecision::Trusted => Ok(CertificateCheckStatus::CertificateOk),
            decision => {
                *record.borrow_mut() = Some((decision, seen));
                Err(git2::Error::from_str("SSH host key not trusted"))
            }
        }
    });
    problem
}

fn current_branch(repo: &Repository) -> String {
    repo.head()
        .ok()
        .and_then(|h| h.shorthand().ok().map(str::to_string))
        .filter(|s| s != "HEAD")
        .unwrap_or_else(|| MAIN.to_string())
}

#[cfg(target_os = "android")]
fn system_git(_repo: &Path, _args: &[&str], _creds: &Credentials) -> Result<()> {
    Err(Error::Git("no system git on Android".into()))
}

#[cfg(not(target_os = "android"))]
fn system_git(repo: &Path, args: &[&str], creds: &Credentials) -> Result<()> {
    system_git_desktop(repo, args, creds)
}

/// The fallback command for `creds`. Only the HTTPS credentials reach it,
/// through askpass. SSH uses the writer's own OpenSSH setup (agent,
/// `~/.ssh/config`, known_hosts): the imported key path and passphrase are
/// never passed to the child.
#[cfg(not(target_os = "android"))]
fn fallback_command(
    repo: &Path,
    args: &[&str],
    creds: &Credentials,
) -> Result<(Command, Option<Askpass>)> {
    let askpass = match creds.https.as_ref().map(Askpass::new).transpose() {
        Ok(a) => a,
        Err(e) => {
            return Err(Error::Git(format!(
                "could not prepare git credentials: {e}"
            )))
        }
    };
    let mut cmd = git_command(repo, args, askpass.as_ref());
    let ssh_remote = Repository::open(repo)
        .ok()
        .and_then(|r| remote_url(&r))
        .is_some_and(|url| is_ssh_remote(&url));
    if ssh_remote {
        // OpenSSH may otherwise ask on /dev/tty to accept an unknown host or
        // for a passphrase. BatchMode fails closed instead. Keep the writer's
        // own ssh command and options.
        cmd.env(
            "GIT_SSH_COMMAND",
            format!("{} -o BatchMode=yes", user_ssh_command(repo)),
        );
    }
    Ok((cmd, askpass))
}

/// `GIT_SSH_COMMAND`, else `core.sshCommand`, else `ssh`.
#[cfg(not(target_os = "android"))]
fn user_ssh_command(repo: &Path) -> String {
    if let Some(cmd) = std::env::var_os("GIT_SSH_COMMAND") {
        let cmd = cmd.to_string_lossy().trim().to_string();
        if !cmd.is_empty() {
            return cmd;
        }
    }
    Repository::open(repo)
        .ok()
        .and_then(|r| r.config().ok())
        .and_then(|c| c.get_string("core.sshCommand").ok())
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "ssh".into())
}

#[cfg(not(target_os = "android"))]
fn system_git_desktop(repo: &Path, args: &[&str], creds: &Credentials) -> Result<()> {
    let (mut cmd, askpass) = fallback_command(repo, args, creds)?;
    let out = cmd.output().map_err(|e| Error::Git(e.to_string()));
    // Remove the credentials before looking at the result.
    drop(askpass);
    let out = out?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(Error::Git(err.trim().to_string()))
    }
}

/// The system `git` command. Credentials never go in its environment or
/// argv: `GIT_ASKPASS` runs this app's `git-askpass`, which reads them from
/// the private file in [`Askpass`].
#[cfg(not(target_os = "android"))]
fn git_command(repo: &Path, args: &[&str], askpass: Option<&Askpass>) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo);
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    if let Some(a) = askpass {
        cmd.env("GIT_ASKPASS", &a.script);
        if let Ok(exe) = std::env::current_exe() {
            cmd.env("AA_GIT_ASKPASS_BIN", exe);
        }
        cmd.env(ASKPASS_CRED_ENV, &a.creds);
    }
    cmd.args(args);
    cmd
}

/// A private temp directory (0700 on Unix) holding the askpass script and a
/// credentials file (0600, created fresh). Removed on drop.
#[cfg(not(target_os = "android"))]
struct Askpass {
    dir: PathBuf,
    script: PathBuf,
    creds: PathBuf,
}

#[cfg(not(target_os = "android"))]
impl Askpass {
    fn new(auth: &GitAuth) -> std::io::Result<Self> {
        let dir = private_temp_dir()?;
        let script = if cfg!(unix) {
            dir.join("askpass.sh")
        } else {
            dir.join("askpass.cmd")
        };
        let me = Self {
            creds: dir.join("credentials"),
            script,
            dir,
        };
        let body = format!("{}\n{}", auth.username, auth.password);
        write_private(&me.creds, body.as_bytes(), false)?;
        #[cfg(unix)]
        write_private(
            &me.script,
            b"#!/bin/sh\nexec \"$AA_GIT_ASKPASS_BIN\" git-askpass \"$1\"\n",
            true,
        )?;
        #[cfg(not(unix))]
        write_private(
            &me.script,
            b"@echo off\r\n\"%AA_GIT_ASKPASS_BIN%\" git-askpass %*\r\n",
            true,
        )?;
        Ok(me)
    }
}

#[cfg(not(target_os = "android"))]
impl Drop for Askpass {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[cfg(not(target_os = "android"))]
fn private_temp_dir() -> std::io::Result<PathBuf> {
    let base = std::env::temp_dir();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    for attempt in 0..16u32 {
        let dir = base.join(format!(
            "aa-git-askpass-{}-{nanos}-{attempt}",
            std::process::id()
        ));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no free askpass directory name"))
}

/// Create `path` (must not exist) readable only by this user, then write it.
#[cfg(not(target_os = "android"))]
fn write_private(path: &Path, data: &[u8], exec: bool) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(if exec { 0o700 } else { 0o600 });
    }
    #[cfg(not(unix))]
    let _ = exec;
    let mut f = opts.open(path)?;
    f.write_all(data)?;
    f.sync_all()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Integrate {
    UpToDate,
    FastForward,
    Merged,
    Conflicts,
}

/// Paths that exist in both `HEAD` and the fetched remote branch and differ
/// between them, filtered by `keep`. Read before [`integrate`] so the caller
/// can capture the local text of each file the merge is about to change
/// (book attribution rebases from it). Empty when there is no remote branch
/// or no local commit yet.
pub fn incoming_modified(
    path: impl AsRef<Path>,
    keep: impl Fn(&str) -> bool,
) -> Result<Vec<String>> {
    let repo = open(path)?;
    let Ok(head) = repo.head().and_then(|h| h.peel_to_tree()) else {
        return Ok(Vec::new());
    };
    let remote = [
        format!("refs/remotes/{ORIGIN}/{MAIN}"),
        format!("refs/remotes/{ORIGIN}/master"),
    ]
    .iter()
    .find_map(|name| repo.find_reference(name).ok())
    .and_then(|r| r.peel_to_tree().ok());
    let Some(remote) = remote else {
        return Ok(Vec::new());
    };
    let diff = repo.diff_tree_to_tree(Some(&head), Some(&remote), None)?;
    let mut out = Vec::new();
    for delta in diff.deltas() {
        if delta.status() != git2::Delta::Modified {
            continue;
        }
        if let Some(rel) = delta.new_file().path().and_then(|p| p.to_str()) {
            let rel = rel.replace('\\', "/");
            if keep(&rel) {
                out.push(rel);
            }
        }
    }
    Ok(out)
}

/// Refuse a fetched remote that holds another universe. A missing or unreadable
/// id on either side passes: a new remote or folder has nothing to mix.
pub fn refuse_other_universe(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();
    let id = |text: &str| -> Option<String> {
        let doc: serde_json::Value = serde_json::from_str(text).ok()?;
        let id = doc.get("id")?.as_str()?;
        (!id.is_empty()).then(|| id.to_string())
    };
    let local = std::fs::read_to_string(path.join("universe.json"))
        .ok()
        .and_then(|text| id(&text));
    let remote = remote_file(path, "universe.json")?.and_then(|text| id(&text));
    match (local, remote) {
        (Some(local), Some(remote)) if local != remote => Err(Error::WrongUniverse),
        _ => Ok(()),
    }
}

pub fn integrate(path: impl AsRef<Path>) -> Result<Integrate> {
    let path = path.as_ref();
    let kept = omitted_chat_files(path);
    let result = integrate_now(path);
    restore_omitted_chats(&kept);
    result
}

fn integrate_now(path: &Path) -> Result<Integrate> {
    {
        let repo = open(path)?;
        if !conflict_paths(&repo)?.is_empty() {
            drop(repo);
            return finish_after_conflicts(path);
        }
        refuse_other_universe(path)?;
        let annotated = match remote_annotated(&repo)? {
            Some(a) => a,
            None => return Ok(Integrate::UpToDate),
        };
        let (analysis, _) = repo.merge_analysis(&[&annotated])?;
        if analysis.is_up_to_date() {
            return Ok(Integrate::UpToDate);
        }
        if analysis.is_fast_forward() {
            fast_forward(&repo, &annotated)?;
            return Ok(Integrate::FastForward);
        }
        let mut opts = MergeOptions::new();
        opts.fail_on_conflict(false);
        repo.merge(&[&annotated], Some(&mut opts), None)?;
    }
    finish_after_conflicts(path)
}

fn omitted_chat_files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let policy = chat_policy(root);
    let allow = chat_allowlist(root);
    let mut out = Vec::new();
    collect_omitted_chats(root, &root.join("chats"), policy, &allow, &mut out);
    out
}

fn collect_omitted_chats(
    root: &Path,
    dir: &Path,
    policy: CommitChats,
    allow: &HashSet<String>,
    out: &mut Vec<(PathBuf, Vec<u8>)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_omitted_chats(root, &path, policy, allow, out);
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if omit_chat(&rel, policy, allow) {
            if let Ok(bytes) = fs::read(&path) {
                out.push((path, bytes));
            }
        }
    }
}

fn restore_omitted_chats(kept: &[(PathBuf, Vec<u8>)]) {
    for (path, bytes) in kept {
        if fs::read(path).ok().as_deref() == Some(bytes.as_slice()) {
            continue;
        }
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = nw_format::atomic_write(path, bytes);
    }
}

fn finish_after_conflicts(path: &Path) -> Result<Integrate> {
    settle_outline_conflicts(path)?;
    let repo = open(path)?;
    if !conflict_paths(&repo)?.is_empty() {
        record_merge_worktree(path)?;
        return Ok(Integrate::Conflicts);
    }
    if repo.state() == git2::RepositoryState::Merge {
        let sig = signature(&repo)?;
        commit_merge_now(&repo, &sig)?;
        return Ok(Integrate::Merged);
    }
    Ok(Integrate::UpToDate)
}

fn remote_annotated(repo: &Repository) -> Result<Option<AnnotatedCommit<'_>>> {
    for name in [
        format!("refs/remotes/{ORIGIN}/{MAIN}"),
        format!("refs/remotes/{ORIGIN}/master"),
    ] {
        if let Ok(r) = repo.find_reference(&name) {
            return Ok(Some(repo.reference_to_annotated_commit(&r)?));
        }
    }
    Ok(None)
}

fn fast_forward(repo: &Repository, commit: &AnnotatedCommit<'_>) -> Result<()> {
    let target = repo.find_commit(commit.id())?;
    // Check out while HEAD still names the old commit. A safe checkout
    // refuses to overwrite a file the writer changed and the remote also
    // changed, and the branch stays put when that happens.
    let mut co = git2::build::CheckoutBuilder::new();
    co.safe();
    if let Err(err) = repo.checkout_tree(target.as_object(), Some(&mut co)) {
        if err.code() == git2::ErrorCode::Conflict {
            return Err(Error::DirtyWorktree);
        }
        return Err(err.into());
    }
    let name = format!("refs/heads/{MAIN}");
    match repo.find_reference(&name) {
        Ok(mut head) => {
            head.set_target(commit.id(), "AuthorAssist fast-forward")?;
        }
        Err(_) => {
            repo.reference(&name, commit.id(), true, "AuthorAssist fast-forward")?;
        }
    }
    repo.set_head(&name)?;
    Ok(())
}

fn commit_merge_now(repo: &Repository, sig: &Signature<'_>) -> Result<()> {
    let mut index = repo.index()?;
    scan_index_secrets(&index)?;
    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;
    let head = repo.head()?.peel_to_commit()?;
    let merge_head = repo.find_reference("MERGE_HEAD")?.peel_to_commit()?;
    repo.commit(
        Some("HEAD"),
        sig,
        sig,
        "AuthorAssist merge",
        &tree,
        &[&head, &merge_head],
    )?;
    repo.cleanup_state()?;
    let _ = std::fs::remove_file(merge_save_path(repo));
    Ok(())
}

pub fn commit_merge(path: impl AsRef<Path>) -> Result<String> {
    let repo = open(path)?;
    if !conflict_paths(&repo)?.is_empty() {
        return Err(Error::ConflictsRemain);
    }
    // Listing conflicts finishes a settled merge (`commit_settled_merge`).
    // The desktop still calls this afterwards, and that must push, not fail.
    if repo.state() != git2::RepositoryState::Merge {
        let _ = std::fs::remove_file(merge_save_path(&repo));
        let head = repo.head()?.peel_to_commit()?;
        return Ok(head.id().to_string());
    }
    let sig = signature(&repo)?;
    let oid = {
        let mut index = repo.index()?;
        scan_index_secrets(&index)?;
        let tree_id = index.write_tree()?;
        let tree = repo.find_tree(tree_id)?;
        let head = repo.head()?.peel_to_commit()?;
        let merge_head = repo.find_reference("MERGE_HEAD")?.peel_to_commit()?;
        repo.commit(
            Some("HEAD"),
            &sig,
            &sig,
            "AuthorAssist merge",
            &tree,
            &[&head, &merge_head],
        )?
    };
    repo.cleanup_state()?;
    let _ = std::fs::remove_file(merge_save_path(&repo));
    Ok(oid.to_string())
}

pub fn conflict_files(path: impl AsRef<Path>) -> Result<Vec<ConflictedPath>> {
    let repo = open(path)?;
    let mut out = Vec::new();
    for rel in conflict_paths(&repo)? {
        let (ours_bytes, theirs_bytes) = conflict_side_bytes(&repo, &rel)?;
        let binary = is_binary(&ours_bytes) || is_binary(&theirs_bytes);
        out.push(ConflictedPath {
            kind: kind_for(&rel),
            path: rel,
            ours: if binary {
                String::new()
            } else {
                String::from_utf8(ours_bytes).unwrap_or_default()
            },
            theirs: if binary {
                String::new()
            } else {
                String::from_utf8(theirs_bytes).unwrap_or_default()
            },
            binary,
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn conflict_paths(repo: &Repository) -> Result<Vec<String>> {
    let index = repo.index()?;
    let mut paths = Vec::new();
    for conflict in index.conflicts()? {
        let conflict = conflict?;
        let path = conflict
            .our
            .as_ref()
            .or(conflict.their.as_ref())
            .or(conflict.ancestor.as_ref())
            .map(|e| String::from_utf8_lossy(&e.path).into_owned());
        if let Some(p) = path {
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
    }
    if repo.state() == git2::RepositoryState::Merge {
        let mut opts = StatusOptions::new();
        opts.update_index(false);
        let st = repo.statuses(Some(&mut opts))?;
        for e in st.iter() {
            if e.status().is_conflicted() {
                if let Ok(p) = e.path() {
                    let p = p.to_string();
                    if !paths.contains(&p) {
                        paths.push(p);
                    }
                }
            }
        }
    }
    Ok(paths)
}

fn conflict_side_bytes(repo: &Repository, rel: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    let ours = blob_bytes_at_stage(repo, rel, 2).or_else(|| blob_bytes_at_head(repo, rel));
    let theirs = blob_bytes_at_stage(repo, rel, 3).or_else(|| blob_bytes_at_merge_head(repo, rel));
    Ok((ours.unwrap_or_default(), theirs.unwrap_or_default()))
}

fn is_binary(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_err()
}

fn blob_bytes_at_stage(repo: &Repository, rel: &str, stage: i32) -> Option<Vec<u8>> {
    let index = repo.index().ok()?;
    let entry = index.get_path(Path::new(rel), stage)?;
    let blob = repo.find_blob(entry.id).ok()?;
    Some(blob.content().to_vec())
}

fn blob_bytes_at_head(repo: &Repository, rel: &str) -> Option<Vec<u8>> {
    let tree = repo.head().ok()?.peel_to_tree().ok()?;
    blob_bytes_in_tree(repo, &tree, rel)
}

fn blob_bytes_at_merge_head(repo: &Repository, rel: &str) -> Option<Vec<u8>> {
    let tree = repo
        .find_reference("MERGE_HEAD")
        .ok()?
        .peel_to_tree()
        .ok()?;
    blob_bytes_in_tree(repo, &tree, rel)
}

fn blob_bytes_in_tree(repo: &Repository, tree: &git2::Tree, rel: &str) -> Option<Vec<u8>> {
    let entry = tree.get_path(Path::new(rel)).ok()?;
    let obj = entry.to_object(repo).ok()?;
    let blob = obj.peel_to_blob().ok()?;
    Some(blob.content().to_vec())
}

fn blob_at_stage(repo: &Repository, rel: &str, stage: i32) -> Option<String> {
    blob_bytes_at_stage(repo, rel, stage).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

fn blob_at_head(repo: &Repository, rel: &str) -> Option<String> {
    blob_bytes_at_head(repo, rel).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

fn blob_at_merge_head(repo: &Repository, rel: &str) -> Option<String> {
    blob_bytes_at_merge_head(repo, rel).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// Resolve `nwProject.nwx` conflicts by item handle. Ambiguous outlines stay
/// conflicted. Dropped scene files are written back so they stay on disk.
pub fn settle_outline_conflicts(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();
    let repo = open(path)?;
    let nwx: Vec<String> = conflict_paths(&repo)?
        .into_iter()
        .filter(|p| p.rsplit('/').next() == Some("nwProject.nwx"))
        .collect();
    drop(repo);
    for rel in nwx {
        let repo = open(path)?;
        let (Some(base), Some(ours), Some(theirs)) = (
            blob_at_stage(&repo, &rel, 1),
            blob_at_stage(&repo, &rel, 2),
            blob_at_stage(&repo, &rel, 3),
        ) else {
            continue;
        };
        let Ok(merged) = nw_format::merge_outline(&base, &ours, &theirs) else {
            continue;
        };
        drop(repo);
        keep_dropped_files(path, &rel, &merged.dropped_files)?;
        resolve_file(path, &rel, &merged.xml)?;
    }
    Ok(())
}

fn keep_dropped_files(root: &Path, nwx_rel: &str, handles: &[String]) -> Result<()> {
    if handles.is_empty() {
        return Ok(());
    }
    let book = nwx_rel
        .trim_end_matches("nwProject.nwx")
        .trim_end_matches('/');
    let repo = open(root)?;
    let conflicts = conflict_paths(&repo)?;
    let mut restore = Vec::new();
    for handle in handles {
        let rel = format!("{book}/content/{handle}.nwd");
        if conflicts.iter().any(|p| p == &rel) {
            continue;
        }
        if root.join(&rel).is_file() {
            let mut index = repo.index()?;
            index.add_path(Path::new(&rel))?;
            index.write()?;
            continue;
        }
        if let Some(text) = blob_at_head(&repo, &rel)
            .or_else(|| blob_at_stage(&repo, &rel, 1))
            .or_else(|| blob_at_stage(&repo, &rel, 2))
            .or_else(|| blob_at_merge_head(&repo, &rel))
            .or_else(|| blob_at_stage(&repo, &rel, 3))
        {
            restore.push((rel, text));
        }
    }
    drop(repo);
    for (rel, text) in restore {
        resolve_file(root, &rel, &text)?;
    }
    Ok(())
}

/// Finish a merge whose conflicts have all been settled. Returns false when
/// conflicts remain or no merge is in progress.
pub fn commit_settled_merge(path: impl AsRef<Path>) -> Result<bool> {
    let repo = open(path)?;
    if repo.state() != git2::RepositoryState::Merge || !conflict_paths(&repo)?.is_empty() {
        return Ok(false);
    }
    let sig = signature(&repo)?;
    commit_merge_now(&repo, &sig)?;
    Ok(true)
}

pub fn kind_for(path: &str) -> ConflictKind {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name == "universe.json" {
        ConflictKind::Universe
    } else if name == "nwProject.nwx" {
        ConflictKind::Nwx
    } else if name.ends_with(".nwd") {
        ConflictKind::Nwd
    } else if name.ends_with(".json") {
        ConflictKind::Json
    } else {
        ConflictKind::Other
    }
}

fn check_rel(rel: &str) -> Result<()> {
    // Normal components only. Windows drops trailing dots and spaces, so a
    // name such as `.. ` counts as `..` there and is refused everywhere.
    let ok = !rel.is_empty()
        && Path::new(rel).components().all(|c| match c {
            std::path::Component::Normal(name) => !name
                .to_string_lossy()
                .trim_end_matches(['.', ' '])
                .is_empty(),
            _ => false,
        });
    if !ok {
        return Err(Error::Git(format!("path escapes repo: {rel}")));
    }
    // Judge the name Windows would create: trailing dots and spaces dropped.
    let as_created = Path::new(rel)
        .components()
        .map(|c| {
            c.as_os_str()
                .to_string_lossy()
                .trim_end_matches(['.', ' '])
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("/");
    if is_secret_path(&as_created) {
        return Err(Error::SecretStaged(rel.to_string()));
    }
    Ok(())
}

fn write_resolved(root: &Path, rel: &str, bytes: &[u8]) -> Result<()> {
    let abs = root.join(rel);
    if let Some(parent) = abs.parent() {
        std::fs::create_dir_all(parent)?;
    }
    nw_format::atomic_write(&abs, bytes)?;
    let repo = open(root)?;
    let mut index = repo.index()?;
    index.add_path(Path::new(rel))?;
    index.write()?;
    Ok(())
}

fn conflict_is_binary(root: &Path, rel: &str) -> Result<bool> {
    let repo = open(root)?;
    let (ours, theirs) = conflict_side_bytes(&repo, rel)?;
    Ok(is_binary(&ours) || is_binary(&theirs))
}

/// Write resolved text and `git add` **only** that path.
pub fn resolve_file(root: impl AsRef<Path>, rel: &str, text: &str) -> Result<()> {
    let root = root.as_ref();
    check_rel(rel)?;
    if conflict_is_binary(root, rel)? {
        return Err(Error::Git(
            "that file is not text — pick ours or theirs".into(),
        ));
    }
    write_resolved(root, rel, text.as_bytes())
}

/// Write the chosen side's bytes and `git add` **only** that path.
pub fn resolve_side(root: impl AsRef<Path>, rel: &str, side: &str) -> Result<()> {
    let root = root.as_ref();
    check_rel(rel)?;
    let repo = open(root)?;
    let (ours, theirs) = conflict_side_bytes(&repo, rel)?;
    drop(repo);
    let bytes = match side {
        "ours" => ours,
        "theirs" => theirs,
        _ => {
            return Err(Error::Git("side must be ours or theirs".into()));
        }
    };
    write_resolved(root, rel, &bytes)
}

const MERGE_SAVE: &str = "authorassist-merge.json";

fn merge_save_path(repo: &Repository) -> PathBuf {
    repo.path().join(MERGE_SAVE)
}

fn worktree_fingerprint_of(root: &Path, rel: &str) -> Result<String> {
    let abs = root.join(rel);
    if !abs.is_file() {
        return Ok("missing".into());
    }
    let bytes = std::fs::read(&abs)?;
    Ok(hex_sha256(&bytes))
}

fn hex_sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn merge_touched_paths(repo: &Repository) -> Result<Vec<String>> {
    let mut paths = conflict_paths(repo)?;
    let head = repo.head()?.peel_to_tree()?;
    let merge_head = repo.find_reference("MERGE_HEAD")?.peel_to_tree()?;
    let diff = repo.diff_tree_to_tree(Some(&head), Some(&merge_head), None)?;
    for delta in diff.deltas() {
        for file in [delta.old_file(), delta.new_file()] {
            if let Some(rel) = file.path().and_then(|p| p.to_str()) {
                let rel = rel.replace('\\', "/");
                if !paths.contains(&rel) {
                    paths.push(rel);
                }
            }
        }
    }
    paths.sort();
    Ok(paths)
}

fn record_merge_worktree(root: &Path) -> Result<()> {
    let repo = open(root)?;
    if repo.state() != git2::RepositoryState::Merge {
        return Ok(());
    }
    let save = merge_save_path(&repo);
    if save.is_file() {
        return Ok(());
    }
    let mut files = serde_json::Map::new();
    for rel in merge_touched_paths(&repo)? {
        files.insert(rel.clone(), json_fingerprint(root, &rel)?);
    }
    let body = serde_json::json!({ "files": files });
    let bytes = serde_json::to_vec(&body).map_err(|e| Error::Git(e.to_string()))?;
    std::fs::write(save, bytes)?;
    Ok(())
}

fn json_fingerprint(root: &Path, rel: &str) -> Result<serde_json::Value> {
    Ok(serde_json::Value::String(worktree_fingerprint_of(
        root, rel,
    )?))
}

fn walk_files(root: &Path, rel: &Path, out: &mut Vec<String>) -> Result<()> {
    let dir = if rel.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let child = rel.join(&name);
        let ty = entry.file_type()?;
        if ty.is_dir() {
            walk_files(root, &child, out)?;
        } else if ty.is_file() {
            out.push(child.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}

fn head_blob(repo: &Repository, rel: &str) -> Option<Vec<u8>> {
    let tree = repo.head().ok()?.peel_to_tree().ok()?;
    let entry = tree.get_path(Path::new(rel)).ok()?;
    let blob = repo.find_blob(entry.id()).ok()?;
    Some(blob.content().to_vec())
}

/// Keep a worktree file across abort when the merge did not touch it, or when
/// the writer changed it after the conflict began.
fn files_to_keep_across_abort(root: &Path) -> Result<Vec<(String, Option<Vec<u8>>)>> {
    let repo = open(root)?;
    let recorded: serde_json::Map<String, serde_json::Value> =
        std::fs::read(merge_save_path(&repo))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|v| v.get("files").and_then(|f| f.as_object()).cloned())
            .unwrap_or_default();
    let touched = if recorded.is_empty() {
        merge_touched_paths(&repo).unwrap_or_default()
    } else {
        recorded.keys().cloned().collect()
    };
    let mut live = Vec::new();
    walk_files(root, Path::new(""), &mut live)?;
    if let Ok(tree) = repo.head().and_then(|h| h.peel_to_tree()) {
        tree.walk(git2::TreeWalkMode::PreOrder, |dir, entry| {
            if entry.kind() == Some(git2::ObjectType::Blob) {
                if let Ok(name) = entry.name() {
                    live.push(format!("{dir}{name}"));
                }
            }
            git2::TreeWalkResult::Ok
        })?;
    }
    let mut keep = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for rel in live.iter().chain(touched.iter()) {
        if !seen.insert(rel.clone()) {
            continue;
        }
        let current = if root.join(rel).is_file() {
            Some(std::fs::read(root.join(rel))?)
        } else {
            None
        };
        let at_conflict = recorded.get(rel).and_then(|v| v.as_str());
        let now = worktree_fingerprint_of(root, rel)?;
        let merge_touched = touched.iter().any(|p| p == rel);
        let edited_since = at_conflict.is_some_and(|was| was != now);
        let unrelated = !merge_touched && current.as_deref() != head_blob(&repo, rel).as_deref();
        if edited_since || unrelated {
            keep.push((rel.clone(), current));
        }
    }
    Ok(keep)
}

fn restore_kept_files(root: &Path, keep: &[(String, Option<Vec<u8>>)]) -> Result<()> {
    for (rel, bytes) in keep {
        let abs = root.join(rel);
        match bytes {
            Some(bytes) => {
                if let Some(parent) = abs.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&abs, bytes)?;
            }
            None => {
                if abs.is_file() {
                    std::fs::remove_file(&abs)?;
                }
            }
        }
    }
    Ok(())
}

pub fn abort_merge(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();
    let repo = open(path)?;
    if repo.state() != git2::RepositoryState::Merge {
        let _ = system_git(path, &["merge", "--abort"], &Credentials::default());
        return Ok(());
    }
    let keep = files_to_keep_across_abort(path)?;
    {
        let repo = open(path)?;
        let head = repo.head()?.peel_to_commit()?;
        repo.reset(head.as_object(), git2::ResetType::Hard, None)?;
        repo.cleanup_state()?;
    }
    let _ = system_git(path, &["merge", "--abort"], &Credentials::default());
    restore_kept_files(path, &keep)?;
    let _ = std::fs::remove_file(path.join(".git").join(MERGE_SAVE));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-git-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn ident(p: &Path) {
        set_identity(p, "Ada", "ada@example.com").unwrap();
    }

    fn write(root: &Path, rel: &str, body: &str) {
        let p = root.join(rel);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(p, body).unwrap();
    }

    #[test]
    fn commit_paths_commits_only_the_named_paths() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        write(&dir, "lease.json", "{}\n");
        write(&dir, "note.txt", "one\n");
        snapshot(&dir, "t0").unwrap();
        write(&dir, "lease.json", "{\"holder\":1}\n");
        write(&dir, "note.txt", "two\n");

        let id = commit_paths(&dir, &["lease.json"], "lease").unwrap();
        assert!(id.is_some());

        let repo = Repository::open(&dir).unwrap();
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head.message().unwrap(), "lease");
        let tree = head.tree().unwrap();
        let blob_text = |name: &str| {
            let entry = tree.get_name(name).unwrap();
            let blob = repo.find_blob(entry.id()).unwrap();
            String::from_utf8(blob.content().to_vec()).unwrap()
        };
        assert_eq!(blob_text("lease.json"), "{\"holder\":1}\n");
        assert_eq!(blob_text("note.txt"), "one\n");

        // note.txt is still dirty and unstaged; lease.json is clean.
        let st = repo.statuses(None).unwrap();
        let state_of = |name: &str| {
            st.iter()
                .find(|e| e.path().ok() == Some(name))
                .map(|e| e.status())
        };
        assert!(state_of("lease.json").is_none());
        let note = state_of("note.txt").unwrap();
        assert!(note.contains(git2::Status::WT_MODIFIED));
        assert!(!note.contains(git2::Status::INDEX_MODIFIED));

        // Nothing left to commit for the named path: no empty commit.
        assert!(commit_paths(&dir, &["lease.json"], "again")
            .unwrap()
            .is_none());
        let after = repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(after.id(), head.id());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `a` pushed a chapter change; `b` holds a different committed change, so
    /// the two have diverged, and has fetched. Both worktrees are then dirty.
    fn diverged_pair(root: &Path) -> (PathBuf, PathBuf, PathBuf, String) {
        let origin = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        std::fs::create_dir_all(&origin).unwrap();
        git2::Repository::init_bare(&origin).unwrap();
        let url = format!("file://{}", origin.display());
        init(&a).unwrap();
        ident(&a);
        write(&a, "lease.json", "{}\n");
        write(&a, "books/one/chapter.nwd", "base\n");
        snapshot(&a, "t0").unwrap();
        set_remote(&a, &url).unwrap();
        push(&a, None).unwrap();

        init(&b).unwrap();
        ident(&b);
        set_remote(&b, &url).unwrap();
        fetch(&b, None).unwrap();
        integrate(&b).unwrap();

        write(&a, "books/one/chapter.nwd", "from a\n");
        snapshot(&a, "t1").unwrap();
        push(&a, None).unwrap();

        write(&b, "books/one/other.nwd", "b committed\n");
        snapshot(&b, "t1b").unwrap();
        fetch(&b, None).unwrap();

        write(&b, "books/one/chapter.nwd", "from b, unsaved\n");
        write(&b, "lease.json", "{\"holder\":\"b\"}\n");
        (origin, a, b, url)
    }

    /// `a` pushed its universe; `b` has its own history and has fetched `a`.
    fn two_universes(root: &Path, id_a: &str, id_b: Option<&str>) -> PathBuf {
        let origin = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        std::fs::create_dir_all(&origin).unwrap();
        git2::Repository::init_bare(&origin).unwrap();
        let url = format!("file://{}", origin.display());
        init(&a).unwrap();
        ident(&a);
        write(&a, "universe.json", &format!("{{\"id\":\"{id_a}\"}}\n"));
        write(&a, "books/one/chapter.nwd", "from a\n");
        snapshot(&a, "t0").unwrap();
        set_remote(&a, &url).unwrap();
        push(&a, None).unwrap();

        init(&b).unwrap();
        ident(&b);
        if let Some(id_b) = id_b {
            write(&b, "universe.json", &format!("{{\"id\":\"{id_b}\"}}\n"));
            write(&b, "books/two/chapter.nwd", "from b\n");
            snapshot(&b, "t0b").unwrap();
        }
        set_remote(&b, &url).unwrap();
        fetch(&b, None).unwrap();
        b
    }

    #[test]
    fn integrate_refuses_another_universe_and_changes_nothing() {
        let root = tmp();
        let b = two_universes(&root, "aaa", Some("bbb"));
        let repo = Repository::open(&b).unwrap();
        let head = repo.head().unwrap().peel_to_commit().unwrap().id();

        let err = integrate(&b).unwrap_err();

        assert_eq!(err.code(), "wrong-universe");
        assert_eq!(repo.head().unwrap().peel_to_commit().unwrap().id(), head);
        assert_eq!(repo.state(), git2::RepositoryState::Clean);
        assert!(repo.statuses(None).unwrap().is_empty());
        assert_eq!(
            std::fs::read_to_string(b.join("universe.json")).unwrap(),
            "{\"id\":\"bbb\"}\n"
        );
        assert!(!b.join("books/one/chapter.nwd").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn integrate_merges_the_same_universe() {
        let root = tmp();
        let b = two_universes(&root, "aaa", Some("aaa"));
        assert_eq!(integrate(&b).unwrap(), Integrate::Merged);
        assert!(b.join("books/one/chapter.nwd").is_file());
        assert!(b.join("books/two/chapter.nwd").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn integrate_fills_a_folder_with_no_universe() {
        let root = tmp();
        let b = two_universes(&root, "aaa", None);
        integrate(&b).unwrap();
        assert!(b.join("books/one/chapter.nwd").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn commit_on_remote_tip_commits_only_the_named_paths_on_the_remote() {
        let root = tmp();
        let (_origin, _a, b, _url) = diverged_pair(&root);
        let repo = Repository::open(&b).unwrap();
        let head_before = repo.head().unwrap().peel_to_commit().unwrap().id();
        let tip = repo
            .find_reference("refs/remotes/origin/main")
            .unwrap()
            .peel_to_commit()
            .unwrap();
        assert_ne!(head_before, tip.id());
        let index_before = std::fs::read(b.join(".git/index")).unwrap();

        let id = commit_on_remote_tip(&b, &["lease.json"], "lease")
            .unwrap()
            .expect("lease changed");

        let repo = Repository::open(&b).unwrap();
        assert_eq!(
            repo.head().unwrap().peel_to_commit().unwrap().id(),
            head_before,
            "HEAD must not move"
        );
        assert_eq!(std::fs::read(b.join(".git/index")).unwrap(), index_before);
        let commit = repo.find_commit(git2::Oid::from_str(&id).unwrap()).unwrap();
        assert_eq!(commit.parent_count(), 1);
        assert_eq!(commit.parent_id(0).unwrap(), tip.id());
        let tree = commit.tree().unwrap();
        let text = |rel: &str| {
            let blob = repo
                .find_blob(tree.get_path(Path::new(rel)).unwrap().id())
                .unwrap();
            String::from_utf8(blob.content().to_vec()).unwrap()
        };
        assert_eq!(text("books/one/chapter.nwd"), "from a\n");
        assert_eq!(text("lease.json"), "{\"holder\":\"b\"}\n");
        assert!(tree.get_path(Path::new("books/one/other.nwd")).is_err());

        // The dirty chapter is still a plain unstaged edit.
        let st = repo.statuses(None).unwrap();
        let chapter = st
            .iter()
            .find(|e| e.path().ok() == Some("books/one/chapter.nwd"))
            .unwrap()
            .status();
        assert!(chapter.contains(git2::Status::WT_MODIFIED));
        assert!(!chapter.contains(git2::Status::INDEX_MODIFIED));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn commit_on_remote_tip_deletes_a_missing_path_and_skips_no_ops() {
        let root = tmp();
        let (_origin, _a, b, _url) = diverged_pair(&root);
        // Identical to the tip: no commit.
        write(&b, "lease.json", "{}\n");
        assert!(commit_on_remote_tip(&b, &["lease.json"], "x")
            .unwrap()
            .is_none());
        std::fs::remove_file(b.join("lease.json")).unwrap();
        let id = commit_on_remote_tip(&b, &["lease.json"], "gone")
            .unwrap()
            .unwrap();
        let repo = Repository::open(&b).unwrap();
        let commit = repo.find_commit(git2::Oid::from_str(&id).unwrap()).unwrap();
        assert!(commit
            .tree()
            .unwrap()
            .get_path(Path::new("lease.json"))
            .is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn commit_on_remote_tip_needs_a_fetched_remote() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        write(&dir, "lease.json", "{}\n");
        snapshot(&dir, "t0").unwrap();
        assert!(!has_remote_tip(&dir).unwrap());
        let err = commit_on_remote_tip(&dir, &["lease.json"], "x").unwrap_err();
        assert!(matches!(err, Error::NeedRemote));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn push_oid_fast_forwards_the_lease_commit_and_refuses_a_stale_head() {
        let root = tmp();
        let (origin, _a, b, _url) = diverged_pair(&root);
        snapshot(&b, "t2b").unwrap();
        let head = Repository::open(&b)
            .unwrap()
            .head()
            .unwrap()
            .peel_to_commit()
            .unwrap()
            .id()
            .to_string();
        // Local history diverged from the remote: not a fast-forward.
        assert!(push_oid(&b, &head, &Credentials::default()).is_err());

        write(&b, "books/one/chapter.nwd", "from b, unsaved\n");
        write(&b, "lease.json", "{\"holder\":\"b\"}\n");
        let id = commit_on_remote_tip(&b, &["lease.json"], "lease")
            .unwrap()
            .unwrap();
        push_oid(&b, &id, &Credentials::default()).unwrap();
        let bare = Repository::open_bare(&origin).unwrap();
        assert_eq!(
            bare.find_reference("refs/heads/main")
                .unwrap()
                .target()
                .unwrap()
                .to_string(),
            id
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reading_status_never_writes_the_index() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        write(&dir, "chapter.nwd", "one\n");
        snapshot(&dir, "t0").unwrap();
        // The same bytes with an older time: the index's file times are stale.
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::options()
            .write(true)
            .open(dir.join("chapter.nwd"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        let index = dir.join(".git/index");
        let before = std::fs::read(&index).unwrap();
        assert!(!status(&dir).unwrap().dirty);
        assert!(worktree_fingerprint(&dir).unwrap().is_empty());
        assert_eq!(std::fs::read(&index).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn worktree_fingerprint_changes_for_a_new_untracked_file() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        write(&dir, "note.txt", "ok\n");
        snapshot(&dir, "t0").unwrap();
        let clean = worktree_fingerprint(&dir).unwrap();
        assert!(clean.is_empty());
        write(&dir, "new.nwd", "fresh\n");
        let dirty = worktree_fingerprint(&dir).unwrap();
        assert_ne!(clean, dirty);
        assert!(dirty.contains("new.nwd"));
        // Same tree, same fingerprint.
        assert_eq!(dirty, worktree_fingerprint(&dir).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn worktree_fingerprint_changes_when_a_dirty_tracked_file_is_rewritten() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        write(&dir, ".gitignore", "ignored.txt\n");
        write(&dir, "chapter.nwd", "one\n");
        snapshot(&dir, "t0").unwrap();
        write(&dir, "chapter.nwd", "two\n");
        let first = worktree_fingerprint(&dir).unwrap();
        assert!(first.contains("chapter.nwd"));
        write(&dir, "chapter.nwd", "three\n");
        let second = worktree_fingerprint(&dir).unwrap();
        assert_ne!(first, second);
        // Ignored files never appear and never change it.
        write(&dir, "ignored.txt", "x\n");
        assert_eq!(second, worktree_fingerprint(&dir).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn init_snapshot_and_clean() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        write(&dir, "universe.json", "{\"n\":1}\n");
        write(&dir, ".gitignore", "auth.json\n");
        let id = snapshot(&dir, "2026-09-02T12:00:00Z").unwrap();
        assert!(id.is_some());
        assert!(snapshot(&dir, "2026-09-02T12:00:01Z").unwrap().is_none());
        let st = status(&dir).unwrap();
        assert!(!st.dirty);
        assert_eq!(st.chip, SyncChip::Off);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn secret_scan_refuses_staged_auth() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        write(&dir, "note.txt", "ok\n");
        snapshot(&dir, "t0").unwrap();
        write(&dir, "auth.json", "{\"k\":1}\n");
        let repo = Repository::open(&dir).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("auth.json")).unwrap();
        index.write().unwrap();
        let err = snapshot(&dir, "t1").unwrap_err();
        assert!(matches!(err, Error::SecretStaged(_)));
        // The refusal also takes the staged secret out of the index on disk.
        let index = Repository::open(&dir).unwrap().index().unwrap();
        assert!(index.get_path(Path::new("auth.json"), 0).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn secret_scan_leaves_index_clean() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        write(&dir, "note.txt", "ok\n");
        snapshot(&dir, "t0").unwrap();
        write(&dir, "s3-keys.json", "{\"k\":1}\n");
        write(&dir, "other.txt", "new\n");
        let err = snapshot(&dir, "t1").unwrap_err();
        assert!(matches!(err, Error::SecretStaged(_)), "{err:?}");
        let index = Repository::open(&dir).unwrap().index().unwrap();
        assert!(index.get_path(Path::new("s3-keys.json"), 0).is_none());
        // The refused call's add_all is not written either.
        assert!(index.get_path(Path::new("other.txt"), 0).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_file_rejects_non_normal_paths() {
        let dir = tmp();
        init(&dir).unwrap();
        for bad in [
            "../x.nwd",
            "/abs.nwd",
            "a/../b.nwd",
            "./a.nwd",
            "",
            ".. /x.nwd",
            "a/.. ./b.nwd",
        ] {
            assert!(resolve_file(&dir, bad, "x").is_err(), "{bad}");
        }
        for secret in ["s3-keys.json", "s3-keys.json.", "a/auth.json "] {
            let err = resolve_file(&dir, secret, "{}").unwrap_err();
            assert!(matches!(err, Error::SecretStaged(_)), "{secret}: {err:?}");
        }
        assert!(!dir.join("s3-keys.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_identity_is_local() {
        let dir = tmp();
        init(&dir).unwrap();
        set_identity(&dir, "Ada", "ada@example.com").unwrap();
        let got = identity(&dir).unwrap().unwrap();
        assert_eq!(got.0, "Ada");
        assert_eq!(got.1, "ada@example.com");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_push_is_an_error_and_leaves_the_remote_alone() {
        let root = tmp();
        let origin = root.join("origin.git");
        let a = root.join("a");
        std::fs::create_dir_all(&origin).unwrap();
        git2::Repository::init_bare(&origin).unwrap();
        let bare = git2::Repository::open_bare(&origin).unwrap();
        bare.config()
            .unwrap()
            .set_bool("daemon.receivepack", true)
            .unwrap();
        drop(bare);
        std::fs::write(origin.join("git-daemon-export-ok"), "").unwrap();
        let (_daemon, url) = git_daemon(&root, "origin.git");
        init(&a).unwrap();
        ident(&a);
        write(&a, "universe.json", "{\"books\":[]}\n");
        write(&a, "scene.nwd", "### Scene\n");
        snapshot(&a, "t0").unwrap();
        set_remote(&a, &url).unwrap();
        push(&a, None).unwrap();
        let tip = git2::Repository::open_bare(&origin)
            .unwrap()
            .find_reference("refs/heads/main")
            .unwrap()
            .target()
            .unwrap();

        let hook = origin.join("hooks/pre-receive");
        std::fs::write(
            &hook,
            "#!/bin/sh\necho 'error: File exceeds the file size limit' >&2\nexit 1\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        write(&a, "scene.nwd", "### Scene\n\nA day of writing.\n");
        snapshot(&a, "t1").unwrap();
        let err = push(&a, None).unwrap_err();
        let message = err.to_string();
        assert!(
            message.contains("File exceeds the file size limit") || message.contains("pre-receive"),
            "{message}"
        );
        let now = git2::Repository::open_bare(&origin)
            .unwrap()
            .find_reference("refs/heads/main")
            .unwrap()
            .target()
            .unwrap();
        assert_eq!(now, tip);
        let st = status(&a).unwrap();
        assert!(matches!(st.chip, SyncChip::Ahead), "{st:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    struct GitDaemon(std::process::Child);

    impl Drop for GitDaemon {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn git_daemon(root: &Path, repo: &str) -> (GitDaemon, String) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let child = std::process::Command::new("git")
            .args([
                "daemon",
                "--reuseaddr",
                "--listen=127.0.0.1",
                &format!("--port={port}"),
                &format!("--base-path={}", root.display()),
                "--export-all",
                "--enable=receive-pack",
                root.to_str().unwrap(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let daemon = GitDaemon(child);
        for _ in 0..50 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        (daemon, format!("git://127.0.0.1:{port}/{repo}"))
    }

    #[test]
    fn push_fetch_ff_and_conflict() {
        let root = tmp();
        let origin = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        std::fs::create_dir_all(&origin).unwrap();
        git2::Repository::init_bare(&origin).unwrap();
        init(&a).unwrap();
        ident(&a);
        write(&a, "universe.json", "{\"books\":[]}\n");
        snapshot(&a, "t0").unwrap();
        let url = format!("file://{}", origin.display());
        set_remote(&a, &url).unwrap();
        push(&a, None).unwrap();

        init(&b).unwrap();
        ident(&b);
        set_remote(&b, &url).unwrap();
        fetch(&b, None).unwrap();
        let r = integrate(&b).unwrap();
        assert!(matches!(r, Integrate::FastForward | Integrate::UpToDate));
        assert!(b.join("universe.json").is_file());

        // incoming_modified lists only files both sides have and the remote changed.
        write(&a, "universe.json", "{\"books\":[1]}\n");
        write(&a, "new.txt", "added\n");
        snapshot(&a, "t0b").unwrap();
        push(&a, None).unwrap();
        fetch(&b, None).unwrap();
        assert_eq!(
            incoming_modified(&b, |_| true).unwrap(),
            vec!["universe.json".to_string()]
        );
        assert!(incoming_modified(&b, |rel| rel.ends_with(".nwd"))
            .unwrap()
            .is_empty());
        integrate(&b).unwrap();
        assert!(incoming_modified(&b, |_| true).unwrap().is_empty());

        write(&a, "scene.nwd", "### A\n");
        snapshot(&a, "t1").unwrap();
        push(&a, None).unwrap();
        write(&b, "scene.nwd", "### B\n");
        snapshot(&b, "t2").unwrap();
        fetch(&b, None).unwrap();
        let r = integrate(&b).unwrap();
        assert_eq!(r, Integrate::Conflicts);
        let files = conflict_files(&b).unwrap();
        assert!(files.iter().any(|f| f.path == "scene.nwd"));
        let scene = files.iter().find(|f| f.path == "scene.nwd").unwrap();
        assert!(scene.ours.contains('B') || scene.theirs.contains('A'));
        resolve_file(&b, "scene.nwd", "### merged\n").unwrap();
        commit_merge(&b).unwrap();
        assert!(conflict_files(&b).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn snapshot_refuses_unresolved_conflicts() {
        let root = tmp();
        let origin = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        std::fs::create_dir_all(&origin).unwrap();
        git2::Repository::init_bare(&origin).unwrap();
        init(&a).unwrap();
        ident(&a);
        write(&a, "universe.json", "{\"books\":[]}\n");
        write(&a, "scene.nwd", "### base\n");
        snapshot(&a, "t0").unwrap();
        let url = format!("file://{}", origin.display());
        set_remote(&a, &url).unwrap();
        push(&a, None).unwrap();

        init(&b).unwrap();
        ident(&b);
        set_remote(&b, &url).unwrap();
        fetch(&b, None).unwrap();
        integrate(&b).unwrap();

        write(&a, "scene.nwd", "### A\n");
        snapshot(&a, "t1").unwrap();
        push(&a, None).unwrap();
        write(&b, "scene.nwd", "### B\n");
        snapshot(&b, "t2").unwrap();
        fetch(&b, None).unwrap();
        assert_eq!(integrate(&b).unwrap(), Integrate::Conflicts);
        let err = snapshot(&b, "t3").unwrap_err();
        assert!(matches!(err, Error::ConflictsRemain), "{err:?}");
        let text = {
            let repo = git2::Repository::open(&b).unwrap();
            let head = repo.head().unwrap().peel_to_commit().unwrap();
            let tree = head.tree().unwrap();
            let entry = tree.get_name("scene.nwd").unwrap();
            let blob = repo.find_blob(entry.id()).unwrap();
            std::str::from_utf8(blob.content()).unwrap().to_owned()
        };
        assert!(!text.contains("<<<<<<<"), "{text}");
        assert!(!conflict_files(&b).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The desktop lists conflicts after the last resolve, which can finish
    /// the merge, then asks to finish it again.
    #[test]
    fn commit_merge_succeeds_when_listing_conflicts_already_finished_it() {
        let root = tmp();
        let origin = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        std::fs::create_dir_all(&origin).unwrap();
        git2::Repository::init_bare(&origin).unwrap();
        init(&a).unwrap();
        ident(&a);
        write(&a, "universe.json", "{\"books\":[]}\n");
        write(&a, "scene.nwd", "### base\n");
        snapshot(&a, "t0").unwrap();
        let url = format!("file://{}", origin.display());
        set_remote(&a, &url).unwrap();
        push(&a, None).unwrap();

        init(&b).unwrap();
        ident(&b);
        set_remote(&b, &url).unwrap();
        fetch(&b, None).unwrap();
        integrate(&b).unwrap();

        write(&a, "scene.nwd", "### A\n");
        snapshot(&a, "t1").unwrap();
        push(&a, None).unwrap();
        write(&b, "scene.nwd", "### B\n");
        snapshot(&b, "t2").unwrap();
        fetch(&b, None).unwrap();
        assert_eq!(integrate(&b).unwrap(), Integrate::Conflicts);
        resolve_file(&b, "scene.nwd", "### merged\n").unwrap();
        assert!(commit_settled_merge(&b).unwrap());
        commit_merge(&b).unwrap();
        assert!(conflict_files(&b).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A chapter saved after fetch, on a file the remote also changed, must
    /// block the fast-forward. HEAD and the file stay as the writer left them.
    #[test]
    fn fast_forward_keeps_local_edit_to_tracked_file() {
        let root = tmp();
        let origin = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        std::fs::create_dir_all(&origin).unwrap();
        git2::Repository::init_bare(&origin).unwrap();
        init(&a).unwrap();
        ident(&a);
        write(&a, "scene.nwd", "### one\n");
        snapshot(&a, "t0").unwrap();
        let url = format!("file://{}", origin.display());
        set_remote(&a, &url).unwrap();
        push(&a, None).unwrap();

        init(&b).unwrap();
        ident(&b);
        set_remote(&b, &url).unwrap();
        fetch(&b, None).unwrap();
        integrate(&b).unwrap();

        write(&a, "scene.nwd", "### two\n");
        snapshot(&a, "t1").unwrap();
        push(&a, None).unwrap();

        fetch(&b, None).unwrap();
        write(&b, "scene.nwd", "### local\n");
        let head_before = Repository::open(&b).unwrap().head().unwrap().target();
        let err = integrate(&b).unwrap_err();
        assert!(
            matches!(err, Error::DirtyWorktree),
            "expected DirtyWorktree, got {err:?}"
        );
        assert_eq!(
            std::fs::read_to_string(b.join("scene.nwd")).unwrap(),
            "### local\n"
        );
        assert_eq!(
            Repository::open(&b).unwrap().head().unwrap().target(),
            head_before
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A local edit to a file the remote did not change still fast-forwards.
    #[test]
    fn fast_forward_keeps_unrelated_local_edit() {
        let root = tmp();
        let origin = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        std::fs::create_dir_all(&origin).unwrap();
        git2::Repository::init_bare(&origin).unwrap();
        init(&a).unwrap();
        ident(&a);
        write(&a, "scene.nwd", "### one\n");
        write(&a, "other.nwd", "### other\n");
        snapshot(&a, "t0").unwrap();
        let url = format!("file://{}", origin.display());
        set_remote(&a, &url).unwrap();
        push(&a, None).unwrap();

        init(&b).unwrap();
        ident(&b);
        set_remote(&b, &url).unwrap();
        fetch(&b, None).unwrap();
        integrate(&b).unwrap();

        write(&a, "other.nwd", "### remote\n");
        snapshot(&a, "t1").unwrap();
        push(&a, None).unwrap();

        fetch(&b, None).unwrap();
        write(&b, "scene.nwd", "### local\n");
        let got = integrate(&b).unwrap();
        assert_eq!(got, Integrate::FastForward);
        assert_eq!(
            std::fs::read_to_string(b.join("other.nwd")).unwrap(),
            "### remote\n"
        );
        assert_eq!(
            std::fs::read_to_string(b.join("scene.nwd")).unwrap(),
            "### local\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn remote_file_reads_lease_without_merge() {
        let root = tmp();
        let origin = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        std::fs::create_dir_all(&origin).unwrap();
        git2::Repository::init_bare(&origin).unwrap();
        init(&a).unwrap();
        ident(&a);
        write(
            &a,
            "lease.json",
            "{\n  \"schemaVersion\": 1,\n  \"deviceId\": \"aaa\",\n  \"name\": \"desk-a\",\n  \"until\": \"2099-01-01T00:00:00Z\"\n}\n",
        );
        write(&a, "universe.json", "{\"books\":[]}\n");
        snapshot(&a, "t0").unwrap();
        let url = format!("file://{}", origin.display());
        set_remote(&a, &url).unwrap();
        push(&a, None).unwrap();

        init(&b).unwrap();
        ident(&b);
        set_remote(&b, &url).unwrap();
        fetch(&b, None).unwrap();
        let remote = remote_file(&b, "lease.json").unwrap().unwrap();
        assert!(remote.contains("desk-a"));
        assert!(!b.join("lease.json").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn outline(items: &str, stamp: &str) -> String {
        format!(
            r#"<?xml version='1.0' encoding='utf-8'?>
<novelWriterXML appVersion="Fixture 1.0" hexVersion="0x0" fileVersion="1.5" fileRevision="6" timeStamp="{stamp}">
  <project id="b7e3c1a0-4d2f-4e91-9c8a-1f2e3d4c5b6a" saveCount="1" autoCount="0" editTime="0">
    <name>Harbor</name>
    <author>Ada</author>
  </project>
  <settings><doBackup>no</doBackup></settings>
  <content items="3" novelWords="3" notesWords="0" novelChars="3" notesChars="0">
    <item handle="1111111111111" parent="None" root="1111111111111" order="0" type="ROOT" class="NOVEL">
      <meta expanded="yes"/>
      <name status="s000001" import="i000001">Novel</name>
    </item>
{items}
  </content>
</novelWriterXML>
"#
        )
    }

    fn scene(handle: &str, order: i32, name: &str) -> String {
        format!(
            r#"    <item handle="{handle}" parent="1111111111111" root="1111111111111" order="{order}" type="FILE" class="NOVEL" layout="DOCUMENT">
      <meta expanded="no" heading="H3" charCount="1" wordCount="1" paraCount="1" cursorPos="0"/>
      <name status="s000001" import="i000001" active="yes">{name}</name>
    </item>"#
        )
    }

    #[test]
    fn outline_merge_keeps_added_scene_and_deleted_file() {
        let root = tmp();
        let origin = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        std::fs::create_dir_all(&origin).unwrap();
        git2::Repository::init_bare(&origin).unwrap();
        let url = format!("file://{}", origin.display());

        init(&a).unwrap();
        ident(&a);
        let base_items = format!(
            "{}\n{}",
            scene("aaaaaaaaaaaaa", 0, "Quay"),
            scene("bbbbbbbbbbbbb", 1, "Tide")
        );
        write(&a, "universe.json", "{\"books\":[]}\n");
        write(&a, "books/wake/nwProject.nwx", &outline(&base_items, "t0"));
        write(&a, "books/wake/content/aaaaaaaaaaaaa.nwd", "### Quay\n");
        write(&a, "books/wake/content/bbbbbbbbbbbbb.nwd", "### Tide\n");
        snapshot(&a, "t0").unwrap();
        set_remote(&a, &url).unwrap();
        push(&a, None).unwrap();

        init(&b).unwrap();
        ident(&b);
        set_remote(&b, &url).unwrap();
        fetch(&b, None).unwrap();
        assert!(matches!(
            integrate(&b).unwrap(),
            Integrate::FastForward | Integrate::UpToDate
        ));

        write(&a, "books/wake/content/ccccccccccccc.nwd", "### Lamp\n");
        std::fs::remove_file(a.join("books/wake/content/bbbbbbbbbbbbb.nwd")).unwrap();
        let without_tide = format!(
            "{}\n{}",
            scene("aaaaaaaaaaaaa", 0, "Quay"),
            scene("ccccccccccccc", 1, "Lamp")
        );
        write(
            &a,
            "books/wake/nwProject.nwx",
            &outline(&without_tide, "t1"),
        );
        snapshot(&a, "t1").unwrap();
        push(&a, None).unwrap();

        let reordered = format!(
            "{}\n{}",
            scene("bbbbbbbbbbbbb", 0, "Tide"),
            scene("aaaaaaaaaaaaa", 1, "Quay")
        );
        write(&b, "books/wake/nwProject.nwx", &outline(&reordered, "t2"));
        snapshot(&b, "t2").unwrap();
        fetch(&b, None).unwrap();
        let integrated = integrate(&b).unwrap();
        assert_eq!(
            integrated,
            Integrate::Merged,
            "outline should settle without a conflict"
        );
        assert!(conflict_files(&b).unwrap().is_empty());
        let nwx = std::fs::read_to_string(b.join("books/wake/nwProject.nwx")).unwrap();
        assert!(nwx.contains("Lamp"), "{nwx}");
        assert!(nwx.contains("Quay"), "{nwx}");
        assert!(!nwx.contains("handle=\"bbbbbbbbbbbbb\""), "{nwx}");
        let tide = b.join("books/wake/content/bbbbbbbbbbbbb.nwd");
        assert!(tide.is_file(), "deleted scene file stays on disk");
        assert_eq!(std::fs::read_to_string(&tide).unwrap(), "### Tide\n");
        assert!(b.join("books/wake/content/ccccccccccccc.nwd").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn kind_classification() {
        assert_eq!(kind_for("universe.json"), ConflictKind::Universe);
        assert_eq!(kind_for("books/the-wake/nwProject.nwx"), ConflictKind::Nwx);
        assert_eq!(
            kind_for("compendium/characters/mara.nwd"),
            ConflictKind::Nwd
        );
        assert_eq!(
            kind_for("compendium/characters/mara.json"),
            ConflictKind::Json
        );
    }

    fn committed_blobs(root: &Path) -> HashSet<String> {
        let repo = Repository::open(root).unwrap();
        let tree = repo.head().unwrap().peel_to_tree().unwrap();
        let mut out = HashSet::new();
        tree.walk(git2::TreeWalkMode::PreOrder, |dir, entry| {
            if entry.kind() == Some(git2::ObjectType::Blob) {
                if let Ok(name) = entry.name() {
                    out.insert(format!("{dir}{name}"));
                }
            }
            0
        })
        .unwrap();
        out
    }

    fn seed_chats(dir: &Path) {
        write(dir, "universe.json", "{\"books\":[]}\n");
        write(dir, ".gitignore", "chats/scratch/\nchats/imported/raw/\n");
        write(dir, "chats/.gitkeep", "\n");
        write(
            dir,
            "chats/index.json",
            r#"{
  "schemaVersion": 1,
  "sessions": [
    {
      "file": "chats/keep-research.jsonl",
      "job": "extract",
      "tag": "research",
      "producedAcceptedCanon": false
    },
    {
      "file": "chats/keep-canon.jsonl",
      "job": "workshop",
      "tag": "workshop",
      "producedAcceptedCanon": true
    },
    {
      "file": "chats/drop.jsonl",
      "job": "check",
      "tag": "scratch",
      "producedAcceptedCanon": false
    }
  ]
}
"#,
        );
        write(dir, "chats/keep-research.jsonl", "{\"role\":\"user\"}\n");
        write(dir, "chats/keep-canon.jsonl", "{\"role\":\"user\"}\n");
        write(dir, "chats/drop.jsonl", "{\"role\":\"user\"}\n");
        write(dir, "chats/scratch/tmp.jsonl", "scratch\n");
    }

    #[test]
    fn omit_chat_policy_table() {
        let mut allow = HashSet::new();
        allow.insert("chats/keep-research.jsonl".into());
        assert!(!omit_chat(
            "chats/keep-research.jsonl",
            CommitChats::Research,
            &allow
        ));
        assert!(omit_chat("chats/drop.jsonl", CommitChats::Research, &allow));
        assert!(!omit_chat(
            "chats/index.json",
            CommitChats::Research,
            &allow
        ));
        assert!(!omit_chat("chats/.gitkeep", CommitChats::None, &allow));
        assert!(omit_chat("chats/drop.jsonl", CommitChats::None, &allow));
        assert!(omit_chat("chats/index.json", CommitChats::None, &allow));
        assert!(!omit_chat("chats/drop.jsonl", CommitChats::All, &allow));
        assert!(omit_chat(
            "chats/scratch/tmp.jsonl",
            CommitChats::All,
            &allow
        ));
        assert!(!omit_chat("universe.json", CommitChats::None, &allow));
        assert!(!omit_chat("chats", CommitChats::None, &allow));
    }

    #[test]
    fn snapshot_none_omits_chats_except_gitkeep() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        seed_chats(&dir);
        snapshot_filtered(&dir, "t0", CommitChats::None).unwrap();
        let blobs = committed_blobs(&dir);
        assert!(blobs.contains("chats/.gitkeep"));
        assert!(!blobs.contains("chats/keep-research.jsonl"));
        assert!(!blobs.contains("chats/drop.jsonl"));
        assert!(!blobs.contains("chats/index.json"));
        assert!(!blobs.contains("chats/scratch/tmp.jsonl"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_research_keeps_tagged_or_accepted_canon() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        seed_chats(&dir);
        snapshot_filtered(&dir, "t0", CommitChats::Research).unwrap();
        let blobs = committed_blobs(&dir);
        assert!(blobs.contains("chats/index.json"));
        assert!(blobs.contains("chats/keep-research.jsonl"));
        assert!(blobs.contains("chats/keep-canon.jsonl"));
        assert!(!blobs.contains("chats/drop.jsonl"));
        assert!(!blobs.contains("chats/scratch/tmp.jsonl"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_all_keeps_non_scratch_sessions() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        seed_chats(&dir);
        snapshot_filtered(&dir, "t0", CommitChats::All).unwrap();
        let blobs = committed_blobs(&dir);
        assert!(blobs.contains("chats/keep-research.jsonl"));
        assert!(blobs.contains("chats/keep-canon.jsonl"));
        assert!(blobs.contains("chats/drop.jsonl"));
        assert!(blobs.contains("chats/index.json"));
        assert!(!blobs.contains("chats/scratch/tmp.jsonl"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_none_drops_previously_committed_chats() {
        let dir = tmp();
        init(&dir).unwrap();
        ident(&dir);
        seed_chats(&dir);
        snapshot_filtered(&dir, "t0", CommitChats::All).unwrap();
        assert!(committed_blobs(&dir).contains("chats/drop.jsonl"));
        snapshot_filtered(&dir, "t1", CommitChats::None).unwrap();
        let blobs = committed_blobs(&dir);
        assert!(blobs.contains("chats/.gitkeep"));
        assert!(!blobs.contains("chats/drop.jsonl"));
        assert!(!blobs.contains("chats/keep-research.jsonl"));
        assert!(dir.join("chats/drop.jsonl").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remote_host_and_https() {
        assert!(is_https_remote("https://gitlab.example/x/y.git"));
        assert!(!is_https_remote("git@github.com:x/y.git"));
        assert!(is_github_remote("https://github.com/x/y.git"));
        assert!(is_github_remote("git@github.com:x/y.git"));
        assert!(!is_github_remote("https://gitlab.com/x/y.git"));
        assert!(!is_github_remote("file:///tmp/origin.git"));
    }

    #[test]
    fn askpass_picks_username_or_password() {
        assert_eq!(
            askpass_reply("Username for 'https://git.example': ", "ada", "s3cret"),
            "ada"
        );
        assert_eq!(
            askpass_reply("Password for 'https://ada@git.example': ", "ada", "s3cret"),
            "s3cret"
        );
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn system_git_command_keeps_the_password_out_of_env_and_argv() {
        let auth = GitAuth {
            username: "ada".into(),
            password: "s3cret-token-108".into(),
        };
        // The SSH key path and passphrase must not reach the child either.
        let creds = Credentials {
            https: Some(auth),
            ssh: SshConfig {
                use_agent: true,
                key_file: Some(PathBuf::from("/app-data/keyfile-path-108")),
                passphrase: Some("key-passphrase-108".into()),
                system_known_hosts: vec![PathBuf::from("/home/ada/.ssh/known_hosts")],
                app_known_hosts: Some(PathBuf::from("/app-data/hosts-file-108")),
            },
        };
        let secrets = [
            "s3cret-token-108",
            "keyfile-path-108",
            "key-passphrase-108",
            "hosts-file-108",
        ];
        let (cmd, askpass) =
            fallback_command(Path::new("/tmp/repo"), &["fetch", ORIGIN], &creds).unwrap();
        let askpass = askpass.unwrap();
        for (k, v) in cmd.get_envs() {
            let k = k.to_string_lossy();
            assert_ne!(k, "AA_GIT_PASSWORD");
            let v = v
                .map(|v| v.to_string_lossy().into_owned())
                .unwrap_or_default();
            for secret in secrets {
                assert!(!v.contains(secret), "{k} carries {secret}");
            }
        }
        for a in cmd.get_args() {
            for secret in secrets {
                assert!(
                    !a.to_string_lossy().contains(secret),
                    "argv carries {secret}"
                );
            }
        }
        let file = fs::read_to_string(&askpass.creds).unwrap();
        assert!(!file.contains("key-passphrase-108"));
        assert!(!file.contains("keyfile-path-108"));
        let envs: Vec<_> = cmd.get_envs().map(|(k, _)| k.to_owned()).collect();
        assert!(envs.iter().any(|k| k == "GIT_ASKPASS"));
        assert!(envs.iter().any(|k| k == ASKPASS_CRED_ENV));

        // The helper still answers git's prompts from the private file.
        assert_eq!(
            askpass_from_file("Username for 'https://git.example': ", &askpass.creds),
            "ada"
        );
        assert_eq!(
            askpass_from_file("Password for 'https://ada@git.example': ", &askpass.creds),
            "s3cret-token-108"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&askpass.dir), 0o700);
            assert_eq!(mode(&askpass.creds), 0o600);
        }
        let dir = askpass.dir.clone();
        drop(askpass);
        assert!(!dir.exists(), "credentials left behind");
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn system_git_command_without_auth_sets_no_askpass() {
        let cmd = git_command(Path::new("/tmp/repo"), &["merge", "--abort"], None);
        assert!(cmd
            .get_envs()
            .all(|(k, _)| k != "GIT_ASKPASS" && k != ASKPASS_CRED_ENV));
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn system_git_over_ssh_never_prompts() {
        let root = tmp();
        init(&root).unwrap();
        let env_of = |root: &Path| {
            let (cmd, _) =
                fallback_command(root, &["fetch", ORIGIN], &Credentials::default()).unwrap();
            cmd.get_envs()
                .find(|(k, _)| *k == "GIT_SSH_COMMAND")
                .and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
        };
        set_remote(&root, "https://git.example/novel.git").unwrap();
        assert_eq!(env_of(&root), None);
        set_remote(&root, "git@git.example:me/novel.git").unwrap();
        if std::env::var_os("GIT_SSH_COMMAND").is_none() {
            assert_eq!(env_of(&root).as_deref(), Some("ssh -o BatchMode=yes"));
            let repo = Repository::open(&root).unwrap();
            repo.config()
                .unwrap()
                .set_str("core.sshCommand", "ssh -i ~/.ssh/work")
                .unwrap();
            assert_eq!(
                env_of(&root).as_deref(),
                Some("ssh -i ~/.ssh/work -o BatchMode=yes")
            );
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn git_auth_debug_redacts_password() {
        let a = GitAuth {
            username: "ada".into(),
            password: "s3cret-token".into(),
        };
        let s = format!("{a:?}");
        assert!(s.contains("ada"));
        assert!(!s.contains("s3cret-token"));
    }

    #[test]
    fn an_address_that_reads_like_a_sign_in_error_is_not_one() {
        let scratch = std::env::temp_dir().join(format!("aa-git-401-auth-{}", std::process::id()));
        let _ = fs::remove_dir_all(&scratch);
        let repo = scratch.join("live");
        fs::create_dir_all(&repo).unwrap();
        init(&repo).unwrap();
        let url = format!("file://{}", scratch.join("authors-novel.git").display());
        set_remote(&repo, &url).unwrap();
        assert_eq!(fetch(&repo, None).unwrap_err().code(), "git");
        let _ = fs::remove_dir_all(&scratch);

        // A real refusal still asks, with or without the address in it.
        let https = "https://git.example/me/authors-novel.git";
        for msg in [
            "remote authentication required but no callback set".to_string(),
            format!("unexpected http status code: 401 for {https}"),
        ] {
            let err = map_network_err(Error::Io(std::io::Error::other(msg)), false, https);
            assert_eq!(err.code(), "need-auth");
        }
    }

    #[test]
    fn need_auth_code() {
        assert_eq!(Error::NeedAuth.code(), "need-auth");
        assert!(!Error::NeedAuth.to_string().contains("s3cret"));
    }

    #[test]
    fn secret_scan_refuses_ssh_keys() {
        assert!(is_secret_path("git-ssh-key"));
        assert!(is_secret_path("notes/id_ed25519"));
        assert!(is_secret_path("id_rsa"));
        assert!(!is_secret_path("id_rsa.pub"));
        assert!(!is_secret_path("id_card.nwd"));
        assert!(is_secret_path("ssh-known-hosts"));
    }

    #[test]
    fn secret_scan_refuses_git_https_json() {
        assert!(is_secret_path("git-https.json"));
        assert!(is_secret_path("github-token.json"));
        assert!(is_secret_path("s3-keys.json"));
        assert!(is_secret_path("drive-token.json"));
        assert!(is_secret_path("xai-api-key.json"));
        assert!(is_secret_path("bedrock-secret-access-key.json"));
    }

    #[test]
    fn android_has_no_system_git_spawn() {
        let src = include_str!("lib.rs");
        assert!(src.contains("no system git on Android"));
        assert!(src.contains("target_os = \"android\""));
        assert!(src.contains("Command::new(\"git\")"));
    }
}
