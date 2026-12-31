use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use aa_ipc::{
    AttributionChange, AttributionEvent, AttributionFileCounts, AttributionInspect, AttributionOp,
    AttributionPolicy, AttributionPolicyPatch, AttributionReason, AttributionReport,
    AttributionReportFile, AttributionSource, AttributionSourceCount, AttributionSpan,
    AttributionSpanMap, AttributionWordCount,
};
use nw_format::atomic_write_str;
use sha2::{Digest, Sha256};

use crate::diff::{accept_resolved, rebase_imported, LlmMeta};
use crate::error::{Error, Result};
use crate::spans::{apply_change, counts, covering, map_pos, scalar_len};

const LOG_MAX: u64 = 20 * 1024 * 1024;
const LOG_KEEP: u32 = 3;
const INSPECT_EVENTS: usize = 200;

#[derive(Clone)]
pub struct Store {
    app_config_dir: PathBuf,
    universe_id: String,
    device_id: String,
}

#[derive(Clone)]
pub struct FileRef {
    pub book_id: String,
    pub path: String,
}

impl Store {
    pub fn open(
        app_config_dir: impl AsRef<Path>,
        universe_id: &str,
        device_id: &str,
    ) -> Result<Self> {
        let id = sanitize_universe_id(universe_id)?;
        Ok(Self {
            app_config_dir: app_config_dir.as_ref().to_path_buf(),
            universe_id: id,
            device_id: device_id.to_string(),
        })
    }

    pub fn dir(&self) -> PathBuf {
        self.app_config_dir
            .join("attribution")
            .join(&self.universe_id)
    }

    pub fn policy(&self) -> AttributionPolicy {
        let path = self.dir().join("policy.json");
        let Ok(text) = fs::read_to_string(&path) else {
            return AttributionPolicy::default_for(&self.universe_id);
        };
        serde_json::from_str(&text)
            .unwrap_or_else(|_| AttributionPolicy::default_for(&self.universe_id))
    }

    pub fn set_policy(&self, disable_paste: bool) -> Result<AttributionPolicy> {
        let old = self.policy();
        let mut next = AttributionPolicy::default_for(&self.universe_id);
        next.disable_paste = disable_paste;
        next.updated_at = Some(now_rfc3339());
        self.write_json(&self.dir().join("policy.json"), &next)?;
        let mut ev = self.base_event(AttributionOp::Policy);
        ev.policy = Some(AttributionPolicyPatch { disable_paste });
        ev.source = None;
        let _ = old;
        self.append_event(&ev)?;
        Ok(next)
    }

    pub fn observe(
        &self,
        file: &FileRef,
        body: &str,
        reason: AttributionReason,
    ) -> Result<AttributionSpanMap> {
        check_path(&file.path)?;
        let hash = body_hash(body);
        if let Some(existing) = self.load_map(file)? {
            if existing.body_hash == hash && existing.scalar_len == scalar_len(body) {
                return Ok(existing);
            }
            let reason = if existing.body_hash != hash {
                AttributionReason::HashMismatch
            } else {
                reason
            };
            return self.write_imported(file, body, reason);
        }
        self.write_imported(file, body, reason)
    }

    /// Cover `body` with one `imported` span and log `hash-mismatch`, even when
    /// the stored hash already matches `body`.
    pub fn reimport(&self, file: &FileRef, body: &str) -> Result<AttributionSpanMap> {
        check_path(&file.path)?;
        self.write_imported(file, body, AttributionReason::HashMismatch)
    }

    /// After a Sync or Get latest changed this file (`docs/addressing-ai.md`
    /// § Sync rebase). When the map matched the pre-merge body, unchanged text
    /// keeps its sources and the incoming text is `imported`; otherwise the
    /// whole file resets to `imported`. Never `user` or `tooling-llm`.
    pub fn rebase(&self, file: &FileRef, before: &str, after: &str) -> Result<AttributionSpanMap> {
        check_path(&file.path)?;
        let Some(map) = self.load_map(file)? else {
            return self.write_imported(file, after, AttributionReason::MissingMap);
        };
        if map.body_hash == body_hash(after) {
            return Ok(map);
        }
        if map.body_hash != body_hash(before) {
            return self.write_imported(file, after, AttributionReason::HashMismatch);
        }
        let mut entered = entered_of(&map);
        let (spans, inserted, deleted) = rebase_imported(before, after, &map.spans);
        add_entered(&mut entered, AttributionSource::Imported, inserted);
        let next = self.finish_map(file, after, spans, entered)?;
        let mut ev = self.file_event(
            file,
            AttributionOp::Observe,
            Some(AttributionSource::Imported),
            &next,
        );
        ev.reason = Some(AttributionReason::SyncRebase);
        ev.insert_len = Some(inserted);
        ev.delete_len = Some(deleted);
        self.append_event(&ev)?;
        Ok(next)
    }

    /// The file's span map, if it has one.
    pub fn span_map(&self, file: &FileRef) -> Result<Option<AttributionSpanMap>> {
        check_path(&file.path)?;
        self.load_map(file)
    }

    pub fn mark_whole(
        &self,
        file: &FileRef,
        body: &str,
        source: AttributionSource,
        op: AttributionOp,
    ) -> Result<AttributionSpanMap> {
        check_path(&file.path)?;
        let len = scalar_len(body);
        let map = self.finish_map(file, body, covering(len, source), entered_one(source, len))?;
        let mut ev = self.file_event(file, op, Some(source), &map);
        ev.insert_len = Some(len);
        ev.delete_len = Some(0);
        self.append_event(&ev)?;
        Ok(map)
    }

    pub fn apply_changes(
        &self,
        file: &FileRef,
        body_after: &str,
        changes: &[AttributionChange],
    ) -> Result<AttributionSpanMap> {
        check_path(&file.path)?;
        let mut map = match self.load_map(file)? {
            Some(m) => m,
            None => self.write_imported(file, "", AttributionReason::MissingMap)?,
        };
        let undoish = changes
            .iter()
            .any(|c| matches!(c.op, Some(AttributionOp::Undo) | Some(AttributionOp::Redo)));
        if undoish {
            if let Some(prev) = pop_matching_undo(&file.path, &body_hash(body_after)) {
                let entered = entered_of(&prev);
                let restored = self.finish_map(file, body_after, prev.spans, entered)?;
                let ev = self.file_event(file, AttributionOp::Undo, None, &restored);
                self.append_event(&ev)?;
                return Ok(restored);
            }
        } else {
            push_undo(&file.path, map.clone());
        }
        let mut entered = entered_of(&map);
        let mut insert_total = 0u64;
        let mut delete_total = 0u64;
        let mut last_source = AttributionSource::User;
        let mut last_op = AttributionOp::Replace;
        // CodeMirror reports every change in one edit against the text before
        // the edit. Apply them in that order, mapping each offset forward.
        let mut applied: Vec<(u64, u64, u64)> = Vec::new();
        for ch in changes {
            // A story chat paste and an applied Selection rewrite are the only
            // changes that name a job. Any other job, or a job on a non-LLM
            // source, is dropped (design § Story chat, § Selection rewrite).
            let llm = ch.source == AttributionSource::ToolingLlm;
            let chat = llm && ch.job == Some(aa_ipc::JobName::StoryChat);
            let rewrite = llm && ch.job == Some(aa_ipc::JobName::Rewrite);
            let template = AttributionSpan {
                start: 0,
                end: 0,
                source: ch.source,
                patch_id: None,
                job: if chat {
                    Some(aa_ipc::JobName::StoryChat)
                } else if rewrite {
                    Some(aa_ipc::JobName::Rewrite)
                } else {
                    None
                },
                session_id: if chat { ch.session_id.clone() } else { None },
                checked_against_compendium: false,
                origin: None,
            };
            let from = map_pos(ch.from, &applied);
            let to = map_pos(ch.to, &applied);
            map.spans = apply_change(&map.spans, from, to, ch.insert_len, &template);
            applied.push((ch.from, ch.to, ch.insert_len));
            add_entered(&mut entered, ch.source, ch.insert_len);
            insert_total += ch.insert_len;
            delete_total += ch.to.saturating_sub(ch.from);
            last_source = ch.source;
            last_op = ch.op.unwrap_or(if ch.insert_len > 0 && ch.from == ch.to {
                AttributionOp::Insert
            } else if ch.insert_len == 0 {
                AttributionOp::Delete
            } else {
                AttributionOp::Replace
            });
        }
        map = self.finish_map(file, body_after, map.spans, entered)?;
        let mut ev = self.file_event(file, last_op, Some(last_source), &map);
        ev.from = changes.first().map(|c| c.from);
        ev.to = changes.last().map(|c| c.to);
        ev.insert_len = Some(insert_total);
        ev.delete_len = Some(delete_total);
        self.append_event(&ev)?;
        Ok(map)
    }

    pub fn blocked_paste(&self, file: &FileRef, insert_len: u64) -> Result<()> {
        check_path(&file.path)?;
        let mut ev = self.base_event(AttributionOp::BlockedPaste);
        ev.source = Some(AttributionSource::Paste);
        ev.book_id = Some(file.book_id.clone());
        ev.path = Some(file.path.clone());
        ev.insert_len = Some(insert_len);
        self.append_event(&ev)
    }

    pub fn accept_manuscript(
        &self,
        file: &FileRef,
        base: &str,
        proposed: &str,
        resolved: &str,
        meta: &LlmMeta,
        delete: bool,
    ) -> Result<Option<AttributionSpanMap>> {
        check_path(&file.path)?;
        if delete {
            let path = self.span_path(file)?;
            let _ = fs::remove_file(path);
            let mut ev = self.base_event(AttributionOp::Accept);
            ev.source = Some(AttributionSource::ToolingLlm);
            ev.book_id = Some(file.book_id.clone());
            ev.path = Some(file.path.clone());
            ev.delete_len = Some(scalar_len(base));
            ev.patch_id = Some(meta.patch_id.clone());
            ev.job = Some(meta.job);
            ev.session_id = meta.session_id.clone();
            ev.checked_against_compendium = meta.checked_against_compendium;
            ev.origin = meta.origin.clone();
            self.append_event(&ev)?;
            return Ok(None);
        }
        let (base_spans, mut entered) = match self.load_map(file)? {
            Some(m) if m.body_hash == body_hash(base) => {
                let entered = entered_of(&m);
                (m.spans, entered)
            }
            _ => {
                let len = scalar_len(base);
                (
                    covering(len, AttributionSource::Imported),
                    entered_one(AttributionSource::Imported, len),
                )
            }
        };
        let spans = accept_resolved(base, proposed, resolved, &base_spans, meta);
        // What the accept added, per source (merge-view edits are `user`).
        let before = counts(&base_spans);
        for (source, n) in counts(&spans) {
            let had = before
                .iter()
                .find(|(s, _)| *s == source)
                .map_or(0, |(_, m)| *m);
            add_entered(&mut entered, source, n.saturating_sub(had));
        }
        let map = self.finish_map(file, resolved, spans, entered)?;
        let mut ev = self.file_event(
            file,
            AttributionOp::Accept,
            Some(AttributionSource::ToolingLlm),
            &map,
        );
        ev.insert_len =
            Some(scalar_len(resolved).saturating_sub(scalar_len(base).min(scalar_len(resolved))));
        ev.delete_len =
            Some(scalar_len(base).saturating_sub(scalar_len(resolved).min(scalar_len(base))));
        ev.patch_id = Some(meta.patch_id.clone());
        ev.job = Some(meta.job);
        ev.session_id = meta.session_id.clone();
        ev.checked_against_compendium = meta.checked_against_compendium;
        ev.origin = meta.origin.clone();
        self.append_event(&ev)?;
        Ok(Some(map))
    }

    pub fn reject_manuscript(&self, file: &FileRef, meta: &LlmMeta) -> Result<()> {
        check_path(&file.path)?;
        let mut ev = self.base_event(AttributionOp::Reject);
        ev.book_id = Some(file.book_id.clone());
        ev.path = Some(file.path.clone());
        ev.patch_id = Some(meta.patch_id.clone());
        ev.job = Some(meta.job);
        ev.origin = meta.origin.clone();
        self.append_event(&ev)
    }

    pub fn inspect(&self) -> Result<AttributionInspect> {
        let policy = self.policy();
        let mut files = Vec::new();
        let spans_root = self.dir().join("spans");
        if spans_root.is_dir() {
            for book in walk_json(&spans_root) {
                let Ok(text) = fs::read_to_string(&book) else {
                    continue;
                };
                let Ok(map) = serde_json::from_str::<AttributionSpanMap>(&text) else {
                    continue;
                };
                files.push(AttributionFileCounts {
                    path: map.path,
                    book_id: map.book_id,
                    scalar_len: map.scalar_len,
                    counts: counts(&map.spans)
                        .into_iter()
                        .map(|(source, scalars)| AttributionSourceCount { source, scalars })
                        .collect(),
                });
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(AttributionInspect {
            policy,
            files,
            events: self.recent_events(INSPECT_EVENTS)?,
        })
    }

    /// Words by source, surviving scalars, and entered scalars for every
    /// tracked scene of one book (`docs/addressing-ai.md` § Visibility).
    /// `read_body` returns the scene body (no `%%~` lines) for a replica path,
    /// or `None` when the file is gone. Nothing is written.
    pub fn report(
        &self,
        book_id: &str,
        read_body: impl Fn(&str) -> Option<String>,
    ) -> Result<AttributionReport> {
        let dir = self.dir().join("spans").join(sanitize_segment(book_id)?);
        let mut files = Vec::new();
        let maps = fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        {
            for path in maps {
                let Ok(text) = fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(map) = serde_json::from_str::<AttributionSpanMap>(&text) else {
                    continue;
                };
                if check_path(&map.path).is_err() {
                    continue;
                }
                let Some(body) = read_body(&map.path) else {
                    continue;
                };
                let handle = handle_of(&map.path)?;
                let stale = map.body_hash != body_hash(&body);
                let (spans, entered) = if stale {
                    let len = scalar_len(&body);
                    (
                        covering(len, AttributionSource::Imported),
                        entered_one(AttributionSource::Imported, len),
                    )
                } else {
                    let entered = entered_of(&map);
                    (map.spans, entered)
                };
                files.push(AttributionReportFile {
                    words: words_by_source(&body, &spans),
                    scalars: to_counts(counts(&spans)),
                    entered,
                    path: map.path,
                    handle,
                    stale,
                });
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(AttributionReport {
            book_id: book_id.to_string(),
            files,
        })
    }

    pub fn export_to(&self, dest: impl AsRef<Path>) -> Result<PathBuf> {
        let src = self.dir();
        let dest = dest.as_ref().join(&self.universe_id);
        copy_dir(&src, &dest)?;
        Ok(dest)
    }

    fn write_imported(
        &self,
        file: &FileRef,
        body: &str,
        reason: AttributionReason,
    ) -> Result<AttributionSpanMap> {
        let len = scalar_len(body);
        let map = self.finish_map(
            file,
            body,
            covering(len, AttributionSource::Imported),
            entered_one(AttributionSource::Imported, len),
        )?;
        let mut ev = self.file_event(
            file,
            AttributionOp::Observe,
            Some(AttributionSource::Imported),
            &map,
        );
        ev.reason = Some(reason);
        ev.insert_len = Some(len);
        self.append_event(&ev)?;
        Ok(map)
    }

    fn finish_map(
        &self,
        file: &FileRef,
        body: &str,
        spans: Vec<AttributionSpan>,
        entered: Vec<AttributionSourceCount>,
    ) -> Result<AttributionSpanMap> {
        let text_len = scalar_len(body);
        let map_len = spans.last().map(|s| s.end).unwrap_or(0);
        if map_len != text_len && !(text_len == 0 && spans.is_empty()) {
            return Err(Error::MapLength { map_len, text_len });
        }
        let map = AttributionSpanMap {
            schema_version: 1,
            universe_id: self.universe_id.clone(),
            book_id: file.book_id.clone(),
            path: file.path.clone(),
            body_hash: body_hash(body),
            scalar_len: text_len,
            updated_at: Some(now_rfc3339()),
            spans,
            entered,
        };
        self.write_json(&self.span_path(file)?, &map)?;
        Ok(map)
    }

    fn load_map(&self, file: &FileRef) -> Result<Option<AttributionSpanMap>> {
        let path = self.span_path(file)?;
        let Ok(text) = fs::read_to_string(&path) else {
            return Ok(None);
        };
        let map = serde_json::from_str(&text).map_err(|e| Error::Json(e.to_string()))?;
        Ok(Some(map))
    }

    fn span_path(&self, file: &FileRef) -> Result<PathBuf> {
        let handle = handle_of(&file.path)?;
        let book = sanitize_segment(&file.book_id)?;
        Ok(self
            .dir()
            .join("spans")
            .join(book)
            .join(format!("{handle}.json")))
    }

    fn write_json<T: serde::Serialize>(&self, path: &Path, value: &T) -> Result<()> {
        let mut text =
            serde_json::to_string_pretty(value).map_err(|e| Error::Json(e.to_string()))?;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        atomic_write_str(path, &text)?;
        set_private(path);
        Ok(())
    }

    fn log_path(&self) -> PathBuf {
        self.dir().join("log.jsonl")
    }

    fn append_event(&self, ev: &AttributionEvent) -> Result<()> {
        let dir = self.dir();
        fs::create_dir_all(&dir)?;
        let path = self.log_path();
        if path.is_file() {
            if let Ok(meta) = fs::metadata(&path) {
                if meta.len() > LOG_MAX {
                    rotate_log(&dir)?;
                }
            }
        }
        let mut line = serde_json::to_string(ev).map_err(|e| Error::Json(e.to_string()))?;
        line.push('\n');
        // Refuse to persist scene text if a future field sneaks in.
        debug_assert!(!line.contains("\"text\""));
        let mut f = OpenOptions::new().create(true).append(true).open(&path)?;
        f.write_all(line.as_bytes())?;
        set_private(&path);
        Ok(())
    }

    fn recent_events(&self, n: usize) -> Result<Vec<AttributionEvent>> {
        let path = self.log_path();
        let Ok(file) = fs::File::open(&path) else {
            return Ok(Vec::new());
        };
        let mut lines: Vec<String> = BufReader::new(file)
            .lines()
            .map_while(std::result::Result::ok)
            .collect();
        if lines.len() > n {
            lines = lines.split_off(lines.len() - n);
        }
        let mut out = Vec::new();
        for line in lines {
            if let Ok(ev) = serde_json::from_str(&line) {
                out.push(ev);
            }
        }
        Ok(out)
    }

    fn base_event(&self, op: AttributionOp) -> AttributionEvent {
        AttributionEvent {
            schema_version: 1,
            id: new_id(),
            ts: now_rfc3339(),
            universe_id: self.universe_id.clone(),
            device_id: self.device_id.clone(),
            op,
            source: None,
            book_id: None,
            path: None,
            from: None,
            to: None,
            insert_len: None,
            delete_len: None,
            body_hash_after: None,
            patch_id: None,
            job: None,
            session_id: None,
            checked_against_compendium: false,
            origin: None,
            policy: None,
            reason: None,
        }
    }

    fn file_event(
        &self,
        file: &FileRef,
        op: AttributionOp,
        source: Option<AttributionSource>,
        map: &AttributionSpanMap,
    ) -> AttributionEvent {
        let mut ev = self.base_event(op);
        ev.source = source;
        ev.book_id = Some(file.book_id.clone());
        ev.path = Some(file.path.clone());
        ev.body_hash_after = Some(map.body_hash.clone());
        ev
    }
}

fn to_counts(rows: Vec<(AttributionSource, u64)>) -> Vec<AttributionSourceCount> {
    rows.into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(source, scalars)| AttributionSourceCount { source, scalars })
        .collect()
}

fn entered_one(source: AttributionSource, len: u64) -> Vec<AttributionSourceCount> {
    let mut out = Vec::new();
    add_entered(&mut out, source, len);
    out
}

/// The map's `entered`, or its current counts when it predates the field.
fn entered_of(map: &AttributionSpanMap) -> Vec<AttributionSourceCount> {
    if map.entered.is_empty() {
        to_counts(counts(&map.spans))
    } else {
        map.entered.clone()
    }
}

fn add_entered(entered: &mut Vec<AttributionSourceCount>, source: AttributionSource, n: u64) {
    if n == 0 {
        return;
    }
    if let Some(row) = entered.iter_mut().find(|row| row.source == source) {
        row.scalars += n;
    } else {
        entered.push(AttributionSourceCount { source, scalars: n });
    }
}

/// Words by source: each counted word (FileFormatSpec 1.5 rules) belongs to
/// the source of its first scalar. Sums to the file's word count. Words a
/// span map does not cover (it should cover everything) count as imported.
pub fn words_by_source(body: &str, spans: &[AttributionSpan]) -> Vec<AttributionWordCount> {
    let mut acc: Vec<AttributionWordCount> = Vec::new();
    let mut i = 0usize;
    for at in nw_format::word_starts(body) {
        while spans.get(i).is_some_and(|span| span.end <= at) {
            i += 1;
        }
        let source = spans
            .get(i)
            .filter(|span| span.start <= at)
            .map_or(AttributionSource::Imported, |span| span.source);
        if let Some(row) = acc.iter_mut().find(|row| row.source == source) {
            row.words += 1;
        } else {
            acc.push(AttributionWordCount { source, words: 1 });
        }
    }
    acc
}

pub fn body_hash(body: &str) -> String {
    let digest = Sha256::digest(body.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn nwd_body(raw: &str) -> String {
    nw_format::NwdDocument::parse(raw, None).body
}

pub fn parse_book_nwd_rel(rel: &str) -> Result<(String, String)> {
    let rel = rel.replace('\\', "/");
    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    let [books, slug, content, file] = parts.as_slice() else {
        return Err(Error::NotNwd(rel));
    };
    if *books != "books" || *content != "content" {
        return Err(Error::NotNwd(rel));
    }
    let handle = file
        .strip_suffix(".nwd")
        .ok_or_else(|| Error::NotNwd(rel.clone()))?;
    if handle.len() != 13
        || !handle
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(Error::NotNwd(rel));
    }
    Ok(((*slug).to_string(), handle.to_string()))
}

fn handle_of(path: &str) -> Result<String> {
    Ok(parse_book_nwd_rel(path)?.1)
}

fn check_path(path: &str) -> Result<()> {
    parse_book_nwd_rel(path).map(|_| ())
}

fn sanitize_universe_id(id: &str) -> Result<String> {
    sanitize_segment(id)
}

fn sanitize_segment(id: &str) -> Result<String> {
    if id.is_empty() || id.len() > 64 {
        return Err(Error::InvalidUniverseId);
    }
    if id == "." || id == ".." || id.starts_with('.') {
        return Err(Error::InvalidUniverseId);
    }
    if id
        .bytes()
        .any(|b| b == b'/' || b == b'\\' || b == b'\0' || b == b':')
    {
        return Err(Error::InvalidUniverseId);
    }
    Ok(id.to_string())
}

fn now_rfc3339() -> String {
    let stamp = nw_format::now_timestamp();
    format!("{}T{}Z", &stamp[..10], &stamp[11..])
}

fn new_id() -> String {
    let mut buf = [0u8; 10];
    let _ = getrandom::fill(&mut buf);
    format!(
        "att_{}",
        buf.iter().map(|b| format!("{b:02x}")).collect::<String>()
    )
}

fn set_private(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
}

fn rotate_log(dir: &Path) -> std::io::Result<()> {
    let newest = dir.join("log.jsonl");
    for i in (1..LOG_KEEP).rev() {
        let from = dir.join(format!("log.jsonl.{i}"));
        let to = dir.join(format!("log.jsonl.{}", i + 1));
        if from.exists() {
            let _ = fs::remove_file(&to);
            fs::rename(&from, &to)?;
        }
    }
    let first = dir.join("log.jsonl.1");
    let _ = fs::remove_file(&first);
    if newest.exists() {
        fs::rename(&newest, first)?;
    }
    Ok(())
}

fn walk_json(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(books) = fs::read_dir(root) else {
        return out;
    };
    for book in books.flatten() {
        let path = book.path();
        if path.is_dir() {
            if let Ok(files) = fs::read_dir(&path) {
                for f in files.flatten() {
                    let p = f.path();
                    if p.extension().and_then(|e| e.to_str()) == Some("json") {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn undo_stack() -> &'static Mutex<HashMap<String, Vec<AttributionSpanMap>>> {
    static STACK: OnceLock<Mutex<HashMap<String, Vec<AttributionSpanMap>>>> = OnceLock::new();
    STACK.get_or_init(|| Mutex::new(HashMap::new()))
}

fn push_undo(path: &str, map: AttributionSpanMap) {
    if let Ok(mut g) = undo_stack().lock() {
        let stack = g.entry(path.to_string()).or_default();
        stack.push(map);
        if stack.len() > 50 {
            stack.remove(0);
        }
    }
}

fn pop_matching_undo(path: &str, hash: &str) -> Option<AttributionSpanMap> {
    let mut g = undo_stack().lock().ok()?;
    let stack = g.get_mut(path)?;
    stack
        .iter()
        .rposition(|m| m.body_hash == hash)
        .map(|i| stack.remove(i))
}

fn copy_dir(src: &Path, dest: &Path) -> Result<()> {
    if !src.is_dir() {
        fs::create_dir_all(dest)?;
        return Ok(());
    }
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if from.is_dir() {
            copy_dir(&from, &to)?;
        } else if from.is_file() {
            // Temp then rename: a link planted at the copy's name is replaced.
            nw_format::atomic_write(&to, &fs::read(&from)?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use aa_ipc::JobName;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-attr-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn store(dir: &Path) -> Store {
        Store::open(dir, "uni-test", "dev-1").unwrap()
    }

    fn file() -> FileRef {
        FileRef {
            book_id: "the-wake".into(),
            path: "books/the-wake/content/aaaaaaaaaaaaa.nwd".into(),
        }
    }

    #[test]
    fn typing_paste_blocked_and_observe() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        s.mark_whole(
            &f,
            "### Scene\n\n",
            AttributionSource::Boilerplate,
            AttributionOp::Create,
        )
        .unwrap();
        let typed = "### Scene\n\nHi\n";
        s.apply_changes(
            &f,
            typed,
            &[AttributionChange {
                from: 11,
                to: 11,
                insert_len: 3,
                source: AttributionSource::User,
                op: Some(AttributionOp::Insert),
                job: None,
                session_id: None,
            }],
        )
        .unwrap();
        let pasted = "### Scene\n\nHi there\n";
        s.apply_changes(
            &f,
            pasted,
            &[AttributionChange {
                from: 13,
                to: 13,
                insert_len: 6,
                source: AttributionSource::Paste,
                op: Some(AttributionOp::Insert),
                job: None,
                session_id: None,
            }],
        )
        .unwrap();
        s.set_policy(true).unwrap();
        s.blocked_paste(&f, 4).unwrap();
        let inspect = s.inspect().unwrap();
        assert!(inspect.policy.disable_paste);
        let log = fs::read_to_string(s.log_path()).unwrap();
        assert!(log.contains("\"op\":\"insert\""));
        assert!(log.contains("\"op\":\"blocked-paste\""));
        assert!(!log.contains("Hi there"));
        assert!(!dir.join("universes").exists());
        // replica-shaped path must not be written
        assert!(!s.dir().starts_with("/tmp/universes"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hash_mismatch_resets_imported() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        s.mark_whole(&f, "aaa", AttributionSource::User, AttributionOp::Create)
            .unwrap();
        let map = s.observe(&f, "bbb", AttributionReason::MissingMap).unwrap();
        assert_eq!(map.spans[0].source, AttributionSource::Imported);
        let log = fs::read_to_string(s.log_path()).unwrap();
        assert!(log.contains("hash-mismatch"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reimport_resets_when_the_hash_already_matches() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        s.mark_whole(
            &f,
            "aaa",
            AttributionSource::ToolingLlm,
            AttributionOp::Create,
        )
        .unwrap();
        let kept = s.observe(&f, "aaa", AttributionReason::MissingMap).unwrap();
        assert_eq!(kept.spans[0].source, AttributionSource::ToolingLlm);
        let map = s.reimport(&f, "aaa").unwrap();
        assert_eq!(map.spans.len(), 1);
        assert_eq!(map.spans[0].source, AttributionSource::Imported);
        assert_eq!(map.spans[0].start, 0);
        assert_eq!(map.spans[0].end, 3);
        assert_eq!(map.scalar_len, 3);
        let log = fs::read_to_string(s.log_path()).unwrap();
        assert!(log.contains("hash-mismatch"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn accept_llm_and_compendium_not_on_sheet() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        s.mark_whole(&f, "hello", AttributionSource::User, AttributionOp::Create)
            .unwrap();
        let meta = LlmMeta {
            patch_id: "pat_1".into(),
            job: JobName::Check,
            session_id: None,
            checked_against_compendium: true,
            origin: None,
        };
        let map = s
            .accept_manuscript(&f, "hello", "hello!", "hello!", &meta, false)
            .unwrap()
            .unwrap();
        assert!(map
            .spans
            .iter()
            .any(|sp| sp.source == AttributionSource::ToolingLlm));
        // Compendium sheet path is refused
        let sheet = FileRef {
            book_id: "the-wake".into(),
            path: "compendium/characters/mara.nwd".into(),
        };
        assert!(s
            .mark_whole(
                &sheet,
                "# Mara\n",
                AttributionSource::User,
                AttributionOp::Insert
            )
            .is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    fn entered(map: &AttributionSpanMap, source: AttributionSource) -> u64 {
        map.entered
            .iter()
            .find(|row| row.source == source)
            .map_or(0, |row| row.scalars)
    }

    fn change(from: u64, to: u64, insert_len: u64, source: AttributionSource) -> AttributionChange {
        AttributionChange {
            from,
            to,
            insert_len,
            source,
            op: None,
            job: None,
            session_id: None,
        }
    }

    /// An applied Selection rewrite is `tooling-llm` with `job: rewrite`
    /// and no session (design § Selection rewrite).
    #[test]
    fn an_applied_rewrite_is_attributed_to_rewrite() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        s.write_imported(&f, "", AttributionReason::MissingMap)
            .unwrap();
        let map = s
            .apply_changes(
                &f,
                "She walked.",
                &[change(0, 0, 11, AttributionSource::User)],
            )
            .unwrap();
        assert!(map
            .spans
            .iter()
            .all(|sp| sp.source == AttributionSource::User));
        let map = s
            .apply_changes(
                &f,
                "I walked.",
                &[AttributionChange {
                    job: Some(aa_ipc::JobName::Rewrite),
                    session_id: Some("ignored".into()),
                    ..change(0, 11, 9, AttributionSource::ToolingLlm)
                }],
            )
            .unwrap();
        let span = map
            .spans
            .iter()
            .find(|sp| sp.source == AttributionSource::ToolingLlm)
            .unwrap();
        assert_eq!(span.job, Some(aa_ipc::JobName::Rewrite));
        assert_eq!(span.session_id, None, "a rewrite has no session");
        assert!(!span.checked_against_compendium);
        // Any other job on an LLM change is not recorded.
        let map = s
            .apply_changes(
                &f,
                "I walked.!",
                &[AttributionChange {
                    job: Some(aa_ipc::JobName::Check),
                    ..change(9, 9, 1, AttributionSource::ToolingLlm)
                }],
            )
            .unwrap();
        assert!(map
            .spans
            .iter()
            .filter(|sp| sp.start >= 9)
            .all(|sp| sp.job.is_none()));
    }

    /// Text pasted from a story chat answer is `tooling-llm` with
    /// `job: story-chat` (design § Story chat, docs/addressing-ai.md).
    #[test]
    fn a_story_chat_paste_is_attributed_to_the_chat() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        s.write_imported(&f, "", AttributionReason::MissingMap)
            .unwrap();
        let map = s
            .apply_changes(
                &f,
                "Advice",
                &[AttributionChange {
                    job: Some(aa_ipc::JobName::StoryChat),
                    session_id: Some("story_1".into()),
                    ..change(0, 0, 6, AttributionSource::ToolingLlm)
                }],
            )
            .unwrap();
        let span = map
            .spans
            .iter()
            .find(|sp| sp.source == AttributionSource::ToolingLlm)
            .unwrap();
        assert_eq!(span.job, Some(aa_ipc::JobName::StoryChat));
        assert_eq!(span.session_id.as_deref(), Some("story_1"));
        // A job on a non-LLM change is not recorded.
        let map = s
            .apply_changes(
                &f,
                "AdviceXY",
                &[AttributionChange {
                    job: Some(aa_ipc::JobName::StoryChat),
                    ..change(6, 6, 2, AttributionSource::User)
                }],
            )
            .unwrap();
        assert!(map
            .spans
            .iter()
            .filter(|sp| sp.source == AttributionSource::User)
            .all(|sp| sp.job.is_none()));
    }

    #[test]
    fn entered_counts_what_came_in_and_never_subtracts() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        // 20 imported scalars.
        let map = s
            .observe(&f, "The tide pulled hard", AttributionReason::Import)
            .unwrap();
        assert_eq!(entered(&map, AttributionSource::Imported), 20);
        // The writer rewrites "pulled" (4..15 is "tide pulled") as "rose".
        let map = s
            .apply_changes(
                &f,
                "The rose hard",
                &[change(4, 15, 4, AttributionSource::User)],
            )
            .unwrap();
        assert_eq!(entered(&map, AttributionSource::Imported), 20);
        assert_eq!(entered(&map, AttributionSource::User), 4);
        let surviving = counts(&map.spans)
            .into_iter()
            .find(|(src, _)| *src == AttributionSource::Imported)
            .map_or(0, |(_, n)| n);
        assert_eq!(surviving, 9);
        // Accepting AI text adds only what the accept inserted.
        let meta = LlmMeta {
            patch_id: "pat_2".into(),
            job: JobName::Check,
            session_id: None,
            checked_against_compendium: true,
            origin: None,
        };
        let map = s
            .accept_manuscript(
                &f,
                "The rose hard",
                "The rose hard at dawn",
                "The rose hard at dawn",
                &meta,
                false,
            )
            .unwrap()
            .unwrap();
        assert_eq!(entered(&map, AttributionSource::ToolingLlm), 8);
        assert_eq!(entered(&map, AttributionSource::Imported), 20);
        // A reset starts history over.
        let map = s
            .observe(&f, "Something else", AttributionReason::MissingMap)
            .unwrap();
        assert_eq!(map.entered.len(), 1);
        assert_eq!(entered(&map, AttributionSource::Imported), 14);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_map_without_entered_reads_as_its_counts() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        let map = s
            .mark_whole(&f, "abc", AttributionSource::User, AttributionOp::Create)
            .unwrap();
        let mut value = serde_json::to_value(&map).unwrap();
        value.as_object_mut().unwrap().remove("entered");
        let text = value.to_string();
        fs::write(s.span_path(&f).unwrap(), text).unwrap();
        let map = s
            .apply_changes(&f, "abcd", &[change(3, 3, 1, AttributionSource::Paste)])
            .unwrap();
        assert_eq!(entered(&map, AttributionSource::User), 3);
        assert_eq!(entered(&map, AttributionSource::Paste), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn report_counts_words_by_first_scalar_and_flags_stale_files() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        let body = "### Scene\n\nOne two three\n";
        s.mark_whole(
            &f,
            "### Scene\n\n",
            AttributionSource::Boilerplate,
            AttributionOp::Create,
        )
        .unwrap();
        // "One two three\n" typed by the writer, then "two" pasted over.
        s.apply_changes(&f, body, &[change(11, 11, 14, AttributionSource::User)])
            .unwrap();
        s.apply_changes(&f, body, &[change(15, 18, 3, AttributionSource::Paste)])
            .unwrap();
        let other = FileRef {
            book_id: "the-wake".into(),
            path: "books/the-wake/content/bbbbbbbbbbbbb.nwd".into(),
        };
        s.mark_whole(
            &other,
            "old words",
            AttributionSource::User,
            AttributionOp::Create,
        )
        .unwrap();
        let report = s
            .report("the-wake", |rel| match rel {
                "books/the-wake/content/aaaaaaaaaaaaa.nwd" => Some(body.to_string()),
                "books/the-wake/content/bbbbbbbbbbbbb.nwd" => Some("changed on disk".to_string()),
                _ => None,
            })
            .unwrap();
        assert_eq!(report.files.len(), 2);
        let a = &report.files[0];
        assert_eq!(a.handle, "aaaaaaaaaaaaa");
        assert!(!a.stale);
        let words = |source| {
            a.words
                .iter()
                .find(|w| w.source == source)
                .map_or(0, |w| w.words)
        };
        assert_eq!(words(AttributionSource::Boilerplate), 1);
        assert_eq!(words(AttributionSource::User), 2);
        assert_eq!(words(AttributionSource::Paste), 1);
        let total: u64 = a.words.iter().map(|w| w.words).sum();
        assert_eq!(total, nw_format::count_text(body).words);
        let b = &report.files[1];
        assert!(b.stale);
        assert_eq!(
            b.words,
            vec![AttributionWordCount {
                source: AttributionSource::Imported,
                words: 3
            }]
        );
        // Another book's maps are not listed.
        assert!(s.report("other-book", |_| None).unwrap().files.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_rebase_keeps_local_sources_for_untouched_text() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        let before = "Mine here.\n";
        s.mark_whole(&f, before, AttributionSource::User, AttributionOp::Create)
            .unwrap();
        let after = "Mine here.\nFrom the laptop.\n";
        let map = s.rebase(&f, before, after).unwrap();
        let user: u64 = map
            .spans
            .iter()
            .filter(|sp| sp.source == AttributionSource::User)
            .map(|sp| sp.end - sp.start)
            .sum();
        let imported: u64 = map
            .spans
            .iter()
            .filter(|sp| sp.source == AttributionSource::Imported)
            .map(|sp| sp.end - sp.start)
            .sum();
        assert_eq!(user, 11);
        assert_eq!(imported, 17);
        assert_eq!(entered(&map, AttributionSource::Imported), 17);
        assert_eq!(entered(&map, AttributionSource::User), 11);
        let log = fs::read_to_string(s.log_path()).unwrap();
        assert!(log.contains("\"reason\":\"sync-rebase\""));
        // A map that did not match the pre-merge body resets the whole file.
        let map = s.rebase(&f, "something else", "Brand new\n").unwrap();
        assert_eq!(map.spans.len(), 1);
        assert_eq!(map.spans[0].source, AttributionSource::Imported);
        // Rebasing to the body the map already has changes nothing.
        let same = s.rebase(&f, "x", "Brand new\n").unwrap();
        assert_eq!(same.spans, map.spans);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn log_has_no_text_field() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        s.mark_whole(
            &f,
            "secret prose",
            AttributionSource::User,
            AttributionOp::Create,
        )
        .unwrap();
        let log = fs::read_to_string(s.log_path()).unwrap();
        assert!(!log.contains("secret prose"));
        assert!(!log.contains("\"text\""));
        let _ = fs::remove_dir_all(&dir);
    }

    fn cursor_origin() -> aa_ipc::PatchOrigin {
        aa_ipc::PatchOrigin {
            kind: aa_ipc::PatchOriginKind::Mcp,
            connection_id: "conn_1".into(),
            connection_label: "Cursor".into(),
            client_name: Some("cursor".into()),
            client_version: None,
        }
    }

    #[test]
    fn mcp_accept_tags_spans_and_reject_writes_no_spans() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        s.mark_whole(&f, "hello", AttributionSource::User, AttributionOp::Create)
            .unwrap();
        let meta = LlmMeta {
            patch_id: "pat_mcp".into(),
            job: JobName::Mcp,
            session_id: None,
            checked_against_compendium: false,
            origin: Some(cursor_origin()),
        };
        let map = s
            .accept_manuscript(&f, "hello", "hello tide", "hello tide", &meta, false)
            .unwrap()
            .unwrap();
        let llm = map
            .spans
            .iter()
            .find(|sp| sp.source == AttributionSource::ToolingLlm)
            .unwrap();
        assert_eq!(llm.job, Some(JobName::Mcp));
        assert!(!llm.checked_against_compendium);
        assert_eq!(llm.origin.as_ref().unwrap().connection_label, "Cursor");
        let log = fs::read_to_string(s.log_path()).unwrap();
        let accept = log
            .lines()
            .find(|l| l.contains("\"op\":\"accept\""))
            .unwrap();
        assert!(accept.contains("\"source\":\"tooling-llm\""));
        assert!(accept.contains("\"connectionLabel\":\"Cursor\""));
        assert!(!accept.contains("checkedAgainstCompendium"));
        assert!(!accept.contains("hello tide"));

        let before = s.inspect().unwrap();
        s.reject_manuscript(&f, &meta).unwrap();
        let after = s.inspect().unwrap();
        assert_eq!(before.files, after.files);
        let log = fs::read_to_string(s.log_path()).unwrap();
        let reject = log
            .lines()
            .find(|l| l.contains("\"op\":\"reject\""))
            .unwrap();
        assert!(reject.contains("\"connectionLabel\":\"Cursor\""));
        assert!(!reject.contains("hello"));
        let _ = fs::remove_dir_all(&dir);
    }

    fn llm_text(body: &str, map: &AttributionSpanMap) -> String {
        let chars: Vec<char> = body.chars().collect();
        map.spans
            .iter()
            .filter(|s| s.source == AttributionSource::ToolingLlm)
            .map(|s| {
                chars
                    .iter()
                    .skip(s.start as usize)
                    .take((s.end - s.start) as usize)
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn replace_all_keeps_the_ai_label_on_the_ai_text() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        let head = "Mara ran. ".repeat(12);
        let ai = "The model wrote this sentence.";
        let mine = " I wrote this one by hand, every word.";
        let before = format!("{head}{ai}{mine}");
        s.mark_whole(
            &f,
            &format!("{head}{mine}"),
            AttributionSource::User,
            AttributionOp::Create,
        )
        .unwrap();
        let mut add = change(
            head.len() as u64,
            head.len() as u64,
            ai.len() as u64,
            AttributionSource::ToolingLlm,
        );
        add.job = Some(JobName::Rewrite);
        let map = s.apply_changes(&f, &before, &[add]).unwrap();
        assert_eq!(llm_text(&before, &map), ai);

        let after = before.replace("Mara", "Jo");
        let changes: Vec<_> = before
            .match_indices("Mara")
            .map(|(i, _)| change(i as u64, i as u64 + 4, 2, AttributionSource::User))
            .collect();
        let map = s.apply_changes(&f, &after, &changes).unwrap();
        assert_eq!(llm_text(&after, &map), ai);
        assert_eq!(map.spans.last().map(|s| s.end), Some(map.scalar_len));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bold_marks_keep_the_ai_label_on_the_ai_text() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        let before = "Hello The model wrote this sentence. Bye";
        s.mark_whole(&f, before, AttributionSource::User, AttributionOp::Create)
            .unwrap();
        let start = "Hello ".len() as u64;
        let end = start + "The model wrote this sentence.".len() as u64;
        let mut mark = change(start, end, end - start, AttributionSource::ToolingLlm);
        mark.job = Some(JobName::Rewrite);
        s.apply_changes(&f, before, &[mark]).unwrap();
        let after = "Hello **The model wrote this sentence.** Bye";
        let map = s
            .apply_changes(
                &f,
                after,
                &[
                    change(start, start, 2, AttributionSource::User),
                    change(end, end, 2, AttributionSource::User),
                ],
            )
            .unwrap();
        assert_eq!(llm_text(after, &map), "The model wrote this sentence.");
        assert_eq!(map.spans.last().map(|s| s.end), Some(map.scalar_len));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn paste_over_a_selection_keeps_the_map_the_length_of_the_text() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        let body =
            "### Harbor night\n\nThe tide pulled at the pilings and I wrote the rest by hand.";
        s.mark_whole(&f, body, AttributionSource::User, AttributionOp::Create)
            .unwrap();
        let map = s
            .apply_changes(
                &f,
                body,
                &[
                    change(18, 33, 0, AttributionSource::User),
                    change(18, 18, 8, AttributionSource::ToolingLlm),
                    change(18, 18, 7, AttributionSource::User),
                ],
            )
            .unwrap();
        assert_eq!(map.spans.last().map(|s| s.end), Some(map.scalar_len));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn several_inserts_at_one_offset_keep_the_map_the_length_of_the_text() {
        let dir = tmp();
        let s = store(&dir);
        let f = file();
        s.mark_whole(&f, "ab", AttributionSource::User, AttributionOp::Create)
            .unwrap();
        let map = s
            .apply_changes(
                &f,
                "aXYb",
                &[
                    change(1, 1, 1, AttributionSource::Paste),
                    change(1, 1, 1, AttributionSource::User),
                ],
            )
            .unwrap();
        assert_eq!(map.spans.last().map(|s| s.end), Some(4));
        let _ = fs::remove_dir_all(&dir);
    }
}
