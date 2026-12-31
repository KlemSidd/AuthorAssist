//! Temp-then-replace writes. Never truncate the destination in place.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

pub fn atomic_write(path: impl AsRef<Path>, data: &[u8]) -> io::Result<()> {
    write_via_temp(path.as_ref(), data, false)
}

/// Like [`atomic_write`], but the temp file is created readable only by this
/// user (0600 on Unix) before any byte is written, so the destination is never
/// world-readable, even for a moment.
pub fn atomic_write_private(path: impl AsRef<Path>, data: &[u8]) -> io::Result<()> {
    write_via_temp(path.as_ref(), data, true)
}

/// Write a new temp file beside `path`, then rename it over `path`. The temp
/// file is always new (`create_new`, a random name), so a link planted where
/// the temp file will be is never followed or truncated, and a rename replaces
/// a link at `path` instead of writing through it. A failed write removes the
/// temp file.
fn write_via_temp(path: &Path, data: &[u8], private: bool) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut attempt = 0;
    let (tmp, mut file) = loop {
        let tmp = tmp_path(path);
        match opts.open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists && attempt < 16 => {
                attempt += 1;
            }
            Err(err) => return Err(err),
        }
    };
    let written = file
        .write_all(data)
        .and_then(|()| file.sync_all())
        .and_then(|()| {
            drop(file);
            replace(&tmp, path)
        });
    if let Err(err) = written {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    fsync_parent(path)?;
    Ok(())
}

pub fn atomic_write_str(path: impl AsRef<Path>, data: &str) -> io::Result<()> {
    atomic_write(path, data.as_bytes())
}

/// `<name>.tmp.<pid>.<n>.<random>`. The counter keeps two threads apart; the
/// random part keeps the name from being guessed and planted in advance.
fn tmp_path(path: &Path) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let mut bytes = [0u8; 6];
    let _ = getrandom::fill(&mut bytes);
    let tag: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    path.with_file_name(format!("{name}.tmp.{}.{n}.{tag}", std::process::id()))
}

fn replace(tmp: &Path, dest: &Path) -> io::Result<()> {
    // std::fs::rename replaces an existing file on Windows too (MOVEFILE_REPLACE_EXISTING).
    fs::rename(tmp, dest)
}

/// Best-effort durability of the directory entry. The rename has already
/// published the bytes, and the file itself was `sync_all`'d. On Windows,
/// `File::open` on a directory fails, and failing the save at this point would
/// make the editor retry a write that already landed, so Windows skips it.
fn fsync_parent(path: &Path) -> io::Result<()> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    // `File::open` on a directory fails on Windows, so that target never
    // reaches it. The binding stays on Unix, where the open is the fsync.
    #[cfg(windows)]
    {
        let _ = parent;
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let dir = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        File::open(dir)?.sync_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn replaces_without_tmp_left() {
        let dir = std::env::temp_dir().join(format!(
            "aa-atomic-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("note.nwd");
        fs::write(&dest, "old\n").unwrap();
        atomic_write_str(&dest, "new\n").unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "new\n");
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    fn private_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aa-atomic-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    #[test]
    fn private_write_is_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = private_dir("private");
        let dest = dir.join("keys.json");
        atomic_write_private(&dest, b"{}\n").unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "{}\n");
        let mode = fs::metadata(&dest).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let leftovers = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .count();
        assert_eq!(leftovers, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn private_write_tightens_existing_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = private_dir("tighten");
        let dest = dir.join("keys.json");
        fs::write(&dest, "old").unwrap();
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o644)).unwrap();
        atomic_write_private(&dest, b"new").unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "new");
        let mode = fs::metadata(&dest).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_dir_all(&dir);
    }
}
