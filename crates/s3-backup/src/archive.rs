use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub schema_version: u32,
    pub id: String,
    pub created_at: String,
    pub universe_id: String,
    pub universe_name: String,
    pub device_id: String,
    pub has_attribution: bool,
}

/// Hard stop for a snapshot zip. Novels are text, but their pictures count
/// too, so this leaves room for them while still not letting a hostile zip fill
/// the disk. Raising it from 512 MiB makes larger existing backups restorable.
const MAX_ZIP_ENTRIES: usize = 100_000;
const MAX_UNCOMPRESSED_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Packs a snapshot, refusing any that [`extract_zip`] would reject.
pub fn write_zip(
    dest: impl AsRef<Path>,
    replica: &Path,
    attribution: Option<&Path>,
    manifest: &Manifest,
) -> Result<()> {
    write_zip_bounded(
        dest,
        replica,
        attribution,
        manifest,
        MAX_ZIP_ENTRIES,
        MAX_UNCOMPRESSED_BYTES,
    )
}

fn write_zip_bounded(
    dest: impl AsRef<Path>,
    replica: &Path,
    attribution: Option<&Path>,
    manifest: &Manifest,
    max_entries: usize,
    max_bytes: u64,
) -> Result<()> {
    let dest = dest.as_ref();
    let text =
        serde_json::to_string_pretty(manifest).map_err(|e| Error::Json(e.to_string()))? + "\n";
    let mut files = Vec::new();
    list_dir(replica, Path::new("replica"), &mut files)?;
    if let Some(attr) = attribution {
        list_dir(attr, Path::new("attribution"), &mut files)?;
    }
    // The manifest is an entry too, and its bytes count on restore.
    if files.len() >= max_entries {
        return Err(Error::SnapshotTooLarge);
    }
    let mut total = text.len() as u64;
    for (from, _) in &files {
        total = total.saturating_add(fs::metadata(from)?.len());
    }
    if total > max_bytes {
        return Err(Error::SnapshotTooLarge);
    }
    let file = File::create(dest)?;
    let packed = pack(file, &text, &files, max_bytes);
    if packed.is_err() {
        let _ = fs::remove_file(dest);
    }
    packed
}

fn pack(file: File, manifest: &str, files: &[(PathBuf, String)], max_bytes: u64) -> Result<()> {
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("manifest.json", opts)
        .map_err(|e| Error::Zip(e.to_string()))?;
    zip.write_all(manifest.as_bytes())?;
    // Counted again here because a file can grow after it was measured.
    let mut remaining = max_bytes.saturating_sub(manifest.len() as u64);
    for (from, name) in files {
        zip.start_file(name, opts)
            .map_err(|e| Error::Zip(e.to_string()))?;
        let got = copy_capped(&mut File::open(from)?, &mut zip, remaining)?
            .ok_or(Error::SnapshotTooLarge)?;
        remaining = remaining.saturating_sub(got);
    }
    zip.finish().map_err(|e| Error::Zip(e.to_string()))?;
    Ok(())
}

pub fn extract_zip(zip_path: impl AsRef<Path>, dest: impl AsRef<Path>) -> Result<Manifest> {
    extract_zip_bounded(zip_path, dest, MAX_ZIP_ENTRIES, MAX_UNCOMPRESSED_BYTES)
}

fn extract_zip_bounded(
    zip_path: impl AsRef<Path>,
    dest: impl AsRef<Path>,
    max_entries: usize,
    max_bytes: u64,
) -> Result<Manifest> {
    let dest = dest.as_ref();
    fs::create_dir_all(dest)?;
    let file = File::open(zip_path.as_ref())?;
    let mut archive = ZipArchive::new(file).map_err(|e| Error::Zip(e.to_string()))?;
    if archive.len() > max_entries {
        return Err(Error::InvalidArchive);
    }
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| Error::Zip(e.to_string()))?;
        let name = entry.name().map_err(|e| Error::Zip(e.to_string()))?;
        let rel = safe_entry_rel(&name, entry.enclosed_name().is_some())?;
        let out = dest.join(&rel);
        if !out.starts_with(dest) {
            return Err(Error::InvalidArchive);
        }
        let declared = entry.size();
        let remaining = max_bytes.saturating_sub(total);
        if declared > remaining {
            return Err(Error::InvalidArchive);
        }
        if entry.is_dir() {
            total = total.saturating_add(declared);
            fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let written = write_capped(&mut entry, &out, remaining)?;
        total = total.saturating_add(written);
    }
    let text = fs::read_to_string(dest.join("manifest.json")).map_err(|_| Error::InvalidArchive)?;
    let manifest: Manifest = serde_json::from_str(&text).map_err(|e| Error::Json(e.to_string()))?;
    if manifest.schema_version != 1 {
        return Err(Error::InvalidArchive);
    }
    if !dest.join("replica").join("universe.json").is_file() {
        return Err(Error::InvalidArchive);
    }
    Ok(manifest)
}

fn safe_entry_rel(raw: &str, enclosed_ok: bool) -> Result<PathBuf> {
    // `enclosed_name` rejects NULL, absolute paths, drive prefixes on
    // platforms that surface them, and `..` that climbs out of the archive.
    // Separators are normalized first so a `..\` name cannot sneak past on a
    // host where `\` is not a path separator.
    if !enclosed_ok || raw.contains('\0') {
        return Err(Error::InvalidArchive);
    }
    let name = raw.replace('\\', "/");
    if has_drive_prefix(&name) || name.starts_with('/') {
        return Err(Error::InvalidArchive);
    }
    let mut rel = PathBuf::new();
    let mut depth = 0usize;
    for component in Path::new(&name).components() {
        match component {
            Component::Normal(part) => {
                let text = part.to_string_lossy();
                if has_drive_prefix(&text) {
                    return Err(Error::InvalidArchive);
                }
                rel.push(part);
                depth += 1;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                depth = depth.checked_sub(1).ok_or(Error::InvalidArchive)?;
                if !rel.pop() {
                    return Err(Error::InvalidArchive);
                }
            }
            Component::Prefix(_) | Component::RootDir => return Err(Error::InvalidArchive),
        }
    }
    if rel.as_os_str().is_empty() {
        return Err(Error::InvalidArchive);
    }
    Ok(rel)
}

fn has_drive_prefix(name: &str) -> bool {
    let bytes = name.as_bytes();
    matches!(bytes, [letter, b':', ..] if letter.is_ascii_alphabetic())
}

/// Streams one entry to `out`, leaving nothing behind if it runs over `max`.
fn write_capped(entry: &mut impl Read, out: &Path, max: u64) -> Result<u64> {
    let mut file = File::create(out)?;
    let copied =
        copy_capped(entry, &mut file, max).and_then(|got| got.ok_or(Error::InvalidArchive));
    if copied.is_err() {
        drop(file);
        let _ = fs::remove_file(out);
    }
    copied
}

/// Copies in chunks, counting the bytes actually read. `None` means the source
/// holds more than `max`; the chunk that would cross it is not written.
fn copy_capped(src: &mut impl Read, dst: &mut impl Write, max: u64) -> Result<Option<u64>> {
    let mut buf = [0u8; 8192];
    let mut got = 0u64;
    loop {
        let n = src.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let n64 = u64::try_from(n).map_err(|_| Error::InvalidArchive)?;
        if got.saturating_add(n64) > max {
            return Ok(None);
        }
        got += n64;
        let Some(chunk) = buf.get(..n) else {
            return Err(Error::InvalidArchive);
        };
        dst.write_all(chunk)?;
    }
    Ok(Some(got))
}

/// Whether [`safe_entry_rel`] would give this path back. Linux and macOS allow
/// `a:b` and `a\b` as names. Restore refuses the first and splits the second.
fn restorable(rel: &Path) -> bool {
    rel.components().all(|part| {
        let text = part.as_os_str().to_string_lossy();
        !has_drive_prefix(&text) && !text.contains('\\')
    })
}

/// Adds each file under `src` as (path on disk, name in the zip).
fn list_dir(src: &Path, prefix: &Path, out: &mut Vec<(PathBuf, String)>) -> Result<()> {
    let mut files = Vec::new();
    collect(src, Path::new(""), &mut files)?;
    files.sort();
    for rel in files {
        let from = src.join(&rel);
        if !from.is_file() {
            continue;
        }
        if !restorable(&rel) {
            return Err(Error::SnapshotFileName(rel.display().to_string()));
        }
        let name = prefix.join(&rel).to_string_lossy().replace('\\', "/");
        out.push((from, name));
    }
    Ok(())
}

fn collect(src: &Path, rel: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !src.is_dir() {
        return Ok(());
    }
    let mut names: Vec<_> = fs::read_dir(src)?.filter_map(|e| e.ok()).collect();
    names.sort_by_key(|e| e.file_name());
    for entry in names {
        let ty = entry.file_type()?;
        if ty.is_symlink() {
            continue;
        }
        let child = rel.join(entry.file_name());
        if ty.is_dir() {
            collect(&entry.path(), &child, out)?;
        } else if ty.is_file() {
            out.push(child);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-s3zip-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_entries(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, bytes) in entries {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn zip_roundtrip() {
        let dir = tmp();
        let replica = dir.join("in");
        fs::create_dir_all(replica.join("books")).unwrap();
        fs::write(replica.join("universe.json"), "{\"id\":\"u1\"}\n").unwrap();
        let attr = dir.join("attr");
        fs::create_dir_all(&attr).unwrap();
        fs::write(attr.join("policy.json"), "{}\n").unwrap();
        let zip = dir.join("s.zip");
        let man = Manifest {
            schema_version: 1,
            id: "20260910T000000Z".into(),
            created_at: "2026-09-10T00:00:00Z".into(),
            universe_id: "u1".into(),
            universe_name: "Ember".into(),
            device_id: "dev".into(),
            has_attribution: true,
        };
        write_zip(&zip, &replica, Some(&attr), &man).unwrap();
        let out = dir.join("out");
        let got = extract_zip(&zip, &out).unwrap();
        assert_eq!(got.universe_id, "u1");
        assert!(out.join("replica/universe.json").is_file());
        assert!(out.join("attribution/policy.json").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_rejects_zip_slip() {
        let dir = tmp();
        let dest = dir.join("dest");
        let sentinel = dir.join("sentinel.txt");
        fs::write(&sentinel, b"sentinel").unwrap();
        let absolute = sentinel.to_string_lossy().into_owned();
        assert!(Path::new(&absolute).is_absolute());
        let zip = dir.join("bad.zip");
        let payload = b"pwned";
        write_entries(
            &zip,
            &[(absolute.as_str(), payload), ("../sentinel.txt", payload)],
        );
        let err = extract_zip(&zip, &dest).unwrap_err();
        assert_eq!(err.code(), "invalid-archive");
        assert_eq!(fs::read(&sentinel).unwrap(), b"sentinel");

        let slip = dir.join("slip.zip");
        write_entries(
            &slip,
            &[("../sentinel.txt", payload), ("..\\sentinel.txt", payload)],
        );
        let err = extract_zip(&slip, &dest).unwrap_err();
        assert_eq!(err.code(), "invalid-archive");
        assert_eq!(fs::read(&sentinel).unwrap(), b"sentinel");

        let slip_win = dir.join("slip-win.zip");
        write_entries(&slip_win, &[("..\\sentinel.txt", payload)]);
        let err = extract_zip(&slip_win, &dest).unwrap_err();
        assert_eq!(err.code(), "invalid-archive");
        assert_eq!(fs::read(&sentinel).unwrap(), b"sentinel");

        let drive = dir.join("drive.zip");
        write_entries(&drive, &[("C:/Windows/sentinel.txt", payload)]);
        let err = extract_zip(&drive, &dest).unwrap_err();
        assert_eq!(err.code(), "invalid-archive");
        assert!(!dest.join("C:/Windows/sentinel.txt").exists());
        assert_eq!(fs::read(&sentinel).unwrap(), b"sentinel");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_caps_uncompressed_bytes_and_entry_count() {
        let dir = tmp();
        let dest = dir.join("out");
        let zip = dir.join("bomb.zip");
        let payload = vec![b'A'; 8 * 1024];
        write_entries(&zip, &[("replica/universe.json", &payload)]);
        let err = extract_zip_bounded(&zip, &dest, 100, 64).unwrap_err();
        assert_eq!(err.code(), "invalid-archive");
        let written = dest.join("replica/universe.json");
        assert!(!written.exists(), "over-cap entry must not be written");
        let on_disk: u64 = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.metadata().map(|m| m.len()).unwrap_or(0))
            .sum();
        assert!(on_disk < 64 * 1024, "extract must not expand onto disk");

        let many = dir.join("many.zip");
        write_entries(&many, &[("a.txt", b"a"), ("b.txt", b"b"), ("c.txt", b"c")]);
        let dest2 = dir.join("out2");
        let err = extract_zip_bounded(&many, &dest2, 2, 1024).unwrap_err();
        assert_eq!(err.code(), "invalid-archive");
        assert!(!dest2.join("a.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn over_cap_stream_leaves_no_partial_file() {
        let dir = tmp();
        let out = dir.join("entry");
        // More than one chunk, so the first is on disk before the cap trips.
        let payload = vec![b'A'; 20 * 1024];
        let err = write_capped(&mut payload.as_slice(), &out, 10 * 1024).unwrap_err();
        assert_eq!(err.code(), "invalid-archive");
        assert!(!out.exists());

        let n = write_capped(&mut payload.as_slice(), &out, 20 * 1024).unwrap();
        assert_eq!(n, 20 * 1024);
        assert_eq!(fs::read(&out).unwrap(), payload);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_name_restore_would_refuse_stops_the_backup() {
        let man = Manifest {
            schema_version: 1,
            id: "20260910T000000Z".into(),
            created_at: "2026-09-10T00:00:00Z".into(),
            universe_id: "u1".into(),
            universe_name: "Ember".into(),
            device_id: "dev".into(),
            has_attribution: false,
        };
        for (name, ok) in [
            ("a:notes.png", false),
            ("a\\b.png", false),
            ("Act 1: dawn.png", true),
        ] {
            let dir = tmp();
            let replica = dir.join("in");
            fs::create_dir_all(&replica).unwrap();
            fs::write(replica.join("universe.json"), "{\"id\":\"u1\"}\n").unwrap();
            fs::write(replica.join(name), "x").unwrap();
            let zip = dir.join("s.zip");
            let packed = write_zip(&zip, &replica, None, &man);
            if ok {
                packed.unwrap();
                extract_zip(&zip, dir.join("out")).unwrap();
                assert!(dir.join("out/replica").join(name).is_file());
            } else {
                let err = packed.unwrap_err();
                assert_eq!(err.code(), "snapshot-file-name");
                assert!(err.to_string().contains(name));
                assert!(!zip.exists());
            }
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn what_backup_accepts_restore_accepts() {
        let dir = tmp();
        let replica = dir.join("in");
        fs::create_dir_all(replica.join("books")).unwrap();
        fs::write(replica.join("universe.json"), "{\"id\":\"u1\"}\n").unwrap();
        fs::write(replica.join("books/a.nwd"), "text").unwrap();
        let attr = dir.join("attr");
        fs::create_dir_all(&attr).unwrap();
        fs::write(attr.join("policy.json"), "{}\n").unwrap();
        let man = Manifest {
            schema_version: 1,
            id: "20260910T000000Z".into(),
            created_at: "2026-09-10T00:00:00Z".into(),
            universe_id: "u1".into(),
            universe_name: "Ember".into(),
            device_id: "dev".into(),
            has_attribution: true,
        };
        // The manifest is an entry and its bytes count, on both sides.
        let manifest_len = serde_json::to_string_pretty(&man).unwrap().len() as u64 + 1;
        let entries = 4;
        let bytes = manifest_len + 12 + 4 + 3;

        let fits = dir.join("fits.zip");
        write_zip_bounded(&fits, &replica, Some(&attr), &man, entries, bytes).unwrap();
        extract_zip_bounded(&fits, dir.join("out"), entries, bytes).unwrap();

        let over = dir.join("over.zip");
        for (max_entries, max_bytes) in [(entries - 1, bytes), (entries, bytes - 1)] {
            let err = write_zip_bounded(&over, &replica, Some(&attr), &man, max_entries, max_bytes)
                .unwrap_err();
            assert_eq!(err.code(), "snapshot-too-large");
            assert!(!over.exists());
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
