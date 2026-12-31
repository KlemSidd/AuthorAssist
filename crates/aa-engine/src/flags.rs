//! App-data feature flags (`settings.flags.json`). Not universe canon.

use std::fs;
use std::path::{Path, PathBuf};

use aa_ipc::FeatureFlags;

const FILE: &str = "settings.flags.json";

fn path(app_config_dir: &Path) -> PathBuf {
    app_config_dir.join(FILE)
}

pub fn load(app_config_dir: &Path) -> FeatureFlags {
    let path = path(app_config_dir);
    let Ok(text) = fs::read_to_string(&path) else {
        return FeatureFlags::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save(app_config_dir: &Path, flags: &FeatureFlags) -> Result<FeatureFlags, String> {
    if flags.mcp_http_port < 1024 {
        return Err("The loopback HTTP port must be from 1024 through 65535.".into());
    }
    fs::create_dir_all(app_config_dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(flags).map_err(|e| e.to_string())? + "\n";
    fs::write(path(app_config_dir), text).map_err(|e| e.to_string())?;
    Ok(load(app_config_dir))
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
        std::env::temp_dir().join(format!("aa-flags-{}-{n}", std::process::id()))
    }

    #[test]
    fn missing_file_is_all_on() {
        let dir = tmp();
        let f = load(&dir);
        assert!(f.jobs_enabled && f.workshop_enabled && f.github_easy_button);
        assert!(!f.mcp_server && !f.mcp_client && !f.mcp_server_http);
        assert_eq!(f.mcp_http_port, aa_ipc::MCP_HTTP_PORT_DEFAULT);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn roundtrip_and_partial_json() {
        let dir = tmp();
        fs::create_dir_all(&dir).unwrap();
        save(
            &dir,
            &FeatureFlags {
                jobs_enabled: false,
                workshop_enabled: true,
                github_easy_button: false,
                mcp_server: true,
                mcp_client: false,
                mcp_server_http: false,
                mcp_http_port: aa_ipc::MCP_HTTP_PORT_DEFAULT,
                story_chat_enabled: true,
            },
        )
        .unwrap();
        let got = load(&dir);
        assert!(!got.jobs_enabled);
        assert!(got.workshop_enabled);
        assert!(!got.github_easy_button);
        assert!(got.mcp_server);
        assert!(!got.mcp_client);
        assert!(!got.mcp_server_http);
        assert_eq!(got.mcp_http_port, aa_ipc::MCP_HTTP_PORT_DEFAULT);
        let text = fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(text.contains("\"jobsEnabled\": false"));
        assert!(text.ends_with('\n'));
        fs::write(dir.join(FILE), "{}\n").unwrap();
        let defaults = load(&dir);
        assert!(defaults.jobs_enabled && defaults.workshop_enabled && defaults.github_easy_button);
        assert!(!defaults.mcp_server && !defaults.mcp_client && !defaults.mcp_server_http);
        assert_eq!(defaults.mcp_http_port, aa_ipc::MCP_HTTP_PORT_DEFAULT);
        let refused = save(
            &dir,
            &FeatureFlags {
                mcp_http_port: 80,
                ..FeatureFlags::default()
            },
        )
        .unwrap_err();
        assert!(refused.contains("1024"), "{refused}");
        let _ = fs::remove_dir_all(&dir);
    }
}
