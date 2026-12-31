//! Cached provider context lengths (issue #473).
//!
//! The file lives in the app config directory, beside the writer's settings.
//! It is not the replica and it is not the writer's override. A fetch runs
//! when the panel asks for the window and when a message is sent. The preview
//! reads the cache and does not call the provider.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::llm::Prefs;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// A cached length the provider published. A miss, a confirmed absence, and a
/// failed call leave the built-in table or the guess to decide.
pub fn published(dir: &Path, provider: &str, model: &str) -> Option<u64> {
    match aa_agent::cached_window(dir, provider, model, now()) {
        aa_agent::CachedWindow::Reported(n) => Some(n),
        _ => None,
    }
}

/// Fetch when this provider can publish a length and the cache is stale.
/// A failure is stored and does not fail the caller.
pub async fn ensure(dir: &Path, prefs: &Prefs) {
    if !aa_agent::asks_for_window(&prefs.provider) || prefs.model_id.trim().is_empty() {
        return;
    }
    let now = now();
    if !matches!(
        aa_agent::cached_window(dir, &prefs.provider, &prefs.model_id, now),
        aa_agent::CachedWindow::Miss
    ) {
        return;
    }
    let query = match crate::llm::runtime(dir, prefs) {
        Ok(rt) => aa_agent::fetch_context_window(&rt).await,
        Err(_) => aa_agent::WindowQuery::Unreachable,
    };
    let _ = aa_agent::store_window_query(dir, &prefs.provider, &prefs.model_id, query, now);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> std::path::PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-limits-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_cached_report_is_the_published_window() {
        let dir = tmp();
        let at = now();
        aa_agent::store_window_query(
            &dir,
            "xai",
            "grok-test",
            aa_agent::WindowQuery::Reported(12_345),
            at,
        )
        .unwrap();
        assert_eq!(published(&dir, "xai", "grok-test"), Some(12_345));
        aa_agent::store_window_query(&dir, "xai", "unlisted", aa_agent::WindowQuery::Unlisted, at)
            .unwrap();
        assert_eq!(published(&dir, "xai", "unlisted"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
