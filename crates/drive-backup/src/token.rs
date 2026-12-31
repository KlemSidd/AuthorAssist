use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveToken {
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

impl std::fmt::Debug for DriveToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DriveToken")
            .field("email", &self.email)
            .field("access_token", &"[redacted]")
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| "[redacted]"),
            )
            .finish()
    }
}

pub struct FileTokenStore {
    path: PathBuf,
}

impl FileTokenStore {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
        }
    }

    pub fn save(&self, token: &DriveToken) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string(token).map_err(|e| Error::Json(e.to_string()))?;
        // Created 0600 before any byte is written, then renamed into place.
        nw_format::atomic_write_private(&self.path, text.as_bytes())?;
        Ok(())
    }

    pub fn load(&self) -> Result<Option<DriveToken>> {
        if !self.path.is_file() {
            return Ok(None);
        }
        let text = fs::read_to_string(&self.path)?;
        let tok: DriveToken =
            serde_json::from_str(&text).map_err(|e| Error::Json(e.to_string()))?;
        if tok.access_token.is_empty() && tok.refresh_token.is_none() {
            Ok(None)
        } else {
            Ok(Some(tok))
        }
    }

    pub fn clear(&self) -> Result<()> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn debug_redacts_tokens() {
        let t = DriveToken {
            access_token: "ya29.secret".into(),
            refresh_token: Some("1//refresh-secret".into()),
            email: Some("ada@example.com".into()),
        };
        let s = format!("{t:?}");
        assert!(s.contains("ada@example.com"));
        assert!(!s.contains("ya29.secret"));
        assert!(!s.contains("refresh-secret"));
    }

    #[test]
    fn file_roundtrip_0600() {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-drive-tok-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let store = FileTokenStore::new(dir.join("drive-token.json"));
        let t = DriveToken {
            access_token: "tok".into(),
            refresh_token: Some("ref".into()),
            email: Some("a@b.c".into()),
        };
        store.save(&t).unwrap();
        let got = store.load().unwrap().unwrap();
        assert_eq!(got.email.as_deref(), Some("a@b.c"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("drive-token.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        store.clear().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
