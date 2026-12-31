//! Local diagnostics: redacted JSONL log + in-process metrics.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use aa_ipc::{DiagMetrics, DiagSnapshot};
use serde_json::json;

const MAX_BYTES: u64 = 5 * 1024 * 1024;
const KEEP: usize = 3;
const RING: usize = 200;

#[derive(Default)]
struct Counters {
    jobs: AtomicU64,
    job_ms: AtomicU64,
    apply_ok: AtomicU64,
    apply_fail: AtomicU64,
    sync_conflicts: AtomicU64,
    nwx_errors: AtomicU64,
    sidecar_restarts: AtomicU64,
    mcp_calls: AtomicU64,
    mcp_errors: AtomicU64,
}

pub struct Diag {
    dir: Mutex<Option<PathBuf>>,
    lines: Mutex<Vec<String>>,
    counters: Counters,
}

impl Diag {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            dir: Mutex::new(None),
            lines: Mutex::new(Vec::new()),
            counters: Counters::default(),
        })
    }

    pub fn set_log_dir(&self, dir: PathBuf) {
        let _ = fs::create_dir_all(&dir);
        if let Ok(mut g) = self.dir.lock() {
            *g = Some(dir);
        }
    }

    pub fn redact(&self, line: &str) -> String {
        redact(line)
    }

    pub fn info(&self, event: &str, message: &str) {
        self.write("info", event, message);
    }

    pub fn warn(&self, event: &str, message: &str) {
        self.write("warn", event, message);
    }

    fn write(&self, level: &str, event: &str, message: &str) {
        let safe = self.redact(message);
        let line = json!({
            "level": level,
            "event": event,
            "message": safe,
        })
        .to_string();
        if let Ok(mut ring) = self.lines.lock() {
            ring.push(line.clone());
            let extra = ring.len().saturating_sub(RING);
            if extra > 0 {
                ring.drain(0..extra);
            }
        }
        if let Ok(g) = self.dir.lock() {
            if let Some(dir) = g.as_ref() {
                let _ = append_rotated(dir, &line);
            }
        }
    }

    pub fn snapshot(&self) -> DiagSnapshot {
        let lines = self.lines.lock().map(|g| g.clone()).unwrap_or_default();
        DiagSnapshot {
            lines,
            metrics: DiagMetrics {
                jobs: self.counters.jobs.load(Ordering::Relaxed),
                job_ms: self.counters.job_ms.load(Ordering::Relaxed),
                apply_ok: self.counters.apply_ok.load(Ordering::Relaxed),
                apply_fail: self.counters.apply_fail.load(Ordering::Relaxed),
                sync_conflicts: self.counters.sync_conflicts.load(Ordering::Relaxed),
                nwx_errors: self.counters.nwx_errors.load(Ordering::Relaxed),
                sidecar_restarts: self.counters.sidecar_restarts.load(Ordering::Relaxed),
                mcp_calls: self.counters.mcp_calls.load(Ordering::Relaxed),
                mcp_errors: self.counters.mcp_errors.load(Ordering::Relaxed),
            },
        }
    }

    pub fn job_ended(&self, ms: u64) {
        self.counters.jobs.fetch_add(1, Ordering::Relaxed);
        self.counters.job_ms.fetch_add(ms, Ordering::Relaxed);
    }

    pub fn apply_ok(&self) {
        self.counters.apply_ok.fetch_add(1, Ordering::Relaxed);
    }

    pub fn apply_fail(&self) {
        self.counters.apply_fail.fetch_add(1, Ordering::Relaxed);
    }

    pub fn sync_conflicts(&self, n: u64) {
        self.counters.sync_conflicts.fetch_add(n, Ordering::Relaxed);
    }

    pub fn nwx_error(&self) {
        self.counters.nwx_errors.fetch_add(1, Ordering::Relaxed);
    }

    /// The desktop listener bumps this. Android builds the counter and does not listen.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub fn mcp_call(&self) {
        self.counters.mcp_calls.fetch_add(1, Ordering::Relaxed);
    }

    /// The desktop listener bumps this. Android builds the counter and does not listen.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub fn mcp_error(&self) {
        self.counters.mcp_errors.fetch_add(1, Ordering::Relaxed);
    }
}

const PREFIXES: &[&str] = &["xai-", "sk-", "ghp_", "github_pat_", "AKIA", "aamcp_"];

pub fn redact(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while !rest.is_empty() {
        let mut hit = None;
        for p in PREFIXES {
            if rest.starts_with(p) {
                hit = Some(*p);
                break;
            }
        }
        if let Some(p) = hit {
            out.push_str("[redacted]");
            rest = &rest[p.len()..];
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .unwrap_or(rest.len());
            rest = &rest[end..];
        } else {
            let Some(ch) = rest.chars().next() else {
                break;
            };
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

fn append_rotated(dir: &Path, line: &str) -> std::io::Result<()> {
    let path = dir.join("authorassist.log");
    if path.is_file() {
        if let Ok(meta) = fs::metadata(&path) {
            if meta.len() > MAX_BYTES {
                rotate(dir)?;
            }
        }
    }
    let mut f = OpenOptions::new().create(true).append(true).open(&path)?;
    writeln!(f, "{line}")?;
    Ok(())
}

fn rotate(dir: &Path) -> std::io::Result<()> {
    let newest = dir.join("authorassist.log");
    for i in (1..KEEP).rev() {
        let from = dir.join(format!("authorassist.log.{i}"));
        let to = dir.join(format!("authorassist.log.{}", i + 1));
        if from.exists() {
            let _ = fs::remove_file(&to);
            fs::rename(&from, &to)?;
        }
    }
    let first = dir.join("authorassist.log.1");
    let _ = fs::remove_file(&first);
    if newest.exists() {
        fs::rename(&newest, first)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_keys_and_tokens() {
        let s = redact(
            "key xai-abcDEF123 sk-proj-zzz ghp_aaaa github_pat_bbbb AKIAIOSFODNN7EXAMPLE done",
        );
        assert!(!s.contains("abcDEF123"), "{s}");
        assert!(!s.contains("sk-proj"), "{s}");
        assert!(!s.contains("ghp_aaaa"), "{s}");
        assert!(!s.contains("github_pat_bbbb"), "{s}");
        assert!(!s.contains("AKIAIOSFODNN7EXAMPLE"), "{s}");
        assert!(s.contains("[redacted]"), "{s}");
        let token = "token aamcp_0123456789abcdef0123456789abcdef done";
        let redacted = redact(token);
        assert!(!redacted.contains("0123456789abcdef"), "{redacted}");
        assert!(redacted.contains("[redacted]"), "{redacted}");
    }
}
