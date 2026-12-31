//! SSH Sync settings (#335): the imported private key, its passphrase, and
//! the app's own known-hosts list.
//!
//! The key file is copied into app-data (0600). The passphrase goes in the
//! OS keychain / Android Keystore through `aa-secrets`. Known hosts the writer
//! trusted live in app-data `ssh-known-hosts`. None of it ever enters the
//! universe replica, a remote, logs, argv, or a child's environment. The
//! webview sees only flags, host names, key types, and fingerprints.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

const KEY_FILE: &str = "git-ssh-key";
const KNOWN_HOSTS: &str = "ssh-known-hosts";
const PASS_SLOT: &str = "git-ssh-passphrase";
const PASS_FILE: &str = "git-ssh-passphrase.json";
/// A private key is a few KB. Refuse anything that is clearly not one.
const MAX_KEY_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedHostView {
    pub host: String,
    pub key_type: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSshStatus {
    pub has_key: bool,
    pub has_passphrase: bool,
    /// Desktop asks the running ssh-agent first. Android has no agent.
    pub uses_agent: bool,
    /// Desktop also trusts hosts in `~/.ssh/known_hosts`.
    pub reads_system_known_hosts: bool,
    pub trusted_hosts: Vec<TrustedHostView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingHostView {
    pub host: String,
    pub key_type: String,
    pub fingerprint: String,
}

fn key_path(dir: &Path) -> PathBuf {
    dir.join(KEY_FILE)
}

fn known_hosts_path(dir: &Path) -> PathBuf {
    dir.join(KNOWN_HOSTS)
}

fn pass_path(dir: &Path) -> PathBuf {
    dir.join(PASS_FILE)
}

fn load_passphrase(dir: &Path) -> Option<String> {
    aa_secrets::load(PASS_SLOT, &pass_path(dir))
        .ok()
        .flatten()
        .filter(|p| !p.is_empty())
}

/// SSH settings for a fetch or push: platform agent and known hosts, plus the
/// imported key and the app's trusted hosts.
pub fn config(dir: &Path) -> git_sync::SshConfig {
    let mut cfg = git_sync::SshConfig::platform_default();
    let key = key_path(dir);
    if key.is_file() {
        cfg.key_file = Some(key);
        cfg.passphrase = load_passphrase(dir);
    }
    cfg.app_known_hosts = Some(known_hosts_path(dir));
    cfg
}

pub fn status(dir: &Path) -> GitSshStatus {
    let platform = git_sync::SshConfig::platform_default();
    GitSshStatus {
        has_key: key_path(dir).is_file(),
        has_passphrase: load_passphrase(dir).is_some(),
        uses_agent: platform.use_agent,
        reads_system_known_hosts: !platform.system_known_hosts.is_empty(),
        trusted_hosts: git_sync::ssh::trusted_hosts(&known_hosts_path(dir))
            .into_iter()
            .map(|h| TrustedHostView {
                host: h.host,
                key_type: h.key_type,
                fingerprint: h.fingerprint,
            })
            .collect(),
    }
}

/// Import a private key from a picked file (`source`) or pasted text, and
/// save or clear its passphrase. An empty passphrase clears it.
pub fn set_key(
    dir: &Path,
    source: Option<&str>,
    text: Option<&str>,
    passphrase: Option<&str>,
) -> Result<GitSshStatus, String> {
    let body = match (source.map(str::trim).filter(|s| !s.is_empty()), text) {
        (Some(path), _) => read_key_file(Path::new(path))?,
        (None, Some(text)) if !text.trim().is_empty() => text.to_string(),
        _ => String::new(),
    };
    if !body.is_empty() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        git_sync::ssh::import_key(&key_path(dir), &body).map_err(|e| e.to_string())?;
    } else if !key_path(dir).is_file() {
        return Err("choose a private key file or paste the key".into());
    }
    if let Some(pass) = passphrase {
        let pass = pass.trim_end_matches(['\r', '\n']);
        if pass.is_empty() {
            aa_secrets::clear(PASS_SLOT, &pass_path(dir)).map_err(|e| e.to_string())?;
        } else {
            aa_secrets::save(PASS_SLOT, pass, &pass_path(dir)).map_err(|e| e.to_string())?;
        }
    }
    Ok(status(dir))
}

fn read_key_file(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|_| {
        "could not read that file. On Android, paste the key text instead".to_string()
    })?;
    if meta.len() > MAX_KEY_BYTES {
        return Err("that file is too large to be a private key".into());
    }
    fs::read_to_string(path).map_err(|_| "that file is not a text private key".to_string())
}

/// Remove the imported key and its passphrase. Trusted hosts stay.
pub fn clear(dir: &Path) -> Result<GitSshStatus, String> {
    match fs::remove_file(key_path(dir)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    aa_secrets::clear(PASS_SLOT, &pass_path(dir)).map_err(|e| e.to_string())?;
    Ok(status(dir))
}

/// The host key the last Sync refused as unknown, if any.
pub fn pending() -> Option<PendingHostView> {
    git_sync::ssh::pending_host_key().map(|seen| PendingHostView {
        host: seen.display_host(),
        key_type: seen.key_type,
        fingerprint: seen.fingerprint,
    })
}

/// Trust the pending host key. `fingerprint` must be the one the writer saw;
/// the key itself never comes from the webview.
pub fn trust(dir: &Path, fingerprint: &str) -> Result<GitSshStatus, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    git_sync::ssh::trust_pending(&known_hosts_path(dir), fingerprint).map_err(|e| e.to_string())?;
    Ok(status(dir))
}

pub fn forget(dir: &Path, host: &str) -> Result<GitSshStatus, String> {
    git_sync::ssh::forget(&known_hosts_path(dir), host.trim()).map_err(|e| e.to_string())?;
    Ok(status(dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    const KEY: &str =
        "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaA==\n-----END OPENSSH PRIVATE KEY-----\n";

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-git-ssh-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn import_from_file_or_text_then_clear() {
        let dir = tmp();
        let src = dir.join("picked_key");
        fs::write(&src, KEY).unwrap();
        let st = set_key(&dir, src.to_str(), None, None).unwrap();
        assert!(st.has_key);
        let cfg = config(&dir);
        assert_eq!(cfg.key_file.as_deref(), Some(key_path(&dir).as_path()));
        assert_eq!(cfg.app_known_hosts, Some(known_hosts_path(&dir)));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(key_path(&dir)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let st = clear(&dir).unwrap();
        assert!(!st.has_key);
        assert!(config(&dir).key_file.is_none());

        let st = set_key(&dir, None, Some(KEY), None).unwrap();
        assert!(st.has_key);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_public_keys_and_nothing() {
        let dir = tmp();
        assert!(set_key(&dir, None, Some("ssh-ed25519 AAAA me@host"), None).is_err());
        assert!(set_key(&dir, None, None, None).is_err());
        assert!(set_key(&dir, Some("/no/such/key"), None, None).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn status_never_carries_key_material() {
        let dir = tmp();
        set_key(&dir, None, Some(KEY), None).unwrap();
        let json = serde_json::to_string(&status(&dir)).unwrap();
        assert!(!json.contains("b3BlbnNzaA"));
        assert!(!json.contains(KEY_FILE));
        let _ = fs::remove_dir_all(&dir);
    }
}
