//! `chats/imported/` listing and Rust-owned `chats/index.json`.
//!
//! Job session JSONL may be staged under app-data; on job_end we move it here.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use aa_ipc::{ChatIndex, ChatSession, ImportedChat};
use nw_format::{atomic_write, atomic_write_str};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::json::chats_to_canonical_json;
use crate::open::OpenUniverse;

const INDEX: &str = "chats/index.json";
const IMPORTED: &str = "chats/imported";

const SECRET_PREFIXES: &[&str] = &["xai-", "sk-", "ghp_", "github_pat_", "AKIA"];

/// Staging JSONL for one job. Appends are flushed so abort can adopt the file.
pub struct SessionLog {
    path: PathBuf,
    file: Mutex<File>,
}

impl SessionLog {
    pub fn create(dir: &Path, job_id: &str) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(format!("{job_id}.jsonl"));
        let file = File::create(&path)?;
        Ok(Self {
            path,
            file: Mutex::new(file),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn append_json(&self, value: &Value) {
        let line = redact_secrets(&value.to_string());
        let Ok(mut file) = self.file.lock() else {
            return;
        };
        let _ = writeln!(file, "{line}");
        let _ = file.flush();
    }
}

/// Strip known key and token prefixes. Scene text is kept.
pub fn redact_secrets(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while !rest.is_empty() {
        let hit = SECRET_PREFIXES
            .iter()
            .find(|p| rest.starts_with(*p))
            .copied();
        if let Some(prefix) = hit {
            out.push_str("[redacted]");
            rest = &rest[prefix.len()..];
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

pub fn list_imported(open: &OpenUniverse) -> Result<Vec<ImportedChat>> {
    let dir = open.root().join(IMPORTED);
    let mut out = Vec::new();
    if !dir.is_dir() {
        return Ok(out);
    }
    let mut names: Vec<_> = fs::read_dir(&dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n != ".gitkeep")
        })
        .collect();
    names.sort();
    for path in names {
        let rel = path
            .strip_prefix(open.root())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("chat")
            .to_string();
        out.push(ImportedChat { path: rel, name });
    }
    Ok(out)
}

pub fn record_session(open: &OpenUniverse, file: &str, job: &str, tag: &str) -> Result<ChatIndex> {
    let mut idx = load_index(open)?;
    idx.sessions.retain(|s| s.file != file);
    idx.sessions.push(ChatSession {
        file: file.to_string(),
        job: job.to_string(),
        tag: tag.to_string(),
        produced_accepted_canon: false,
    });
    write_index(open, &idx)?;
    Ok(idx)
}

/// Move a staging JSONL into `chats/` and tag it. Staging path may be outside
/// the universe (app-data `sessions-staging`). The staging file goes only once
/// the copy is on disk and indexed; removing it is best effort.
pub fn adopt_staging(open: &OpenUniverse, staging: &Path, job: &str) -> Result<String> {
    if !staging.is_file() {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("staging session missing: {}", staging.display()),
        )));
    }
    let name = staging
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::InvalidName)?;
    if !name.ends_with(".jsonl") {
        return Err(Error::InvalidName);
    }
    let rel = format!("chats/{name}");
    let dest = open.jail.resolve(&rel)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    atomic_write(&dest, &fs::read(staging)?)?;
    record_session(open, &rel, job, "research")?;
    let _ = fs::remove_file(staging);
    Ok(rel)
}

/// How long a transcript that never reached a universe is kept.
const STAGING_KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Remove job transcripts earlier versions, crashes, and failed copies left in
/// `staging`: those a universe in `universes_dir` already holds in full, and
/// those not written to for 30 days. A running job's file, in this or another
/// copy of the app, is neither. Best effort.
pub fn sweep_staging(staging: &Path, universes_dir: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(staging) else {
        return;
    };
    let chats: Vec<PathBuf> = fs::read_dir(universes_dir)
        .map(|dirs| dirs.flatten().map(|d| d.path().join("chats")).collect())
        .unwrap_or_default();
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name
            .to_str()
            .is_some_and(|n| n.starts_with("job_") && n.ends_with(".jsonl"))
        {
            continue;
        }
        // Not through a link: `DirEntry::metadata` does not follow one.
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let expired = meta
            .modified()
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age > STAGING_KEPT);
        let copied = || {
            meta.len() > 0
                && chats.iter().any(|dir| {
                    fs::metadata(dir.join(&name))
                        .is_ok_and(|copy| copy.is_file() && copy.len() == meta.len())
                })
        };
        if expired || copied() {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Drop one session row from `chats/index.json` (the file is already gone).
pub fn forget_session(open: &OpenUniverse, file: &str) -> Result<()> {
    let mut idx = load_index(open)?;
    let before = idx.sessions.len();
    idx.sessions.retain(|s| s.file != file);
    if idx.sessions.len() != before {
        write_index(open, &idx)?;
    }
    Ok(())
}

fn load_index(open: &OpenUniverse) -> Result<ChatIndex> {
    let path = open.root().join(INDEX);
    if !path.is_file() {
        return Ok(ChatIndex {
            schema_version: 1,
            sessions: vec![],
        });
    }
    let text = fs::read_to_string(&path)?;
    let idx: ChatIndex = serde_json::from_str(&text).map_err(|e| Error::Json(e.to_string()))?;
    if idx.schema_version != 1 {
        return Err(Error::UnsupportedSchema(idx.schema_version));
    }
    Ok(idx)
}

fn write_index(open: &OpenUniverse, idx: &ChatIndex) -> Result<()> {
    let text = chats_to_canonical_json(idx)?;
    let path = open.jail.resolve(INDEX)?;
    atomic_write_str(path, &text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{close, create};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> std::path::PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-chats-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn list_imported_skips_gitkeep() {
        let parent = tmp();
        let open = create(&parent, "Chats").unwrap();
        let imported = open.root().join("chats/imported/pantser.txt");
        fs::write(&imported, "hello from chat\n").unwrap();
        let list = list_imported(&open).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].path, "chats/imported/pantser.txt");
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn adopt_staging_copies_and_indexes() {
        let parent = tmp();
        let open = create(&parent, "Chats").unwrap();
        let staging = parent.join("ses.jsonl");
        fs::write(&staging, "{\"type\":\"session\"}\n").unwrap();
        let rel = adopt_staging(&open, &staging, "extract").unwrap();
        assert_eq!(rel, "chats/ses.jsonl");
        assert!(!staging.exists());
        assert!(open.root().join(&rel).is_file());
        let idx = load_index(&open).unwrap();
        assert_eq!(idx.sessions.len(), 1);
        assert_eq!(idx.sessions[0].job, "extract");
        assert_eq!(idx.sessions[0].tag, "research");
        let text = fs::read_to_string(open.root().join("chats/index.json")).unwrap();
        assert!(text.contains("\"schemaVersion\": 1"));
        assert!(text.find("\"file\"").unwrap() < text.find("\"job\"").unwrap());
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_failed_copy_keeps_the_staging_file() {
        let parent = tmp();
        let open = create(&parent, "Chats").unwrap();
        let staging = parent.join("ses.jsonl");
        fs::write(&staging, "{}\n").unwrap();
        // A folder where the copy belongs makes the write fail.
        fs::create_dir_all(open.root().join("chats/ses.jsonl/x")).unwrap();
        assert!(adopt_staging(&open, &staging, "extract").is_err());
        assert!(staging.is_file());
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn sweep_takes_copied_and_old_transcripts_only() {
        let parent = tmp();
        let staging = parent.join("staging");
        let universes = parent.join("universes");
        let chats = universes.join("u1/chats");
        fs::create_dir_all(&staging).unwrap();
        fs::create_dir_all(&chats).unwrap();
        let put = |name: &str, text: &str| fs::write(staging.join(name), text).unwrap();
        put("job_copied.jsonl", "abc\n");
        fs::write(chats.join("job_copied.jsonl"), "abc\n").unwrap();
        put("job_partial.jsonl", "abc\ndef\n");
        fs::write(chats.join("job_partial.jsonl"), "abc\n").unwrap();
        put("job_running.jsonl", "abc\n");
        put("job_just_started.jsonl", "");
        put("notes.jsonl", "mine\n");
        let left = || {
            let mut names: Vec<String> = fs::read_dir(&staging)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        let now = SystemTime::now();
        sweep_staging(&staging, &universes, now);
        assert_eq!(
            left(),
            [
                "job_just_started.jsonl",
                "job_partial.jsonl",
                "job_running.jsonl",
                "notes.jsonl"
            ]
        );
        sweep_staging(&staging, &universes, now + STAGING_KEPT * 2);
        assert_eq!(left(), ["notes.jsonl"]);
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn session_log_adopts_events_and_redacts_secrets() {
        let parent = tmp();
        let open = create(&parent, "Chats").unwrap();
        let log = SessionLog::create(&parent.join("staging"), "job_1").unwrap();
        log.append_json(&serde_json::json!({"type":"user","text":"Mara has a sister"}));
        log.append_json(&serde_json::json!({"type":"text_delta","delta":"noted"}));
        log.append_json(&serde_json::json!({"type":"tool_start","toolName":"read"}));
        log.append_json(&serde_json::json!({"type":"patch_enqueued","patchId":"pat_1"}));
        log.append_json(&serde_json::json!({
            "type": "error",
            "message": "rejected xai-secretkey and ghp_abcdefghijklmnopqrstuvwxyz and AKIAEXAMPLEKEY"
        }));
        log.append_json(&serde_json::json!({"type":"job_end","reason":"failed"}));
        let rel = adopt_staging(&open, log.path(), "extract").unwrap();
        assert_eq!(rel, "chats/job_1.jsonl");
        let text = fs::read_to_string(open.root().join(&rel)).unwrap();
        assert!(text.contains("Mara has a sister"), "{text}");
        assert!(text.contains("text_delta"), "{text}");
        assert!(text.contains("\"toolName\":\"read\""), "{text}");
        assert!(text.contains("pat_1"), "{text}");
        assert!(text.contains("\"reason\":\"failed\""), "{text}");
        assert!(!text.contains("xai-secretkey"), "{text}");
        assert!(!text.contains("ghp_abcdefghijklmnopqrstuvwxyz"), "{text}");
        assert!(!text.contains("AKIAEXAMPLEKEY"), "{text}");
        assert!(text.contains("[redacted]"), "{text}");
        let idx = load_index(&open).unwrap();
        assert_eq!(idx.sessions[0].file, "chats/job_1.jsonl");
        assert_eq!(idx.sessions[0].tag, "research");
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }
}
