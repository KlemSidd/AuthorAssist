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

//! GitHub easy button: device flow or PAT, token in keychain / Android Keystore.
//!
//! Isolated from `git-sync` so any-URL remotes keep working without GitHub.

mod error;
mod store;

pub use error::{Error, Result};
pub use store::{FileTokenStore, GithubToken, TokenStore};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const USER_AGENT: &str = "AuthorAssist";
const SLOT: &str = "github-token";

#[derive(Debug, Clone)]
pub struct DeviceSession {
    pub device_code: String,
    pub interval: u32,
    pub expires_in: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceStart {
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_uri_complete: Option<String>,
    pub interval: u32,
    pub expires_in: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevicePoll {
    Pending,
    SlowDown,
    SignedIn(GithubToken),
    Denied,
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubUser {
    pub login: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubStatus {
    pub signed_in: bool,
    pub login: Option<String>,
    pub device_flow_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubPoll {
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedRepo {
    pub name: String,
    pub html_url: String,
    pub clone_url: String,
    pub private: bool,
}

/// Easy-button payload. `private` is always true; there is no public flag.
pub fn private_repo_payload(name: &str) -> Value {
    json!({
        "name": name,
        "private": true,
        "auto_init": false,
    })
}

pub fn client_id() -> Option<String> {
    std::env::var("AUTHORASSIST_GITHUB_CLIENT_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn default_store(app_config_dir: impl AsRef<std::path::Path>) -> FileTokenStore {
    FileTokenStore::new(app_config_dir.as_ref().join("github-token.json"))
}

pub fn save_token(store: &FileTokenStore, token: &GithubToken) -> Result<()> {
    let packed = serde_json::to_string(token).unwrap_or_default();
    aa_secrets::save(SLOT, &packed, store.path())?;
    Ok(())
}

pub fn load_token(store: &FileTokenStore) -> Result<Option<GithubToken>> {
    let Some(pw) = aa_secrets::load(SLOT, store.path())? else {
        return Ok(None);
    };
    if let Ok(tok) = serde_json::from_str::<GithubToken>(&pw) {
        if !tok.token.is_empty() {
            return Ok(Some(tok));
        }
    }
    if !pw.is_empty() && !pw.starts_with('{') {
        return Ok(Some(GithubToken {
            token: pw,
            login: None,
            source: "keyring".into(),
        }));
    }
    Ok(None)
}

pub fn clear_token(store: &FileTokenStore) -> Result<()> {
    aa_secrets::clear(SLOT, store.path())?;
    Ok(())
}

pub fn start_device_flow() -> Result<(DeviceStart, DeviceSession)> {
    let client_id = client_id().ok_or(Error::NoClientId)?;
    let body = ureq::post("https://github.com/login/device/code")
        .set("Accept", "application/json")
        .set("User-Agent", USER_AGENT)
        .send_form(&[("client_id", client_id.as_str()), ("scope", "repo")])
        .map_err(api_err)?;
    let v: Value = body.into_json().map_err(api_err)?;
    parse_device_start(&v)
}

pub fn parse_device_start(v: &Value) -> Result<(DeviceStart, DeviceSession)> {
    let device_code = v
        .get("device_code")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Api("device_code missing".into()))?
        .to_string();
    let user_code = v
        .get("user_code")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Api("user_code missing".into()))?
        .to_string();
    let verification_uri = v
        .get("verification_uri")
        .and_then(Value::as_str)
        .unwrap_or("https://github.com/login/device")
        .to_string();
    let verification_uri_complete = v
        .get("verification_uri_complete")
        .and_then(Value::as_str)
        .map(str::to_string);
    let interval = v.get("interval").and_then(Value::as_u64).unwrap_or(5) as u32;
    let expires_in = v.get("expires_in").and_then(Value::as_u64).unwrap_or(900) as u32;
    Ok((
        DeviceStart {
            user_code,
            verification_uri,
            verification_uri_complete,
            interval,
            expires_in,
        },
        DeviceSession {
            device_code,
            interval,
            expires_in,
        },
    ))
}

pub fn poll_device_once(session: &DeviceSession) -> Result<DevicePoll> {
    let client_id = client_id().ok_or(Error::NoClientId)?;
    let body = ureq::post("https://github.com/login/oauth/access_token")
        .set("Accept", "application/json")
        .set("User-Agent", USER_AGENT)
        .send_form(&[
            ("client_id", client_id.as_str()),
            ("device_code", session.device_code.as_str()),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ])
        .map_err(api_err)?;
    let v: Value = body.into_json().map_err(api_err)?;
    Ok(parse_device_poll(&v))
}

pub fn parse_device_poll(v: &Value) -> DevicePoll {
    if let Some(err) = v.get("error").and_then(Value::as_str) {
        return match err {
            "authorization_pending" => DevicePoll::Pending,
            "slow_down" => DevicePoll::SlowDown,
            "access_denied" => DevicePoll::Denied,
            "expired_token" => DevicePoll::Expired,
            _ => DevicePoll::Pending,
        };
    }
    match v.get("access_token").and_then(Value::as_str) {
        Some(tok) if !tok.is_empty() => DevicePoll::SignedIn(GithubToken {
            token: tok.to_string(),
            login: None,
            source: "device".into(),
        }),
        _ => DevicePoll::Pending,
    }
}

pub fn fetch_user(token: &str) -> Result<GithubUser> {
    let token = token.trim();
    if token.is_empty() {
        return Err(Error::InvalidToken);
    }
    let body = ureq::get("https://api.github.com/user")
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", USER_AGENT)
        .set("Authorization", &format!("Bearer {token}"))
        .call()
        .map_err(api_err)?;
    let v: Value = body.into_json().map_err(api_err)?;
    let login = v
        .get("login")
        .and_then(Value::as_str)
        .ok_or(Error::InvalidToken)?
        .to_string();
    Ok(GithubUser { login })
}

pub fn sign_in_pat(store: &FileTokenStore, token: &str) -> Result<GithubUser> {
    let user = fetch_user(token)?;
    save_token(
        store,
        &GithubToken {
            token: token.trim().to_string(),
            login: Some(user.login.clone()),
            source: "pat".into(),
        },
    )?;
    Ok(user)
}

pub fn create_private_repo(token: &str, name: &str) -> Result<CreatedRepo> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Api("repo name is empty".into()));
    }
    let payload = private_repo_payload(name);
    if payload.get("private") != Some(&Value::Bool(true)) {
        return Err(Error::PublicForbidden);
    }
    if payload.get("public") == Some(&Value::Bool(true)) {
        return Err(Error::PublicForbidden);
    }
    let resp = ureq::post("https://api.github.com/user/repos")
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", USER_AGENT)
        .set("Authorization", &format!("Bearer {token}"))
        .send_json(payload)
        .map_err(api_err)?;
    let v: Value = resp.into_json().map_err(api_err)?;
    parse_created_repo(&v)
}

pub fn parse_created_repo(v: &Value) -> Result<CreatedRepo> {
    let private = v.get("private").and_then(Value::as_bool).unwrap_or(false);
    if !private {
        return Err(Error::PublicForbidden);
    }
    Ok(CreatedRepo {
        name: v
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Api("name missing".into()))?
            .to_string(),
        html_url: v
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        clone_url: v
            .get("clone_url")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Api("clone_url missing".into()))?
            .to_string(),
        private: true,
    })
}

fn api_err(err: impl std::fmt::Display) -> Error {
    let s = err.to_string();
    let redacted = if s.contains("gho_") || s.contains("ghp_") || s.contains("github_pat_") {
        "GitHub API error (token redacted)".into()
    } else {
        s
    };
    Error::Api(redacted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> std::path::PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-gh-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn private_payload_is_always_private() {
        let p = private_repo_payload("ember-sea");
        assert_eq!(p["private"], true);
        assert_eq!(p["name"], "ember-sea");
        assert!(p.get("public").is_none());
        assert_ne!(p["private"], false);
    }

    #[test]
    fn parse_device_start_and_poll() {
        let start = serde_json::json!({
            "device_code": "keep-secret",
            "user_code": "WDJB-MJHT",
            "verification_uri": "https://github.com/login/device",
            "expires_in": 900,
            "interval": 5
        });
        let (ui, sess) = parse_device_start(&start).unwrap();
        assert_eq!(ui.user_code, "WDJB-MJHT");
        assert_eq!(sess.device_code, "keep-secret");
        assert_eq!(
            parse_device_poll(&serde_json::json!({"error": "authorization_pending"})),
            DevicePoll::Pending
        );
        assert_eq!(
            parse_device_poll(&serde_json::json!({"error": "slow_down"})),
            DevicePoll::SlowDown
        );
        assert_eq!(
            parse_device_poll(&serde_json::json!({"error": "access_denied"})),
            DevicePoll::Denied
        );
        assert_eq!(
            parse_device_poll(&serde_json::json!({"error": "expired_token"})),
            DevicePoll::Expired
        );
        match parse_device_poll(&serde_json::json!({"access_token": "gho_secret"})) {
            DevicePoll::SignedIn(t) => {
                assert_eq!(t.token, "gho_secret");
                assert_eq!(t.source, "device");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parse_created_repo_rejects_public() {
        let public = serde_json::json!({
            "name": "oops",
            "private": false,
            "html_url": "https://github.com/x/oops",
            "clone_url": "https://github.com/x/oops.git"
        });
        let err = parse_created_repo(&public).unwrap_err();
        assert!(matches!(err, Error::PublicForbidden));
        let private = serde_json::json!({
            "name": "ember-sea",
            "private": true,
            "html_url": "https://github.com/ada/ember-sea",
            "clone_url": "https://github.com/ada/ember-sea.git"
        });
        let repo = parse_created_repo(&private).unwrap();
        assert!(repo.private);
        assert_eq!(repo.clone_url, "https://github.com/ada/ember-sea.git");
    }

    #[test]
    fn file_store_roundtrip_and_mode() {
        let dir = tmp();
        let store = FileTokenStore::new(dir.join("github-token.json"));
        assert!(store.load().unwrap().is_none());
        store
            .save(&GithubToken {
                token: "gho_test".into(),
                login: Some("ada".into()),
                source: "pat".into(),
            })
            .unwrap();
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(loaded.login.as_deref(), Some("ada"));
        assert_eq!(loaded.token, "gho_test");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("github-token.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        store.clear().unwrap();
        assert!(store.load().unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn debug_redacts_token() {
        let t = GithubToken {
            token: "gho_secret_value".into(),
            login: Some("ada".into()),
            source: "pat".into(),
        };
        let s = format!("{t:?}");
        assert!(!s.contains("gho_secret_value"));
        assert!(s.contains("ada"));
    }

    #[test]
    fn android_save_token_skips_plaintext_file() {
        let dir = tmp();
        let path = dir.join("github-token.json");
        let tok = GithubToken {
            token: "gho_android".into(),
            login: Some("ada".into()),
            source: "pat".into(),
        };
        let packed = serde_json::to_string(&tok).unwrap();
        aa_secrets::save_on(
            aa_secrets::Platform::Android,
            "github-token-android-test",
            &packed,
            &path,
        )
        .unwrap();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
