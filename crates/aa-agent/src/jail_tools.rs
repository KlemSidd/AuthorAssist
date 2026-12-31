//! Jailed `read` / `grep` / `find` / `ls`. Overlay JSON only via `compendium_as_of`.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use universe::PathJail;

use crate::glob::glob_match;
use crate::host::JobHost;

pub const MAX_READ_BYTES: u64 = 256 * 1024;
pub const GREP_LIMIT: usize = 100;
pub const FIND_LIMIT: usize = 1000;
pub const LS_LIMIT: usize = 500;
/// A model-driven grep never loads a larger file. The walk reports the skip.
pub const GREP_MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

const SKIP_DIRS: &[&str] = &[".git", "node_modules", ".pi", ".authorassist"];

/// Story chat sessions (design § Story chat). A past model answer is never a
/// source a later job or an outside agent reads as fact.
pub const HIDDEN_PREFIX: &str = "chats/story";

pub fn hidden_rel(rel: &str) -> bool {
    let posix = rel.replace('\\', "/");
    let posix = posix.trim_start_matches("./").trim_end_matches('/');
    posix == HIDDEN_PREFIX || posix.starts_with("chats/story/")
}

/// App internals and story sessions. No jailed tool reads or lists them.
fn denied_rel(rel: &str) -> bool {
    let posix = rel.replace('\\', "/");
    hidden_rel(&posix)
        || posix
            .trim_start_matches("./")
            .trim_end_matches('/')
            .split('/')
            .any(|part| SKIP_DIRS.contains(&part))
}

const HIDDEN_MESSAGE: &str = "chats/story/ holds story chat sessions and is not readable";

#[derive(Clone)]
pub struct JailedRead {
    pub host: JobHost,
}

#[derive(Clone)]
pub struct JailedGrep {
    pub host: JobHost,
}

#[derive(Clone)]
pub struct JailedFind {
    pub host: JobHost,
}

#[derive(Clone)]
pub struct JailedLs {
    pub host: JobHost,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReadArgs {
    pub path: String,
    #[serde(default)]
    pub offset: Option<u32>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GrepArgs {
    pub pattern: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub glob: Option<String>,
    #[serde(default, alias = "ignoreCase")]
    pub ignore_case: Option<bool>,
    #[serde(default)]
    pub literal: Option<bool>,
    #[serde(default)]
    pub context: Option<u32>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FindArgs {
    pub pattern: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LsArgs {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

pub fn execute_read(host: &JobHost, args: &ReadArgs) -> String {
    let jail = &host.jail;
    let abs = match jail.resolve(&args.path) {
        Ok(p) => p,
        Err(e) => return e.to_string(),
    };
    let rel = match rel_posix(jail, &abs) {
        Ok(r) => r,
        Err(e) => return e,
    };
    if hidden_rel(&rel) {
        return HIDDEN_MESSAGE.into();
    }
    if denied_rel(&rel) {
        return format!("{rel} is app data and is not readable");
    }
    if blocked_compendium_rel(jail, &rel, &host.explicit_set()) {
        return "use compendium_as_of for Compendium overlay JSON; includeInAi: false is hidden"
            .into();
    }
    if blocked_pending_patch(jail, &rel) {
        return "that proposal holds a page hidden from AI".into();
    }
    let st = match fs::metadata(&abs) {
        Ok(s) => s,
        Err(e) => return e.to_string(),
    };
    if !st.is_file() {
        return format!("Not a file: {}", args.path);
    }
    if st.len() > MAX_READ_BYTES {
        let file = match fs::File::open(&abs) {
            Ok(f) => f,
            Err(e) => return e.to_string(),
        };
        let buf = match read_capped(file, MAX_READ_BYTES) {
            Ok(b) => b,
            Err(e) => return e.to_string(),
        };
        let text = String::from_utf8_lossy(&buf);
        return format!("{text}\n\n[Truncated at {MAX_READ_BYTES} bytes]");
    }
    let text = match fs::read_to_string(&abs) {
        Ok(t) => t,
        Err(e) => return e.to_string(),
    };
    // The full file, before any offset or limit. A truncated read does not record.
    host.note_read(&rel, universe::content_hash(&text));
    let all: Vec<&str> = text.split('\n').collect();
    let start = args
        .offset
        .map(|o| o.saturating_sub(1) as usize)
        .unwrap_or(0);
    if start >= all.len() {
        return format!(
            "Offset {:?} is beyond end of file ({} lines)",
            args.offset,
            all.len()
        );
    }
    let slice = if let Some(lim) = args.limit {
        let end = (start + lim as usize).min(all.len());
        all.get(start..end).unwrap_or(&[])
    } else {
        all.get(start..).unwrap_or(&[])
    };
    slice.join("\n")
}

/// Read at most `cap` bytes from `r`. Never buffers the rest of the stream.
fn read_capped<R: Read>(r: R, cap: u64) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(cap.min(MAX_READ_BYTES) as usize);
    r.take(cap).read_to_end(&mut buf)?;
    Ok(buf)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrepHit {
    pub path: String,
    pub line: u32,
    pub snippet: String,
}

/// Grep hits under the jail. `skip` gets each replica-relative POSIX path and
/// returns true to leave that file out (the MCP server drops books whose grant
/// is off).
pub fn grep_hits(
    jail: &PathJail,
    args: &GrepArgs,
    explicit: &HashSet<String>,
    skip: &dyn Fn(&str) -> bool,
) -> Result<Vec<GrepHit>, String> {
    grep_hits_counted(jail, args, explicit, skip).map(|(hits, _skipped)| hits)
}

fn grep_hits_counted(
    jail: &PathJail,
    args: &GrepArgs,
    explicit: &HashSet<String>,
    skip: &dyn Fn(&str) -> bool,
) -> Result<(Vec<GrepHit>, usize), String> {
    let start = jail
        .resolve(args.path.as_deref().unwrap_or("."))
        .map_err(|e| e.to_string())?;
    let source = if args.literal.unwrap_or(false) {
        regex::escape(&args.pattern)
    } else {
        args.pattern.clone()
    };
    let mut builder = regex::RegexBuilder::new(&source);
    builder.case_insensitive(args.ignore_case.unwrap_or(false));
    let rx = builder
        .build()
        .map_err(|e| format!("invalid pattern: {e}"))?;
    let limit = args.limit.map(|n| n.max(1) as usize).unwrap_or(GREP_LIMIT);
    let mut hits = Vec::new();
    let mut skipped = 0usize;
    walk_files(jail, &start, &mut |abs, rel| {
        if hits.len() >= limit || skip(rel) {
            return;
        }
        if blocked_compendium_rel(jail, rel, explicit) || blocked_pending_patch(jail, rel) {
            return;
        }
        if let Some(g) = &args.glob {
            if !glob_match(rel, g) {
                return;
            }
        }
        let Ok(meta) = fs::metadata(abs) else {
            return;
        };
        if meta.len() > GREP_MAX_FILE_BYTES {
            skipped += 1;
            return;
        }
        let buf = match fs::File::open(abs).and_then(|f| read_capped(f, GREP_MAX_FILE_BYTES)) {
            Ok(b) => b,
            Err(_) => return,
        };
        if buf.contains(&0) {
            return;
        }
        let text = String::from_utf8_lossy(&buf);
        for (i, line) in text.split('\n').enumerate() {
            if hits.len() >= limit {
                break;
            }
            if !rx.is_match(line) {
                continue;
            }
            let mut snippet = line.trim().to_string();
            if snippet.chars().count() > 160 {
                snippet = snippet.chars().take(160).collect();
            }
            hits.push(GrepHit {
                path: rel.to_string(),
                line: (i + 1) as u32,
                snippet,
            });
        }
    });
    Ok((hits, skipped))
}

pub fn execute_grep(host: &JobHost, args: &GrepArgs) -> String {
    execute_grep_filtered(host, args, &|_| false)
}

/// [`execute_grep`] that leaves out every file for which `skip(rel)` is true.
pub fn execute_grep_filtered(
    host: &JobHost,
    args: &GrepArgs,
    skip: &dyn Fn(&str) -> bool,
) -> String {
    let limit = args.limit.map(|n| n.max(1) as usize).unwrap_or(GREP_LIMIT);
    match grep_hits_counted(&host.jail, args, &host.explicit_set(), skip) {
        Err(e) => e,
        Ok((hits, skipped)) => {
            let mut text = if hits.is_empty() {
                "No matches found".to_string()
            } else {
                hits.iter()
                    .map(|h| format!("{}:{}: {}", h.path, h.line, h.snippet))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            if hits.len() >= limit {
                text.push_str(&format!("\n\n[{limit} matches limit reached]"));
            }
            if skipped > 0 {
                let files = if skipped == 1 { "file" } else { "files" };
                text.push_str(&format!("\n\n[skipped {skipped} {files} over 4 MiB]"));
            }
            text
        }
    }
}

pub fn execute_find(host: &JobHost, args: &FindArgs) -> String {
    execute_find_filtered(host, args, &|_| false)
}

/// [`execute_find`] that leaves out every file for which `skip(rel)` is true.
pub fn execute_find_filtered(
    host: &JobHost,
    args: &FindArgs,
    skip: &dyn Fn(&str) -> bool,
) -> String {
    let jail = &host.jail;
    let start = match jail.resolve(args.path.as_deref().unwrap_or(".")) {
        Ok(p) => p,
        Err(e) => return e.to_string(),
    };
    let limit = args.limit.map(|n| n.max(1) as usize).unwrap_or(FIND_LIMIT);
    let explicit = host.explicit_set();
    let mut hits = Vec::new();
    walk_files(jail, &start, &mut |_abs, rel| {
        if hits.len() >= limit || skip(rel) {
            return;
        }
        if blocked_compendium_rel(jail, rel, &explicit) || blocked_pending_patch(jail, rel) {
            return;
        }
        let base = rel.rsplit('/').next().unwrap_or(rel);
        if glob_match(rel, &args.pattern) || glob_match(base, &args.pattern) {
            hits.push(rel.to_string());
        }
    });
    if hits.is_empty() {
        return "No files found matching pattern".into();
    }
    let mut text = hits.join("\n");
    if hits.len() >= limit {
        text.push_str(&format!("\n\n[{limit} results limit reached]"));
    }
    text
}

pub fn execute_ls(host: &JobHost, args: &LsArgs) -> String {
    let jail = &host.jail;
    let abs = match jail.resolve(args.path.as_deref().unwrap_or(".")) {
        Ok(p) => p,
        Err(e) => return e.to_string(),
    };
    let st = match fs::metadata(&abs) {
        Ok(s) => s,
        Err(e) => return e.to_string(),
    };
    if !st.is_dir() {
        return format!("Not a directory: {}", args.path.as_deref().unwrap_or("."));
    }
    let here = rel_posix(jail, &abs).unwrap_or_default();
    if hidden_rel(&here) {
        return HIDDEN_MESSAGE.into();
    }
    if denied_rel(&here) {
        return format!("{here} is app data and is not readable");
    }
    let limit = args.limit.map(|n| n.max(1) as usize).unwrap_or(LS_LIMIT);
    let mut names: Vec<String> = match fs::read_dir(&abs) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect(),
        Err(e) => return e.to_string(),
    };
    names.sort_by_key(|a| a.to_lowercase());
    let mut rows = Vec::new();
    let mut truncated = false;
    for name in &names {
        let child = abs.join(name);
        if jail.resolve(&child).is_err() {
            continue;
        }
        if rel_posix(jail, &child).is_ok_and(|r| denied_rel(&r)) {
            continue;
        }
        if rows.len() >= limit {
            truncated = true;
            break;
        }
        let suffix = fs::metadata(&child)
            .ok()
            .map(|s| if s.is_dir() { "/" } else { "" })
            .unwrap_or("");
        rows.push(format!("{name}{suffix}"));
    }
    if rows.is_empty() {
        return "(empty directory)".into();
    }
    let mut text = rows.join("\n");
    if truncated {
        text.push_str(&format!("\n\n[{limit} entries limit reached]"));
    }
    text
}

pub fn blocked_compendium_rel(
    jail: &PathJail,
    rel: &str,
    explicit: &std::collections::HashSet<String>,
) -> bool {
    let posix = rel.replace('\\', "/");
    if !posix.starts_with("compendium/") {
        return false;
    }
    if posix.ends_with(".json") {
        return true;
    }
    if !posix.ends_with(".nwd") {
        return false;
    }
    let json_rel = posix.replacen(".nwd", ".json", 1);
    let Ok(abs) = jail.resolve(&json_rel) else {
        return false;
    };
    let Ok(text) = fs::read_to_string(abs) else {
        return false;
    };
    let Ok(entry) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    if entry.get("includeInAi") != Some(&serde_json::Value::Bool(false)) {
        return false;
    }
    let id = entry.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let slug = entry.get("slug").and_then(|v| v.as_str()).unwrap_or("");
    !explicit.contains(id) && !explicit.contains(slug)
}

/// True when `rel` is a Compendium page the agent may not read.
pub fn hidden_compendium_page(
    jail: &PathJail,
    rel: &str,
    explicit: &std::collections::HashSet<String>,
) -> bool {
    let posix = rel.replace('\\', "/");
    if !posix.starts_with("compendium/") {
        return false;
    }
    let json_rel = if posix.ends_with(".nwd") {
        posix.replacen(".nwd", ".json", 1)
    } else if posix.ends_with(".json") {
        posix
    } else {
        return false;
    };
    let Ok(abs) = jail.resolve(&json_rel) else {
        return false;
    };
    let Ok(text) = fs::read_to_string(abs) else {
        return false;
    };
    let Ok(entry) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    if entry.get("includeInAi") != Some(&serde_json::Value::Bool(false)) {
        return false;
    }
    let id = entry.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let slug = entry.get("slug").and_then(|v| v.as_str()).unwrap_or("");
    !explicit.contains(id) && !explicit.contains(slug)
}

/// A pending patch that holds text for a page the agent may not read.
pub fn blocked_pending_patch(jail: &PathJail, rel: &str) -> bool {
    let posix = rel.replace('\\', "/");
    if !posix.starts_with("patches/pending/") || !posix.ends_with(".json") {
        return false;
    }
    let Ok(abs) = jail.resolve(&posix) else {
        return false;
    };
    let Ok(text) = fs::read_to_string(abs) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    let Some(files) = value.get("files").and_then(|v| v.as_array()) else {
        return false;
    };
    let empty = std::collections::HashSet::new();
    files.iter().any(|file| {
        file.get("path")
            .and_then(|v| v.as_str())
            .is_some_and(|path| hidden_compendium_page(jail, path, &empty))
    })
}

fn rel_posix(jail: &PathJail, abs: &Path) -> Result<String, String> {
    abs.strip_prefix(jail.root())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .map_err(|_| format!("path escape: {}", abs.display()))
}

fn walk_files(jail: &PathJail, start: &Path, visit: &mut impl FnMut(&Path, &str)) {
    let Ok(start) = jail.resolve(start) else {
        return;
    };
    let Ok(st) = fs::metadata(&start) else {
        return;
    };
    if rel_posix(jail, &start).is_ok_and(|r| denied_rel(&r)) {
        return;
    }
    if st.is_file() {
        if let Ok(rel) = rel_posix(jail, &start) {
            visit(&start, &rel);
        }
        return;
    }
    if !st.is_dir() {
        return;
    }
    let mut seen = HashSet::new();
    seen.insert(start.clone());
    walk_dir(jail, &start, &mut seen, visit);
}

fn walk_dir(
    jail: &PathJail,
    dir: &Path,
    seen: &mut HashSet<PathBuf>,
    visit: &mut impl FnMut(&Path, &str),
) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for ent in rd.filter_map(|e| e.ok()) {
        let name = ent.file_name();
        let name_s = name.to_string_lossy();
        if SKIP_DIRS.contains(&name_s.as_ref()) {
            continue;
        }
        let child: PathBuf = dir.join(&name);
        let Ok(abs) = jail.resolve(&child) else {
            continue;
        };
        let Ok(st) = fs::metadata(&abs) else {
            continue;
        };
        if rel_posix(jail, &abs).is_ok_and(|r| denied_rel(&r)) {
            continue;
        }
        if st.is_dir() {
            if seen.insert(abs.clone()) {
                walk_dir(jail, &abs, seen, visit);
            }
        } else if st.is_file() {
            if let Ok(rel) = rel_posix(jail, &abs) {
                visit(&abs, &rel);
            }
        }
    }
}

#[cfg(test)]
mod hidden_tests {
    use super::*;

    #[test]
    fn story_sessions_are_hidden_from_every_read_tool() {
        let dir = std::env::temp_dir().join(format!(
            "aa-hidden-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("chats/story")).unwrap();
        fs::create_dir_all(dir.join("chats/imported")).unwrap();
        fs::write(dir.join("chats/story/story_1.jsonl"), "ANSWER-SENTINEL\n").unwrap();
        fs::write(dir.join("chats/imported/raw.txt"), "IMPORTED-SENTINEL\n").unwrap();
        let host = JobHost {
            jail: PathJail::new(&dir).unwrap(),
            explicit_ids: std::sync::Arc::new(vec![]),
            job: aa_ipc::JobName::Extract,
            session_id: "t".into(),
            enqueue: std::sync::Arc::new(|_| Err("no".into())),
            on_event: std::sync::Arc::new(|_| {}),
            reads: Default::default(),
        };
        let read = execute_read(
            &host,
            &ReadArgs {
                path: "chats/story/story_1.jsonl".into(),
                offset: None,
                limit: None,
            },
        );
        assert!(!read.contains("ANSWER-SENTINEL"), "{read}");
        let grep: GrepArgs =
            serde_json::from_value(serde_json::json!({ "pattern": "SENTINEL" })).unwrap();
        let hits = execute_grep(&host, &grep);
        assert!(
            !hits.contains("ANSWER-SENTINEL") && hits.contains("IMPORTED-SENTINEL"),
            "{hits}"
        );
        let find: FindArgs = serde_json::from_value(serde_json::json!({ "pattern": "*" })).unwrap();
        let found = execute_find(&host, &find);
        assert!(
            !found.contains("chats/story") && found.contains("chats/imported/raw.txt"),
            "{found}"
        );
        let ls: LsArgs = serde_json::from_value(serde_json::json!({ "path": "chats" })).unwrap();
        let listed = execute_ls(&host, &ls);
        assert!(
            !listed.contains("story") && listed.contains("imported"),
            "{listed}"
        );
        let ls: LsArgs =
            serde_json::from_value(serde_json::json!({ "path": "chats/story" })).unwrap();
        assert!(!execute_ls(&host, &ls).contains("story_1"));
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{EnqueueFn, EventFn, JobHost};
    use aa_ipc::JobName;
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-agent-jail-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn host(root: &Path) -> JobHost {
        let enqueue: EnqueueFn = Arc::new(|_| Ok("pat_x".into()));
        let on_event: EventFn = Arc::new(|_| {});
        JobHost {
            jail: PathJail::new(root).unwrap(),
            explicit_ids: Arc::new(vec![]),
            job: JobName::Extract,
            session_id: "s".into(),
            enqueue,
            on_event,
            reads: Default::default(),
        }
    }

    #[test]
    fn read_etc_passwd_denied() {
        let dir = tmp();
        fs::write(dir.join("ok.txt"), "hi\n").unwrap();
        let h = host(&dir);
        let out = execute_read(
            &h,
            &ReadArgs {
                path: "/etc/passwd".into(),
                offset: None,
                limit: None,
            },
        );
        assert!(
            out.contains("path escape")
                || out.contains("PathEscape")
                || out.to_lowercase().contains("escape"),
            "{out}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_app_data_auth_json_denied() {
        let dir = tmp();
        let outside = dir.join("app-data");
        fs::create_dir_all(&outside).unwrap();
        let auth = outside.join("auth.json");
        fs::write(&auth, "{\"apiKey\":\"secret\"}\n").unwrap();
        let uni = dir.join("uni");
        fs::create_dir_all(&uni).unwrap();
        fs::write(uni.join("universe.json"), "{}\n").unwrap();
        let h = host(&uni);
        let out = execute_read(
            &h,
            &ReadArgs {
                path: auth.display().to_string(),
                offset: None,
                limit: None,
            },
        );
        assert!(
            out.contains("path escape") || out.contains("escape") || out.contains("PathEscape"),
            "{out}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_inside_ok() {
        let dir = tmp();
        fs::write(dir.join("note.nwd"), "hello\n").unwrap();
        let h = host(&dir);
        let out = execute_read(
            &h,
            &ReadArgs {
                path: "note.nwd".into(),
                offset: None,
                limit: None,
            },
        );
        assert_eq!(out, "hello\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_over_cap_is_truncated() {
        let dir = tmp();
        let big = MAX_READ_BYTES as usize + 4096;
        fs::write(dir.join("big.nwd"), "a".repeat(big)).unwrap();
        let h = host(&dir);
        let out = execute_read(
            &h,
            &ReadArgs {
                path: "big.nwd".into(),
                offset: None,
                limit: None,
            },
        );
        let notice = format!("\n\n[Truncated at {MAX_READ_BYTES} bytes]");
        assert!(out.ends_with(&notice), "missing truncation notice");
        assert_eq!(out.len() - notice.len(), MAX_READ_BYTES as usize);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_huge_sparse_file_does_not_load_it_whole() {
        // 1 TiB sparse file: reading it whole fails (or never finishes).
        let dir = tmp();
        let f = fs::File::create(dir.join("huge.nwd")).unwrap();
        f.set_len(1 << 40).unwrap();
        drop(f);
        let h = host(&dir);
        let out = execute_read(
            &h,
            &ReadArgs {
                path: "huge.nwd".into(),
                offset: None,
                limit: None,
            },
        );
        let notice = format!("\n\n[Truncated at {MAX_READ_BYTES} bytes]");
        assert!(out.ends_with(&notice), "{}", &out[..out.len().min(200)]);
        assert_eq!(out.len() - notice.len(), MAX_READ_BYTES as usize);
        let _ = fs::remove_dir_all(&dir);
    }

    /// A reader that panics if asked for bytes past `limit`.
    struct Tripwire {
        served: u64,
        limit: u64,
    }

    impl Read for Tripwire {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            assert!(
                self.served + out.len() as u64 <= self.limit,
                "read past cap: served {} asked {}",
                self.served,
                out.len()
            );
            out.fill(b'x');
            self.served += out.len() as u64;
            Ok(out.len())
        }
    }

    #[test]
    fn read_capped_never_reads_past_cap() {
        let r = Tripwire {
            served: 0,
            limit: MAX_READ_BYTES,
        };
        let buf = read_capped(r, MAX_READ_BYTES).unwrap();
        assert_eq!(buf.len(), MAX_READ_BYTES as usize);
    }

    #[test]
    fn read_small_file_offset_and_limit_unchanged() {
        let dir = tmp();
        fs::write(dir.join("s.nwd"), "one\ntwo\nthree\nfour\n").unwrap();
        let h = host(&dir);
        let out = execute_read(
            &h,
            &ReadArgs {
                path: "s.nwd".into(),
                offset: Some(2),
                limit: Some(2),
            },
        );
        assert_eq!(out, "two\nthree");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn grep_hits_inside_the_book_and_denies_escape() {
        let dir = tmp();
        let uni = dir.join("uni");
        fs::create_dir_all(uni.join("books/wake/content")).unwrap();
        fs::write(
            uni.join("books/wake/content/aaa.nwd"),
            "line one\nthe lantern\n",
        )
        .unwrap();
        let outside = dir.join("outside.txt");
        fs::write(&outside, "secret lantern\n").unwrap();
        std::os::unix::fs::symlink(&outside, uni.join("books/wake/content/leak.nwd")).unwrap();
        let jail = PathJail::new(&uni).unwrap();
        let hits = grep_hits(
            &jail,
            &GrepArgs {
                pattern: "lantern".into(),
                path: Some("books/wake/content".into()),
                glob: Some("*.nwd".into()),
                ignore_case: Some(false),
                literal: Some(true),
                context: None,
                limit: None,
            },
            &std::collections::HashSet::new(),
            &|_| false,
        )
        .unwrap();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].path, "books/wake/content/aaa.nwd");
        assert_eq!(hits[0].line, 2);
        assert!(hits[0].snippet.contains("lantern"));
        assert!(hits.iter().all(|h| !h.path.contains("outside")));
        let err = grep_hits(
            &jail,
            &GrepArgs {
                pattern: "lantern".into(),
                path: Some("../outside.txt".into()),
                glob: None,
                ignore_case: None,
                literal: Some(true),
                context: None,
                limit: None,
            },
            &std::collections::HashSet::new(),
            &|_| false,
        )
        .unwrap_err();
        assert!(
            err.to_lowercase().contains("escape") || err.contains("PathEscape"),
            "{err}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_loop_does_not_recurse() {
        let dir = tmp();
        fs::create_dir_all(dir.join("books/wake/content")).unwrap();
        fs::write(dir.join("books/wake/content/a.nwd"), "lantern\n").unwrap();
        std::os::unix::fs::symlink("..", dir.join("books/wake/loop")).unwrap();
        let h = host(&dir);
        let found = execute_find(
            &h,
            &FindArgs {
                pattern: "*.nwd".into(),
                path: None,
                limit: None,
            },
        );
        assert_eq!(found.matches("a.nwd").count(), 1, "{found}");
        let grepped = execute_grep(
            &h,
            &GrepArgs {
                pattern: "lantern".into(),
                path: None,
                glob: None,
                ignore_case: None,
                literal: Some(true),
                context: None,
                limit: None,
            },
        );
        assert_eq!(grepped.matches("a.nwd").count(), 1, "{grepped}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_refuses_app_internals() {
        let dir = tmp();
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::create_dir_all(dir.join(".pi")).unwrap();
        fs::create_dir_all(dir.join(".authorassist/index")).unwrap();
        fs::write(dir.join(".git/config"), "SENTINEL-GIT\n").unwrap();
        fs::write(dir.join(".pi/settings.json"), "SENTINEL-PI\n").unwrap();
        fs::write(dir.join(".authorassist/index/x.json"), "SENTINEL-INDEX\n").unwrap();
        let h = host(&dir);
        for path in [
            ".git/config",
            ".pi/settings.json",
            ".authorassist/index/x.json",
        ] {
            let out = execute_read(
                &h,
                &ReadArgs {
                    path: path.into(),
                    offset: None,
                    limit: None,
                },
            );
            assert!(!out.contains("SENTINEL"), "{path}: {out}");
            assert!(out.contains("not readable"), "{path}: {out}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ls_hides_app_internals() {
        let dir = tmp();
        fs::create_dir_all(dir.join("books")).unwrap();
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::create_dir_all(dir.join(".pi")).unwrap();
        fs::create_dir_all(dir.join(".authorassist")).unwrap();
        fs::create_dir_all(dir.join("node_modules")).unwrap();
        let h = host(&dir);
        let listed = execute_ls(
            &h,
            &LsArgs {
                path: Some(".".into()),
                limit: None,
            },
        );
        assert!(listed.contains("books/"), "{listed}");
        assert!(!listed.contains("limit reached"), "{listed}");
        for hidden in [".git", ".pi", ".authorassist", "node_modules"] {
            assert!(!listed.contains(hidden), "{hidden} in {listed}");
        }
        let refused = execute_ls(
            &h,
            &LsArgs {
                path: Some(".git".into()),
                limit: None,
            },
        );
        assert!(refused.contains("not readable"), "{refused}");
        fs::create_dir_all(dir.join("notes")).unwrap();
        let capped = execute_ls(
            &h,
            &LsArgs {
                path: Some(".".into()),
                limit: Some(1),
            },
        );
        assert!(capped.starts_with("books/"), "{capped}");
        assert!(!capped.contains("notes"), "{capped}");
        assert!(capped.contains("1 entries limit reached"), "{capped}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn grep_skips_oversized_files() {
        let dir = tmp();
        fs::create_dir_all(dir.join("books")).unwrap();
        let big = dir.join("books/big.nwd");
        {
            use std::io::Write;
            let mut file = fs::File::create(&big).unwrap();
            writeln!(file, "lantern").unwrap();
            file.set_len(GREP_MAX_FILE_BYTES + 1).unwrap();
        }
        fs::write(dir.join("books/small.nwd"), "lantern\n").unwrap();
        let h = host(&dir);
        let out = execute_grep(
            &h,
            &GrepArgs {
                pattern: "lantern".into(),
                path: None,
                glob: None,
                ignore_case: None,
                literal: Some(true),
                context: None,
                limit: None,
            },
        );
        assert!(out.contains("books/small.nwd"), "{out}");
        assert!(!out.contains("big.nwd"), "{out}");
        assert!(out.ends_with("[skipped 1 file over 4 MiB]"), "{out}");
        let _ = fs::remove_dir_all(&dir);
    }
}
