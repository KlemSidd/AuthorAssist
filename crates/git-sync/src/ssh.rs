//! SSH remotes for Sync (#335).
//!
//! Credentials: the ssh-agent first (desktop), then the key file the writer
//! imported in Settings. Host keys fail closed: a host must be in a
//! known-hosts file (desktop `~/.ssh/known_hosts`, or the app's own list in
//! app-data, which the writer adds to by confirming a fingerprint). Never
//! auto-accept.
//!
//! Key paths, passphrases, and known-hosts entries never enter the universe
//! tree, a remote, logs, argv, or a child's environment.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine as _;
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256};

/// SSH settings for one fetch or push.
#[derive(Clone, Default)]
pub struct SshConfig {
    /// Ask the running ssh-agent (or Pageant on Windows) first.
    pub use_agent: bool,
    /// Private key copied into app-data by Settings.
    pub key_file: Option<PathBuf>,
    /// Passphrase for `key_file`, from the keychain.
    pub passphrase: Option<String>,
    /// Read-only known-hosts files (desktop: `~/.ssh/known_hosts`).
    pub system_known_hosts: Vec<PathBuf>,
    /// The app's own known-hosts list in app-data. Trusting a host writes here.
    pub app_known_hosts: Option<PathBuf>,
}

impl std::fmt::Debug for SshConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshConfig")
            .field("use_agent", &self.use_agent)
            .field("key_file", &self.key_file.as_ref().map(|_| "[set]"))
            .field(
                "passphrase",
                &self.passphrase.as_ref().map(|_| "[redacted]"),
            )
            .field("system_known_hosts", &self.system_known_hosts.len())
            .field("app_known_hosts", &self.app_known_hosts.is_some())
            .finish()
    }
}

impl SshConfig {
    /// Agent plus the user's OpenSSH known-hosts files. No app list, no key.
    /// Android has neither an agent nor `~/.ssh`.
    pub fn platform_default() -> Self {
        Self {
            use_agent: !cfg!(target_os = "android"),
            key_file: None,
            passphrase: None,
            system_known_hosts: system_known_hosts(),
            app_known_hosts: None,
        }
    }
}

/// `~/.ssh/known_hosts` and the system-wide file, on desktop only.
pub fn system_known_hosts() -> Vec<PathBuf> {
    if cfg!(target_os = "android") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    if let Some(home) = home {
        out.push(PathBuf::from(home).join(".ssh").join("known_hosts"));
    }
    if cfg!(unix) {
        out.push(PathBuf::from("/etc/ssh/ssh_known_hosts"));
    }
    out
}

/// `ssh://`, `git+ssh://`, `ssh+git://`, or scp-like `user@host:path`.
pub fn is_ssh_remote(url: &str) -> bool {
    let u = url.trim();
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("ssh://")
        || lower.starts_with("git+ssh://")
        || lower.starts_with("ssh+git://")
    {
        return true;
    }
    scp_like(u).is_some()
}

/// `(user, host, path)` for `user@host:path` / `host:path`. Not a URL with a
/// scheme and not a Windows drive path (`C:\x`).
fn scp_like(u: &str) -> Option<(Option<&str>, &str, &str)> {
    if u.contains("://") {
        return None;
    }
    let colon = u.find(':')?;
    let slash = u.find('/').unwrap_or(usize::MAX);
    if colon > slash {
        return None;
    }
    let (left, path) = (u.get(..colon)?, u.get(colon + 1..)?);
    let (user, host) = match left.rsplit_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, left),
    };
    // A one-letter "host" is a Windows drive letter.
    if host.is_empty() || host.len() == 1 || path.is_empty() {
        return None;
    }
    Some((user, host, path))
}

/// Host and port of an SSH remote. Port is `None` for the default 22.
pub fn ssh_host_port(url: &str) -> Option<(String, Option<u16>)> {
    let u = url.trim();
    let lower = u.to_ascii_lowercase();
    for scheme in ["ssh://", "git+ssh://", "ssh+git://"] {
        if lower.starts_with(scheme) {
            let rest = u.get(scheme.len()..)?;
            let authority = rest.split('/').next().unwrap_or("");
            let hostport = authority.rsplit('@').next().unwrap_or("");
            if let Some(inner) = hostport.strip_prefix('[') {
                let (host, after) = inner.split_once(']')?;
                let port = after.strip_prefix(':').and_then(|p| p.parse().ok());
                return Some((host.to_string(), port.filter(|p| *p != 22)));
            }
            let (host, port) = match hostport.rsplit_once(':') {
                Some((h, p)) => (h, p.parse::<u16>().ok()),
                None => (hostport, None),
            };
            if host.is_empty() {
                return None;
            }
            return Some((host.to_string(), port.filter(|p| *p != 22)));
        }
    }
    scp_like(u).map(|(_, host, _)| (host.to_string(), None))
}

/// `SHA256:<base64>` like `ssh-keygen -l`.
pub fn fingerprint(key_blob: &[u8]) -> String {
    format!(
        "SHA256:{}",
        STANDARD_NO_PAD.encode(Sha256::digest(key_blob))
    )
}

/// The algorithm name inside an SSH public key blob (`ssh-ed25519`, ...).
pub fn blob_key_type(key_blob: &[u8]) -> Option<String> {
    let len = u32::from_be_bytes(key_blob.get(..4)?.try_into().ok()?) as usize;
    let name = key_blob.get(4..4 + len)?;
    std::str::from_utf8(name).ok().map(str::to_string)
}

/// A host key a server presented.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenHostKey {
    pub host: String,
    pub port: Option<u16>,
    pub key_type: String,
    pub fingerprint: String,
    /// Base64 of the public key blob (public data).
    pub key_base64: String,
}

impl SeenHostKey {
    pub fn new(host: &str, port: Option<u16>, key_blob: &[u8]) -> Self {
        Self {
            host: host.to_string(),
            port,
            key_type: blob_key_type(key_blob).unwrap_or_else(|| "unknown".into()),
            fingerprint: fingerprint(key_blob),
            key_base64: STANDARD.encode(key_blob),
        }
    }

    /// The `host` or `[host]:port` name known-hosts files use.
    pub fn host_pattern(&self) -> String {
        host_name(&self.host, self.port)
    }

    /// Host and port for messages: `git.example.com` or `git.example.com:2222`.
    pub fn display_host(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.host.clone(),
        }
    }
}

fn host_name(host: &str, port: Option<u16>) -> String {
    match port {
        Some(port) => format!("[{host}]:{port}"),
        None => host.to_string(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyDecision {
    /// A known-hosts line lists this exact key for this host.
    Trusted,
    /// No line for this host and key type. The writer may confirm it.
    Unknown,
    /// The host is listed with a different key of the same type, or this key
    /// is `@revoked`. Never offered for trust.
    Changed,
}

/// Decide whether `seen` is trusted by any of `files`. A missing file counts
/// as empty. A changed key in any file wins over a match in another.
pub fn decide(seen: &SeenHostKey, files: &[PathBuf]) -> HostKeyDecision {
    let name = seen.host_pattern();
    let mut trusted = false;
    for path in files {
        let Ok(body) = fs::read_to_string(path) else {
            continue;
        };
        match decide_text(&name, &seen.key_type, &seen.key_base64, &body) {
            HostKeyDecision::Changed => return HostKeyDecision::Changed,
            HostKeyDecision::Trusted => trusted = true,
            HostKeyDecision::Unknown => {}
        }
    }
    if trusted {
        HostKeyDecision::Trusted
    } else {
        HostKeyDecision::Unknown
    }
}

fn decide_text(name: &str, key_type: &str, key_b64: &str, body: &str) -> HostKeyDecision {
    let mut trusted = false;
    let mut changed = false;
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split_whitespace();
        let Some(mut first) = fields.next() else {
            continue;
        };
        let mut marker = None;
        if first.starts_with('@') {
            marker = Some(first);
            let Some(next) = fields.next() else {
                continue;
            };
            first = next;
        }
        let (Some(kt), Some(kb)) = (fields.next(), fields.next()) else {
            continue;
        };
        if !hosts_match(first, name) {
            continue;
        }
        match marker {
            // A CA line signs host certificates; plain keys are not covered.
            Some("@cert-authority") => continue,
            Some("@revoked") => {
                if kb == key_b64 {
                    return HostKeyDecision::Changed;
                }
                continue;
            }
            Some(_) => continue,
            None => {}
        }
        if kb == key_b64 {
            trusted = true;
        } else if kt == key_type {
            changed = true;
        }
    }
    if changed {
        HostKeyDecision::Changed
    } else if trusted {
        HostKeyDecision::Trusted
    } else {
        HostKeyDecision::Unknown
    }
}

/// OpenSSH host-field matching: comma list, `*` / `?` globs, `!` negation,
/// and hashed `|1|salt|hash` entries.
fn hosts_match(field: &str, name: &str) -> bool {
    if let Some(rest) = field.strip_prefix("|1|") {
        return hashed_match(rest, name);
    }
    let mut hit = false;
    for pattern in field.split(',') {
        if let Some(neg) = pattern.strip_prefix('!') {
            if glob(&neg.to_ascii_lowercase(), &name.to_ascii_lowercase()) {
                return false;
            }
        } else if glob(&pattern.to_ascii_lowercase(), &name.to_ascii_lowercase()) {
            hit = true;
        }
    }
    hit
}

fn hashed_match(rest: &str, name: &str) -> bool {
    let Some((salt, hash)) = rest.split_once('|') else {
        return false;
    };
    let (Ok(salt), Ok(hash)) = (STANDARD.decode(salt), STANDARD.decode(hash)) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha1>::new_from_slice(&salt) else {
        return false;
    };
    mac.update(name.as_bytes());
    mac.verify_slice(&hash).is_ok()
}

fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ti < t.len() {
        match p.get(pi) {
            Some('?') => {
                pi += 1;
                ti += 1;
            }
            Some('*') => {
                star = Some(pi);
                mark = ti;
                pi += 1;
            }
            Some(c) if Some(c) == t.get(ti) => {
                pi += 1;
                ti += 1;
            }
            _ => match star {
                Some(s) => {
                    pi = s + 1;
                    mark += 1;
                    ti = mark;
                }
                None => return false,
            },
        }
    }
    while p.get(pi) == Some(&'*') {
        pi += 1;
    }
    pi == p.len()
}

/// Append `seen` to the app's known-hosts file. Created 0600. Refuses when the
/// file already lists a different key of that type for the host.
pub fn trust(app_known_hosts: &Path, seen: &SeenHostKey) -> std::io::Result<()> {
    let body = fs::read_to_string(app_known_hosts).unwrap_or_default();
    match decide_text(
        &seen.host_pattern(),
        &seen.key_type,
        &seen.key_base64,
        &body,
    ) {
        HostKeyDecision::Trusted => return Ok(()),
        HostKeyDecision::Changed => {
            return Err(std::io::Error::other(format!(
                "{} is already trusted with a different key; forget it first",
                seen.display_host()
            )))
        }
        HostKeyDecision::Unknown => {}
    }
    let mut next = body;
    if !next.is_empty() && !next.ends_with('\n') {
        next.push('\n');
    }
    next.push_str(&format!(
        "{} {} {}\n",
        seen.host_pattern(),
        seen.key_type,
        seen.key_base64
    ));
    write_private_replace(app_known_hosts, next.as_bytes())
}

/// One trusted entry in the app's own list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedHost {
    pub host: String,
    pub key_type: String,
    pub fingerprint: String,
}

/// Entries in the app's known-hosts file, for Settings.
pub fn trusted_hosts(app_known_hosts: &Path) -> Vec<TrustedHost> {
    let body = fs::read_to_string(app_known_hosts).unwrap_or_default();
    body.lines()
        .filter_map(|line| {
            let mut f = line.split_whitespace();
            let (host, kt, kb) = (f.next()?, f.next()?, f.next()?);
            if host.starts_with('#') || host.starts_with('@') {
                return None;
            }
            let blob = STANDARD.decode(kb).ok()?;
            Some(TrustedHost {
                host: host.to_string(),
                key_type: kt.to_string(),
                fingerprint: fingerprint(&blob),
            })
        })
        .collect()
}

/// Drop every entry for `host` (as listed: `host` or `[host]:port`).
pub fn forget(app_known_hosts: &Path, host: &str) -> std::io::Result<()> {
    let body = fs::read_to_string(app_known_hosts).unwrap_or_default();
    let kept: String = body
        .lines()
        .filter(|line| line.split_whitespace().next() != Some(host))
        .map(|line| format!("{line}\n"))
        .collect();
    write_private_replace(app_known_hosts, kept.as_bytes())
}

fn write_private_replace(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)
}

/// One step in the SSH credential plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshStep {
    Agent,
    KeyFile,
}

/// The credential to offer on the `attempt`-th SSH_KEY request (0-based).
/// libgit2 asks again after each rejected credential.
pub fn ssh_step(cfg: &SshConfig, attempt: usize) -> Option<SshStep> {
    let mut plan = Vec::with_capacity(2);
    if cfg.use_agent {
        plan.push(SshStep::Agent);
    }
    if cfg.key_file.as_ref().is_some_and(|p| p.is_file()) {
        plan.push(SshStep::KeyFile);
    }
    plan.get(attempt).cloned()
}

/// Copy a private key into app-data (0600), after a light format check.
/// Returns the stored path. The key's text is never logged.
pub fn import_key(dest: &Path, key_text: &str) -> std::io::Result<PathBuf> {
    let text = key_text.trim();
    let looks = text.starts_with("-----BEGIN ") && text.contains("PRIVATE KEY-----");
    if !looks {
        return Err(std::io::Error::other(
            "that is not a private key file (expected -----BEGIN ... PRIVATE KEY-----)",
        ));
    }
    if text.contains("PUBLIC KEY") {
        return Err(std::io::Error::other(
            "pick the private key, not the .pub file",
        ));
    }
    let mut body = text.to_string();
    body.push('\n');
    write_private_replace(dest, body.as_bytes())?;
    Ok(dest.to_path_buf())
}

static LAST_UNKNOWN: Mutex<Option<SeenHostKey>> = Mutex::new(None);

/// The last unknown host key a fetch or push refused, for the trust prompt.
pub fn pending_host_key() -> Option<SeenHostKey> {
    LAST_UNKNOWN.lock().ok().and_then(|g| g.clone())
}

pub(crate) fn set_pending_host_key(seen: Option<SeenHostKey>) {
    if let Ok(mut g) = LAST_UNKNOWN.lock() {
        *g = seen;
    }
}

/// Trust the pending host key, but only if `fingerprint` is the one the
/// writer saw. Clears it afterwards.
pub fn trust_pending(app_known_hosts: &Path, fingerprint: &str) -> std::io::Result<SeenHostKey> {
    let Some(seen) = pending_host_key() else {
        return Err(std::io::Error::other(
            "no host key is waiting for confirmation",
        ));
    };
    if seen.fingerprint != fingerprint.trim() {
        return Err(std::io::Error::other(
            "fingerprint does not match the key the server presented",
        ));
    }
    trust(app_known_hosts, &seen)?;
    set_pending_host_key(None);
    Ok(seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-ssh-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    /// A syntactically valid ssh-ed25519 blob with `fill` as the key bytes.
    fn blob(fill: u8) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&11u32.to_be_bytes());
        out.extend_from_slice(b"ssh-ed25519");
        out.extend_from_slice(&32u32.to_be_bytes());
        out.extend_from_slice(&[fill; 32]);
        out
    }

    #[test]
    fn ssh_urls() {
        assert!(is_ssh_remote("ssh://git@example.com/novel.git"));
        assert!(is_ssh_remote("git@example.com:me/novel.git"));
        assert!(is_ssh_remote("backup.lan:novel.git"));
        assert!(!is_ssh_remote("https://example.com/novel.git"));
        assert!(!is_ssh_remote("C:\\novels\\ember"));
        assert!(!is_ssh_remote("/srv/git/novel.git"));
        assert!(!is_ssh_remote("./a:b"));
        assert_eq!(
            ssh_host_port("ssh://git@example.com:2222/n.git"),
            Some(("example.com".into(), Some(2222)))
        );
        assert_eq!(
            ssh_host_port("ssh://example.com:22/n.git"),
            Some(("example.com".into(), None))
        );
        assert_eq!(
            ssh_host_port("ssh://[::1]:2200/n.git"),
            Some(("::1".into(), Some(2200)))
        );
        assert_eq!(
            ssh_host_port("me@backup.lan:novel.git"),
            Some(("backup.lan".into(), None))
        );
    }

    #[test]
    fn fingerprint_and_type() {
        let b = blob(7);
        assert_eq!(blob_key_type(&b).as_deref(), Some("ssh-ed25519"));
        let fp = fingerprint(&b);
        assert!(fp.starts_with("SHA256:"));
        assert!(!fp.ends_with('='));
    }

    #[test]
    fn host_key_decisions() {
        let seen = SeenHostKey::new("git.example.com", None, &blob(1));
        let other = STANDARD.encode(blob(2));
        let file = tmp("known_hosts");

        // Missing file: unknown.
        assert_eq!(
            decide(&seen, std::slice::from_ref(&file)),
            HostKeyDecision::Unknown
        );

        fs::write(
            &file,
            format!("git.example.com ssh-ed25519 {}\n", seen.key_base64),
        )
        .unwrap();
        assert_eq!(
            decide(&seen, std::slice::from_ref(&file)),
            HostKeyDecision::Trusted
        );

        // Same type, different key: changed, never trusted.
        fs::write(&file, format!("git.example.com ssh-ed25519 {other}\n")).unwrap();
        assert_eq!(
            decide(&seen, std::slice::from_ref(&file)),
            HostKeyDecision::Changed
        );

        // Other host only: unknown.
        fs::write(
            &file,
            format!("other.example.com ssh-ed25519 {}\n", seen.key_base64),
        )
        .unwrap();
        assert_eq!(
            decide(&seen, std::slice::from_ref(&file)),
            HostKeyDecision::Unknown
        );

        // Port must match the [host]:port form.
        let on_port = SeenHostKey::new("git.example.com", Some(2222), &blob(1));
        fs::write(
            &file,
            format!("git.example.com ssh-ed25519 {}\n", seen.key_base64),
        )
        .unwrap();
        assert_eq!(
            decide(&on_port, std::slice::from_ref(&file)),
            HostKeyDecision::Unknown
        );
        fs::write(
            &file,
            format!("[git.example.com]:2222 ssh-ed25519 {}\n", seen.key_base64),
        )
        .unwrap();
        assert_eq!(
            decide(&on_port, std::slice::from_ref(&file)),
            HostKeyDecision::Trusted
        );

        // Revoked key: refused even with a matching line.
        fs::write(
            &file,
            format!(
                "git.example.com ssh-ed25519 {k}\n@revoked * ssh-ed25519 {k}\n",
                k = seen.key_base64
            ),
        )
        .unwrap();
        assert_eq!(
            decide(&seen, std::slice::from_ref(&file)),
            HostKeyDecision::Changed
        );

        // A changed key in one file beats a match in another.
        let second = tmp("app_known_hosts");
        fs::write(&file, format!("git.example.com ssh-ed25519 {other}\n")).unwrap();
        fs::write(
            &second,
            format!("git.example.com ssh-ed25519 {}\n", seen.key_base64),
        )
        .unwrap();
        assert_eq!(decide(&seen, &[second, file]), HostKeyDecision::Changed);
    }

    #[test]
    fn hashed_and_glob_hosts() {
        let salt = [9u8; 20];
        let mut mac = Hmac::<Sha1>::new_from_slice(&salt).unwrap();
        mac.update(b"git.example.com");
        let hash = mac.finalize().into_bytes();
        let field = format!("|1|{}|{}", STANDARD.encode(salt), STANDARD.encode(hash));
        assert!(hosts_match(&field, "git.example.com"));
        assert!(!hosts_match(&field, "evil.example.com"));
        assert!(hosts_match("*.example.com", "git.example.com"));
        assert!(hosts_match("a.lan,git.example.com", "GIT.example.com"));
        assert!(!hosts_match(
            "*.example.com,!git.example.com",
            "git.example.com"
        ));
        assert!(hosts_match("git?.lan", "git1.lan"));
        assert!(!hosts_match("git?.lan", "git.lan"));
    }

    #[test]
    fn trust_writes_0600_and_refuses_a_changed_key() {
        let file = tmp("app_known_hosts");
        let seen = SeenHostKey::new("backup.lan", Some(2200), &blob(3));
        trust(&file, &seen).unwrap();
        trust(&file, &seen).unwrap();
        let body = fs::read_to_string(&file).unwrap();
        assert_eq!(body.lines().count(), 1, "{body}");
        assert!(body.starts_with("[backup.lan]:2200 ssh-ed25519 "));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let changed = SeenHostKey::new("backup.lan", Some(2200), &blob(4));
        assert!(trust(&file, &changed).is_err());
        let listed = trusted_hosts(&file);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].fingerprint, seen.fingerprint);
        forget(&file, "[backup.lan]:2200").unwrap();
        assert!(trusted_hosts(&file).is_empty());
    }

    #[test]
    fn trust_pending_needs_the_seen_fingerprint() {
        let file = tmp("app_known_hosts");
        let seen = SeenHostKey::new("pending.lan", None, &blob(5));
        set_pending_host_key(Some(seen.clone()));
        assert!(trust_pending(&file, "SHA256:not-it").is_err());
        assert_eq!(pending_host_key(), Some(seen.clone()));
        let got = trust_pending(&file, &seen.fingerprint).unwrap();
        assert_eq!(got, seen);
        assert_eq!(pending_host_key(), None);
        assert_eq!(decide(&seen, &[file]), HostKeyDecision::Trusted);
    }

    #[test]
    fn credential_plan_is_agent_then_key_file() {
        let key = tmp("id_ed25519");
        fs::write(&key, "k").unwrap();
        let both = SshConfig {
            use_agent: true,
            key_file: Some(key.clone()),
            ..SshConfig::default()
        };
        assert_eq!(ssh_step(&both, 0), Some(SshStep::Agent));
        assert_eq!(ssh_step(&both, 1), Some(SshStep::KeyFile));
        assert_eq!(ssh_step(&both, 2), None);

        let key_only = SshConfig {
            use_agent: false,
            key_file: Some(key),
            ..SshConfig::default()
        };
        assert_eq!(ssh_step(&key_only, 0), Some(SshStep::KeyFile));

        let missing = SshConfig {
            use_agent: false,
            key_file: Some(tmp("gone")),
            ..SshConfig::default()
        };
        assert_eq!(ssh_step(&missing, 0), None);
    }

    #[test]
    fn import_key_checks_format_and_mode() {
        let dest = tmp("ssh-key");
        assert!(import_key(&dest, "ssh-ed25519 AAAA me@host").is_err());
        assert!(import_key(
            &dest,
            "-----BEGIN PUBLIC KEY-----\nx\n-----END PUBLIC KEY-----"
        )
        .is_err());
        let key =
            "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaA==\n-----END OPENSSH PRIVATE KEY-----";
        import_key(&dest, key).unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap().trim(), key);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&dest).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn debug_hides_key_and_passphrase() {
        let cfg = SshConfig {
            use_agent: true,
            key_file: Some(PathBuf::from("/secret/path/id_ed25519")),
            passphrase: Some("hunter2".into()),
            ..SshConfig::default()
        };
        let s = format!("{cfg:?}");
        assert!(!s.contains("hunter2"));
        assert!(!s.contains("/secret/path"));
    }
}
