//! Scratch space for copies of the writer's text (backup, restore, export),
//! and the staging folder a universe is downloaded into.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

/// A private folder in the system temp folder, removed when dropped.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new(label: &str) -> std::io::Result<Self> {
        Self::inside(&std::env::temp_dir(), label)
    }

    fn inside(parent: &Path, label: &str) -> std::io::Result<Self> {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
        let path = parent.join(format!(
            "aa-{label}-{}-{:016x}",
            std::process::id(),
            u64::from_ne_bytes(bytes)
        ));
        // Not recursive: an existing path is an error, never someone else's folder reused.
        private_dir_builder().create(&path)?;
        Ok(Self(path))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn private_dir_builder() -> fs::DirBuilder {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
}

/// Beside `universes/`, so adopting is a rename on one disk and the Library,
/// which lists only `universes/`, never shows a half-made folder.
const STAGING_DIR: &str = "universe-staging";
/// Held shared by every download in progress, in every running copy of the
/// app. Whoever can take it exclusively knows that no download is live, so
/// whatever is left in [`STAGING_DIR`] came from a crash.
const STAGING_LOCK: &str = "universe-staging.lock";

/// A private folder to assemble a universe in, removed when dropped. Once it
/// has been renamed away there is nothing left to remove.
pub(crate) struct Staging {
    // Field order is drop order: the folder goes while the lock is still held.
    scratch: Scratch,
    _held: File,
}

impl Staging {
    pub(crate) fn new(data_dir: &Path) -> std::io::Result<Self> {
        fs::create_dir_all(data_dir)?;
        sweep_staging(data_dir);
        let held = staging_lock(data_dir)?;
        // Waits only while another caller is sweeping leftovers.
        lock::shared(&held)?;
        let parent = data_dir.join(STAGING_DIR);
        private_dir_builder().recursive(true).create(&parent)?;
        Ok(Self {
            scratch: Scratch::inside(&parent, "open")?,
            _held: held,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        self.scratch.path()
    }
}

/// Remove what a crashed or killed download left behind. Does nothing while any
/// download is live. Best effort.
pub(crate) fn sweep_staging(data_dir: &Path) {
    let dir = data_dir.join(STAGING_DIR);
    if !dir.is_dir() {
        return;
    }
    let Ok(held) = staging_lock(data_dir) else {
        return;
    };
    if !lock::try_exclusive(&held) {
        return;
    }
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        // `file_type` does not follow links, and neither removal does.
        let _ = match entry.file_type() {
            Ok(kind) if kind.is_dir() => fs::remove_dir_all(entry.path()),
            _ => fs::remove_file(entry.path()),
        };
    }
}

fn staging_lock(data_dir: &Path) -> std::io::Result<File> {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(data_dir.join(STAGING_LOCK))
}

/// Advisory file locks, released when the file closes or the process dies.
/// `flock` directly on Unix: std's `File::lock` reports "unsupported" on
/// Android.
#[cfg(unix)]
mod lock {
    use std::fs::File;
    use std::os::fd::AsRawFd;

    #[allow(unsafe_code)]
    fn flock(file: &File, op: libc::c_int) -> std::io::Result<()> {
        // SAFETY: the descriptor belongs to `file`, which outlives the call.
        if unsafe { libc::flock(file.as_raw_fd(), op) } == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }

    pub(super) fn shared(file: &File) -> std::io::Result<()> {
        flock(file, libc::LOCK_SH)
    }

    pub(super) fn try_exclusive(file: &File) -> bool {
        flock(file, libc::LOCK_EX | libc::LOCK_NB).is_ok()
    }
}

#[cfg(not(unix))]
mod lock {
    use std::fs::File;

    pub(super) fn shared(file: &File) -> std::io::Result<()> {
        file.lock_shared()
    }

    pub(super) fn try_exclusive(file: &File) -> bool {
        file.try_lock().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_removes_the_folder_and_its_contents() {
        let scratch = Scratch::new("test").unwrap();
        let path = scratch.path().to_path_buf();
        fs::write(path.join("chapter.nwd"), "text").unwrap();
        drop(scratch);
        assert!(!path.exists());
    }

    #[test]
    fn an_early_error_return_removes_the_folder() {
        fn fails(seen: &mut PathBuf) -> Result<(), ()> {
            let scratch = Scratch::new("test").map_err(|_| ())?;
            *seen = scratch.path().to_path_buf();
            assert!(seen.is_dir());
            Err(())
        }
        let mut seen = PathBuf::new();
        assert!(fails(&mut seen).is_err());
        assert!(!seen.exists());
    }

    #[test]
    fn two_guards_get_different_paths() {
        let a = Scratch::new("test").unwrap();
        let b = Scratch::new("test").unwrap();
        assert_ne!(a.path(), b.path());
    }

    #[cfg(unix)]
    #[test]
    fn folder_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new("test").unwrap();
        let mode = fs::metadata(scratch.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn a_leftover_from_a_crash_is_swept() {
        let data = Scratch::new("test").unwrap();
        // A crash leaves the folder and no one holding the lock.
        let left = data.path().join(STAGING_DIR).join("aa-open-1-dead");
        fs::create_dir_all(left.join(".git")).unwrap();
        fs::write(left.join("chapter.nwd"), "text").unwrap();
        sweep_staging(data.path());
        assert!(!left.exists());
    }

    #[test]
    fn a_live_download_is_never_touched() {
        let data = Scratch::new("test").unwrap();
        let first = Staging::new(data.path()).unwrap();
        fs::write(first.path().join("chapter.nwd"), "text").unwrap();
        // Another download, and the Library's own sweep, while the first runs.
        // Each opens the lock file itself, as a second process would.
        let second = Staging::new(data.path()).unwrap();
        sweep_staging(data.path());
        assert!(first.path().join("chapter.nwd").is_file());
        assert!(second.path().is_dir());
        drop(second);
        sweep_staging(data.path());
        assert!(first.path().join("chapter.nwd").is_file());
        let path = first.path().to_path_buf();
        drop(first);
        assert!(!path.exists());
    }
}
