use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::archive::{extract_zip, write_zip, Manifest};
use crate::error::{Error, Result};
use crate::keys::{latest_key, sanitize_prefix, snapshot_zip_key};
use crate::lease::{acquire, release};
use crate::store::{ObjectStore, PutCond};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatestPointer {
    pub schema_version: u32,
    pub id: String,
    pub created_at: String,
    /// Which universe the newest snapshot holds, and its name, so a list can
    /// show them without downloading it. Older versions write neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub universe_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub universe_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotInfo {
    pub id: String,
    pub created_at: String,
    pub universe_id: String,
    pub universe_name: String,
    pub has_attribution: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn backup(
    store: &impl ObjectStore,
    prefix: &str,
    zip_path: &Path,
    manifest: &Manifest,
    ours: &aa_ipc::Lease,
    our_id: &str,
    now: &str,
    steal: bool,
) -> Result<SnapshotInfo> {
    let prefix = sanitize_prefix(prefix)?;
    let bytes = fs::read(zip_path)?;
    // A failed acquire returns here: the lease may be another device's.
    acquire(store, &prefix, ours, our_id, now, steal)?;
    // Release whatever the upload returns, or the other device waits out the lease.
    let uploaded = (|| {
        let key = snapshot_zip_key(&prefix, &manifest.id);
        store.put(&key, &bytes, PutCond::Unconditional)?;
        let pointer = LatestPointer {
            schema_version: 1,
            id: manifest.id.clone(),
            created_at: manifest.created_at.clone(),
            universe_id: Some(manifest.universe_id.clone()),
            universe_name: Some(manifest.universe_name.clone()),
        };
        let mut text =
            serde_json::to_string_pretty(&pointer).map_err(|e| Error::Json(e.to_string()))?;
        text.push('\n');
        store.put(
            &latest_key(&prefix),
            text.as_bytes(),
            PutCond::Unconditional,
        )?;
        Ok::<_, Error>(())
    })();
    let _ = release(store, &prefix, our_id, now);
    uploaded?;
    Ok(SnapshotInfo {
        id: manifest.id.clone(),
        created_at: manifest.created_at.clone(),
        universe_id: manifest.universe_id.clone(),
        universe_name: manifest.universe_name.clone(),
        has_attribution: manifest.has_attribution,
    })
}

pub fn download(
    store: &impl ObjectStore,
    prefix: &str,
    id: Option<&str>,
    dest_zip: &Path,
) -> Result<Manifest> {
    let prefix = sanitize_prefix(prefix)?;
    let id = match id {
        Some(id) => id.to_string(),
        None => {
            let obj = store.get(&latest_key(&prefix))?.ok_or(Error::NotFound)?;
            let p: LatestPointer =
                serde_json::from_slice(&obj.body).map_err(|e| Error::Json(e.to_string()))?;
            p.id
        }
    };
    let obj = store
        .get(&snapshot_zip_key(&prefix, &id))?
        .ok_or(Error::NotFound)?;
    if let Some(parent) = dest_zip.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(dest_zip, &obj.body)?;
    let tmp = dest_zip.with_extension("scan");
    fs::create_dir_all(&tmp)?;
    let man = extract_zip(dest_zip, &tmp)?;
    let _ = fs::remove_dir_all(&tmp);
    Ok(man)
}

pub fn list_snapshots(store: &impl ObjectStore, prefix: &str) -> Result<Vec<String>> {
    let prefix = sanitize_prefix(prefix)?;
    let root = if prefix.is_empty() {
        "snapshots/".to_string()
    } else {
        format!("{prefix}/snapshots/")
    };
    let keys = store.list_prefix(&root)?;
    let mut ids = Vec::new();
    for k in keys {
        // {prefix}/snapshots/{id}/snapshot.zip
        if let Some(rest) = k.strip_prefix(&root) {
            if let Some(id) = rest.split('/').next() {
                if !id.is_empty() && !ids.iter().any(|x: &String| x == id) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids.sort();
    ids.reverse();
    Ok(ids)
}

/// Where backups go when the writer set no prefix: one folder per universe.
pub const DEFAULT_ROOT: &str = "authorassist/";

/// One universe that has a backup in the store.
#[derive(Debug, Clone, PartialEq)]
pub struct UniverseBackup {
    /// The prefix it is under.
    pub prefix: String,
    /// `None` only under a custom prefix written by an older version.
    pub universe_id: Option<String>,
    pub name: Option<String>,
    pub latest_id: String,
    pub latest_at: String,
}

/// The newest snapshot under `prefix`. When `latest.json` cannot be read or
/// makes no sense, the newest snapshot key stands in for it, so a damaged
/// pointer does not hide the backups.
pub fn latest_snapshot(store: &impl ObjectStore, prefix: &str) -> Result<LatestPointer> {
    let prefix = sanitize_prefix(prefix)?;
    let pointer = store.get(&latest_key(&prefix)).and_then(|found| {
        let body = found.ok_or(Error::NotFound)?.body;
        let pointer: LatestPointer =
            serde_json::from_slice(&body).map_err(|e| Error::Json(e.to_string()))?;
        if is_snapshot_id(&pointer.id) {
            Ok(pointer)
        } else {
            Err(Error::Json("latest.json names no snapshot".into()))
        }
    });
    let err = match pointer {
        Ok(pointer) => return Ok(pointer),
        Err(err) => err,
    };
    let newest = list_snapshots(store, &prefix)?
        .into_iter()
        .find(|id| is_snapshot_id(id));
    match newest {
        Some(id) => Ok(LatestPointer {
            schema_version: 1,
            created_at: date_of(&id),
            id,
            universe_id: None,
            universe_name: None,
        }),
        None => Err(err),
    }
}

/// Every universe with a backup, newest first. A custom `prefix` is the only
/// place looked at. With none, each folder under [`DEFAULT_ROOT`] that has a
/// `latest.json` is one universe.
///
/// A universe that cannot be read is left out so the rest still show. When
/// none can be read, that error is returned, never an empty list.
pub fn list_universes(store: &impl ObjectStore, prefix: &str) -> Result<Vec<UniverseBackup>> {
    let candidates: Vec<(String, Option<String>)> = if prefix.trim().is_empty() {
        // This lists every snapshot key too; the store pages through them.
        store
            .list_prefix(DEFAULT_ROOT)?
            .iter()
            .filter_map(|key| {
                let id = key
                    .strip_prefix(DEFAULT_ROOT)?
                    .strip_suffix("/latest.json")?;
                (!id.is_empty() && !id.contains('/'))
                    .then(|| (format!("{DEFAULT_ROOT}{id}"), Some(id.to_string())))
            })
            .collect()
    } else {
        vec![(sanitize_prefix(prefix)?, None)]
    };
    let mut found = Vec::new();
    let mut failed = None;
    for (prefix, folder_id) in candidates {
        match latest_snapshot(store, &prefix) {
            Ok(latest) => found.push(UniverseBackup {
                prefix,
                universe_id: folder_id.or(latest.universe_id),
                name: latest.universe_name.filter(|name| !name.trim().is_empty()),
                latest_id: latest.id,
                latest_at: latest.created_at,
            }),
            // Nothing was ever backed up there.
            Err(Error::NotFound) => {}
            Err(err) => failed = Some(err),
        }
    }
    if let (true, Some(err)) = (found.is_empty(), failed) {
        return Err(err);
    }
    found.sort_by(|a, b| b.latest_at.cmp(&a.latest_at));
    Ok(found)
}

fn is_snapshot_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// `20261222T101500Z` back to `2026-12-22T10:15:00Z`; empty for anything else.
fn date_of(id: &str) -> String {
    let part = |range: std::ops::Range<usize>| {
        id.get(range)
            .filter(|p| p.bytes().all(|b| b.is_ascii_digit()))
    };
    match (
        id.len(),
        part(0..4),
        part(4..6),
        part(6..8),
        part(9..11),
        part(11..13),
        part(13..15),
    ) {
        (16, Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(s)) => {
            format!("{y}-{mo}-{d}T{h}:{mi}:{s}Z")
        }
        _ => String::new(),
    }
}

pub fn pack_zip(
    dest: &Path,
    replica: &Path,
    attribution: Option<&Path>,
    manifest: &Manifest,
) -> Result<()> {
    write_zip(dest, replica, attribution, manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract_zip;
    use crate::store::{MemoryStore, Object};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-s3snap-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn backup_download_list() {
        let dir = tmp();
        let replica = dir.join("rep");
        fs::create_dir_all(&replica).unwrap();
        fs::write(replica.join("universe.json"), "{\"id\":\"u\"}\n").unwrap();
        let zip = dir.join("a.zip");
        let man = Manifest {
            schema_version: 1,
            id: "20260910T010000Z".into(),
            created_at: "2026-09-10T01:00:00Z".into(),
            universe_id: "u".into(),
            universe_name: "N".into(),
            device_id: "dev".into(),
            has_attribution: false,
        };
        pack_zip(&zip, &replica, None, &man).unwrap();
        let store = MemoryStore::new();
        let lease = aa_ipc::Lease {
            schema_version: 1,
            device_id: "dev".into(),
            name: "box".into(),
            until: "2026-09-10T09:00:00Z".into(),
        };
        backup(
            &store,
            "uni",
            &zip,
            &man,
            &lease,
            "dev",
            "2026-09-10T01:00:00Z",
            false,
        )
        .unwrap();
        assert_eq!(
            list_snapshots(&store, "uni").unwrap(),
            vec!["20260910T010000Z"]
        );
        let out = dir.join("down.zip");
        let got = download(&store, "uni", None, &out).unwrap();
        assert_eq!(got.id, man.id);
        let scan = dir.join("scan");
        extract_zip(&out, &scan).unwrap();
        assert!(scan.join("replica/universe.json").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    /// A store whose snapshot upload fails, as a dropped network would.
    struct FailingUpload(MemoryStore);

    impl ObjectStore for FailingUpload {
        fn get(&self, key: &str) -> Result<Option<Object>> {
            self.0.get(key)
        }

        fn put(&self, key: &str, body: &[u8], cond: PutCond) -> Result<String> {
            if key.ends_with("snapshot.zip") {
                return Err(Error::Io(std::io::Error::other("upload failed")));
            }
            self.0.put(key, body, cond)
        }

        fn list_prefix(&self, prefix: &str) -> Result<Vec<String>> {
            self.0.list_prefix(prefix)
        }
    }

    fn put(store: &MemoryStore, key: &str, body: &str) {
        store
            .put(key, body.as_bytes(), PutCond::Unconditional)
            .unwrap();
    }

    fn snapshot_key(folder: &str, id: &str) -> String {
        format!("{folder}/snapshots/{id}/snapshot.zip")
    }

    #[test]
    fn lists_one_entry_per_universe_with_and_without_names() {
        let store = MemoryStore::new();
        // Written by an older version: no name, no universe id.
        put(
            &store,
            "authorassist/01-old/latest.json",
            r#"{"schemaVersion":1,"id":"20260901T000000Z","createdAt":"2026-09-01T00:00:00Z"}"#,
        );
        put(
            &store,
            "authorassist/new/latest.json",
            r#"{"schemaVersion":1,"id":"20260902T000000Z","createdAt":"2026-09-02T00:00:00Z","universeId":"new","universeName":"Ember Sea"}"#,
        );
        for id in ["20260801T000000Z", "20260902T000000Z"] {
            put(&store, &snapshot_key("authorassist/new", id), "zip");
        }
        put(&store, "authorassist/new/lease.json", "{}");
        put(&store, "elsewhere/x/latest.json", "{}");
        let got = list_universes(&store, "  ").unwrap();
        let summary: Vec<_> = got
            .iter()
            .map(|u| {
                (
                    u.universe_id.as_deref(),
                    u.name.as_deref(),
                    u.prefix.as_str(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (Some("new"), Some("Ember Sea"), "authorassist/new"),
                (Some("01-old"), None, "authorassist/01-old"),
            ]
        );
    }

    #[test]
    fn a_bad_pointer_hides_nothing() {
        let store = MemoryStore::new();
        // Damaged, but its snapshots are there: the newest one stands in.
        put(&store, "authorassist/a/latest.json", "not json");
        for id in ["20260903T040506Z", "20260801T000000Z"] {
            put(&store, &snapshot_key("authorassist/a", id), "zip");
        }
        // Damaged with no snapshots: left out, the others still show.
        put(&store, "authorassist/b/latest.json", "not json");
        put(
            &store,
            "authorassist/c/latest.json",
            r#"{"schemaVersion":1,"id":"20260101T000000Z","createdAt":"2026-01-01T00:00:00Z"}"#,
        );
        let got = list_universes(&store, "").unwrap();
        let ids: Vec<_> = got.iter().map(|u| u.prefix.as_str()).collect();
        assert_eq!(ids, vec!["authorassist/a", "authorassist/c"]);
        assert_eq!(got[0].latest_id, "20260903T040506Z");
        assert_eq!(got[0].latest_at, "2026-09-03T04:05:06Z");
        // Nothing readable at all is an error, not "no backups".
        assert!(list_universes(&store, "authorassist/b").is_err());
    }

    #[test]
    fn a_custom_prefix_is_the_only_candidate() {
        let store = MemoryStore::new();
        assert!(list_universes(&store, "novels").unwrap().is_empty());
        assert!(list_universes(&store, "").unwrap().is_empty());
        put(
            &store,
            "novels/latest.json",
            r#"{"schemaVersion":1,"id":"20260101T000000Z","createdAt":"2026-01-01T00:00:00Z","universeId":"u","universeName":"N"}"#,
        );
        put(&store, "authorassist/other/latest.json", "{}");
        let got = list_universes(&store, "/novels/").unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].universe_id.as_deref(), Some("u"));
        assert_eq!(got[0].prefix, "novels");
    }

    #[test]
    fn a_pointer_from_before_names_still_reads() {
        let old: LatestPointer = serde_json::from_str(
            r#"{"schemaVersion":1,"id":"20260910T010000Z","createdAt":"2026-09-10T01:00:00Z"}"#,
        )
        .unwrap();
        assert_eq!(old.universe_name, None);
        assert_eq!(old.universe_id, None);
    }

    #[test]
    fn a_failed_upload_frees_the_lease() {
        let dir = tmp();
        let zip = dir.join("a.zip");
        fs::write(&zip, "zip").unwrap();
        let man = Manifest {
            schema_version: 1,
            id: "20260910T010000Z".into(),
            created_at: "2026-09-10T01:00:00Z".into(),
            universe_id: "u".into(),
            universe_name: "N".into(),
            device_id: "dev".into(),
            has_attribution: false,
        };
        let store = FailingUpload(MemoryStore::new());
        let lease = |id: &str| aa_ipc::Lease {
            schema_version: 1,
            device_id: id.into(),
            name: "box".into(),
            until: "2026-09-10T09:00:00Z".into(),
        };
        let now = "2026-09-10T01:00:00Z";
        backup(&store, "uni", &zip, &man, &lease("dev"), "dev", now, false).unwrap_err();
        acquire(&store, "uni", &lease("other"), "other", now, false).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
