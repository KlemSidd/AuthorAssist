//! Reading an image file the writer named (a Compendium picture).

use std::fs;
use std::io::Read;
use std::path::Path;

use crate::error::{Error, Result};

/// Largest image a Compendium picture may be read from.
pub const IMAGE_SOURCE_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Read an image the writer named. Regular files only (no FIFO, device, or
/// directory), at most [`IMAGE_SOURCE_MAX_BYTES`].
pub(crate) fn read_image_source(source: &Path) -> Result<Vec<u8>> {
    // Follows a symlink to its target.
    let meta = fs::metadata(source)?;
    if !meta.is_file() {
        return Err(Error::NotImage(source.display().to_string()));
    }
    let too_big = || Error::NotImage(format!("{} is larger than 64 MiB", source.display()));
    if meta.len() > IMAGE_SOURCE_MAX_BYTES {
        return Err(too_big());
    }
    let mut buf = Vec::with_capacity(meta.len() as usize);
    fs::File::open(source)?
        .take(IMAGE_SOURCE_MAX_BYTES + 1)
        .read_to_end(&mut buf)?;
    if buf.len() as u64 > IMAGE_SOURCE_MAX_BYTES {
        return Err(too_big());
    }
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("aa-image-source-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn refuses_a_file_over_the_cap_without_reading_it() {
        let dir = tmp("big");
        let big = dir.join("big.png");
        // Sparse: no bytes are written, and the check must not read any.
        fs::File::create(&big)
            .unwrap()
            .set_len(IMAGE_SOURCE_MAX_BYTES + 1)
            .unwrap();
        let started = std::time::Instant::now();
        let err = read_image_source(&big).unwrap_err();
        assert!(matches!(err, Error::NotImage(_)), "{err:?}");
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_a_directory() {
        let dir = tmp("dir");
        let err = read_image_source(&dir).unwrap_err();
        assert!(matches!(err, Error::NotImage(_)), "{err:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_fifo() {
        let dir = tmp("fifo");
        let fifo = dir.join("pipe.png");
        let made = std::process::Command::new("mkfifo").arg(&fifo).status();
        if !made.is_ok_and(|s| s.success()) {
            let _ = fs::remove_dir_all(&dir);
            return;
        }
        let err = read_image_source(&fifo).unwrap_err();
        assert!(matches!(err, Error::NotImage(_)), "{err:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}
