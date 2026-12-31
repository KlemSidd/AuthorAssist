use aa_ipc::{
    Finding, FindingCode, FindingSeverity, JobName, PatchAuthor, PatchFile, PatchKind, PatchRecord,
    PatchStatus, Span, StoryTime,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::host::JobHost;

#[derive(Clone)]
pub struct ProposeCompendium {
    pub host: JobHost,
}

/// The one document a Recap job may write, fixed by Rust before the run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecapPin {
    /// `books/<slug>/content/<handle>.nwd` of the recap-role document.
    pub path: String,
    /// Refuse a body longer than this (design: 1,000).
    pub max_words: usize,
}

pub const RECAP_MAX_WORDS: usize = 1_000;

#[derive(Clone)]
pub struct ProposeRecap {
    pub host: JobHost,
    pub pin: RecapPin,
}

#[derive(Clone)]
pub struct ProposeManuscript {
    pub host: JobHost,
}

#[derive(Clone)]
pub struct ReportFindings {
    pub host: JobHost,
}

/// One file in a propose call.
///
/// Overlay JSON is a field delta: `set` / `remove` (or a partial `proposedText`
/// object) change only the named keys. The queued `proposedText` is the full
/// merged file. A `.nwd` body is the whole file. `newFile` is the full body.
/// `deleteFile` enqueues an empty body.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct FileInput {
    pub path: String,
    #[serde(default, alias = "proposedText")]
    pub proposed_text: String,
    /// Top-level keys to write on an existing overlay. Omitted keys stay.
    #[serde(default)]
    pub set: Option<Map<String, Value>>,
    /// Top-level overlay keys to delete. Silence does not delete.
    #[serde(default)]
    pub remove: Vec<String>,
    /// Full replacement body when a `.nwd` changes.
    #[serde(default)]
    pub nwd: Option<String>,
    #[serde(default, alias = "newFile")]
    pub new_file: Option<bool>,
    #[serde(default, alias = "deleteFile")]
    pub delete_file: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FindingInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub severity: Option<FindingSeverity>,
    #[serde(default)]
    pub code: Option<FindingCode>,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub at: Option<StoryTime>,
    #[serde(default, alias = "compendiumId")]
    pub compendium_id: Option<String>,
    #[serde(default)]
    pub span: Option<Span>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProposeArgs {
    pub summary: String,
    #[serde(default)]
    pub files: Vec<FileInput>,
    #[serde(default)]
    pub findings: Vec<FindingInput>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FindingsArgs {
    pub summary: String,
    pub findings: Vec<FindingInput>,
}

fn posix(p: &str) -> String {
    p.replace('\\', "/")
}

pub fn assert_compendium_paths(files: &[FileInput]) -> Option<String> {
    for f in files {
        let p = posix(&f.path);
        if p.contains("..") || p.starts_with('/') || p.contains('\0') {
            return Some(format!("path escape: {}", f.path));
        }
        if p.ends_with(".nwx") || p.ends_with("nwProject.nwx") {
            return Some(format!("*.nwx is forbidden: {}", f.path));
        }
        if !p.starts_with("compendium/") {
            return Some(format!(
                "Compendium patch path must be under compendium/: {}",
                f.path
            ));
        }
    }
    None
}

pub fn assert_manuscript_paths(files: &[FileInput]) -> Option<String> {
    let Ok(rx) = regex::Regex::new(r"^books/[^/]+/content/[^/]+\.nwd$") else {
        return Some("manuscript path check is unavailable".into());
    };
    for f in files {
        let p = posix(&f.path);
        if p.contains("..") || p.starts_with('/') || p.contains('\0') {
            return Some(format!("path escape: {}", f.path));
        }
        if p.ends_with(".nwx") || p.ends_with("nwProject.nwx") {
            return Some(format!("*.nwx is forbidden: {}", f.path));
        }
        if !rx.is_match(&p) {
            return Some(format!(
                "Manuscript patch path must be books/<slug>/content/<handle>.nwd: {}",
                f.path
            ));
        }
    }
    None
}

fn findings_of(raw: &[FindingInput]) -> Vec<Finding> {
    raw.iter()
        .enumerate()
        .map(|(i, f)| Finding {
            id: f
                .id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&format!("fnd_{}", i + 1))
                .to_string(),
            severity: f.severity.unwrap_or(FindingSeverity::Info),
            code: f.code.unwrap_or(FindingCode::Other),
            message: f.message.clone(),
            at: f.at.clone(),
            compendium_id: f.compendium_id.clone(),
            span: f.span.clone(),
        })
        .collect()
}

fn pretty_json(value: &Value) -> Result<String, String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

fn read_current(host: &JobHost, rel: &str) -> Result<String, String> {
    let abs = host.jail.resolve(rel).map_err(|e| e.to_string())?;
    std::fs::read_to_string(&abs).map_err(|e| format!("read {rel}: {e}"))
}

fn apply_object(obj: &mut Map<String, Value>, incoming: &Map<String, Value>, remove: &[String]) {
    for (k, v) in incoming {
        obj.insert(k.clone(), v.clone());
    }
    for k in remove {
        obj.remove(k);
    }
}

/// Base hash for a whole-file body. A new file has none. MCP with no `read`
/// keeps an empty base (the queue stamps enqueue time). Every other job must
/// have read the file first.
fn whole_file_base(host: &JobHost, path: &str, new_file: bool) -> Result<String, String> {
    if new_file {
        return Ok(String::new());
    }
    if host.job == JobName::Mcp {
        return Ok(host.read_hash(path).unwrap_or_default());
    }
    host.read_hash(path).ok_or_else(|| {
        format!("{path}: read it with the read tool first, then propose the whole file")
    })
}

/// Build the full `proposedText` stored on the patch record, and the hash of
/// the text that proposal was built from.
fn resolve_text(host: &JobHost, f: &FileInput) -> Result<(String, String), String> {
    let path = posix(&f.path);
    if crate::jail_tools::hidden_compendium_page(&host.jail, &path, &host.explicit_set()) {
        return Err("that sheet is not available".into());
    }
    let delete = f.delete_file.unwrap_or(false);
    let new_file = f.new_file.unwrap_or(false);
    if delete {
        if !f.proposed_text.is_empty() || f.nwd.is_some() || f.set.is_some() || !f.remove.is_empty()
        {
            return Err("deleteFile requires an empty body".into());
        }
        return Ok((String::new(), host.read_hash(&path).unwrap_or_default()));
    }

    if path.ends_with(".nwd") {
        if f.set.is_some() || !f.remove.is_empty() {
            return Err(format!(
                "{path}: .nwd is a whole file; pass nwd, not set/remove"
            ));
        }
        let body = f.nwd.clone().filter(|s| !s.is_empty()).or_else(|| {
            if f.proposed_text.is_empty() {
                None
            } else {
                Some(f.proposed_text.clone())
            }
        });
        let body = body.ok_or_else(|| format!("{path}: .nwd body required"))?;
        let base = whole_file_base(host, &path, new_file)?;
        return Ok((body, base));
    }

    if !path.ends_with(".json") {
        if new_file || !f.proposed_text.is_empty() {
            let base = whole_file_base(host, &path, new_file)?;
            return Ok((f.proposed_text.clone(), base));
        }
        return Err(format!("{path}: pass the full body"));
    }

    if new_file {
        if !f.proposed_text.is_empty() {
            return Ok((f.proposed_text.clone(), String::new()));
        }
        let Some(set) = &f.set else {
            return Err(format!("{path}: newFile needs the full body"));
        };
        let mut obj = Map::new();
        apply_object(&mut obj, set, &f.remove);
        return pretty_json(&Value::Object(obj)).map(|text| (text, String::new()));
    }

    if f.proposed_text.is_empty() && f.set.is_none() && f.remove.is_empty() {
        return Err(format!("{path}: pass set or remove"));
    }

    let current = read_current(host, &path)?;
    let base = universe::content_hash(&current);
    let mut value: Value = serde_json::from_str(&current).map_err(|e| format!("{path}: {e}"))?;
    let Some(obj) = value.as_object_mut() else {
        return Err(format!("{path}: overlay is not a JSON object"));
    };
    if !f.proposed_text.is_empty() {
        let incoming: Value = serde_json::from_str(&f.proposed_text)
            .map_err(|e| format!("{path}: proposedText is not JSON: {e}"))?;
        let Some(incoming) = incoming.as_object() else {
            return Err(format!("{path}: proposedText must be a JSON object"));
        };
        apply_object(obj, incoming, &[]);
    }
    if let Some(set) = &f.set {
        apply_object(obj, set, &[]);
    }
    for k in &f.remove {
        obj.remove(k);
    }
    pretty_json(&value).map(|text| (text, base))
}

fn overlay_universe(host: &JobHost) -> aa_ipc::Universe {
    universe::load_doc(host.jail.root()).unwrap_or(aa_ipc::Universe {
        schema_version: 1,
        id: "local".into(),
        name: "local".into(),
        created_at: None,
        updated_at: None,
        books: Vec::new(),
        series: None,
        compendium_types: None,
        compendium_folders: None,
        settings: None,
        extra: Default::default(),
    })
}

fn record(
    host: &JobHost,
    kind: PatchKind,
    summary: &str,
    files: &[FileInput],
    findings: &[FindingInput],
) -> Result<PatchRecord, String> {
    let universe = if kind == PatchKind::Compendium {
        Some(overlay_universe(host))
    } else {
        None
    };
    let mut out = Vec::with_capacity(files.len());
    for f in files {
        let (proposed_text, base_hash) = resolve_text(host, f)?;
        let path = posix(&f.path);
        let delete_file = f.delete_file.unwrap_or(false);
        if let Some(universe) = &universe {
            universe::require_compendium_patch_at(
                host.jail.root(),
                universe,
                &path,
                &proposed_text,
                delete_file,
            )
            .map_err(|e| e.to_string())?;
        }
        out.push(PatchFile {
            path,
            base_hash,
            proposed_text,
            diff: None,
            new_file: f.new_file.unwrap_or(false),
            delete_file,
        });
    }
    Ok(PatchRecord {
        schema_version: 1,
        id: String::new(),
        created_at: String::new(),
        job: host.job,
        status: PatchStatus::Pending,
        kind,
        files: out,
        session_id: Some(host.session_id.clone()),
        group_id: None,
        summary: Some(summary.to_string()),
        findings: findings_of(findings),
        author: Some(PatchAuthor::Agent),
        origin: None,
        structure: None,
    })
}

fn enqueue(host: &JobHost, rec: PatchRecord) -> String {
    let summary = rec.summary.clone().unwrap_or_default();
    let paths: Vec<String> = rec.files.iter().map(|f| f.path.clone()).collect();
    let findings: Vec<Value> = rec
        .findings
        .iter()
        .map(|f| {
            json!({
                "id": f.id,
                "severity": f.severity,
                "message": f.message,
                "compendiumId": f.compendium_id,
            })
        })
        .collect();
    match host.enqueue(rec) {
        Ok(queued) => {
            host.emit(json!({
                "type": "patch_enqueued",
                "patchId": queued.id,
                "summary": summary,
                "paths": paths,
                "findings": findings,
            }));
            queued.reply()
        }
        Err(e) => format!("enqueue failed: {e}"),
    }
}

pub fn execute_compendium(host: &JobHost, args: &ProposeArgs) -> String {
    if args.files.is_empty() {
        return "enqueue failed: files must be non-empty".into();
    }
    if let Some(err) = assert_compendium_paths(&args.files) {
        return err;
    }
    let rec = match record(
        host,
        PatchKind::Compendium,
        &args.summary,
        &args.files,
        &args.findings,
    ) {
        Ok(rec) => rec,
        Err(e) => return e,
    };
    enqueue(host, rec)
}

pub fn execute_manuscript(host: &JobHost, args: &ProposeArgs) -> String {
    // MCP checks that tool's permission in aa-mcp-server, then queues through this same path.
    if !matches!(host.job, JobName::Check | JobName::Mcp) {
        return "propose_manuscript_patch is only available on Check".into();
    }
    if args.files.is_empty() {
        return "enqueue failed: files must be non-empty".into();
    }
    if let Some(err) = assert_manuscript_paths(&args.files) {
        return err;
    }
    let rec = match record(
        host,
        PatchKind::Manuscript,
        &args.summary,
        &args.files,
        &args.findings,
    ) {
        Ok(rec) => rec,
        Err(e) => return e,
    };
    enqueue(host, rec)
}

fn prose_words(body: &str) -> usize {
    body.lines()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty() && !l.starts_with('%') && !l.starts_with('@') && !l.starts_with('#')
        })
        .map(|l| l.split_whitespace().count())
        .sum()
}

/// `propose_recap_patch`: exactly one manuscript file, the pinned recap
/// document. Keeps its `%%~` headers and leading heading, and refuses a body
/// over the word cap, another path, `newFile`, `deleteFile`, and `*.nwx`.
pub fn execute_recap(host: &JobHost, pin: &RecapPin, args: &ProposeArgs) -> String {
    if host.job != JobName::Recap {
        return "propose_recap_patch is only available on the Recap job".into();
    }
    let [file] = args.files.as_slice() else {
        return format!("propose_recap_patch takes exactly one file: {}", pin.path);
    };
    let path = posix(&file.path);
    if path.contains("..") || path.starts_with('/') || path.contains('\0') {
        return format!("path escape: {}", file.path);
    }
    if path.ends_with(".nwx") {
        return format!("*.nwx is forbidden: {}", file.path);
    }
    if path != pin.path {
        return format!(
            "propose_recap_patch writes only the recap document {}, not {}",
            pin.path, file.path
        );
    }
    if file.new_file.unwrap_or(false) {
        return "propose_recap_patch cannot create a file".into();
    }
    if file.delete_file.unwrap_or(false) {
        return "propose_recap_patch cannot delete a file".into();
    }
    if file.set.is_some() || !file.remove.is_empty() {
        return "propose_recap_patch takes the recap body in nwd".into();
    }
    let proposed = file
        .nwd
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| file.proposed_text.clone());
    // Drop any headers or heading the model wrote; the document keeps its own.
    let mut lines: Vec<&str> = proposed.lines().filter(|l| !l.starts_with("%%~")).collect();
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    if lines
        .first()
        .is_some_and(|l| l.trim_start().starts_with('#'))
    {
        lines.remove(0);
    }
    let body = lines.join("\n").trim().to_string();
    if body.is_empty() {
        return "propose_recap_patch needs a recap body".into();
    }
    let words = prose_words(&body);
    if words > pin.max_words {
        return format!(
            "recap body is {words} words; the limit is {}. Aim for 150 to 300.",
            pin.max_words
        );
    }
    let current = match read_current(host, &path) {
        Ok(text) => text,
        Err(e) => return e,
    };
    let mut head: Vec<&str> = Vec::new();
    let mut rest = current.lines();
    let mut heading = None;
    for line in rest.by_ref() {
        if line.starts_with("%%~") {
            head.push(line);
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        if line.trim_start().starts_with('#') {
            heading = Some(line);
        }
        break;
    }
    let mut text = String::new();
    for line in head {
        text.push_str(line);
        text.push('\n');
    }
    if let Some(h) = heading {
        text.push_str(h);
        text.push_str("\n\n");
    }
    text.push_str(&body);
    text.push('\n');
    let rec = PatchRecord {
        schema_version: 1,
        id: String::new(),
        created_at: String::new(),
        job: host.job,
        status: PatchStatus::Pending,
        kind: PatchKind::Manuscript,
        files: vec![PatchFile {
            path,
            base_hash: universe::content_hash(&current),
            proposed_text: text,
            diff: None,
            new_file: false,
            delete_file: false,
        }],
        session_id: Some(host.session_id.clone()),
        group_id: None,
        summary: Some(args.summary.clone()),
        findings: Vec::new(),
        author: Some(PatchAuthor::Agent),
        origin: None,
        structure: None,
    };
    enqueue(host, rec)
}

pub fn execute_findings(host: &JobHost, args: &FindingsArgs) -> String {
    if args.findings.is_empty() {
        return "enqueue failed: findings must be non-empty".into();
    }
    let rec = match record(host, PatchKind::Finding, &args.summary, &[], &args.findings) {
        Ok(rec) => rec,
        Err(e) => return e,
    };
    enqueue(host, rec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{EnqueueFn, EventFn, JobHost};
    use std::sync::{Arc, Mutex};
    use universe::PathJail;

    fn tmp_host(job: JobName) -> (JobHost, Arc<Mutex<Vec<PatchRecord>>>) {
        let dir = std::env::temp_dir().join(format!(
            "aa-agent-propose-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let bag = Arc::new(Mutex::new(Vec::new()));
        let bag2 = Arc::clone(&bag);
        let enqueue: EnqueueFn = Arc::new(move |rec| {
            let id = "pat_test".to_string();
            bag2.lock().unwrap().push(rec);
            Ok(id.into())
        });
        let on_event: EventFn = Arc::new(|_| {});
        let host = JobHost {
            jail: PathJail::new(&dir).unwrap(),
            explicit_ids: Arc::new(vec![]),
            job,
            session_id: "s".into(),
            enqueue,
            on_event,
            reads: Default::default(),
        };
        (host, bag)
    }

    #[test]
    fn refuses_a_holdings_manuscript_path() {
        let err = assert_manuscript_paths(&[FileInput {
            path: "holdings/content/aaaaaaaaaaaaa.nwd".into(),
            proposed_text: "### Loose\n\n".into(),
            ..FileInput::default()
        }]);
        let err = err.expect("holdings path");
        assert!(err.contains("holdings/content/aaaaaaaaaaaaa.nwd"), "{err}");
        assert!(err.contains("books/<slug>/content/<handle>.nwd"), "{err}");
    }

    #[test]
    fn refuses_nwx_and_escape() {
        let (host, _) = tmp_host(JobName::Extract);
        let err = execute_compendium(
            &host,
            &ProposeArgs {
                summary: "x".into(),
                files: vec![FileInput {
                    path: "books/a/nwProject.nwx".into(),
                    proposed_text: "<xml/>".into(),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(err.contains("nwx") || err.contains("compendium"), "{err}");
        let err = execute_compendium(
            &host,
            &ProposeArgs {
                summary: "x".into(),
                files: vec![FileInput {
                    path: "../etc/passwd".into(),
                    proposed_text: "x".into(),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(
            err.contains("escape") || err.contains("compendium"),
            "{err}"
        );
    }

    /// `work.json` is user-IPC only (design § Forms). Every propose tool, for
    /// every job and for MCP, refuses it.
    #[test]
    fn no_propose_tool_enqueues_work_json() {
        let paths = [
            "books/x/work.json",
            "books/x/content/../work.json",
            "compendium/../books/x/work.json",
            "books/x/content/work.json",
        ];
        for job in [
            JobName::Extract,
            JobName::Check,
            JobName::Workshop,
            JobName::Mcp,
        ] {
            let (host, bag) = tmp_host(job);
            for path in paths {
                let args = ProposeArgs {
                    summary: "set form".into(),
                    files: vec![FileInput {
                        path: path.into(),
                        proposed_text: "{\"schemaVersion\":1,\"form\":\"serial\"}\n".into(),
                        new_file: Some(true),
                        ..FileInput::default()
                    }],
                    findings: vec![],
                };
                let a = execute_compendium(&host, &args);
                let b = execute_manuscript(&host, &args);
                assert!(
                    !a.contains("pat_test"),
                    "{job:?} compendium queued {path}: {a}"
                );
                assert!(
                    !b.contains("pat_test"),
                    "{job:?} manuscript queued {path}: {b}"
                );
            }
            assert!(bag.lock().unwrap().is_empty(), "{job:?} queued work.json");
        }
    }

    fn recap_host(dir: &std::path::Path) -> (JobHost, Arc<Mutex<Vec<PatchRecord>>>) {
        let (mut host, bag) = tmp_host(JobName::Recap);
        host.jail = PathJail::new(dir).unwrap();
        (host, bag)
    }

    fn recap_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aa-recap-tool-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let content = dir.join("books/tide/content");
        std::fs::create_dir_all(&content).unwrap();
        std::fs::write(
            content.join("bbbbbbbbbbbbb.nwd"),
            "%%~name: Previously\n%%~path: aaaaaaaaaaaaa/bbbbbbbbbbbbb\n%%~kind: NOVEL/DOCUMENT\n### Previously\n\nOld recap.\n",
        )
        .unwrap();
        dir
    }

    fn one(path: &str, body: &str) -> ProposeArgs {
        ProposeArgs {
            summary: "recap".into(),
            files: vec![FileInput {
                path: path.into(),
                nwd: Some(body.into()),
                ..FileInput::default()
            }],
            findings: vec![],
        }
    }

    #[test]
    fn recap_tool_refuses_everything_but_its_one_document() {
        let dir = recap_dir();
        let (host, bag) = recap_host(&dir);
        let pin = RecapPin {
            path: "books/tide/content/bbbbbbbbbbbbb.nwd".into(),
            max_words: RECAP_MAX_WORDS,
        };
        // A non-recap path, and a recap document in another work.
        for path in [
            "books/tide/content/ccccccccccccc.nwd",
            "books/other/content/bbbbbbbbbbbbb.nwd",
            "books/tide/nwProject.nwx",
            "books/tide/work.json",
            "compendium/characters/mara.json",
        ] {
            let out = execute_recap(&host, &pin, &one(path, "Text."));
            assert!(!out.contains("Enqueued"), "{path}: {out}");
        }
        // A second file.
        let mut two = one("books/tide/content/bbbbbbbbbbbbb.nwd", "Text.");
        two.files.push(two.files[0].clone());
        assert!(execute_recap(&host, &pin, &two).contains("exactly one file"));
        // newFile and deleteFile.
        let mut new_file = one("books/tide/content/bbbbbbbbbbbbb.nwd", "Text.");
        new_file.files[0].new_file = Some(true);
        assert!(execute_recap(&host, &pin, &new_file).contains("cannot create"));
        let mut delete = one("books/tide/content/bbbbbbbbbbbbb.nwd", "");
        delete.files[0].delete_file = Some(true);
        delete.files[0].nwd = None;
        assert!(execute_recap(&host, &pin, &delete).contains("cannot delete"));
        // A body over 1,000 words.
        let long = "word ".repeat(1_001);
        let out = execute_recap(
            &host,
            &pin,
            &one("books/tide/content/bbbbbbbbbbbbb.nwd", &long),
        );
        assert!(out.contains("limit is 1000"), "{out}");
        assert!(bag.lock().unwrap().is_empty());
        // The right document: headers and heading kept, a model heading dropped.
        let out = execute_recap(
            &host,
            &pin,
            &one(
                "books/tide/content/bbbbbbbbbbbbb.nwd",
                "%%~name: hijack\n# Other\n\nNew recap text.",
            ),
        );
        assert!(out.contains("Enqueued"), "{out}");
        let recs = bag.lock().unwrap();
        assert_eq!(recs.len(), 1);
        let text = &recs[0].files[0].proposed_text;
        assert!(
            text.starts_with("%%~name: Previously\n%%~path: aaaaaaaaaaaaa/bbbbbbbbbbbbb\n"),
            "{text}"
        );
        assert!(
            text.contains("### Previously\n\nNew recap text.\n"),
            "{text}"
        );
        assert!(
            !text.contains("hijack") && !text.contains("# Other"),
            "{text}"
        );
        drop(recs);
        // Not on any other job.
        let (check, _) = tmp_host(JobName::Check);
        let out = execute_recap(
            &check,
            &pin,
            &one("books/tide/content/bbbbbbbbbbbbb.nwd", "x"),
        );
        assert!(out.contains("only available on the Recap job"), "{out}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workshop_cannot_enqueue_manuscript() {
        let (host, bag) = tmp_host(JobName::Workshop);
        let err = execute_manuscript(
            &host,
            &ProposeArgs {
                summary: "rewrite".into(),
                files: vec![FileInput {
                    path: "books/a/content/aaaaaaaaaaaaa.nwd".into(),
                    proposed_text: "hi".into(),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(err.contains("Check"), "{err}");
        assert!(bag.lock().unwrap().is_empty());
    }

    #[test]
    fn extract_cannot_enqueue_manuscript() {
        let (host, bag) = tmp_host(JobName::Extract);
        let err = execute_manuscript(
            &host,
            &ProposeArgs {
                summary: "rewrite".into(),
                files: vec![FileInput {
                    path: "books/a/content/aaaaaaaaaaaaa.nwd".into(),
                    proposed_text: "hi".into(),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(err.contains("Check"), "{err}");
        assert!(bag.lock().unwrap().is_empty());
    }

    #[test]
    fn mcp_can_enqueue_manuscript() {
        let (host, bag) = tmp_host(JobName::Mcp);
        let text = execute_manuscript(
            &host,
            &ProposeArgs {
                summary: "rewrite".into(),
                files: vec![FileInput {
                    path: "books/a/content/aaaaaaaaaaaaa.nwd".into(),
                    proposed_text: "hi".into(),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(text.starts_with("Enqueued "), "{text}");
        let queued = bag.lock().unwrap();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].job, JobName::Mcp);
        assert!(queued[0].origin.is_none());
    }

    #[test]
    fn check_manuscript_ok() {
        let (host, bag) = tmp_host(JobName::Check);
        let path = "books/wake/content/aaaaaaaaaaaaa.nwd";
        let body = "### Scene\n";
        host.note_read(path, universe::content_hash(body));
        let out = execute_manuscript(
            &host,
            &ProposeArgs {
                summary: "fix".into(),
                files: vec![FileInput {
                    path: path.into(),
                    proposed_text: body.into(),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(out.contains("Enqueued"), "{out}");
        assert_eq!(bag.lock().unwrap().len(), 1);
    }

    fn write_overlay(host: &JobHost, rel: &str, body: &str) {
        let abs = host.jail.resolve(rel).unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        std::fs::write(abs, body).unwrap();
    }

    const OVERLAY: &str = r#"{
  "schemaVersion": 1,
  "id": "mara",
  "type": "character",
  "name": "Mara",
  "slug": "mara",
  "aliases": ["Captain"],
  "includeInAi": true,
  "nwd": "compendium/characters/mara.nwd",
  "progressions": [{"id": "p1", "field": "age", "value": 30, "appliesFrom": {"bookId": "wake"}}]
}
"#;

    fn queued_json(bag: &Mutex<Vec<PatchRecord>>) -> Value {
        let text = bag.lock().unwrap()[0].files[0].proposed_text.clone();
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn one_field_set_keeps_omitted_keys() {
        let (host, bag) = tmp_host(JobName::Extract);
        let rel = "compendium/characters/mara.json";
        write_overlay(&host, rel, OVERLAY);
        let mut set = Map::new();
        set.insert("name".into(), Value::String("Mara Sen".into()));
        let out = execute_compendium(
            &host,
            &ProposeArgs {
                summary: "rename".into(),
                files: vec![FileInput {
                    path: rel.into(),
                    set: Some(set),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(out.contains("Enqueued"), "{out}");
        let v = queued_json(&bag);
        assert_eq!(v["name"], "Mara Sen");
        assert_eq!(v["aliases"][0], "Captain");
        assert_eq!(v["includeInAi"], true);
        assert_eq!(v["progressions"][0]["id"], "p1");
    }

    #[test]
    fn partial_proposed_text_does_not_drop_keys() {
        let (host, bag) = tmp_host(JobName::Extract);
        let rel = "compendium/characters/mara.json";
        write_overlay(&host, rel, OVERLAY);
        let out = execute_compendium(
            &host,
            &ProposeArgs {
                summary: "rename".into(),
                files: vec![FileInput {
                    path: rel.into(),
                    proposed_text: r#"{"name":"Mara Sen"}"#.into(),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(out.contains("Enqueued"), "{out}");
        let v = queued_json(&bag);
        assert_eq!(v["name"], "Mara Sen");
        assert_eq!(v["includeInAi"], true);
        assert!(v.get("progressions").is_some());
        assert!(v.get("aliases").is_some());
    }

    #[test]
    fn explicit_remove_drops_only_that_key() {
        let (host, bag) = tmp_host(JobName::Extract);
        let rel = "compendium/characters/mara.json";
        write_overlay(&host, rel, OVERLAY);
        let out = execute_compendium(
            &host,
            &ProposeArgs {
                summary: "drop alias".into(),
                files: vec![FileInput {
                    path: rel.into(),
                    remove: vec!["aliases".into()],
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(out.contains("Enqueued"), "{out}");
        let v = queued_json(&bag);
        assert!(v.get("aliases").is_none(), "{v}");
        assert_eq!(v["includeInAi"], true);
        assert_eq!(v["progressions"][0]["field"], "age");
        assert_eq!(v["name"], "Mara");
    }

    #[test]
    fn new_file_enqueues_the_full_body() {
        let (host, bag) = tmp_host(JobName::Extract);
        let body = "{\"schemaVersion\":1,\"id\":\"new\",\"type\":\"character\",\"name\":\"New\",\"slug\":\"new\",\"nwd\":\"compendium/characters/new.nwd\"}\n";
        let out = execute_compendium(
            &host,
            &ProposeArgs {
                summary: "create".into(),
                files: vec![FileInput {
                    path: "compendium/characters/new.json".into(),
                    proposed_text: body.into(),
                    new_file: Some(true),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(out.contains("Enqueued"), "{out}");
        let rec = &bag.lock().unwrap()[0];
        assert!(rec.files[0].new_file);
        assert_eq!(rec.files[0].proposed_text, body);
    }

    #[test]
    fn delete_enqueues_empty_body() {
        let (host, bag) = tmp_host(JobName::Extract);
        let out = execute_compendium(
            &host,
            &ProposeArgs {
                summary: "delete".into(),
                files: vec![FileInput {
                    path: "compendium/characters/mara.json".into(),
                    delete_file: Some(true),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(out.contains("Enqueued"), "{out}");
        let file = &bag.lock().unwrap()[0].files[0];
        assert!(file.delete_file);
        assert!(file.proposed_text.is_empty());
    }

    #[test]
    fn refuses_an_invented_overlay_schema() {
        let (host, bag) = tmp_host(JobName::Extract);
        let out = execute_compendium(
            &host,
            &ProposeArgs {
                summary: "add Holmes".into(),
                files: vec![FileInput {
                    path: "compendium/sherlock-holmes.json".into(),
                    proposed_text: r#"{"name":"Sherlock Holmes","entityType":"CHARACTER"}"#.into(),
                    new_file: Some(true),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(!out.contains("Enqueued"), "{out}");
        assert!(out.contains("schemaVersion"), "{out}");
        assert!(out.contains("characters/"), "{out}");
        assert!(bag.lock().unwrap().is_empty());
    }

    fn scene_file(host: &JobHost, rel: &str, body: &str) {
        let abs = host.jail.resolve(rel).unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        std::fs::write(abs, body).unwrap();
    }

    fn manuscript(path: &str, body: &str) -> ProposeArgs {
        ProposeArgs {
            summary: "scene".into(),
            files: vec![FileInput {
                path: path.into(),
                nwd: Some(body.into()),
                ..FileInput::default()
            }],
            findings: vec![],
        }
    }

    #[test]
    fn nwd_proposal_without_read_is_refused_on_check() {
        let (host, bag) = tmp_host(JobName::Check);
        let rel = "books/a/content/aaaaaaaaaaaaa.nwd";
        scene_file(&host, rel, "### Scene\n\nOld.\n");
        let out = execute_manuscript(&host, &manuscript(rel, "### Scene\n\nNew.\n"));
        assert!(out.contains("read it with the read tool first"), "{out}");
        assert!(bag.lock().unwrap().is_empty());
    }

    #[test]
    fn nwd_proposal_carries_the_read_hash() {
        let (host, bag) = tmp_host(JobName::Check);
        let rel = "books/a/content/aaaaaaaaaaaaa.nwd";
        let text = "### Scene\n\nOld.\n";
        scene_file(&host, rel, text);
        let seen = crate::jail_tools::execute_read(
            &host,
            &crate::jail_tools::ReadArgs {
                path: rel.into(),
                offset: None,
                limit: None,
            },
        );
        assert!(seen.contains("Old."), "{seen}");
        let out = execute_manuscript(&host, &manuscript(rel, "### Scene\n\nNew.\n"));
        assert!(out.contains("Enqueued"), "{out}");
        assert_eq!(
            bag.lock().unwrap()[0].files[0].base_hash,
            universe::content_hash(text)
        );
    }

    #[test]
    fn edit_after_read_makes_the_proposal_stale() {
        let parent = std::env::temp_dir().join(format!(
            "aa-agent-stale-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&parent).unwrap();
        let mut open = universe::create(&parent, "Stale").unwrap();
        universe::create_book(&mut open, "Wake", "wake").unwrap();
        let root = open.root().to_path_buf();
        let scene = std::fs::read_dir(root.join("books/wake/content"))
            .unwrap()
            .filter_map(|ent| ent.ok())
            .map(|ent| ent.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "nwd"))
            .unwrap();
        let rel = scene
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let open = Arc::new(Mutex::new(open));
        let queued = Arc::clone(&open);
        let (mut host, _) = tmp_host(JobName::Check);
        host.jail = PathJail::new(&root).unwrap();
        host.enqueue = Arc::new(move |rec| {
            let guard = queued.lock().unwrap();
            let stored = universe::enqueue_patch(&guard, rec).map_err(|err| err.to_string())?;
            Ok(stored.id.into())
        });
        let seen = crate::jail_tools::execute_read(
            &host,
            &crate::jail_tools::ReadArgs {
                path: rel.clone(),
                offset: None,
                limit: None,
            },
        );
        assert!(!seen.is_empty(), "{seen}");
        std::fs::write(&scene, "Writer typed this after the read.\n").unwrap();
        let out = execute_manuscript(
            &host,
            &manuscript(&rel, "### Scene\n\nFrom the old read.\n"),
        );
        let lower = out.to_lowercase();
        assert!(out.contains("enqueue failed"), "{out}");
        assert!(lower.contains("stale"), "{out}");
        drop(open);
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn json_merge_uses_the_hash_it_merged_into() {
        let (host, bag) = tmp_host(JobName::Extract);
        let rel = "compendium/characters/mara.json";
        write_overlay(&host, rel, OVERLAY);
        let mut set = Map::new();
        set.insert("name".into(), Value::String("Mara Sen".into()));
        let out = execute_compendium(
            &host,
            &ProposeArgs {
                summary: "rename".into(),
                files: vec![FileInput {
                    path: rel.into(),
                    set: Some(set),
                    ..FileInput::default()
                }],
                findings: vec![],
            },
        );
        assert!(out.contains("Enqueued"), "{out}");
        assert_eq!(
            bag.lock().unwrap()[0].files[0].base_hash,
            universe::content_hash(OVERLAY)
        );
    }

    #[test]
    fn mcp_job_without_read_keeps_empty_base() {
        let (host, bag) = tmp_host(JobName::Mcp);
        let rel = "books/a/content/aaaaaaaaaaaaa.nwd";
        let out = execute_manuscript(&host, &manuscript(rel, "### Scene\n\nNew.\n"));
        assert!(out.starts_with("Enqueued "), "{out}");
        assert!(bag.lock().unwrap()[0].files[0].base_hash.is_empty());
    }
}
