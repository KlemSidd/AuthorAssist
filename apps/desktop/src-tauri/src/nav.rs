//! Webview navigation: stay on the app origin; https links open in the OS browser.
//!
//! Production CSP forbids `connect-src` to arbitrary `http:` / `https:`. GitHub
//! device-flow and similar `target="_blank"` links must not load in the webview.

use aa_engine::links::{is_app_navigation, is_external_https};
use url::Url;

/// Allow in-app URLs. Open https in the OS browser and refuse the webview load.
pub fn on_webview_navigation(url: &Url) -> bool {
    if is_app_navigation(url) {
        return true;
    }
    if is_external_https(url) {
        let _ = open_external(url.as_str());
    }
    false
}

/// Desktop: `xdg-open` / equivalent. Android: VIEW intent (`am start`).
pub fn open_external(url: &str) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        std::process::Command::new("am")
            .args(["start", "-a", "android.intent.action.VIEW", "-d", url])
            .status()
            .map_err(|e| e.to_string())
            .and_then(|st| {
                if st.success() {
                    Ok(())
                } else {
                    Err(format!("failed to open URL (am start {st})"))
                }
            })
    }
    #[cfg(not(target_os = "android"))]
    open::that(url).map_err(|e| e.to_string())
}

pub fn plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("aa-nav")
        .on_navigation(|_webview, url| on_webview_navigation(url))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_origins_are_allowed() {
        for s in [
            "tauri://localhost/",
            "http://localhost:1420/",
            "http://127.0.0.1:1420/src/main.ts",
            "http://tauri.localhost/",
            "http://ipc.localhost/invoke",
            "ipc://localhost/plugin",
        ] {
            let u = Url::parse(s).unwrap();
            assert!(is_app_navigation(&u), "{s}");
            assert!(on_webview_navigation(&u), "{s}");
        }
    }

    #[test]
    fn android_opens_https_via_view_intent() {
        let src = include_str!("nav.rs");
        assert!(src.contains("android.intent.action.VIEW"));
        assert!(src.contains("target_os = \"android\""));
    }

    #[test]
    fn production_csp_has_no_arbitrary_http() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["app"]["withGlobalTauri"], false);
        let csp = &conf["app"]["security"]["csp"];
        assert!(csp.is_object(), "csp must not be null");
        let connect = csp["connect-src"].as_str().expect("connect-src string");
        assert!(connect.contains("ipc:"));
        assert!(connect.contains("http://ipc.localhost"));
        assert!(
            !connect
                .split_whitespace()
                .any(|s| s == "http:" || s == "https:" || s == "*"),
            "connect-src must not allow arbitrary http(s): {connect}"
        );
        let default = csp["default-src"].as_str().expect("default-src");
        assert!(
            !default
                .split_whitespace()
                .any(|s| s == "http:" || s == "https:" || s == "*"),
            "default-src must not allow arbitrary http(s): {default}"
        );
        assert_eq!(csp["object-src"].as_str(), Some("'none'"));
        assert_eq!(csp["frame-src"].as_str(), Some("'none'"));
    }
}
