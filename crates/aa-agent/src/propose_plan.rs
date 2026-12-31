//! `propose_plan_patch` and `propose_scene_rows` (docs/snowflake-design.md
//! § propose_plan_patch, SD1). Narrow and checked here, not only in the
//! prompt: one plan-role note of the session's work, the current step or one
//! before it, its heading and helper lines kept, every scene-list row id
//! kept, and a size cap that stops runaway output. `patch.enqueue` checks
//! the plan role again.

use std::collections::BTreeMap;

use aa_ipc::{
    JobName, NodeRole, PatchAuthor, PatchFile, PatchKind, PatchRecord, PatchStatus, PlanSceneRow,
    WorkMeta,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::host::JobHost;
use crate::propose::{FileInput, ProposeArgs};

/// The work and step a Snowflake session follows, fixed by Rust per turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanPin {
    pub book_id: String,
    pub step: String,
}

/// The pin an outside agent gets: every plan note of the work. SD1's
/// current-step limit is the in-app coach's, not an MCP client's.
pub const ANY_STEP: &str = "*";

/// Fallback word caps by step. The cap in force is at least three times the
/// step's largest sized target.
fn base_cap(step: &str) -> usize {
    match step {
        "sentence" => 60,
        "paragraph" => 250,
        "page" => 1_500,
        "four-pages" => 4_000,
        "narratives" => 30_000,
        _ => 4_000,
    }
}

/// Most scene-list rows a proposal may hold.
pub const SCENE_ROWS_MAX: usize = 400;

struct WorkView {
    book_path: String,
    work: WorkMeta,
}

fn load_work(host: &JobHost, scope_id: &str) -> Result<WorkView, String> {
    let (book_id, group) = universe::split_scope(scope_id);
    let universe = universe::load_doc(host.jail.root()).map_err(|e| e.to_string())?;
    let book = universe
        .books
        .iter()
        .find(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| format!("unknown work {book_id}"))?;
    let rel = format!("{}/work.json", book.path.trim_end_matches('/'));
    let abs = host.jail.resolve(&rel).map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(abs).map_err(|_| "this work has no plan".to_string())?;
    // A season's or story's own plan when the pin names one.
    let work = universe::project_scope(
        universe::parse_work(&text).map_err(|e| e.to_string())?,
        group,
    );
    if work.plan.is_none() {
        return Err("this work has no plan".into());
    }
    Ok(WorkView {
        book_path: book.path.trim_end_matches('/').to_string(),
        work,
    })
}

fn note_rel(host: &JobHost, view: &WorkView, step: &str) -> Option<String> {
    view.work.nodes.iter().find_map(|(h, n)| {
        (n.role == Some(NodeRole::Plan)
            && n.plan_step.as_deref() == Some(step)
            && plan_handle(host, view, h))
        .then(|| format!("{}/content/{h}.nwd", view.book_path))
    })
}

fn step_of_rel(host: &JobHost, view: &WorkView, rel: &str) -> Option<String> {
    let handle = rel.rsplit('/').next()?.strip_suffix(".nwd")?;
    let node = view.work.nodes.get(handle)?;
    (node.role == Some(NodeRole::Plan)
        && rel == format!("{}/content/{handle}.nwd", view.book_path)
        && plan_handle(host, view, handle))
    .then(|| node.plan_step.clone())
    .flatten()
}

fn plan_handle(host: &JobHost, view: &WorkView, handle: &str) -> bool {
    let Ok(root) = host.jail.resolve(&view.book_path) else {
        return false;
    };
    !universe::under_novel_root(&root, handle)
}

/// Steps the session may change: its own, and any step before it.
fn writable_steps(view: &WorkView, current: &str) -> Vec<String> {
    let Some(plan) = view.work.plan.as_ref() else {
        return Vec::new();
    };
    let order = universe::plan_display_order(plan);
    if current == ANY_STEP {
        return order;
    }
    match order.iter().position(|s| s == current) {
        Some(pos) => order.into_iter().take(pos + 1).collect(),
        None => vec![current.to_string()],
    }
}

fn cap_for(view: &WorkView, step: &str) -> usize {
    let targets = universe::plan_effective_targets(&view.work);
    let sized = targets
        .get(&format!("{step}.words.max"))
        .map(|v| (*v as usize).saturating_mul(3))
        .unwrap_or(0);
    base_cap(step).max(sized)
}

/// The note's `%%~` header lines, its body, and the hash of the raw text.
fn read_current(host: &JobHost, rel: &str) -> Result<(String, String, String), String> {
    let abs = host.jail.resolve(rel).map_err(|e| e.to_string())?;
    let raw = std::fs::read_to_string(&abs).map_err(|e| format!("read {rel}: {e}"))?;
    let hashed = universe::content_hash(&raw);
    let mut headers = String::new();
    let mut body = String::new();
    let mut in_head = true;
    for line in raw.lines() {
        if in_head && line.starts_with("%%~") {
            headers.push_str(line);
            headers.push('\n');
            continue;
        }
        in_head = false;
        body.push_str(line);
        body.push('\n');
    }
    Ok((headers, body, hashed))
}

/// The note's own leading lines: its heading and the `%Synopsis:` helper
/// right after it.
fn head_lines(current: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lines = current.lines().filter(|l| !l.trim().is_empty());
    if let Some(first) = lines.next() {
        if first.trim_start().starts_with('#') {
            out.push(first.to_string());
            if let Some(second) = lines.next() {
                if second.trim_start().to_lowercase().starts_with("%synopsis:") {
                    out.push(second.to_string());
                }
            }
        }
    }
    out
}

/// Drop a heading and helper the model wrote at the top, so the note keeps
/// its own.
fn strip_head(text: &str) -> String {
    let mut lines: Vec<&str> = text.lines().filter(|l| !l.starts_with("%%~")).collect();
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    if lines
        .first()
        .is_some_and(|l| l.trim_start().starts_with("# "))
    {
        lines.remove(0);
        while lines.first().is_some_and(|l| l.trim().is_empty()) {
            lines.remove(0);
        }
        if lines
            .first()
            .is_some_and(|l| l.trim_start().to_lowercase().starts_with("%synopsis:"))
        {
            lines.remove(0);
        }
    }
    lines.join("\n").trim().to_string()
}

fn record(
    host: &JobHost,
    summary: &str,
    path: String,
    proposed_text: String,
    base_hash: String,
) -> PatchRecord {
    PatchRecord {
        schema_version: 1,
        id: String::new(),
        created_at: String::new(),
        job: host.job,
        status: PatchStatus::Pending,
        kind: PatchKind::Manuscript,
        files: vec![PatchFile {
            path,
            base_hash,
            proposed_text,
            diff: None,
            new_file: false,
            delete_file: false,
        }],
        session_id: Some(host.session_id.clone()),
        group_id: None,
        summary: Some(summary.to_string()),
        findings: Vec::new(),
        author: Some(PatchAuthor::Agent),
        origin: None,
        structure: None,
    }
}

fn enqueue(host: &JobHost, rec: PatchRecord) -> String {
    let summary = rec.summary.clone().unwrap_or_default();
    let paths: Vec<String> = rec.files.iter().map(|f| f.path.clone()).collect();
    match host.enqueue(rec) {
        Ok(queued) => {
            host.emit(json!({
                "type": "patch_enqueued",
                "patchId": queued.id,
                "summary": summary,
                "paths": paths,
                "findings": Value::Array(Vec::new()),
            }));
            queued.reply()
        }
        Err(e) => format!("enqueue failed: {e}"),
    }
}

fn row_ids(text: &str) -> Vec<String> {
    universe::plan_scene_rows(text)
        .into_iter()
        .filter_map(|r| r.row_id)
        .collect()
}

/// `propose_plan_patch`: the full new body of one plan note.
pub fn execute_plan(host: &JobHost, pin: &PlanPin, args: &ProposeArgs) -> String {
    if !matches!(host.job, JobName::Plan | JobName::Mcp) {
        return "propose_plan_patch is only available in a Snowflake session".into();
    }
    let [file] = args.files.as_slice() else {
        return "propose_plan_patch takes exactly one plan note".into();
    };
    let view = match load_work(host, &pin.book_id) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let path = file.path.replace('\\', "/");
    if path.contains("..") || path.starts_with('/') || path.contains('\0') {
        return format!("path escape: {}", file.path);
    }
    if path.ends_with(".nwx") {
        return format!("*.nwx is forbidden: {}", file.path);
    }
    let Some(step) = step_of_rel(host, &view, &path) else {
        let hint = note_rel(host, &view, &pin.step).unwrap_or_default();
        return format!(
            "propose_plan_patch changes only a plan note of this work, not {}. This step's note is {hint}.",
            file.path
        );
    };
    if !writable_steps(&view, &pin.step).contains(&step) {
        return format!(
            "this session is on step {}; it can change that step's note or an earlier one, not {step}",
            pin.step
        );
    }
    if file.new_file.unwrap_or(false) || file.delete_file.unwrap_or(false) {
        return "propose_plan_patch cannot create or delete a note".into();
    }
    if file.set.is_some() || !file.remove.is_empty() {
        return "propose_plan_patch takes the note body in nwd".into();
    }
    let proposed = file
        .nwd
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| file.proposed_text.clone());
    let body = strip_head(&proposed);
    let (headers, current, hashed) = match read_current(host, &path) {
        Ok(t) => t,
        Err(e) => return e,
    };
    if step == "scenes" {
        let rows = universe::plan_scene_rows(&body).len();
        if rows > SCENE_ROWS_MAX {
            return format!("the scene list has {rows} rows; the limit is {SCENE_ROWS_MAX}");
        }
        let kept = row_ids(&body);
        if let Some(lost) = row_ids(&current).into_iter().find(|id| !kept.contains(id)) {
            return format!(
                "the scene list must keep every %Plan.row id (missing {lost}). Use propose_scene_rows to delete a row."
            );
        }
    } else {
        let words = universe::plan_word_count(&universe::plan_prose_of(&body));
        let cap = cap_for(&view, &step);
        if words > cap {
            return format!("that note is {words} words; this step's limit is {cap}");
        }
    }
    let mut text = headers;
    for line in head_lines(&current) {
        text.push_str(&line);
        text.push_str("\n\n");
    }
    text.push_str(&body);
    text.push('\n');
    // A plan note is often built from plan_get, so a missing read stays allowed.
    let base = host.read_hash(&path).unwrap_or(hashed);
    enqueue(host, record(host, &args.summary, path, text, base))
}

/// One row to add or change.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowInput {
    /// Existing row to change. Absent adds a row.
    #[serde(default)]
    pub row_id: Option<String>,
    #[serde(default)]
    pub chapter: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub pov: Option<String>,
    /// What happens.
    #[serde(default)]
    pub synopsis: Option<String>,
    /// `%Plan.<name>` columns to set. An empty value clears one.
    #[serde(default)]
    pub columns: BTreeMap<String, String>,
    /// For a new row: put it right after this row id.
    #[serde(default)]
    pub after: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneRowsArgs {
    pub summary: String,
    #[serde(default)]
    pub upsert: Vec<RowInput>,
    #[serde(default)]
    pub delete: Vec<String>,
}

fn clean(s: &str) -> String {
    s.replace(['\n', '\r'], " ").trim().to_string()
}

fn new_row_id(taken: &[String]) -> String {
    let base = universe::new_ulid()
        .unwrap_or_else(|_| "row".into())
        .to_lowercase();
    let mut n = 8;
    loop {
        let id = format!("r{}", base.chars().rev().take(n).collect::<String>());
        if !taken.contains(&id) || n >= base.len() {
            return id;
        }
        n += 2;
    }
}

/// `propose_scene_rows`: change the scene list as data. Rust writes the note.
pub fn execute_scene_rows(host: &JobHost, pin: &PlanPin, args: &SceneRowsArgs) -> String {
    if !matches!(host.job, JobName::Plan | JobName::Mcp) {
        return "propose_scene_rows is only available in a Snowflake session".into();
    }
    if args.upsert.is_empty() && args.delete.is_empty() {
        return "propose_scene_rows needs rows to add, change, or delete".into();
    }
    let view = match load_work(host, &pin.book_id) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if !writable_steps(&view, &pin.step)
        .iter()
        .any(|s| s == "scenes")
    {
        return format!(
            "this session is on step {}; the scene list (step 8) comes later",
            pin.step
        );
    }
    let Some(path) = note_rel(host, &view, "scenes") else {
        return "this work's plan has no scene list note".into();
    };
    let (headers, current, hashed) = match read_current(host, &path) {
        Ok(t) => t,
        Err(e) => return e,
    };
    let preamble = universe::plan_scene_list_preamble(&current);
    let mut rows: Vec<PlanSceneRow> = universe::plan_scene_rows(&current);
    let mut taken: Vec<String> = rows.iter().filter_map(|r| r.row_id.clone()).collect();
    // Rows without an id get one now, so every row can be named later.
    for row in &mut rows {
        if row.row_id.is_none() {
            let id = new_row_id(&taken);
            taken.push(id.clone());
            row.row_id = Some(id);
        }
    }
    for id in &args.delete {
        let before = rows.len();
        rows.retain(|r| r.row_id.as_deref() != Some(id.as_str()));
        if rows.len() == before {
            return format!("no row {id} in the scene list");
        }
    }
    for input in &args.upsert {
        let apply = |row: &mut PlanSceneRow| {
            if let Some(c) = &input.chapter {
                row.chapter = Some(clean(c)).filter(|s| !s.is_empty());
            }
            if let Some(t) = &input.title {
                row.title = clean(t);
            }
            if let Some(p) = &input.pov {
                row.pov = Some(clean(p)).filter(|s| !s.is_empty());
            }
            if let Some(s) = &input.synopsis {
                row.synopsis = Some(clean(s)).filter(|s| !s.is_empty());
            }
            for (k, v) in &input.columns {
                let key = clean(k).to_lowercase();
                if key.is_empty()
                    || key == "row"
                    || !key
                        .chars()
                        .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
                {
                    continue;
                }
                let v = clean(v);
                if v.is_empty() {
                    row.plan.remove(&key);
                } else {
                    row.plan.insert(key, v);
                }
            }
        };
        match &input.row_id {
            Some(id) => {
                let Some(row) = rows
                    .iter_mut()
                    .find(|r| r.row_id.as_deref() == Some(id.as_str()))
                else {
                    return format!("no row {id} in the scene list");
                };
                apply(row);
            }
            None => {
                let title = input.title.as_deref().map(clean).unwrap_or_default();
                if title.is_empty() {
                    return "a new row needs a title".into();
                }
                let id = new_row_id(&taken);
                taken.push(id.clone());
                let mut row = PlanSceneRow {
                    row_id: Some(id),
                    chapter: None,
                    title,
                    pov: None,
                    synopsis: None,
                    plan: BTreeMap::new(),
                    notes: Vec::new(),
                };
                apply(&mut row);
                let at = input
                    .after
                    .as_deref()
                    .and_then(|a| rows.iter().position(|r| r.row_id.as_deref() == Some(a)))
                    .map(|i| i + 1)
                    .unwrap_or(rows.len());
                if row.chapter.is_none() {
                    row.chapter = at
                        .checked_sub(1)
                        .and_then(|i| rows.get(i))
                        .and_then(|r| r.chapter.clone());
                }
                rows.insert(at, row);
            }
        }
    }
    if rows.len() > SCENE_ROWS_MAX {
        return format!(
            "the scene list would have {} rows; the limit is {SCENE_ROWS_MAX}",
            rows.len()
        );
    }
    let text = format!(
        "{headers}{}",
        universe::plan_render_scene_list(&current, &preamble, &rows)
    );
    enqueue(host, record(host, &args.summary, path, text, hashed))
}

/// `queue_plan_action` input: one Planning action for the pinned work.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanActionArgs {
    pub summary: String,
    pub action: aa_ipc::StructureOp,
}

/// `queue_plan_action`: queue one Planning action (a step state, a check, a
/// custom step, Build outline, and the rest) as a structure record. Rust
/// runs the writer's command on Accept, or on enqueue when the writer set
/// Planning to Act. Only for the session's own work.
pub fn execute_plan_action(host: &JobHost, pin: &PlanPin, args: &PlanActionArgs) -> String {
    if !matches!(host.job, JobName::Plan | JobName::Mcp) {
        return "queue_plan_action is only available in a Snowflake session".into();
    }
    let Some(book) = args.action.plan_book() else {
        return "queue_plan_action takes a Planning action".into();
    };
    let (book, group) = universe::split_scope(book);
    let (pin_book, pin_group) = universe::split_scope(&pin.book_id);
    let same = group == pin_group
        && universe::load_doc(host.jail.root())
            .ok()
            .and_then(|u| {
                u.books
                    .iter()
                    .find(|b| b.id == book || b.slug == book)
                    .map(|b| b.id == pin_book || b.slug == pin_book)
            })
            .unwrap_or(false);
    if !same {
        return format!(
            "queue_plan_action acts only on this session's work ({})",
            pin.book_id
        );
    }
    if args.summary.trim().is_empty() {
        return "queue_plan_action needs a one-line summary".into();
    }
    let rec = PatchRecord {
        schema_version: 1,
        id: String::new(),
        created_at: String::new(),
        job: host.job,
        status: PatchStatus::Pending,
        kind: PatchKind::Structure,
        files: Vec::new(),
        session_id: Some(host.session_id.clone()),
        group_id: None,
        summary: Some(args.summary.chars().take(200).collect()),
        findings: Vec::new(),
        author: Some(PatchAuthor::Agent),
        origin: None,
        structure: Some(args.action.clone()),
    };
    enqueue(host, rec)
}

/// The arguments `queue_plan_action` takes, for the tool definition.
pub fn plan_action_parameters() -> Value {
    json!({
        "type": "object",
        "properties": {
            "summary": {"type": "string", "description": "One line on what this does and why."},
            "action": {
                "type": "object",
                "description": "One of: {op: planState, bookId, change: {change: setStep, step, state (todo|active|done|skipped|off)} | {change: stillFine, step} | {change: ignoreCheck, check, ignore} | {change: renameStep, step, label} | {change: reorderSteps, order} | {change: setTargets, targets} | {change: linkRow, rowId, handle} | {change: setCast, ids}}; {op: planAddStep, bookId, label}; {op: planImportOutline, bookId}; {op: planBuildOutline, bookId, rowIds}; {op: planUnbuild, bookId, handles}; {op: planFlashSynopsis, bookId}; {op: planRemove, bookId}; {op: planNewVersion, spec: {sourceBookId, title, cast, plan, sceneList}}.",
                "properties": {"op": {"type": "string"}},
                "required": ["op"]
            }
        },
        "required": ["summary", "action"]
    })
}

/// The arguments `propose_plan_patch` takes, for the tool definition.
pub fn plan_patch_parameters() -> Value {
    json!({
        "type": "object",
        "properties": {
            "summary": {"type": "string", "description": "One line on what changes and why."},
            "files": {
                "type": "array",
                "minItems": 1,
                "maxItems": 1,
                "items": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "The plan note: books/<slug>/content/<handle>.nwd"},
                        "nwd": {"type": "string", "description": "The note's full new body. Its heading and helper line are kept."}
                    },
                    "required": ["path", "nwd"]
                }
            }
        },
        "required": ["summary", "files"]
    })
}

/// The arguments `propose_scene_rows` takes, for the tool definition.
pub fn scene_rows_parameters() -> Value {
    json!({
        "type": "object",
        "properties": {
            "summary": {"type": "string"},
            "upsert": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "rowId": {"type": "string", "description": "An existing row to change; omit to add a row."},
                        "chapter": {"type": "string"},
                        "title": {"type": "string"},
                        "pov": {"type": "string", "description": "A Compendium character."},
                        "synopsis": {"type": "string", "description": "What happens."},
                        "columns": {"type": "object", "additionalProperties": {"type": "string"}, "description": "%Plan.<name> columns, such as pages, quarter, conflict. An empty value clears one."},
                        "after": {"type": "string", "description": "For a new row: the row id it follows."}
                    }
                }
            },
            "delete": {"type": "array", "items": {"type": "string"}, "description": "Row ids to delete."}
        },
        "required": ["summary"]
    })
}

/// A one-file input as `ProposeArgs`, for MCP callers that pass path and body.
pub fn single(summary: &str, path: &str, nwd: &str) -> ProposeArgs {
    ProposeArgs {
        summary: summary.to_string(),
        files: vec![FileInput {
            path: path.to_string(),
            nwd: Some(nwd.to_string()),
            ..FileInput::default()
        }],
        findings: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Setup {
        parent: std::path::PathBuf,
        open: universe::OpenUniverse,
        book: String,
        status: aa_ipc::PlanStatus,
    }

    fn setup() -> Setup {
        let parent = crate::replica_fixture::tmp();
        let mut open = universe::create(&parent, "Plan Sea").unwrap();
        let book = universe::create_book(&mut open, "The Tide Breaks", "the-tide-breaks").unwrap();
        let (status, _) = universe::plan_start(
            &mut open,
            &aa_ipc::PlanStart {
                book_id: book.id.clone(),
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        Setup {
            parent,
            open,
            book: book.id,
            status,
        }
    }

    fn rel(s: &Setup, step: &str) -> String {
        s.status
            .steps
            .iter()
            .find(|x| x.id == step)
            .unwrap()
            .note_rel
            .clone()
            .unwrap()
    }

    fn capture(open: &universe::OpenUniverse) -> (JobHost, Arc<Mutex<Vec<PatchRecord>>>) {
        let queued = Arc::new(Mutex::new(Vec::new()));
        let q = Arc::clone(&queued);
        let mut host = crate::replica_fixture::job_host(open, JobName::Plan);
        host.enqueue = Arc::new(move |rec| {
            q.lock().unwrap().push(rec);
            Ok("pat_plan".into())
        });
        (host, queued)
    }

    fn pin(s: &Setup, step: &str) -> PlanPin {
        PlanPin {
            book_id: s.book.clone(),
            step: step.into(),
        }
    }

    #[test]
    fn a_plan_patch_keeps_the_heading_and_stays_on_plan_notes() {
        let s = setup();
        let (host, queued) = capture(&s.open);
        let sentence = rel(&s, "sentence");
        let out = execute_plan(
            &host,
            &pin(&s, "sentence"),
            &single(
                "Tighten",
                &sentence,
                "# Something else\n\nA navigator who hears drowned ships.",
            ),
        );
        assert_eq!(out, "Enqueued pat_plan");
        let rec = queued.lock().unwrap()[0].clone();
        assert_eq!(rec.job, JobName::Plan);
        let text = &rec.files[0].proposed_text;
        assert!(text.contains("# One sentence\n\n%Synopsis:"), "{text}");
        assert!(text.contains("A navigator who hears drowned ships."));
        assert!(!text.contains("Something else"));

        // Refusals: a later step, a manuscript scene, nwx, two files, size.
        let page = rel(&s, "page");
        assert!(
            execute_plan(&host, &pin(&s, "sentence"), &single("x", &page, "Later."))
                .contains("step sentence")
        );
        // An earlier step is fine while on a later one.
        assert_eq!(
            execute_plan(&host, &pin(&s, "page"), &single("x", &sentence, "Earlier.")),
            "Enqueued pat_plan"
        );
        assert!(execute_plan(
            &host,
            &pin(&s, "sentence"),
            &single("x", "books/the-tide-breaks/content/aaaaaaaaaaaaa.nwd", "x")
        )
        .contains("only a plan note"));
        assert!(execute_plan(
            &host,
            &pin(&s, "sentence"),
            &single("x", "books/the-tide-breaks/nwProject.nwx", "x")
        )
        .contains("nwx"));
        let mut two = single("x", &sentence, "a");
        two.files.push(two.files[0].clone());
        assert!(execute_plan(&host, &pin(&s, "sentence"), &two).contains("exactly one"));
        let long = "word ".repeat(200);
        assert!(
            execute_plan(&host, &pin(&s, "sentence"), &single("x", &sentence, &long))
                .contains("limit")
        );
        let mut chat = host.clone();
        chat.job = JobName::StoryChat;
        assert!(
            execute_plan(&chat, &pin(&s, "sentence"), &single("x", &sentence, "a"))
                .contains("Snowflake session")
        );
        universe::close(&s.open).unwrap();
        let _ = std::fs::remove_dir_all(s.parent);
    }

    #[test]
    fn scene_rows_are_edited_as_data_and_keep_their_ids() {
        let mut s = setup();
        let (host, queued) = capture(&s.open);
        let args: SceneRowsArgs = serde_json::from_value(json!({
            "summary": "First scenes",
            "upsert": [
                {"title": "The seizure", "chapter": "Chapter 1", "pov": "Mara", "synopsis": "The guild impounds the boat.", "columns": {"conflict": "Guild vs Mara"}},
                {"title": "Report", "pov": "Voss", "synopsis": "Voss reads."}
            ]
        }))
        .unwrap();
        assert!(execute_scene_rows(&host, &pin(&s, "sentence"), &args).contains("comes later"));
        assert_eq!(
            execute_scene_rows(&host, &pin(&s, "scenes"), &args),
            "Enqueued pat_plan"
        );
        let text = queued.lock().unwrap()[0].files[0].proposed_text.clone();
        let rows = universe::plan_scene_rows(&text);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.row_id.is_some()));
        assert_eq!(rows[1].chapter.as_deref(), Some("Chapter 1"));
        // The file's %%~ headers stay first, then the note's own heading.
        assert_eq!(
            text.lines().find(|l| !l.starts_with("%%~")),
            Some("# Scene list")
        );

        // A full-body plan patch on the scene list must keep every row id.
        let scenes = rel(&s, "scenes");
        let hash = universe::read_nwd(&s.open, &scenes).unwrap().hash;
        universe::write_nwd(&mut s.open, &scenes, &text, &hash, false).unwrap();
        let dropped = "### Only one\n@pov: Mara\n";
        assert!(
            execute_plan(&host, &pin(&s, "scenes"), &single("x", &scenes, dropped))
                .contains("keep every")
        );
        let id = rows[0].row_id.clone().unwrap();
        let del: SceneRowsArgs =
            serde_json::from_value(json!({"summary": "cut", "delete": [id]})).unwrap();
        assert_eq!(
            execute_scene_rows(&host, &pin(&s, "scenes"), &del),
            "Enqueued pat_plan"
        );
        let after = queued.lock().unwrap().last().unwrap().files[0]
            .proposed_text
            .clone();
        assert_eq!(universe::plan_scene_rows(&after).len(), 1);
        universe::close(&s.open).unwrap();
        let _ = std::fs::remove_dir_all(s.parent);
    }
}
