//! Engine glue for `crates/attribution`. Write-path failures are logged, not fatal.

use crate::host::{Engine, State};
use aa_engine_macros::command;
use aa_ipc::{
    AttributionChange, AttributionInspect, AttributionOp, AttributionPolicy, AttributionReason,
    AttributionReport, AttributionSource, AttributionSpanMap, PatchKind,
};
use attribution::{llm_meta_for, FileRef, Store};
use universe::{ApplyOutcome, OpenUniverse};

use crate::error::InvokeError;
use crate::state::AppState;

fn settings_dir(app: &Engine) -> Result<std::path::PathBuf, InvokeError> {
    app.path().app_config_dir().map_err(InvokeError::from)
}

pub fn store(app: &Engine, open: &OpenUniverse) -> Result<Store, InvokeError> {
    let dir = settings_dir(app)?;
    let (device_id, _) = universe::load_or_create_device(&dir)?;
    Ok(Store::open(dir, &open.universe.id, &device_id)?)
}

pub fn file_ref(open: &OpenUniverse, rel: &str) -> Result<FileRef, InvokeError> {
    let rel = rel.replace('\\', "/");
    let (slug, _) = universe::parse_book_nwd_rel(&rel)?;
    let book = open
        .universe
        .books
        .iter()
        .find(|b| b.slug == slug || b.id == slug)
        .ok_or(universe::Error::UnknownBook(slug))?;
    Ok(FileRef {
        book_id: book.id.clone(),
        path: rel,
    })
}

pub fn observe_rel(
    app: &Engine,
    open: &OpenUniverse,
    rel: &str,
    body: &str,
    reason: AttributionReason,
) {
    let Ok(store) = store(app, open) else {
        return;
    };
    let Ok(file) = file_ref(open, rel) else {
        return;
    };
    let _ = store.observe(&file, body, reason);
}

fn is_book_scene(rel: &str) -> bool {
    rel.starts_with("books/") && rel.contains("/content/") && rel.ends_with(".nwd")
}

/// Local bodies of the book scenes the fetched remote changes, read under the
/// write lock just before `git_sync::integrate` (`docs/addressing-ai.md`
/// § Sync rebase). Only those files are read.
pub fn capture_incoming(state: &AppState, root: &std::path::Path) -> Vec<(String, String)> {
    let Ok(rels) = git_sync::incoming_modified(root, is_book_scene) else {
        return Vec::new();
    };
    if rels.is_empty() {
        return Vec::new();
    }
    let Ok(guard) = state.open.lock() else {
        return Vec::new();
    };
    let Some(open) = guard.as_ref() else {
        return Vec::new();
    };
    rels.into_iter()
        .filter_map(|rel| {
            universe::read_nwd(open, &rel)
                .ok()
                .map(|doc| (rel, doc.text))
        })
        .collect()
}

/// After the merge: keep this device's sources for text the merge did not
/// change. A file still in conflict is left for the conflict flow (it resets
/// to `imported` when next opened). A failure leaves the old map, which
/// resets to `imported` on next open, like the other attribution write paths.
pub fn rebase_incoming(
    app: &Engine,
    state: &AppState,
    root: &std::path::Path,
    before: Vec<(String, String)>,
) {
    if before.is_empty() {
        return;
    }
    let conflicted: Vec<String> = git_sync::conflict_files(root)
        .map(|files| files.into_iter().map(|f| f.path).collect())
        .unwrap_or_default();
    let Ok(guard) = state.open.lock() else {
        return;
    };
    let Some(open) = guard.as_ref() else {
        return;
    };
    let Ok(store) = store(app, open) else {
        return;
    };
    for (rel, old) in before {
        if conflicted.contains(&rel) {
            continue;
        }
        let Ok(file) = file_ref(open, &rel) else {
            continue;
        };
        let Ok(doc) = universe::read_nwd(open, &rel) else {
            continue;
        };
        let _ = store.rebase(&file, &old, &doc.text);
    }
}

pub fn mark_boilerplate(app: &Engine, open: &OpenUniverse, rel: &str, body: &str) {
    let Ok(store) = store(app, open) else {
        return;
    };
    let Ok(file) = file_ref(open, rel) else {
        return;
    };
    let _ = store.mark_whole(
        &file,
        body,
        AttributionSource::Boilerplate,
        AttributionOp::Create,
    );
}

/// The source of the text at scalar `offset` in `rel`, from its span map.
/// `user` when the file has no map or no span there.
pub fn source_at(app: &Engine, open: &OpenUniverse, rel: &str, offset: u64) -> AttributionSource {
    let (Ok(store), Ok(file)) = (store(app, open), file_ref(open, rel)) else {
        return AttributionSource::User;
    };
    store
        .span_map(&file)
        .ok()
        .flatten()
        .and_then(|m| {
            m.spans
                .into_iter()
                .find(|s| s.start <= offset && offset < s.end)
                .map(|s| s.source)
        })
        .unwrap_or(AttributionSource::User)
}

/// Text copied from elsewhere into `rel`: `before` → `after` differ in one
/// run, which takes `source`. Text that did not change keeps its spans.
pub fn mark_copy(
    app: &Engine,
    open: &OpenUniverse,
    rel: &str,
    before: &str,
    after: &str,
    source: AttributionSource,
) {
    let (Ok(store), Ok(file)) = (store(app, open), file_ref(open, rel)) else {
        return;
    };
    let a: Vec<char> = before.chars().collect();
    let b: Vec<char> = after.chars().collect();
    let prefix = a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count();
    let suffix = a
        .iter()
        .skip(prefix)
        .rev()
        .zip(b.iter().skip(prefix).rev())
        .take_while(|(x, y)| x == y)
        .count();
    let from = prefix as u64;
    let to = (a.len() - suffix) as u64;
    let insert_len = (b.len() - suffix - prefix) as u64;
    if store.span_map(&file).ok().flatten().is_none() {
        let _ = store.observe(&file, before, AttributionReason::MissingMap);
    }
    let _ = store.apply_changes(
        &file,
        after,
        &[aa_ipc::AttributionChange {
            from,
            to,
            insert_len,
            source,
            op: Some(AttributionOp::Insert),
            job: None,
            session_id: None,
        }],
    );
}

/// Text copied from `src_rel` and appended to `dst_rel` keeps the sources
/// it had there, span by span. `dst_before` is the destination body before
/// the append; `segment` is the appended text, found in the source body.
pub fn copy_spans(
    app: &Engine,
    open: &OpenUniverse,
    src_rel: &str,
    dst_rel: &str,
    dst_before: &str,
    segment: &str,
) {
    let (Ok(store), Ok(dst), Ok(src)) = (
        store(app, open),
        file_ref(open, dst_rel),
        file_ref(open, src_rel),
    ) else {
        return;
    };
    let Ok(src_doc) = universe::read_nwd(open, src_rel) else {
        return;
    };
    let src_text = src_doc.text;
    let seg_trim = segment.trim_end_matches('\n');
    let Some(byte) = src_text.find(seg_trim) else {
        mark_copy(
            app,
            open,
            dst_rel,
            dst_before,
            &format!("{dst_before}{segment}"),
            AttributionSource::User,
        );
        return;
    };
    let off = src_text.get(..byte).map(|t| t.chars().count()).unwrap_or(0) as u64;
    let len = segment.chars().count() as u64;
    let spans = store
        .span_map(&src)
        .ok()
        .flatten()
        .map(|m| m.spans)
        .unwrap_or_default();
    if store.span_map(&dst).ok().flatten().is_none() {
        let _ = store.observe(&dst, dst_before, AttributionReason::MissingMap);
    }
    let base = dst_before.chars().count() as u64;
    let mut changes = Vec::new();
    let mut at = 0u64;
    while at < len {
        let pos = off + at;
        let span = spans.iter().find(|s| s.start <= pos && pos < s.end);
        let (source, end) = match span {
            Some(s) => (s.source, (s.end - off).min(len)),
            None => {
                let next = spans
                    .iter()
                    .filter(|s| s.start > pos)
                    .map(|s| s.start - off)
                    .min()
                    .unwrap_or(len)
                    .min(len);
                (AttributionSource::User, next)
            }
        };
        let run = end.saturating_sub(at).max(1);
        changes.push(aa_ipc::AttributionChange {
            from: base,
            to: base,
            insert_len: run,
            source,
            op: Some(AttributionOp::Insert),
            job: None,
            session_id: None,
        });
        at += run;
    }
    let _ = store.apply_changes(&dst, &format!("{dst_before}{segment}"), &changes);
}

pub fn mark_imported(app: &Engine, open: &OpenUniverse, rels: &[String]) {
    let Ok(store) = store(app, open) else {
        return;
    };
    for rel in rels {
        if !rel.contains("/content/") {
            continue;
        }
        let Ok(file) = file_ref(open, rel) else {
            continue;
        };
        let Ok(doc) = universe::read_nwd(open, rel) else {
            continue;
        };
        let _ = store.mark_whole(
            &file,
            &doc.text,
            AttributionSource::Imported,
            AttributionOp::Create,
        );
    }
}

pub fn mark_stubs(app: &Engine, open: &OpenUniverse, rels: &[String]) {
    let Ok(store) = store(app, open) else {
        return;
    };
    for rel in rels {
        let Ok(file) = file_ref(open, rel) else {
            continue;
        };
        let Ok(doc) = universe::read_nwd(open, rel) else {
            continue;
        };
        let _ = store.mark_whole(
            &file,
            &doc.text,
            AttributionSource::Compendium,
            AttributionOp::Accept,
        );
    }
}

pub fn mark_rels(
    app: &Engine,
    open: &OpenUniverse,
    rels: &[String],
    source: AttributionSource,
    op: AttributionOp,
) {
    let Ok(store) = store(app, open) else {
        return;
    };
    for rel in rels {
        let Ok(file) = file_ref(open, rel) else {
            continue;
        };
        let Ok(read) = universe::read_nwd(open, rel) else {
            continue;
        };
        let _ = store.mark_whole(&file, &read.text, source, op);
    }
}

pub fn mark_book_docs(
    app: &Engine,
    open: &OpenUniverse,
    book_id: &str,
    source: AttributionSource,
    op: AttributionOp,
    reason: Option<AttributionReason>,
) {
    let Ok(store) = store(app, open) else {
        return;
    };
    let Ok(docs) = universe::list_docs(open, book_id) else {
        return;
    };
    for doc in docs {
        let Ok(file) = file_ref(open, &doc.rel) else {
            continue;
        };
        let Ok(read) = universe::read_nwd(open, &doc.rel) else {
            continue;
        };
        if let Some(reason) = reason {
            let _ = store.observe(&file, &read.text, reason);
        } else {
            let _ = store.mark_whole(&file, &read.text, source, op);
        }
    }
}

/// What follows every apply, by the writer's Accept or an agent at Act: the
/// watcher skips our own writes, attribution records them, and open editors
/// and sheets hear which files changed.
pub fn finish_apply(
    app: Option<&Engine>,
    own_writes: &crate::watch::OwnWrites,
    open: &OpenUniverse,
    out: &ApplyOutcome,
) {
    let rels = crate::watch::replaced_paths(
        out.record
            .files
            .iter()
            .map(|f| f.path.as_str())
            .chain(out.touched.iter().map(String::as_str))
            .chain(out.stub_rels.iter().map(String::as_str)),
    );
    crate::watch::note_paths(own_writes, &rels);
    if let Some(app) = app {
        apply_outcome(app, open, out);
        crate::watch::emit_replaced(app, &rels);
    }
}

pub fn apply_outcome(app: &Engine, open: &OpenUniverse, out: &ApplyOutcome) {
    let Ok(store) = store(app, open) else {
        return;
    };
    if out.record.kind == PatchKind::Manuscript {
        let meta = llm_meta_for(&out.record);
        for delta in &out.manuscript {
            let Ok(file) = file_ref(open, &delta.path) else {
                continue;
            };
            let _ = store.accept_manuscript(
                &file,
                &delta.base_body,
                &delta.proposed_body,
                &delta.resolved_body,
                &meta,
                delta.delete,
            );
        }
    }
    for rel in &out.boilerplate {
        let Ok(doc) = universe::read_nwd(open, rel) else {
            continue;
        };
        mark_boilerplate(app, open, rel, &doc.text);
    }
    mark_stubs(app, open, &out.stub_rels);
    if let Some(applied) = &out.plan {
        crate::plan::attribute(app, open, applied);
        let _ = app.emit("work:changed", "");
        if matches!(applied, universe::PlanApplied::NewVersion { .. }) {
            let _ = app.emit("universe:changed", ());
        }
    }
}

pub fn reject_record(app: &Engine, open: &OpenUniverse, rec: &aa_ipc::PatchRecord) {
    if rec.kind != PatchKind::Manuscript {
        return;
    }
    let Ok(store) = store(app, open) else {
        return;
    };
    for f in &rec.files {
        let Ok(file) = file_ref(open, &f.path) else {
            continue;
        };
        let _ = store.reject_manuscript(&file, &llm_meta_for(rec));
    }
}

#[command(background)]
pub fn attribution_policy_get(
    app: Engine,
    state: State<AppState>,
) -> Result<AttributionPolicy, InvokeError> {
    let guard = state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(store(&app, open)?.policy())
}

#[command]
pub fn attribution_policy_set(
    app: Engine,
    state: State<AppState>,
    disable_paste: bool,
) -> Result<AttributionPolicy, InvokeError> {
    let guard = state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    // Checked under the open lock: a switch sets the flag before it swaps.
    state.refuse_window_behind()?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(store(&app, open)?.set_policy(disable_paste)?)
}

#[command]
pub fn attribution_apply(
    app: Engine,
    state: State<AppState>,
    path: String,
    body: String,
    changes: Vec<AttributionChange>,
) -> Result<AttributionSpanMap, InvokeError> {
    let guard = state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    // Checked under the open lock: a switch sets the flag before it swaps.
    state.refuse_window_behind()?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let store = store(&app, open)?;
    let file = file_ref(open, &path)?;
    Ok(store.apply_changes(&file, &body, &changes)?)
}

#[command]
pub fn attribution_blocked_paste(
    app: Engine,
    state: State<AppState>,
    path: String,
    insert_len: u64,
) -> Result<(), InvokeError> {
    let guard = state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    // Checked under the open lock: a switch sets the flag before it swaps.
    state.refuse_window_behind()?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let store = store(&app, open)?;
    let file = file_ref(open, &path)?;
    store.blocked_paste(&file, insert_len)?;
    Ok(())
}

#[command]
pub fn attribution_inspect(
    app: Engine,
    state: State<AppState>,
) -> Result<AttributionInspect, InvokeError> {
    let guard = state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(store(&app, open)?.inspect()?)
}

/// Words by source for every tracked scene of one book. Rust reads each scene
/// body itself; no body crosses to the webview (`docs/addressing-ai.md` § Visibility).
#[command]
pub fn attribution_report(
    app: Engine,
    state: State<AppState>,
    book_id: String,
) -> Result<AttributionReport, InvokeError> {
    let guard = state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let book = open
        .universe
        .books
        .iter()
        .find(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| universe::Error::UnknownBook(book_id.clone()))?;
    let store = store(&app, open)?;
    Ok(store.report(&book.id, |rel| {
        universe::read_nwd(open, rel).ok().map(|doc| doc.text)
    })?)
}

/// `dest` lands inside `root` (canonical), even when it or its folders do not
/// exist yet: the nearest existing parent is resolved, then the rest appended.
fn dest_inside_replica(root: &std::path::Path, dest: &std::path::Path) -> std::io::Result<bool> {
    if dest.exists() {
        return Ok(std::fs::canonicalize(dest)?.starts_with(root));
    }
    let mut cur = dest.to_path_buf();
    while let Some(parent) = cur.parent() {
        if parent.as_os_str().is_empty() {
            break;
        }
        if parent.exists() {
            let rest = dest.strip_prefix(parent).unwrap_or(dest);
            return Ok(std::fs::canonicalize(parent)?.join(rest).starts_with(root));
        }
        cur = parent.to_path_buf();
    }
    Ok(dest.starts_with(root))
}

#[command]
pub fn attribution_export(
    app: Engine,
    state: State<AppState>,
    dest: String,
) -> Result<String, InvokeError> {
    crate::commands::refuse_window_path(&app, "dest", &dest)?;
    let guard = state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    // The replica is synced; an export written into it would reach the remote.
    let root = std::fs::canonicalize(open.root()).map_err(universe::Error::from)?;
    if dest_inside_replica(&root, std::path::Path::new(&dest)).map_err(universe::Error::from)? {
        return Err(universe::Error::PathEscape(dest).into());
    }
    let path = store(&app, open)?.export_to(dest)?;
    Ok(path.display().to_string())
}

#[command]
pub fn attribution_observe(
    app: Engine,
    state: State<AppState>,
    path: String,
    body: String,
    reset: Option<bool>,
) -> Result<AttributionSpanMap, InvokeError> {
    let guard = state.open.lock().map_err(|e| InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    })?;
    // Checked under the open lock: a switch sets the flag before it swaps.
    state.refuse_window_behind()?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    let store = store(&app, open)?;
    let file = file_ref(open, &path)?;
    if reset.unwrap_or(false) {
        return Ok(store.reimport(&file, &body)?);
    }
    Ok(store.observe(&file, &body, AttributionReason::MissingMap)?)
}

#[cfg(test)]
mod book_from_collection_tests {
    use super::*;
    use aa_ipc::{AttributionOp, AttributionSource};
    use attribution::{FileRef, Store};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};
    use universe::{
        book_tree, holdings_book_from_collection, holdings_create_collection,
        holdings_create_snippet, read_nwd, write_nwd,
    };
    use universe::{create as create_universe, OpenUniverse};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "aa-attr-book-from-collection-{}-{n}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_body(open: &mut OpenUniverse, rel: &str, body: &str) {
        let read = read_nwd(open, rel).unwrap();
        write_nwd(open, rel, body, &read.hash, false).unwrap();
    }

    /// Acceptance for #102: after New book from collection, only the seeded
    /// title-page H1 is marked boilerplate. A moved collection H1 is not.
    #[test]
    fn only_seeded_title_page_h1_is_boilerplate() {
        let parent = tmp();
        let attr_dir = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let collection = holdings_create_collection(&mut uni, "Shorts").unwrap();
        let part = holdings_create_snippet(&mut uni, &collection.handle, "Part One").unwrap();
        let scene = holdings_create_snippet(&mut uni, &collection.handle, "Harbor").unwrap();
        let part_body = "# Part One\n\nA whole part, already H1.\n";
        let scene_body = "### Harbor\n\nTide against the pilings.\n";
        write_body(&mut uni, part.rel.as_deref().unwrap(), part_body);
        write_body(&mut uni, scene.rel.as_deref().unwrap(), scene_body);

        let (book, title_page_rel) = holdings_book_from_collection(
            &mut uni,
            &collection.handle,
            "Short stories",
            aa_ipc::WorkPreset::Novel,
        )
        .unwrap();

        // Same marking the holdings_book_from_collection command performs.
        let store = Store::open(&attr_dir, &uni.universe.id, "dev-1").unwrap();
        let title_doc = read_nwd(&uni, &title_page_rel).unwrap();
        store
            .mark_whole(
                &FileRef {
                    book_id: book.id.clone(),
                    path: title_page_rel.clone(),
                },
                &title_doc.text,
                AttributionSource::Boilerplate,
                AttributionOp::Create,
            )
            .unwrap();

        let rows = book_tree(&uni, &book.id).unwrap();
        let moved_h1 = rows.iter().find(|item| item.name == "Part One").unwrap();
        let moved_rel = moved_h1.rel.as_deref().unwrap();
        assert_eq!(moved_h1.heading.as_deref(), Some("H1"));
        assert_ne!(moved_rel, title_page_rel.as_str());
        assert!(rows.iter().any(|item| item.name == "Harbor"));

        let title_map = store
            .observe(
                &FileRef {
                    book_id: book.id.clone(),
                    path: title_page_rel.clone(),
                },
                &title_doc.text,
                AttributionReason::MissingMap,
            )
            .unwrap();
        assert_eq!(title_map.spans[0].source, AttributionSource::Boilerplate);

        // The command never marked the moved H1, so it has no span map yet —
        // and therefore is not boilerplate.
        let inspect = store.inspect().unwrap();
        assert!(
            inspect.files.iter().all(|f| f.path != moved_rel),
            "moved H1 must not receive a boilerplate span map"
        );
        let title_counts = inspect
            .files
            .iter()
            .find(|f| f.path == title_page_rel)
            .unwrap();
        assert!(title_counts
            .counts
            .iter()
            .any(|c| c.source == AttributionSource::Boilerplate && c.scalars > 0));

        let _ = fs::remove_dir_all(&parent);
        let _ = fs::remove_dir_all(&attr_dir);
    }
}
