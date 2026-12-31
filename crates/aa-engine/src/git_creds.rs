//! HTTPS git username + password/token. OS keychain / Android Keystore +
//! 0600 app-data fallback.
//!
//! Never the universe replica. GitHub PAT still lives in `github-token.json`.
//! Android never writes a plaintext fallback file.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const SLOT: &str = "git-https";
const FILE: &str = "git-https.json";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHttpsCreds {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for GitHttpsCreds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHttpsCreds")
            .field("username", &self.username)
            .field("password", &"[redacted]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHttpsStatus {
    pub has_creds: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
}

fn store_path(app_config_dir: &Path) -> PathBuf {
    app_config_dir.join(FILE)
}

fn unpack(blob: &str) -> Option<GitHttpsCreds> {
    let creds: GitHttpsCreds = serde_json::from_str(blob).ok()?;
    if creds.username.is_empty() || creds.password.is_empty() {
        None
    } else {
        Some(creds)
    }
}

pub fn save(
    app_config_dir: &Path,
    username: &str,
    password: &str,
) -> Result<GitHttpsStatus, String> {
    let username = username.trim();
    let password = password.trim();
    if username.is_empty() || password.is_empty() {
        return Err("HTTPS username and password/token are required".into());
    }
    if username == "$KEYCHAIN" || password == "$KEYCHAIN" {
        return Err("do not store $KEYCHAIN; paste the real credential".into());
    }
    let creds = GitHttpsCreds {
        username: username.to_string(),
        password: password.to_string(),
    };
    let packed = serde_json::to_string(&creds).map_err(|e| e.to_string())?;
    aa_secrets::save(SLOT, &packed, &store_path(app_config_dir)).map_err(|e| e.to_string())?;
    Ok(status_from(Some(&creds)))
}

pub fn load(app_config_dir: &Path) -> Result<Option<GitHttpsCreds>, String> {
    Ok(aa_secrets::load(SLOT, &store_path(app_config_dir))
        .map_err(|e| e.to_string())?
        .and_then(|blob| unpack(&blob)))
}

pub fn clear(app_config_dir: &Path) -> Result<GitHttpsStatus, String> {
    aa_secrets::clear(SLOT, &store_path(app_config_dir)).map_err(|e| e.to_string())?;
    Ok(GitHttpsStatus {
        has_creds: false,
        username: None,
    })
}

pub fn status(app_config_dir: &Path) -> Result<GitHttpsStatus, String> {
    Ok(status_from(load(app_config_dir)?.as_ref()))
}

fn status_from(creds: Option<&GitHttpsCreds>) -> GitHttpsStatus {
    GitHttpsStatus {
        has_creds: creds.is_some(),
        username: creds.map(|c| c.username.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("aa-git-https-{}-{n}", std::process::id()))
    }

    #[test]
    fn debug_redacts_password() {
        let c = GitHttpsCreds {
            username: "ada".into(),
            password: "s3cret-token".into(),
        };
        let s = format!("{c:?}");
        assert!(s.contains("ada"));
        assert!(!s.contains("s3cret-token"));
    }

    #[test]
    fn file_roundtrip_is_0600() {
        let dir = tmp();
        fs::create_dir_all(&dir).unwrap();
        save(&dir, "ada", "s3cret-token").unwrap();
        let got = load(&dir).unwrap().unwrap();
        assert_eq!(got.username, "ada");
        assert_eq!(got.password, "s3cret-token");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join(FILE)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let st = clear(&dir).unwrap();
        assert!(!st.has_creds);
        assert!(load(&dir).unwrap().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_empty_and_keychain_placeholder() {
        let dir = tmp();
        fs::create_dir_all(&dir).unwrap();
        assert!(save(&dir, "", "x").is_err());
        assert!(save(&dir, "ada", "$KEYCHAIN").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn android_save_does_not_write_plaintext() {
        let dir = tmp();
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        let packed = serde_json::to_string(&GitHttpsCreds {
            username: "ada".into(),
            password: "s3cret-token".into(),
        })
        .unwrap();
        aa_secrets::save_on(
            aa_secrets::Platform::Android,
            "git-https-android-test",
            &packed,
            &path,
        )
        .unwrap();
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
