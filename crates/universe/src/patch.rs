//! Patch queue: `patches/pending|accepted|rejected` + `log.jsonl`.
//!
//! Apply takes the short `write_mu` (held by the Tauri command). Jobs/Sync
//! take `run_mu` later; this module never holds a long lock.

use std::fs;
use std::path::{Path, PathBuf};

use aa_ipc::{
    ApplyRemainingReport, CompendiumEntry, JobName, PatchFile, PatchKind, PatchOrigin,
    PatchOriginal, PatchPreview, PatchRecord, PatchStatus, ResolvedFile, StructureOp, WriteAck,
};

/// Manuscript file state captured around `apply` so attribution can run after.
#[derive(Debug, Clone)]
pub struct ManuscriptDelta {
    pub path: String,
    pub base_body: String,
    pub proposed_body: String,
    pub resolved_body: String,
    pub delete: bool,
}

#[derive(Debug, Clone)]
pub struct ApplyOutcome {
    pub ack: WriteAck,
    pub record: PatchRecord,
    pub manuscript: Vec<ManuscriptDelta>,
    pub stub_rels: Vec<String>,
    /// Replica paths this apply wrote, so the watcher can ignore them.
    pub touched: Vec<String>,
    /// New documents that should be marked boilerplate. A subset of `touched`.
    pub boilerplate: Vec<String>,
    /// A plan action's writes, attributed as the writer's command does.
    pub plan: Option<crate::plan_apply::PlanApplied>,
}

#[derive(Debug, Default)]
struct StructureEffect {
    touched: Vec<String>,
    boilerplate: Vec<String>,
    plan: Option<crate::plan_apply::PlanApplied>,
}
use nw_format::{atomic_write_str, unix_newlines};

use crate::error::{Error, Result};
use crate::id::new_ulid;
use crate::json::patch_to_canonical_json;
use crate::nwd::{content_hash, parse_book_nwd_rel};
use crate::open::{rfc3339_now, OpenUniverse};

pub const EMPTY_HASH: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

const PENDING: &str = "patches/pending";
const ACCEPTED: &str = "patches/accepted";
const REJECTED: &str = "patches/rejected";
const LOG: &str = "patches/log.jsonl";

pub fn list(open: &OpenUniverse) -> Result<Vec<PatchRecord>> {
    let mut out = Vec::new();
    let dir = open.root().join(PENDING);
    if !dir.is_dir() {
        return Ok(out);
    }
    let mut names: Vec<_> = fs::read_dir(&dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    names.sort();
    for path in names {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut rec) = serde_json::from_str::<PatchRecord>(&text) else {
            continue;
        };
        if rec.status == PatchStatus::Pending {
            if let Ok(true) = any_stale(open, &rec) {
                rec.status = PatchStatus::Stale;
                let _ = write_record(open, PENDING, &rec);
            }
        }
        out.push(rec);
    }
    Ok(out)
}

pub fn preview(open: &OpenUniverse, id: &str) -> Result<PatchPreview> {
    let record = load_pending(open, id)?;
    let mut originals = Vec::new();
    for file in &record.files {
        originals.push(read_original(open, &file.path)?);
    }
    Ok(PatchPreview { record, originals })
}

pub fn enqueue(open: &OpenUniverse, mut rec: PatchRecord) -> Result<PatchRecord> {
    if rec.schema_version != 1 {
        return Err(Error::UnsupportedSchema(rec.schema_version));
    }
    validate_origin(&rec)?;
    validate_kind(&rec)?;
    validate_snowflake(open, &rec)?;
    if rec.id.trim().is_empty() {
        rec.id = format!("pat_{}", new_ulid()?);
    }
    if rec.created_at.trim().is_empty() {
        rec.created_at = rfc3339_now();
    }
    rec.status = PatchStatus::Pending;
    for f in &mut rec.findings {
        if f.id.trim().is_empty() {
            f.id = format!("fnd_{}", new_ulid()?);
        }
    }
    for file in &mut rec.files {
        prepare_file(open, rec.kind, file)?;
    }
    write_record(open, PENDING, &rec)?;
    Ok(rec)
}

pub fn apply(
    open: &mut OpenUniverse,
    id: &str,
    resolved: Option<Vec<ResolvedFile>>,
) -> Result<WriteAck> {
    Ok(apply_detailed(open, id, resolved)?.ack)
}

pub fn apply_detailed(
    open: &mut OpenUniverse,
    id: &str,
    resolved: Option<Vec<ResolvedFile>>,
) -> Result<ApplyOutcome> {
    let mut rec = load_pending(open, id)?;
    if rec.status == PatchStatus::Stale {
        return Err(Error::Stale(rec.id));
    }
    if rec.kind == PatchKind::Finding || rec.kind == PatchKind::Structure {
        if rec.kind == PatchKind::Structure && any_stale(open, &rec)? {
            rec.status = PatchStatus::Stale;
            write_record(open, PENDING, &rec)?;
            return Err(Error::Stale(rec.id));
        }
        let effect = if rec.kind == PatchKind::Structure {
            let op = rec.structure.clone().ok_or_else(|| {
                Error::InvalidPatch("kind structure needs a structure operation".into())
            })?;
            match apply_structure(open, &op) {
                Ok(effect) => effect,
                Err(Error::Stale(_)) => {
                    rec.status = PatchStatus::Stale;
                    write_record(open, PENDING, &rec)?;
                    return Err(Error::Stale(rec.id));
                }
                Err(e) => return Err(e),
            }
        } else {
            StructureEffect::default()
        };
        rec.status = PatchStatus::Accepted;
        move_record(open, &rec, ACCEPTED)?;
        append_log(open, &rec, "accepted")?;
        return Ok(ApplyOutcome {
            ack: WriteAck {
                hash: EMPTY_HASH.to_string(),
            },
            record: rec,
            manuscript: Vec::new(),
            stub_rels: Vec::new(),
            touched: effect.touched,
            boilerplate: effect.boilerplate,
            plan: effect.plan,
        });
    }
    if any_stale(open, &rec)? {
        rec.status = PatchStatus::Stale;
        write_record(open, PENDING, &rec)?;
        return Err(Error::Stale(rec.id));
    }
    honor_locks(open, &rec)?;

    let texts: Vec<(String, String, bool, String)> = rec
        .files
        .iter()
        .map(|f| {
            let text = resolved
                .as_ref()
                .and_then(|rs| rs.iter().find(|r| r.path == f.path))
                .map(|r| r.text.clone())
                .unwrap_or_else(|| f.proposed_text.clone());
            (
                f.path.clone(),
                unix_newlines(&text),
                f.delete_file,
                unix_newlines(&f.proposed_text),
            )
        })
        .collect();

    if rec.kind == PatchKind::Compendium {
        for (path, text, delete, _) in &texts {
            crate::compendium::require_patch_file(open, path, text, *delete)?;
        }
    }

    let mut manuscript = Vec::new();
    if rec.kind == PatchKind::Manuscript {
        for (path, resolved_text, delete, proposed_text) in &texts {
            let orig = read_original(open, path)?;
            manuscript.push(ManuscriptDelta {
                path: path.clone(),
                base_body: nwd_body_text(&orig.text),
                proposed_body: nwd_body_text(proposed_text),
                resolved_body: nwd_body_text(resolved_text),
                delete: *delete,
            });
        }
    }

    let originals = snapshot_originals(open, &texts)?;
    for (i, (path, text, delete, _)) in texts.iter().enumerate() {
        if let Err(e) = (|| {
            failpoint(&format!("apply:{path}"))?;
            apply_one(open, path, text, *delete)
        })() {
            let rollback = originals
                .get(..=i)
                .and_then(|slice| restore_originals(open, slice));
            return Err(match rollback {
                Some(restore) => Error::RollbackFailed {
                    cause: e.to_string(),
                    rollback: restore.to_string(),
                },
                None => e,
            });
        }
    }
    let mut stub_rels = Vec::new();
    if rec.kind == PatchKind::Compendium {
        for (path, text, delete, _) in &texts {
            if *delete || !path.ends_with(".json") {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<CompendiumEntry>(text) {
                stub_rels.extend(crate::compendium::maybe_upsert_stubs(open, &entry));
            }
        }
    }

    rec.status = PatchStatus::Accepted;
    move_record(open, &rec, ACCEPTED)?;
    append_log(open, &rec, "accepted")?;
    mark_overlapping_stale(open, &rec)?;
    rebuild_touched(open, &rec);

    let hash = texts
        .first()
        .map(|(_, t, _, _)| content_hash(t))
        .unwrap_or_else(|| EMPTY_HASH.to_string());
    Ok(ApplyOutcome {
        ack: WriteAck { hash },
        record: rec,
        manuscript,
        stub_rels,
        touched: Vec::new(),
        boilerplate: Vec::new(),
        plan: None,
    })
}

fn nwd_body_text(raw: &str) -> String {
    nw_format::NwdDocument::parse(raw, None).body
}

pub fn reject(open: &OpenUniverse, id: &str) -> Result<()> {
    let mut rec = load_pending(open, id)?;
    rec.status = PatchStatus::Rejected;
    move_record(open, &rec, REJECTED)?;
    append_log(open, &rec, "rejected")?;
    Ok(())
}

/// Apply every non-stale pending patch. Skip stale; do not auto-apply them.
/// `prefer_id` is applied first with `resolved` (open merge view).
///
/// A non-stale failure after one or more patches landed returns
/// `Error::PartialApply`, which carries the report and outcomes of what is
/// already on disk. Callers that write to disk must not drop it.
pub fn apply_remaining(
    open: &mut OpenUniverse,
    prefer_id: Option<&str>,
    resolved: Option<Vec<ResolvedFile>>,
) -> Result<ApplyRemainingReport> {
    Ok(apply_remaining_detailed(open, prefer_id, resolved)?.0)
}

/// A non-stale failure after `accepted` patches already landed. With none
/// accepted the cause is returned bare; otherwise it is wrapped so the caller
/// can still refresh editors and attribute what is on disk.
fn partial_apply(
    accepted: u32,
    ids: Vec<String>,
    paths: Vec<String>,
    outcomes: Vec<ApplyOutcome>,
    cause: Error,
) -> Error {
    partial_apply_with_stale(accepted, 0, ids, paths, outcomes, cause)
}

fn partial_apply_with_stale(
    accepted: u32,
    skipped_stale: u32,
    ids: Vec<String>,
    paths: Vec<String>,
    outcomes: Vec<ApplyOutcome>,
    cause: Error,
) -> Error {
    if accepted == 0 {
        return cause;
    }
    Error::PartialApply(Box::new(crate::error::PartialApply {
        report: ApplyRemainingReport {
            accepted,
            skipped_stale,
            ids,
            paths,
        },
        outcomes,
        cause,
    }))
}

pub fn apply_remaining_detailed(
    open: &mut OpenUniverse,
    prefer_id: Option<&str>,
    resolved: Option<Vec<ResolvedFile>>,
) -> Result<(ApplyRemainingReport, Vec<ApplyOutcome>)> {
    let mut accepted = 0u32;
    let mut ids = Vec::new();
    let mut paths = Vec::new();
    let mut outcomes = Vec::new();

    if let Some(id) = prefer_id {
        if let Ok(rec) = load_pending(open, id) {
            if rec.status != PatchStatus::Stale {
                match apply_detailed(open, id, resolved) {
                    Ok(out) => {
                        accepted += 1;
                        ids.push(rec.id.clone());
                        paths.extend(rec.files.iter().map(|f| f.path.clone()));
                        outcomes.push(out);
                    }
                    Err(Error::Stale(_)) => {}
                    Err(e) => {
                        return Err(partial_apply(accepted, ids, paths, outcomes, e));
                    }
                }
            }
        }
    }

    let mut tried = std::collections::HashSet::new();
    loop {
        let items = list(open)?;
        let Some(next) = items
            .iter()
            .find(|p| p.status != PatchStatus::Stale && !tried.contains(&p.id))
            .cloned()
        else {
            let skipped_stale = items
                .iter()
                .filter(|p| p.status == PatchStatus::Stale)
                .count() as u32;
            return Ok((
                ApplyRemainingReport {
                    accepted,
                    skipped_stale,
                    ids,
                    paths,
                },
                outcomes,
            ));
        };
        tried.insert(next.id.clone());
        match apply_detailed(open, &next.id, None) {
            Ok(out) => {
                accepted += 1;
                ids.push(next.id.clone());
                paths.extend(next.files.iter().map(|f| f.path.clone()));
                outcomes.push(out);
            }
            Err(Error::Stale(_)) => {
                if let Ok(mut rec) = load_pending(open, &next.id) {
                    if rec.status != PatchStatus::Stale {
                        rec.status = PatchStatus::Stale;
                        let _ = write_record(open, PENDING, &rec);
                    }
                }
                continue;
            }
            Err(e) => {
                let skipped = list(open)
                    .map(|items| {
                        items
                            .iter()
                            .filter(|p| p.status == PatchStatus::Stale)
                            .count() as u32
                    })
                    .unwrap_or(0);
                return Err(partial_apply_with_stale(
                    accepted, skipped, ids, paths, outcomes, e,
                ));
            }
        }
    }
}

fn prepare_file(open: &OpenUniverse, kind: PatchKind, file: &mut PatchFile) -> Result<()> {
    validate_path(kind, &file.path)?;
    if file.delete_file && file.new_file {
        return Err(Error::InvalidPatch(
            "file cannot be both newFile and deleteFile".into(),
        ));
    }
    if file.delete_file && !file.proposed_text.is_empty() {
        return Err(Error::InvalidPatch(
            "deleteFile requires empty proposedText".into(),
        ));
    }
    let orig = read_original(open, &file.path)?;
    if file.new_file {
        if !orig.missing {
            return Err(Error::AlreadyExists(open.jail.resolve(&file.path)?));
        }
        file.base_hash = EMPTY_HASH.to_string();
    } else {
        if orig.missing && !file.delete_file {
            return Err(Error::InvalidPatch(format!(
                "missing file for patch: {}",
                file.path
            )));
        }
        if !file.base_hash.is_empty() && file.base_hash != orig.hash {
            return Err(Error::Stale(file.path.clone()));
        }
        file.base_hash = orig.hash;
    }
    if kind == PatchKind::Compendium {
        crate::compendium::require_patch_file(
            open,
            &file.path,
            &file.proposed_text,
            file.delete_file,
        )?;
    }
    if file.diff.is_none() {
        file.diff = Some(compute_diff(&file.path, &orig.text, &file.proposed_text));
    }
    Ok(())
}

fn validate_origin(rec: &PatchRecord) -> Result<()> {
    match (rec.job, rec.origin.as_ref()) {
        (JobName::Mcp, None) => Err(Error::InvalidPatch("job mcp requires origin".into())),
        (JobName::Mcp, Some(origin)) => check_origin(origin),
        (_, Some(_)) => Err(Error::InvalidPatch(
            "origin is only allowed when job is mcp".into(),
        )),
        (_, None) => Ok(()),
    }
}

fn check_origin(origin: &PatchOrigin) -> Result<()> {
    if origin.connection_id.trim().is_empty() || origin.connection_label.trim().is_empty() {
        return Err(Error::InvalidPatch(
            "origin needs connectionId and connectionLabel".into(),
        ));
    }
    Ok(())
}

/// A Snowflake coach writes only plan notes (SD1): every manuscript file of a
/// `job: snowflake` record must be a `plan`-role note.
fn validate_snowflake(open: &OpenUniverse, rec: &PatchRecord) -> Result<()> {
    if rec.job != JobName::Plan || rec.kind != PatchKind::Manuscript {
        return Ok(());
    }
    for file in &rec.files {
        if file.new_file || file.delete_file || !crate::plan::is_plan_note(open, &file.path) {
            return Err(Error::InvalidPatch(format!(
                "a Snowflake patch may change only an existing plan note: {}",
                file.path
            )));
        }
    }
    Ok(())
}

fn validate_kind(rec: &PatchRecord) -> Result<()> {
    match rec.kind {
        PatchKind::Finding => {
            if !rec.files.is_empty() {
                return Err(Error::InvalidPatch(
                    "kind finding must have empty files[]".into(),
                ));
            }
            if rec.structure.is_some() {
                return Err(Error::InvalidPatch(
                    "kind finding cannot carry a structure operation".into(),
                ));
            }
            Ok(())
        }
        PatchKind::Structure => {
            if !rec.files.is_empty() {
                return Err(Error::InvalidPatch(
                    "kind structure must have empty files[]".into(),
                ));
            }
            if rec.structure.is_none() {
                return Err(Error::InvalidPatch(
                    "kind structure needs a structure operation".into(),
                ));
            }
            Ok(())
        }
        PatchKind::Compendium | PatchKind::Manuscript => {
            if rec.structure.is_some() {
                return Err(Error::InvalidPatch(
                    "a file patch cannot carry a structure operation".into(),
                ));
            }
            if rec.files.is_empty() {
                return Err(Error::InvalidPatch("file patch has no files".into()));
            }
            for f in &rec.files {
                validate_path(rec.kind, &f.path)?;
            }
            Ok(())
        }
    }
}

fn validate_path(kind: PatchKind, path: &str) -> Result<()> {
    let path = path.replace('\\', "/");
    if path.contains("..") || path.contains('\0') || path.starts_with('/') {
        return Err(Error::PathEscape(path));
    }
    if path.ends_with(".nwx") || path.ends_with("nwProject.nwx") {
        return Err(Error::NwxForbidden);
    }
    match kind {
        PatchKind::Compendium => {
            if !path.starts_with("compendium/") {
                return Err(Error::NotCompendium(path));
            }
            Ok(())
        }
        PatchKind::Manuscript => parse_book_nwd_rel(&path).map(|_| ()),
        PatchKind::Finding | PatchKind::Structure => Ok(()),
    }
}

fn apply_structure(open: &mut OpenUniverse, op: &StructureOp) -> Result<StructureEffect> {
    match op {
        StructureOp::BookCreate { title, slug, place } => {
            let book = crate::book::create_book(open, title, slug)?;
            if let Some(place) = place {
                crate::plan_version::place_work(open, &book.id, place)?;
            }
            let rels = doc_rels(open, &book.id);
            Ok(StructureEffect {
                touched: rels.clone(),
                boilerplate: rels,
                plan: None,
            })
        }
        StructureOp::BookDelete { book_id } => {
            crate::book::delete_book(open, book_id)?;
            Ok(StructureEffect::default())
        }
        StructureOp::SeriesCreate { name } => {
            crate::series::series_create(open, name)?;
            Ok(StructureEffect::default())
        }
        StructureOp::SeriesRename { series_id, name } => {
            crate::series::series_rename(open, series_id, name)?;
            Ok(StructureEffect::default())
        }
        StructureOp::SeriesRemove { series_id } => {
            crate::series::series_remove(open, series_id)?;
            Ok(StructureEffect::default())
        }
        StructureOp::SeriesPlaceBook {
            book_id,
            series_id,
            index,
        } => {
            crate::series::series_place_book(
                open,
                book_id,
                series_id.as_deref(),
                index.map(|i| i as usize),
            )?;
            Ok(StructureEffect::default())
        }
        StructureOp::ItemCreate { book_id, spec } => {
            let item = crate::items::create_item(open, book_id, spec.clone(), false)?;
            let rels = item.rel.into_iter().collect::<Vec<_>>();
            Ok(StructureEffect {
                touched: rels.clone(),
                boilerplate: rels,
                plan: None,
            })
        }
        StructureOp::ItemSplit { spec } => {
            let result = crate::items::split_item(open, spec)?;
            Ok(StructureEffect {
                touched: result.item.rel.into_iter().collect(),
                boilerplate: Vec::new(),
                plan: None,
            })
        }
        StructureOp::ItemMove {
            book_id,
            handle,
            new_parent,
            new_order,
        } => {
            crate::items::move_item(open, book_id, handle, new_parent, *new_order, false)?;
            Ok(StructureEffect::default())
        }
        StructureOp::ItemRename {
            book_id,
            handle,
            name,
        } => {
            crate::items::rename_item(open, book_id, handle, name, false)?;
            Ok(StructureEffect::default())
        }
        StructureOp::ItemDelete { book_id, handle } => {
            crate::items::delete_item(open, book_id, handle, false)?;
            Ok(StructureEffect::default())
        }
        StructureOp::ItemEmptyTrash { book_id } => {
            crate::items::empty_trash(open, book_id, false)?;
            Ok(StructureEffect::default())
        }
        StructureOp::HoldingsCreateCollection { name } => {
            let item = crate::holdings::create_collection(open, name)?;
            Ok(StructureEffect {
                touched: item.rel.into_iter().collect(),
                boilerplate: Vec::new(),
                plan: None,
            })
        }
        StructureOp::HoldingsCreateSnippet { parent, name } => {
            let item = crate::holdings::create_snippet(open, parent, name)?;
            Ok(StructureEffect {
                touched: item.rel.into_iter().collect(),
                boilerplate: Vec::new(),
                plan: None,
            })
        }
        StructureOp::HoldingsSetAside {
            book_id,
            handle,
            collection,
        } => {
            crate::holdings::set_aside(open, book_id, handle, collection)?;
            Ok(StructureEffect::default())
        }
        StructureOp::HoldingsMoveToBook {
            source_book_id,
            handle,
            dest_book_id,
            parent,
        } => {
            crate::holdings::move_to_book(open, source_book_id, handle, dest_book_id, parent)?;
            Ok(StructureEffect::default())
        }
        StructureOp::HoldingsDelete { handle } => {
            crate::holdings::delete_item(open, handle)?;
            Ok(StructureEffect::default())
        }
        StructureOp::HoldingsEmptyTrash => {
            crate::holdings::empty_trash(open)?;
            Ok(StructureEffect::default())
        }
        StructureOp::HoldingsBookFromCollection { collection, title } => {
            // An outside agent's book is a novel: picking a form writes
            // work.json, which stays user IPC only (design § Forms).
            let (_book, title_page) = crate::holdings::book_from_collection(
                open,
                collection,
                title,
                aa_ipc::WorkPreset::Novel,
            )?;
            Ok(StructureEffect {
                touched: vec![title_page.clone()],
                boilerplate: vec![title_page],
                plan: None,
            })
        }
        StructureOp::OrphanDelete { rel } => {
            crate::orphans::delete(open, rel)?;
            Ok(StructureEffect {
                touched: vec![rel.clone()],
                boilerplate: Vec::new(),
                plan: None,
            })
        }
        StructureOp::OrphanRestore { book_id, handle } => {
            let item = crate::orphans::restore(open, book_id, handle, false)?;
            Ok(StructureEffect {
                touched: item.rel.into_iter().collect(),
                boilerplate: Vec::new(),
                plan: None,
            })
        }
        StructureOp::CompendiumSetImage { id, source } => {
            crate::compendium::set_image(open, id, Path::new(source), None)?;
            Ok(StructureEffect::default())
        }
        StructureOp::PlanStart { spec } => {
            plan_effect(crate::plan_apply::start(open, spec, false)?.1)
        }
        StructureOp::PlanAddStep { book_id, label } => {
            plan_effect(crate::plan_apply::add_step(open, book_id, label, false)?.1)
        }
        StructureOp::PlanImportOutline { book_id } => {
            plan_effect(crate::plan_apply::import_outline(open, book_id)?.1)
        }
        StructureOp::PlanBuildOutline { book_id, row_ids } => {
            plan_effect(crate::plan_apply::build(open, book_id, row_ids.as_deref(), false)?.1)
        }
        StructureOp::PlanUnbuild { book_id, handles } => {
            crate::plan_build::unbuild(open, book_id, handles, false)?;
            plan_effect(crate::plan_apply::PlanApplied::State)
        }
        StructureOp::PlanFlashSynopsis { book_id } => {
            plan_effect(crate::plan_apply::flash_synopsis(open, book_id, false)?.1)
        }
        StructureOp::PlanNewVersion { spec } => {
            plan_effect(crate::plan_apply::new_version(open, spec)?.1)
        }
        StructureOp::PlanRemove { book_id } => {
            crate::plan::remove(open, book_id)?;
            plan_effect(crate::plan_apply::PlanApplied::State)
        }
        StructureOp::PlanState { book_id, change } => {
            crate::plan_apply::state_change(open, book_id, change)?;
            plan_effect(crate::plan_apply::PlanApplied::State)
        }
    }
}

fn plan_effect(applied: crate::plan_apply::PlanApplied) -> Result<StructureEffect> {
    Ok(StructureEffect {
        touched: applied.touched(),
        boilerplate: Vec::new(),
        plan: Some(applied),
    })
}

fn doc_rels(open: &OpenUniverse, book_id: &str) -> Vec<String> {
    crate::nwd::list_docs(open, book_id)
        .map(|docs| docs.into_iter().map(|doc| doc.rel).collect())
        .unwrap_or_default()
}

pub(crate) fn read_original(open: &OpenUniverse, rel: &str) -> Result<PatchOriginal> {
    let abs = open.jail.resolve(rel)?;
    if !abs.is_file() {
        return Ok(PatchOriginal {
            path: rel.to_string(),
            text: String::new(),
            hash: EMPTY_HASH.to_string(),
            missing: true,
        });
    }
    let text = fs::read_to_string(&abs)?;
    Ok(PatchOriginal {
        path: rel.to_string(),
        hash: content_hash(&text),
        text,
        missing: false,
    })
}

fn any_stale(open: &OpenUniverse, rec: &PatchRecord) -> Result<bool> {
    for file in &rec.files {
        let orig = read_original(open, &file.path)?;
        if orig.hash != file.base_hash {
            return Ok(true);
        }
    }
    if let Some(StructureOp::ItemSplit { spec }) = &rec.structure {
        let rows = crate::items::tree(open, &spec.book_id)?;
        let Some(item) = rows.iter().find(|i| i.handle == spec.handle) else {
            return Ok(true);
        };
        let Some(rel) = item.rel.as_deref() else {
            return Ok(true);
        };
        let current = crate::nwd::read_nwd(open, rel)?;
        if current.hash != spec.expected_hash {
            return Ok(true);
        }
    }
    Ok(false)
}

fn honor_locks(open: &mut OpenUniverse, rec: &PatchRecord) -> Result<()> {
    if rec.kind != PatchKind::Manuscript {
        return Ok(());
    }
    let mut seen = Vec::new();
    for file in &rec.files {
        let (slug, _) = parse_book_nwd_rel(&file.path)?;
        if seen.contains(&slug) {
            continue;
        }
        let book = open
            .universe
            .books
            .iter()
            .find(|b| b.slug == slug || b.id == slug)
            .ok_or_else(|| Error::UnknownBook(slug.clone()))?;
        let root = open.jail.resolve(&book.path)?;
        crate::nwd::honor_book_lock(open, &slug, &root, false)?;
        seen.push(slug);
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Test-only fault injection: names of steps that should fail.
    static FAILPOINTS: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

#[cfg(test)]
fn failpoint(name: &str) -> Result<()> {
    if FAILPOINTS.with(|f| f.borrow().contains(name)) {
        return Err(Error::Io(std::io::Error::other(format!(
            "injected {name} failure"
        ))));
    }
    Ok(())
}

#[cfg(not(test))]
#[inline(always)]
fn failpoint(_name: &str) -> Result<()> {
    Ok(())
}

fn snapshot_originals(
    open: &OpenUniverse,
    texts: &[(String, String, bool, String)],
) -> Result<Vec<(String, Option<Vec<u8>>)>> {
    let mut originals = Vec::with_capacity(texts.len());
    for (path, _, _, _) in texts {
        let abs = open.jail.resolve(path)?;
        let bytes = if abs.is_file() {
            Some(fs::read(&abs)?)
        } else {
            None
        };
        originals.push((path.clone(), bytes));
    }
    Ok(originals)
}

/// Restores `originals` in reverse. `Some` bytes are written back; `None`
/// means the file did not exist and is removed. Returns the first restore
/// error after trying every entry.
fn restore_originals(
    open: &OpenUniverse,
    originals: &[(String, Option<Vec<u8>>)],
) -> Option<Error> {
    let mut first: Option<Error> = None;
    let mut note = |r: Result<()>| {
        if let Err(err) = r {
            first.get_or_insert(err);
        }
    };
    for (path, bytes) in originals.iter().rev() {
        let abs = match open.jail.resolve(path) {
            Ok(abs) => abs,
            Err(err) => {
                note(Err(err));
                continue;
            }
        };
        match bytes {
            Some(data) => note(nw_format::atomic_write(&abs, data).map_err(Error::from)),
            None => note(remove_if_present(&abs)),
        }
    }
    first
}

pub(crate) fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn apply_one(open: &OpenUniverse, rel: &str, text: &str, delete: bool) -> Result<()> {
    let abs = open.jail.resolve(rel)?;
    if delete {
        match fs::remove_file(&abs) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    } else {
        atomic_write_str(abs, text)?;
        Ok(())
    }
}

fn mark_overlapping_stale(open: &OpenUniverse, applied: &PatchRecord) -> Result<()> {
    let paths: Vec<_> = applied.files.iter().map(|f| f.path.as_str()).collect();
    for mut other in list(open)? {
        if other.id == applied.id || other.status != PatchStatus::Pending {
            continue;
        }
        let overlap = other.files.iter().any(|f| paths.contains(&f.path.as_str()));
        if overlap {
            other.status = PatchStatus::Stale;
            write_record(open, PENDING, &other)?;
        }
    }
    Ok(())
}

fn rebuild_touched(open: &OpenUniverse, rec: &PatchRecord) {
    if rec.kind != PatchKind::Manuscript {
        return;
    }
    let mut slugs = Vec::new();
    for file in &rec.files {
        if let Ok((slug, _)) = parse_book_nwd_rel(&file.path) {
            if !slugs.contains(&slug) {
                let _ = crate::index::rebuild_book_index(open, &slug);
                slugs.push(slug);
            }
        }
    }
}

fn load_pending(open: &OpenUniverse, id: &str) -> Result<PatchRecord> {
    let path = record_path(open, PENDING, id)?;
    if !path.is_file() {
        return Err(Error::UnknownPatch(id.to_string()));
    }
    let text = fs::read_to_string(&path)?;
    serde_json::from_str(&text).map_err(|e| Error::Json(e.to_string()))
}

fn write_record(open: &OpenUniverse, dir: &str, rec: &PatchRecord) -> Result<()> {
    let path = record_path(open, dir, &rec.id)?;
    let text = patch_to_canonical_json(rec)?;
    atomic_write_str(path, &text)?;
    Ok(())
}

fn move_record(open: &OpenUniverse, rec: &PatchRecord, dest_dir: &str) -> Result<()> {
    write_record(open, dest_dir, rec)?;
    let src = record_path(open, PENDING, &rec.id)?;
    match fs::remove_file(&src) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn record_path(open: &OpenUniverse, dir: &str, id: &str) -> Result<PathBuf> {
    if id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err(Error::PathEscape(id.to_string()));
    }
    open.jail.resolve(format!("{dir}/{id}.json"))
}

fn append_log(open: &OpenUniverse, rec: &PatchRecord, action: &str) -> Result<()> {
    let path = open.jail.resolve(LOG)?;
    let mut body = if path.is_file() {
        fs::read_to_string(&path)?
    } else {
        String::new()
    };
    let line = serde_json::json!({
        "at": rfc3339_now(),
        "id": rec.id,
        "action": action,
        "kind": rec.kind,
        "summary": rec.summary,
    });
    body.push_str(&line.to_string());
    body.push('\n');
    atomic_write_str(path, &body)?;
    Ok(())
}

fn compute_diff(path: &str, old: &str, new: &str) -> String {
    format!("--- a/{path}\n+++ b/{path}\n")
        + if old == new {
            "@@ unchanged @@\n"
        } else {
            "@@\n"
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::compendium;
    use crate::open::{close, create};
    use aa_ipc::{
        Finding, FindingCode, FindingSeverity, ItemCreate, JobName, PatchAuthor, PatchFile,
        PatchKind, PatchOrigin, PatchOriginKind, PatchRecord, PatchStatus, ResolvedFile,
    };
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-patch-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn base_rec(kind: PatchKind, files: Vec<PatchFile>) -> PatchRecord {
        PatchRecord {
            schema_version: 1,
            id: String::new(),
            created_at: String::new(),
            job: JobName::Extract,
            status: PatchStatus::Pending,
            kind,
            files,
            session_id: None,
            group_id: None,
            summary: Some("test".into()),
            findings: vec![],
            author: Some(PatchAuthor::User),
            origin: None,
            structure: None,
        }
    }

    #[test]
    fn empty_hash_matches_sha256_of_empty() {
        assert_eq!(content_hash(""), EMPTY_HASH);
    }

    #[test]
    fn a_snowflake_patch_may_change_only_plan_notes() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let book = crate::book::create_book(&mut uni, "Tide", "tide").unwrap();
        let (status, _) = crate::plan::start(
            &mut uni,
            &aa_ipc::PlanStart {
                book_id: book.id.clone(),
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        let note = status.steps[0].note_rel.clone().unwrap();
        let scene = crate::items::tree(&uni, &book.id)
            .unwrap()
            .into_iter()
            .find(|i| i.class == "NOVEL" && i.item_type == "FILE")
            .and_then(|i| i.rel)
            .unwrap();
        let file = |path: &str| PatchFile {
            path: path.to_string(),
            base_hash: String::new(),
            proposed_text: "# X\n\nBody.\n".into(),
            diff: None,
            new_file: false,
            delete_file: false,
        };
        let mut ok = base_rec(PatchKind::Manuscript, vec![file(&note)]);
        ok.job = JobName::Plan;
        assert!(enqueue(&uni, ok).is_ok());
        let mut bad = base_rec(PatchKind::Manuscript, vec![file(&scene)]);
        bad.job = JobName::Plan;
        assert!(enqueue(&uni, bad).is_err());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(parent);
    }

    #[test]
    fn enqueue_apply_compendium_round_trip() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let sheet = compendium::create(&mut uni, "character", "Mara").unwrap();
        let json_path = sheet.entry.nwd.replace(".nwd", ".json");
        let disk = fs::read_to_string(uni.root().join(&json_path)).unwrap();
        let mut next = disk.clone();
        next = next.replace("\"Mara\"", "\"Mara Sen\"");
        let rec = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: json_path.clone(),
                    base_hash: String::new(),
                    proposed_text: next.clone(),
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        assert!(rec.id.starts_with("pat_"));
        assert!(uni
            .root()
            .join(PENDING)
            .join(format!("{}.json", rec.id))
            .is_file());
        apply(&mut uni, &rec.id, None).unwrap();
        let after = fs::read_to_string(uni.root().join(&json_path)).unwrap();
        assert!(after.contains("Mara Sen"));
        assert!(!uni
            .root()
            .join(PENDING)
            .join(format!("{}.json", rec.id))
            .exists());
        assert!(uni
            .root()
            .join(ACCEPTED)
            .join(format!("{}.json", rec.id))
            .is_file());
        let log = fs::read_to_string(uni.root().join(LOG)).unwrap();
        assert!(log.contains(&rec.id));
        assert!(log.contains("accepted"));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    fn set_failpoints(names: &[&str]) {
        FAILPOINTS.with(|f| {
            let mut f = f.borrow_mut();
            f.clear();
            f.extend(names.iter().map(|name| (*name).to_string()));
        });
    }

    #[test]
    fn failed_second_file_rolls_back_first() {
        // Compendium patch: the entry json, then its .nwd. The failpoint is
        // the .nwd, so the json write has to come back.
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let sheet = compendium::create(&mut uni, "character", "Mara").unwrap();
        let nwd_path = sheet.entry.nwd.clone();
        let json_path = nwd_path.replace(".nwd", ".json");
        let json_before = fs::read(uni.root().join(&json_path)).unwrap();
        let nwd_before = fs::read(uni.root().join(&nwd_path)).unwrap();
        let mut next_json = String::from_utf8(json_before.clone()).unwrap();
        next_json = next_json.replace("\"Mara\"", "\"Mara Sen\"");
        let rec = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![
                    PatchFile {
                        path: json_path.clone(),
                        base_hash: String::new(),
                        proposed_text: next_json,
                        diff: None,
                        new_file: false,
                        delete_file: false,
                    },
                    PatchFile {
                        path: nwd_path.clone(),
                        base_hash: String::new(),
                        proposed_text: "# Mara Sen\n\nchanged\n".into(),
                        diff: None,
                        new_file: false,
                        delete_file: false,
                    },
                ],
            ),
        )
        .unwrap();
        let fail = format!("apply:{nwd_path}");
        set_failpoints(&[&fail]);
        let err = apply(&mut uni, &rec.id, None).unwrap_err();
        assert!(
            !matches!(err, Error::RollbackFailed { .. }),
            "restore should succeed: {err}"
        );
        assert_eq!(fs::read(uni.root().join(&json_path)).unwrap(), json_before);
        assert_eq!(fs::read(uni.root().join(&nwd_path)).unwrap(), nwd_before);
        set_failpoints(&[]);
        let pending = list(&uni).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, rec.id);
        assert_eq!(pending[0].status, PatchStatus::Pending);
        apply(&mut uni, &rec.id, None).unwrap();
        let json_after = fs::read_to_string(uni.root().join(&json_path)).unwrap();
        let nwd_after = fs::read_to_string(uni.root().join(&nwd_path)).unwrap();
        assert!(json_after.contains("Mara Sen"), "{json_after}");
        assert!(nwd_after.contains("changed"), "{nwd_after}");
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn failed_new_file_is_removed() {
        // Compendium patch: a new companion .nwd, then the existing json.
        // The failpoint is the json, so the new file must be removed.
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let sheet = compendium::create(&mut uni, "character", "Mara").unwrap();
        let json_path = sheet.entry.nwd.replace(".nwd", ".json");
        let new_rel = format!(
            "{}/side.nwd",
            std::path::Path::new(&sheet.entry.nwd)
                .parent()
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        );
        let json_before = fs::read(uni.root().join(&json_path)).unwrap();
        let rec = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![
                    PatchFile {
                        path: new_rel.clone(),
                        base_hash: String::new(),
                        proposed_text: "# Side\n\nhello\n".into(),
                        diff: None,
                        new_file: true,
                        delete_file: false,
                    },
                    PatchFile {
                        path: json_path.clone(),
                        base_hash: String::new(),
                        proposed_text: String::from_utf8(json_before.clone())
                            .unwrap()
                            .replace("\"Mara\"", "\"Mara Sen\""),
                        diff: None,
                        new_file: false,
                        delete_file: false,
                    },
                ],
            ),
        )
        .unwrap();
        let fail = format!("apply:{json_path}");
        set_failpoints(&[&fail]);
        assert!(apply(&mut uni, &rec.id, None).is_err());
        assert!(
            !uni.root().join(&new_rel).exists(),
            "{new_rel} was left behind"
        );
        assert_eq!(fs::read(uni.root().join(&json_path)).unwrap(), json_before);
        set_failpoints(&[]);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn stale_hash_writes_nothing() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let sheet = compendium::create(&mut uni, "location", "Harbor").unwrap();
        let rec = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: sheet.entry.nwd.clone(),
                    base_hash: String::new(),
                    proposed_text: "# Harbor\n\nchanged\n".into(),
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        fs::write(uni.root().join(&sheet.entry.nwd), "# Harbor\n\nclobber\n").unwrap();
        let err = apply(&mut uni, &rec.id, None).unwrap_err();
        assert!(matches!(err, Error::Stale(_)));
        let disk = fs::read_to_string(uni.root().join(&sheet.entry.nwd)).unwrap();
        assert!(disk.contains("clobber"));
        let pending = list(&uni).unwrap();
        assert_eq!(pending[0].status, PatchStatus::Stale);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn second_patch_same_path_becomes_stale() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let sheet = compendium::create(&mut uni, "object", "Compass").unwrap();
        let a = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: sheet.entry.nwd.clone(),
                    base_hash: String::new(),
                    proposed_text: "# A\n".into(),
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        let b = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: sheet.entry.nwd.clone(),
                    base_hash: String::new(),
                    proposed_text: "# B\n".into(),
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        apply(&mut uni, &a.id, None).unwrap();
        let listed = list(&uni).unwrap();
        let other = listed.iter().find(|p| p.id == b.id).unwrap();
        assert_eq!(other.status, PatchStatus::Stale);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn apply_remaining_acks_findings_and_files_skips_stale() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let sheet = compendium::create(&mut uni, "object", "Compass").unwrap();
        let nwd = sheet.entry.nwd.clone();
        let keep = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: nwd.clone(),
                    base_hash: String::new(),
                    proposed_text: "# Remaining\n".into(),
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        let overlap = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: nwd.clone(),
                    base_hash: String::new(),
                    proposed_text: "# Overlap\n".into(),
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        let finding = enqueue(
            &uni,
            PatchRecord {
                findings: vec![Finding {
                    id: "fnd_01".into(),
                    severity: FindingSeverity::Warning,
                    code: FindingCode::MissingInsert,
                    message: "no short".into(),
                    at: None,
                    compendium_id: Some("compass".into()),
                    span: None,
                }],
                job: JobName::Check,
                ..base_rec(PatchKind::Finding, vec![])
            },
        )
        .unwrap();
        let report = apply_remaining(&mut uni, Some(&keep.id), None).unwrap();
        assert_eq!(report.accepted, 2);
        assert_eq!(report.skipped_stale, 1);
        assert_eq!(report.ids[0], keep.id);
        assert!(report.ids.contains(&finding.id));
        assert!(!report.ids.contains(&overlap.id));
        assert!(uni
            .root()
            .join(ACCEPTED)
            .join(format!("{}.json", keep.id))
            .is_file());
        assert!(uni
            .root()
            .join(PENDING)
            .join(format!("{}.json", overlap.id))
            .is_file());
        let leftover = list(&uni).unwrap();
        assert_eq!(leftover.len(), 1);
        assert_eq!(leftover[0].status, PatchStatus::Stale);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn apply_remaining_partial_failure_keeps_earlier_patches() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let a = compendium::create(&mut uni, "object", "Compass")
            .unwrap()
            .entry
            .nwd;
        let b = compendium::create(&mut uni, "object", "Lantern")
            .unwrap()
            .entry
            .nwd;
        let c = compendium::create(&mut uni, "object", "Anchor")
            .unwrap()
            .entry
            .nwd;
        let mk = |uni: &OpenUniverse, path: &str, text: &str| {
            enqueue(
                uni,
                base_rec(
                    PatchKind::Compendium,
                    vec![PatchFile {
                        path: path.to_string(),
                        base_hash: String::new(),
                        proposed_text: text.into(),
                        diff: None,
                        new_file: false,
                        delete_file: false,
                    }],
                ),
            )
            .unwrap()
        };
        let pa = mk(&uni, &a, "# Compass\n\nfirst\n");
        let pb = mk(&uni, &b, "# Lantern\n\nsecond\n");
        let c_before = fs::read(uni.root().join(&c)).unwrap();
        let pc = mk(&uni, &c, "# Anchor\n\nthird\n");
        let fail = format!("apply:{c}");
        set_failpoints(&[&fail]);
        let err = apply_remaining_detailed(&mut uni, Some(&pa.id), None).unwrap_err();
        set_failpoints(&[]);
        let Error::PartialApply(p) = err else {
            panic!("expected PartialApply, got {err}");
        };
        assert_eq!(p.report.accepted, 2);
        assert_eq!(p.report.ids.len(), 2);
        assert!(p.report.ids.contains(&pa.id));
        assert!(p.report.ids.contains(&pb.id));
        assert!(!p.report.ids.contains(&pc.id));
        assert_eq!(p.outcomes.len(), 2);
        assert!(p.cause.to_string().contains("injected"), "{}", p.cause);
        assert_eq!(
            fs::read_to_string(uni.root().join(&a)).unwrap(),
            "# Compass\n\nfirst\n"
        );
        assert_eq!(
            fs::read_to_string(uni.root().join(&b)).unwrap(),
            "# Lantern\n\nsecond\n"
        );
        // The failed patch rolled back and is still pending.
        assert_eq!(fs::read(uni.root().join(&c)).unwrap(), c_before);
        let left = list(&uni).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, pc.id);
        // Zero accepted: the cause comes back bare.
        set_failpoints(&[&fail]);
        let bare = apply_remaining_detailed(&mut uni, None, None).unwrap_err();
        set_failpoints(&[]);
        assert!(matches!(bare, Error::Io(_)), "{bare}");
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn apply_remaining_uses_open_merge_resolution() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let sheet = compendium::create(&mut uni, "lore", "Physics").unwrap();
        let rec = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: sheet.entry.nwd.clone(),
                    base_hash: String::new(),
                    proposed_text: "# proposed\n".into(),
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        let extra = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: "compendium/lore/orbits.nwd".into(),
                    base_hash: String::new(),
                    proposed_text: "# Orbits\n".into(),
                    diff: None,
                    new_file: true,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        let report = apply_remaining(
            &mut uni,
            Some(&rec.id),
            Some(vec![ResolvedFile {
                path: sheet.entry.nwd.clone(),
                text: "# merged live\n".into(),
            }]),
        )
        .unwrap();
        assert_eq!(report.accepted, 2);
        assert_eq!(report.skipped_stale, 0);
        assert_eq!(report.ids[0], rec.id);
        assert!(report.ids.contains(&extra.id));
        let body = fs::read_to_string(uni.root().join(&sheet.entry.nwd)).unwrap();
        assert!(body.contains("merged live"));
        assert!(!body.contains("proposed"));
        assert!(uni.root().join("compendium/lore/orbits.nwd").is_file());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn refuses_nwx() {
        let parent = tmp();
        let uni = create(&parent, "Ember Sea").unwrap();
        let err = enqueue(
            &uni,
            base_rec(
                PatchKind::Manuscript,
                vec![PatchFile {
                    path: "books/the-wake/nwProject.nwx".into(),
                    base_hash: String::new(),
                    proposed_text: "<xml/>\n".into(),
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap_err();
        assert!(matches!(err, Error::NwxForbidden));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn manuscript_apply_and_resolved_text_wins() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let items = crate::items::tree(&uni, &book.id).unwrap();
        let scene = items.iter().find(|i| i.item_type == "FILE").unwrap();
        let rel = scene.rel.clone().unwrap();
        let orig = fs::read_to_string(uni.root().join(&rel)).unwrap();
        let rec = enqueue(
            &uni,
            base_rec(
                PatchKind::Manuscript,
                vec![PatchFile {
                    path: rel.clone(),
                    base_hash: String::new(),
                    proposed_text: "### Scene\n\nfrom agent\n".into(),
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        apply(
            &mut uni,
            &rec.id,
            Some(vec![ResolvedFile {
                path: rel.clone(),
                text: "### Scene\n\nfrom merge view\n".into(),
            }]),
        )
        .unwrap();
        let after = fs::read_to_string(uni.root().join(&rel)).unwrap();
        assert!(after.contains("from merge view"));
        assert!(!after.contains("from agent"));
        assert_ne!(after, orig);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn enqueue_fills_empty_finding_ids() {
        let parent = tmp();
        let uni = create(&parent, "Ember Sea").unwrap();
        let rec = enqueue(
            &uni,
            PatchRecord {
                findings: vec![Finding {
                    id: "  ".into(),
                    severity: FindingSeverity::Warning,
                    code: FindingCode::StaleReference,
                    message: "still 24 hours".into(),
                    at: None,
                    compendium_id: Some("physics".into()),
                    span: None,
                }],
                job: JobName::Check,
                ..base_rec(PatchKind::Finding, vec![])
            },
        )
        .unwrap();
        assert!(
            rec.findings[0].id.starts_with("fnd_"),
            "{}",
            rec.findings[0].id
        );
        assert!(rec.findings[0].id.len() > 4);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn finding_ack_writes_no_files() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let rec = enqueue(
            &uni,
            PatchRecord {
                findings: vec![Finding {
                    id: "fnd_01".into(),
                    severity: FindingSeverity::Error,
                    code: FindingCode::Contradiction,
                    message: "day length".into(),
                    at: None,
                    compendium_id: Some("physics".into()),
                    span: None,
                }],
                job: JobName::Check,
                ..base_rec(PatchKind::Finding, vec![])
            },
        )
        .unwrap();
        apply(&mut uni, &rec.id, None).unwrap();
        assert!(uni
            .root()
            .join(ACCEPTED)
            .join(format!("{}.json", rec.id))
            .is_file());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn apply_compendium_upserts_stubs_when_enabled() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        create_book(&mut uni, "The Wake", "").unwrap();
        crate::items::create_item(
            &mut uni,
            "the-wake",
            ItemCreate {
                parent: None,
                item_type: "ROOT".into(),
                class: "CHARACTER".into(),
                layout: None,
                name: "Characters".into(),
                heading: None,
            },
            false,
        )
        .unwrap();
        let sheet = compendium::create(&mut uni, "character", "Mara Sen").unwrap();
        let tree = crate::items::tree(&uni, "the-wake").unwrap();
        assert!(tree.iter().all(|i| i.name != "Mara Sen"));
        uni.universe.settings.as_mut().unwrap().generate_stub_notes = Some(true);
        crate::open::save_doc(uni.root(), &uni.universe).unwrap();
        let json_path = sheet.entry.nwd.replace(".nwd", ".json");
        let disk = fs::read_to_string(uni.root().join(&json_path)).unwrap();
        let rec = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: json_path,
                    base_hash: String::new(),
                    proposed_text: disk,
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        apply(&mut uni, &rec.id, None).unwrap();
        let stub = crate::items::tree(&uni, "the-wake")
            .unwrap()
            .into_iter()
            .find(|i| i.name == "Mara Sen" && i.layout.as_deref() == Some("NOTE"));
        assert!(
            stub.is_some(),
            "accept upserts stub notes when setting is on"
        );
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn reject_moves_to_rejected() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let sheet = compendium::create(&mut uni, "lore", "Physics").unwrap();
        let rec = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: sheet.entry.nwd.clone(),
                    base_hash: String::new(),
                    proposed_text: "# no\n".into(),
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        reject(&uni, &rec.id).unwrap();
        assert!(uni
            .root()
            .join(REJECTED)
            .join(format!("{}.json", rec.id))
            .is_file());
        let log = fs::read_to_string(uni.root().join(LOG)).unwrap();
        assert!(log.contains("rejected"));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn new_file_and_delete_file() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let rec = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: "compendium/lore/orbits.nwd".into(),
                    base_hash: String::new(),
                    proposed_text: "# Orbits\n".into(),
                    diff: None,
                    new_file: true,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        apply(&mut uni, &rec.id, None).unwrap();
        assert!(uni.root().join("compendium/lore/orbits.nwd").is_file());
        let del = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: "compendium/lore/orbits.nwd".into(),
                    base_hash: String::new(),
                    proposed_text: String::new(),
                    diff: None,
                    new_file: false,
                    delete_file: true,
                }],
            ),
        )
        .unwrap();
        apply(&mut uni, &del.id, None).unwrap();
        assert!(!uni.root().join("compendium/lore/orbits.nwd").exists());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn finding_cannot_carry_files() {
        let parent = tmp();
        let uni = create(&parent, "Ember Sea").unwrap();
        let err = enqueue(
            &uni,
            base_rec(
                PatchKind::Finding,
                vec![PatchFile {
                    path: "compendium/lore/x.nwd".into(),
                    base_hash: EMPTY_HASH.into(),
                    proposed_text: String::new(),
                    diff: None,
                    new_file: true,
                    delete_file: false,
                }],
            ),
        )
        .unwrap_err();
        assert!(matches!(err, Error::InvalidPatch(_)));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn enqueue_refuses_an_overlay_that_is_not_an_entry() {
        let parent = tmp();
        let uni = create(&parent, "Ember Sea").unwrap();
        let err = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: "compendium/sherlock-holmes.json".into(),
                    base_hash: String::new(),
                    proposed_text: r#"{"name":"Sherlock Holmes","entityType":"CHARACTER"}"#.into(),
                    diff: None,
                    new_file: true,
                    delete_file: false,
                }],
            ),
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("schemaVersion"), "{msg}");
        assert!(msg.contains("characters/"), "{msg}");
        assert!(!uni.root().join("compendium/sherlock-holmes.json").is_file());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn apply_refuses_resolved_text_that_drops_the_entry_schema() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let sheet = compendium::create(&mut uni, "character", "Mara").unwrap();
        let json_rel = sheet.entry.nwd.replace(".nwd", ".json");
        let original = fs::read_to_string(uni.root().join(&json_rel)).unwrap();
        let rec = enqueue(
            &uni,
            base_rec(
                PatchKind::Compendium,
                vec![PatchFile {
                    path: json_rel.clone(),
                    base_hash: String::new(),
                    proposed_text: original.clone(),
                    diff: None,
                    new_file: false,
                    delete_file: false,
                }],
            ),
        )
        .unwrap();
        let err = apply(
            &mut uni,
            &rec.id,
            Some(vec![ResolvedFile {
                path: json_rel.clone(),
                text: "{\"name\":\"Mara\"}\n".into(),
            }]),
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("schemaVersion"), "{msg}");
        assert!(msg.contains("characters/"), "{msg}");
        assert_eq!(
            fs::read_to_string(uni.root().join(&json_rel)).unwrap(),
            original
        );
        assert_eq!(compendium::list(&uni).unwrap().len(), 1);
        assert!(uni
            .root()
            .join(PENDING)
            .join(format!("{}.json", rec.id))
            .is_file());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    fn cursor_origin() -> PatchOrigin {
        PatchOrigin {
            kind: PatchOriginKind::Mcp,
            connection_id: "conn_1".into(),
            connection_label: "Cursor".into(),
            client_name: Some("cursor".into()),
            client_version: Some("1.2.3".into()),
        }
    }

    #[test]
    fn mcp_without_origin_is_rejected() {
        let parent = tmp();
        let uni = create(&parent, "Ember Sea").unwrap();
        let mut rec = base_rec(PatchKind::Finding, vec![]);
        rec.job = JobName::Mcp;
        let err = enqueue(&uni, rec).unwrap_err();
        assert!(matches!(err, Error::InvalidPatch(_)));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn origin_on_a_non_mcp_job_is_rejected() {
        let parent = tmp();
        let uni = create(&parent, "Ember Sea").unwrap();
        for job in [
            JobName::Extract,
            JobName::Check,
            JobName::Workshop,
            JobName::GitMerge,
        ] {
            let mut rec = base_rec(PatchKind::Finding, vec![]);
            rec.job = job;
            rec.origin = Some(cursor_origin());
            let err = enqueue(&uni, rec).unwrap_err();
            assert!(matches!(err, Error::InvalidPatch(_)), "{job:?}");
        }
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn mcp_origin_is_stored_and_other_jobs_omit_it() {
        let parent = tmp();
        let uni = create(&parent, "Ember Sea").unwrap();
        let mut mcp = base_rec(PatchKind::Finding, vec![]);
        mcp.job = JobName::Mcp;
        mcp.origin = Some(cursor_origin());
        let stored = enqueue(&uni, mcp).unwrap();
        assert_eq!(stored.job, JobName::Mcp);
        assert_eq!(stored.origin.as_ref().unwrap().connection_label, "Cursor");
        let text = fs::read_to_string(uni.root().join(PENDING).join(format!("{}.json", stored.id)))
            .unwrap();
        assert!(text.contains("\"job\": \"mcp\""));
        assert!(text.contains("\"connectionLabel\": \"Cursor\""));
        assert!(text.contains("\"clientName\": \"cursor\""));

        let plain = enqueue(&uni, base_rec(PatchKind::Finding, vec![])).unwrap();
        let plain_text =
            fs::read_to_string(uni.root().join(PENDING).join(format!("{}.json", plain.id)))
                .unwrap();
        assert!(plain_text.contains("\"job\": \"extract\""));
        assert!(!plain_text.contains("origin"));
        let back: PatchRecord = serde_json::from_str(&plain_text).unwrap();
        assert_eq!(back.job, JobName::Extract);
        assert!(back.origin.is_none());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn mcp_origin_needs_a_connection() {
        let parent = tmp();
        let uni = create(&parent, "Ember Sea").unwrap();
        let mut rec = base_rec(PatchKind::Finding, vec![]);
        rec.job = JobName::Mcp;
        let mut origin = cursor_origin();
        origin.connection_label = "  ".into();
        rec.origin = Some(origin);
        let err = enqueue(&uni, rec).unwrap_err();
        assert!(matches!(err, Error::InvalidPatch(_)));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn structure_accept_creates_the_book_and_refuses_file_bytes() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let mut refused = base_rec(PatchKind::Structure, vec![]);
        refused.structure = Some(StructureOp::BookCreate {
            title: "The Wake".into(),
            slug: "the-wake".into(),
            place: None,
        });
        refused.files.push(PatchFile {
            path: "books/the-wake/nwProject.nwx".into(),
            base_hash: String::new(),
            proposed_text: "<project/>".into(),
            diff: None,
            new_file: true,
            delete_file: false,
        });
        assert!(enqueue(&uni, refused).is_err());

        let mut queued = base_rec(PatchKind::Structure, vec![]);
        queued.summary = Some("Create The Wake".into());
        queued.structure = Some(StructureOp::BookCreate {
            title: "The Wake".into(),
            slug: "the-wake".into(),
            place: None,
        });
        let rec = enqueue(&uni, queued).unwrap();
        assert!(rec.files.is_empty());
        assert!(uni.universe.books.is_empty());
        let out = apply_detailed(&mut uni, &rec.id, None).unwrap();
        assert_eq!(out.record.kind, PatchKind::Structure);
        assert!(out.boilerplate.iter().any(|rel| rel.ends_with(".nwd")));
        assert_eq!(uni.universe.books.len(), 1);
        assert_eq!(uni.universe.books[0].slug, "the-wake");
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }
}
