//! Stop signals must drop the universe lock.
//!
//! `tauri dev` restarts the app by sending SIGTERM (`kill`, not `kill -9`) to
//! the running process. An agent restart does the same to the process group,
//! then SIGKILL about a second later. The default SIGTERM action ends the
//! process before the window `Destroyed` handler runs, so
//! `.authorassist/universe.lock` stays and the next launch asks for Clear lock.
//!
//! The signals are blocked for the whole process and waited on here, then the
//! same release as window teardown runs.

use std::sync::{Arc, Mutex};

use universe::OpenUniverse;

#[cfg(unix)]
use crate::commands::release_open_locks;

pub fn block_stop_signals() {
    #[cfg(unix)]
    unix::block();
}

pub fn watch_stop(open: Arc<Mutex<Option<OpenUniverse>>>) {
    #[cfg(unix)]
    unix::watch(open);
    #[cfg(not(unix))]
    {
        let _ = open;
    }
}

/// Opens a universe, waits for SIGTERM, and releases the lock. The desktop
/// test spawns the app binary with `--shutdown-probe`.
pub fn run_shutdown_probe() {
    block_stop_signals();
    let Ok(dir) = std::env::var("AA_PROBE_DIR") else {
        eprintln!("AA_PROBE_DIR is not set");
        std::process::exit(1);
    };
    let open = match universe::create(&dir, "Probe") {
        Ok(open) => open,
        Err(err) => {
            eprintln!("probe universe: {err}");
            std::process::exit(1);
        }
    };
    let root = open.root().to_path_buf();
    let slot = Arc::new(Mutex::new(Some(open)));
    watch_stop(Arc::clone(&slot));
    if let Err(err) = std::fs::write(
        std::path::Path::new(&dir).join("ready"),
        root.display().to_string(),
    ) {
        eprintln!("probe ready: {err}");
        std::process::exit(1);
    }
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

#[cfg(unix)]
mod unix {
    use super::*;

    fn stop_signals() -> [i32; 3] {
        [libc::SIGTERM, libc::SIGINT, libc::SIGHUP]
    }

    pub fn block() {
        #[allow(unsafe_code)] // An empty libc sigset is only valid after sigemptyset.
        unsafe {
            let mut set = std::mem::zeroed::<libc::sigset_t>();
            if libc::sigemptyset(&mut set) != 0 {
                return;
            }
            for sig in stop_signals() {
                libc::sigaddset(&mut set, sig);
            }
            libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        }
    }

    pub fn watch(open: Arc<Mutex<Option<OpenUniverse>>>) {
        let _ = std::thread::Builder::new()
            .name("aa-shutdown".into())
            .spawn(move || {
                if wait().is_none() {
                    return;
                }
                release_open_locks(&open);
                std::process::exit(0);
            });
    }

    fn wait() -> Option<i32> {
        #[allow(unsafe_code)] // sigwait reads the set this thread blocked in block().
        unsafe {
            let mut set = std::mem::zeroed::<libc::sigset_t>();
            if libc::sigemptyset(&mut set) != 0 {
                return None;
            }
            for sig in stop_signals() {
                libc::sigaddset(&mut set, sig);
            }
            let mut sig = 0;
            if libc::sigwait(&set, &mut sig) == 0 {
                Some(sig)
            } else {
                None
            }
        }
    }
}
