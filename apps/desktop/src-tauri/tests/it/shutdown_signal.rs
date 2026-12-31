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

//! SIGTERM is how `tauri dev` and an agent restart stop the app. The universe
//! lock must be gone when that process exits, without Clear lock.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

#[cfg(unix)]
#[test]
fn sigterm_clears_the_universe_lock() {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-sigterm-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_authorassist"))
        .arg("--shutdown-probe")
        .env("AA_PROBE_DIR", &dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .process_group(0)
        .spawn()
        .expect("spawn shutdown probe");

    let ready = dir.join("ready");
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ready.is_file() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("probe did not arm the stop handler");
        }
        if let Some(status) = child.try_wait().unwrap() {
            panic!("probe exited before it was ready: {status}");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let root = PathBuf::from(fs::read_to_string(&ready).unwrap().trim());
    let lock = root.join(".authorassist/universe.lock");
    assert!(lock.is_file(), "probe must hold {lock:?}");

    let status = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .expect("kill");
    assert!(status.success(), "SIGTERM was not delivered");

    let deadline = Instant::now() + Duration::from_secs(5);
    let finished = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("probe ignored SIGTERM and left {lock:?}");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(finished.success(), "probe exit: {finished}");
    assert!(
        !lock.exists(),
        "SIGTERM must remove the universe lock so the next launch does not ask for Clear lock"
    );
    let _ = fs::remove_dir_all(&dir);
}
