//! App-data `recents.json` (not in the universe repo).

use std::path::{Path, PathBuf};

use aa_ipc::RecentDto;
use nw_format::atomic_write_str;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

const MAX_RECENTS: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecentsFile {
    schema_version: u32,
    items: Vec<RecentDto>,
}

pub fn load(path: impl AsRef<Path>) -> Result<Vec<RecentDto>> {
    let path = path.as_ref();
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let file: RecentsFile =
                serde_json::from_str(&text).map_err(|e| Error::Json(e.to_string()))?;
            Ok(file.items)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

pub fn record(recents_path: impl AsRef<Path>, item: RecentDto) -> Result<Vec<RecentDto>> {
    let path = recents_path.as_ref();
    let mut items = load(path)?;
    items.retain(|r| r.id != item.id);
    items.insert(0, item);
    items.truncate(MAX_RECENTS);
    save(path, &items)?;
    Ok(items)
}

/// Drop one universe from recents (after its replica is deleted).
pub fn forget(recents_path: impl AsRef<Path>, id: &str) -> Result<()> {
    let path = recents_path.as_ref();
    let mut items = load(path)?;
    let before = items.len();
    items.retain(|r| r.id != id);
    if items.len() != before {
        save(path, &items)?;
    }
    Ok(())
}

pub fn save(path: impl AsRef<Path>, items: &[RecentDto]) -> Result<()> {
    let file = RecentsFile {
        schema_version: 1,
        items: items.to_vec(),
    };
    let mut text = serde_json::to_string_pretty(&file).map_err(|e| Error::Json(e.to_string()))?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    atomic_write_str(path, &text)?;
    Ok(())
}

pub fn existing_only(items: Vec<RecentDto>) -> Vec<RecentDto> {
    items
        .into_iter()
        .filter(|r| PathBuf::from(&r.path).join(crate::UNIVERSE_FILE).is_file())
        .collect()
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
        let dir = std::env::temp_dir().join(format!("aa-recents-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn prepends_and_dedupes() {
        let dir = tmp();
        let path = dir.join("recents.json");
        record(
            &path,
            RecentDto {
                path: "/a".into(),
                name: "A".into(),
                id: "1".into(),
                opened_at: "t1".into(),
            },
        )
        .unwrap();
        record(
            &path,
            RecentDto {
                path: "/b".into(),
                name: "B".into(),
                id: "2".into(),
                opened_at: "t2".into(),
            },
        )
        .unwrap();
        let items = record(
            &path,
            RecentDto {
                path: "/a".into(),
                name: "A2".into(),
                id: "1".into(),
                opened_at: "t3".into(),
            },
        )
        .unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "1");
        assert_eq!(items[0].path, "/a");
        assert_eq!(items[0].name, "A2");
        assert_eq!(items[1].id, "2");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
