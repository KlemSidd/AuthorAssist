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

//! The bridge is a process: these tests spawn `authorassist-mcp`.
#![cfg(unix)]

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The bridge built with these tests uses the same profile, so the same folder
/// as the app built with it (`aa_secrets::APP_ID`).
const APP_ID: &str = if cfg!(debug_assertions) {
    "io.authorassist.desktop.dev"
} else {
    "io.authorassist.desktop"
};
const TOKEN: &str = "aamcp_abababababababababababababababababababababababababababababababab";
const INIT: &str = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n";
const RESPONSE: &str =
    "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":\"2025-11-25\"}}\n";

struct Temp {
    path: PathBuf,
}

impl Temp {
    fn new(label: &str) -> Self {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("aa-mcp-bridge-{label}-{}-{n}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct RestoreMode {
    path: PathBuf,
}

impl Drop for RestoreMode {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o700));
    }
}

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_authorassist-mcp"))
}

fn is_root() -> bool {
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .is_some_and(|text| text.trim() == "0")
}

fn wait_child(child: &mut std::process::Child) -> std::process::ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if start.elapsed() > Duration::from_secs(5) {
            let _ = child.kill();
            panic!("bridge hung");
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn read_output(pipe: &mut Option<impl Read>) -> String {
    let mut buf = String::new();
    if let Some(pipe) = pipe.as_mut() {
        let _ = pipe.read_to_string(&mut buf);
    }
    buf
}

struct Fake {
    _temp: Temp,
    sock: PathBuf,
    got: mpsc::Receiver<Vec<u8>>,
}

impl Fake {
    fn bind() -> Self {
        let temp = Temp::new("sock");
        let sock = temp.path().join("mcp.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let (tx, got) = mpsc::channel();
        thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let mut buf = Vec::new();
            let mut chunk = [0u8; 1024];
            let mut replied = false;
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        let needle = b"\"initialize\"";
                        if !replied
                            && buf.contains(&b'\n')
                            && buf.windows(needle.len()).any(|window| window == needle)
                        {
                            let _ = stream.write_all(RESPONSE.as_bytes());
                            let _ = stream.flush();
                            replied = true;
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = tx.send(buf);
        });
        Self {
            _temp: temp,
            sock,
            got,
        }
    }
}

fn write_endpoint(config_root: &Path, endpoint: &Path) {
    let dir = config_root.join(APP_ID);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("mcp-endpoint.txt"),
        format!("{}\n", endpoint.display()),
    )
    .unwrap();
}

fn spawn(config_root: &Path, home: &Path, token: Option<&str>) -> std::process::Child {
    let mut cmd = bin();
    cmd.env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", config_root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(token) = token {
        cmd.env("AUTHORASSIST_MCP_TOKEN", token);
    }
    cmd.spawn().unwrap()
}

#[test]
fn initialize_round_trips_and_ignores_app_data() {
    let fake = Fake::bind();
    let config = Temp::new("config");
    let home = Temp::new("home");
    write_endpoint(config.path(), &fake.sock);

    let data = home.path().join(".local/share").join(APP_ID);
    fs::create_dir_all(&data).unwrap();
    let decoy_sock = home.path().join("decoy.sock");
    let _decoy = UnixListener::bind(&decoy_sock).unwrap();
    fs::write(
        data.join("mcp-endpoint.txt"),
        format!("{}\n", decoy_sock.display()),
    )
    .unwrap();
    let home_config = home.path().join(".config").join(APP_ID);
    fs::create_dir_all(&home_config).unwrap();
    fs::write(
        home_config.join("mcp-endpoint.txt"),
        format!("{}\n", decoy_sock.display()),
    )
    .unwrap();

    let _restore = if is_root() {
        None
    } else {
        fs::set_permissions(home.path(), fs::Permissions::from_mode(0o000)).unwrap();
        Some(RestoreMode {
            path: home.path().to_path_buf(),
        })
    };

    let mut child = spawn(config.path(), home.path(), Some(TOKEN));
    child
        .stdin
        .take()
        .unwrap()
        .write_all(INIT.as_bytes())
        .unwrap();
    let status = wait_child(&mut child);
    let stdout = read_output(&mut child.stdout);
    let stderr = read_output(&mut child.stderr);
    assert!(status.success(), "stderr={stderr}");
    assert_eq!(stdout, RESPONSE);
    let got = fake.got.recv_timeout(Duration::from_secs(2)).unwrap();
    let text = String::from_utf8(got).unwrap();
    assert!(text.starts_with(&format!("{TOKEN}\n")), "{text}");
    assert!(text.contains("\"method\":\"initialize\""));
    assert!(!text.contains(&decoy_sock.display().to_string()));
}

#[test]
fn missing_or_invalid_token_sends_nothing() {
    for token in [None, Some(""), Some("nope"), Some("aamcp_ZZ")] {
        let listener_dir = Temp::new("refuse");
        let sock = listener_dir.path().join("mcp.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        listener.set_nonblocking(true).unwrap();
        let config = Temp::new("config");
        let home = Temp::new("home");
        write_endpoint(config.path(), &sock);
        let mut child = spawn(config.path(), home.path(), token);
        let status = wait_child(&mut child);
        let stdout = read_output(&mut child.stdout);
        let stderr = read_output(&mut child.stderr);
        assert!(!status.success(), "token={token:?}");
        assert!(stdout.is_empty(), "{stdout}");
        assert!(stderr.contains("AUTHORASSIST_MCP_TOKEN is missing or not valid"));
        assert!(!stderr.contains("aamcp_"));
        match listener.accept() {
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
            other => panic!("bridge sent data: {other:?}"),
        }
    }
}

#[test]
fn app_not_running_has_the_message_and_sends_nothing() {
    let listener_dir = Temp::new("down");
    let sock = listener_dir.path().join("mcp.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    listener.set_nonblocking(true).unwrap();
    let config = Temp::new("config");
    let home = Temp::new("home");
    fs::create_dir_all(config.path().join(APP_ID)).unwrap();
    let mut child = spawn(config.path(), home.path(), Some(TOKEN));
    let status = wait_child(&mut child);
    let stdout = read_output(&mut child.stdout);
    let stderr = read_output(&mut child.stderr);
    assert_eq!(status.code(), Some(1));
    assert!(stdout.is_empty());
    assert!(stderr.contains("Open AuthorAssist and the universe first"));
    match listener.accept() {
        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
        other => panic!("bridge connected without an endpoint file: {other:?}"),
    }
}

#[test]
fn a_dev_bridge_never_reaches_the_installed_app() {
    if !cfg!(debug_assertions) {
        return;
    }
    let listener_dir = Temp::new("installed");
    let sock = listener_dir.path().join("mcp.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    listener.set_nonblocking(true).unwrap();
    let config = Temp::new("config");
    let home = Temp::new("home");
    // Only the installed app's endpoint file exists.
    let installed = config.path().join("io.authorassist.desktop");
    fs::create_dir_all(&installed).unwrap();
    fs::write(
        installed.join("mcp-endpoint.txt"),
        format!("{}\n", sock.display()),
    )
    .unwrap();
    let mut child = spawn(config.path(), home.path(), Some(TOKEN));
    let status = wait_child(&mut child);
    let stderr = read_output(&mut child.stderr);
    assert_eq!(status.code(), Some(1));
    assert!(stderr.contains("Open AuthorAssist and the universe first"));
    match listener.accept() {
        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
        other => panic!("a dev bridge reached the installed app: {other:?}"),
    }
}

#[test]
fn missing_socket_is_app_not_running() {
    let config = Temp::new("config");
    let home = Temp::new("home");
    let missing = home.path().join("no-such.sock");
    write_endpoint(config.path(), &missing);
    let mut child = spawn(config.path(), home.path(), Some(TOKEN));
    let status = wait_child(&mut child);
    let stderr = read_output(&mut child.stderr);
    assert!(!status.success());
    assert!(stderr.contains("Open AuthorAssist and the universe first"));
}
