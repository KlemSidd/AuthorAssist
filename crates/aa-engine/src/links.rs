//! Which links the app opens in the OS browser. The webview stays on the app origin; an https
//! link elsewhere goes to the browser through [`crate::Host::open_url`].
//!
//! Production CSP forbids `connect-src` to arbitrary `http:` / `https:`. GitHub device-flow and
//! similar `target="_blank"` links must not load in the webview.

use url::Url;

use crate::host::Engine;

/// Origins the writing webview may navigate to (app protocol, IPC, Vite `devUrl`).
pub fn is_app_navigation(url: &Url) -> bool {
    match url.scheme() {
        "tauri" | "ipc" => true,
        "http" | "https" => matches!(
            url.host_str(),
            Some("localhost" | "127.0.0.1" | "[::1]" | "tauri.localhost" | "ipc.localhost")
        ),
        _ => false,
    }
}

pub fn is_external_https(url: &Url) -> bool {
    url.scheme() == "https" && !is_app_navigation(url)
}

/// `raw` parsed, if it is an https link outside the app origin.
pub fn external_https(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw).map_err(|e| e.to_string())?;
    if !is_external_https(&url) {
        return Err("only https URLs outside the app origin can be opened".into());
    }
    Ok(url)
}

/// Opens an https link outside the app origin in the OS browser.
pub fn open_https(engine: &Engine, raw: &str) -> Result<(), String> {
    let url = external_https(raw)?;
    engine.host().open_url(url.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Url {
        Url::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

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
            assert!(is_app_navigation(&parse(s)), "{s}");
        }
    }

    #[test]
    fn arbitrary_http_https_are_not_webview_navigations() {
        for s in [
            "http://example.com/",
            "https://evil.example/steal",
            "https://x.ai/v1/chat",
            "file:///etc/passwd",
            "javascript:alert(1)",
        ] {
            let u = parse(s);
            assert!(!is_app_navigation(&u), "{s}");
            assert_eq!(is_external_https(&u), u.scheme() == "https", "{s}");
        }
    }

    #[test]
    fn github_device_flow_is_external_https() {
        let u = parse("https://github.com/login/device");
        assert!(is_external_https(&u));
        assert!(!is_app_navigation(&u));
    }

    #[test]
    fn only_external_https_is_opened() {
        assert!(external_https("http://example.com").is_err());
        assert!(external_https("file:///tmp/x").is_err());
        assert!(external_https("http://localhost:1420/").is_err());
        assert!(external_https("not a url").is_err());
        assert!(external_https("https://github.com/login/device").is_ok());
    }
}
