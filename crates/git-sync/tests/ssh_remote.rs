//! Sync over an `ssh://` remote against a throwaway local sshd (#335).
//!
//! Skipped (with a note) when `sshd`, `ssh-keygen`, or `git` is missing, or
//! when sshd cannot start as this user. The sshd child is ours: it is stopped
//! with `Child::kill` on its own pid, never a process group.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use git_sync::{Credentials, Error, SshConfig};

struct Sshd {
    child: Child,
}

impl Drop for Sshd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn tmp() -> PathBuf {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-sshd-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn find_sshd() -> Option<PathBuf> {
    [
        "/usr/sbin/sshd",
        "/usr/local/sbin/sshd",
        "/opt/homebrew/sbin/sshd",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}

fn have(bin: &str) -> bool {
    Command::new(bin)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn keygen(path: &Path) {
    let ok = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "aa-test", "-f"])
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ssh-keygen failed");
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn start_sshd(dir: &Path) -> Option<(Sshd, u16)> {
    let sshd = find_sshd()?;
    let host_key = dir.join("host_ed25519");
    keygen(&host_key);
    let port = free_port();
    let config = dir.join("sshd_config");
    fs::write(
        &config,
        format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {host}\nAuthorizedKeysFile {auth}\n\
             PasswordAuthentication no\nKbdInteractiveAuthentication no\nPubkeyAuthentication yes\n\
             StrictModes no\nUsePAM no\nPermitRootLogin prohibit-password\nPidFile {pid}\n\
             LogLevel ERROR\n",
            host = host_key.display(),
            auth = dir.join("authorized_keys").display(),
            pid = dir.join("sshd.pid").display(),
        ),
    )
    .unwrap();
    let child = Command::new(&sshd)
        .args(["-D", "-e", "-f"])
        .arg(&config)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let mut guard = Sshd { child };
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Some((guard, port));
        }
        if let Ok(Some(_)) = guard.child.try_wait() {
            let mut err = String::new();
            if let Some(mut s) = guard.child.stderr.take() {
                use std::io::Read;
                let _ = s.read_to_string(&mut err);
            }
            eprintln!("skip: sshd exited: {}", err.trim());
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("skip: sshd did not listen on {port}");
    None
}

fn user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_else(|_| "root".into())
}

#[test]
fn ssh_remote_push_fetch_with_fail_closed_host_keys() {
    if !have("git") || !have("ssh-keygen") || find_sshd().is_none() {
        eprintln!("skip: sshd, ssh-keygen, or git is missing");
        return;
    }
    let dir = tmp();
    let user_key = dir.join("id_ed25519");
    keygen(&user_key);
    fs::copy(dir.join("id_ed25519.pub"), dir.join("authorized_keys")).unwrap();
    let Some((_sshd, port)) = start_sshd(&dir) else {
        return;
    };

    let bare = dir.join("remote.git");
    assert!(Command::new("git")
        .args(["init", "-q", "--bare", "-b", "main"])
        .arg(&bare)
        .status()
        .unwrap()
        .success());
    let url = format!("ssh://{}@127.0.0.1:{port}{}", user(), bare.display());
    assert!(git_sync::is_ssh_remote(&url));

    let work = dir.join("work");
    git_sync::init(&work).unwrap();
    git_sync::set_identity(&work, "Ada", "ada@example.com").unwrap();
    fs::write(work.join("universe.json"), "{\"books\":[]}\n").unwrap();
    git_sync::snapshot(&work, "2026-12-01T00:00:00Z").unwrap();
    git_sync::set_remote(&work, &url).unwrap();

    let app_hosts = dir.join("app").join("ssh-known-hosts");
    let creds = Credentials {
        https: None,
        ssh: SshConfig {
            use_agent: false,
            key_file: Some(user_key.clone()),
            passphrase: None,
            system_known_hosts: Vec::new(),
            app_known_hosts: Some(app_hosts.clone()),
        },
    };

    // Unknown host: refused, with the host and fingerprint, before any key is sent.
    let err = git_sync::push_with(&work, &creds).unwrap_err();
    let Error::HostKeyUnknown {
        host, fingerprint, ..
    } = &err
    else {
        panic!("expected an unknown host key, got {err:?}");
    };
    assert_eq!(host, &format!("127.0.0.1:{port}"));
    assert!(fingerprint.starts_with("SHA256:"));
    assert_eq!(err.code(), "ssh-host-unknown");
    let pending = git_sync::ssh::pending_host_key().unwrap();
    assert_eq!(&pending.fingerprint, fingerprint);

    // The writer confirms the fingerprint; then Sync works with the key file.
    git_sync::ssh::trust_pending(&app_hosts, fingerprint).unwrap();
    git_sync::push_with(&work, &creds).unwrap();

    let other = dir.join("other");
    git_sync::init(&other).unwrap();
    git_sync::set_identity(&other, "Ada", "ada@example.com").unwrap();
    git_sync::set_remote(&other, &url).unwrap();
    git_sync::fetch_with(&other, &creds).unwrap();
    assert_eq!(
        git_sync::remote_file(&other, "universe.json")
            .unwrap()
            .as_deref(),
        Some("{\"books\":[]}\n")
    );

    // A changed host key stops Sync and is never offered for trust.
    let forged = dir.join("forged");
    keygen(&forged);
    let forged_pub = fs::read_to_string(forged.with_extension("pub")).unwrap();
    let blob = forged_pub.split_whitespace().nth(1).unwrap();
    fs::write(
        &app_hosts,
        format!("[127.0.0.1]:{port} ssh-ed25519 {blob}\n"),
    )
    .unwrap();
    git_sync::ssh::forget(&app_hosts, "nothing").unwrap();
    let err = git_sync::fetch_with(&other, &creds).unwrap_err();
    assert_eq!(err.code(), "ssh-host-changed", "{err}");

    // No key the server accepts: a clear SSH error, not an HTTPS one.
    git_sync::ssh::forget(&app_hosts, &format!("[127.0.0.1]:{port}")).unwrap();
    fs::write(
        &app_hosts,
        format!(
            "[127.0.0.1]:{port} {} {}\n",
            pending.key_type, pending.key_base64
        ),
    )
    .unwrap();
    let stranger = dir.join("stranger");
    keygen(&stranger);
    let no_key = Credentials {
        https: None,
        ssh: SshConfig {
            key_file: Some(stranger),
            ..creds.ssh.clone()
        },
    };
    let err = git_sync::fetch_with(&other, &no_key).unwrap_err();
    assert!(
        matches!(err, Error::NeedSshKey | Error::Git(_)),
        "unexpected {err:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}
