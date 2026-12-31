//! Plan actions that create or copy text, run the same way by the writer's
//! command and by Accept of an agent's structure record
//! (docs/snowflake-design.md § MCP). Each returns a [`PlanApplied`] that
//! says what was written, so the desktop attributes it the same way on
//! both paths.

use aa_ipc::{
    PlanBuildResult, PlanNewVersion, PlanNewVersionResult, PlanStart, PlanStateChange, PlanStatus,
};

use crate::error::Result;
use crate::open::OpenUniverse;

/// What a plan action wrote, for attribution and the file watcher.
#[derive(Debug, Clone, PartialEq)]
pub enum PlanApplied {
    /// New plan notes: the whole text is boilerplate.
    Created { rels: Vec<String> },
    /// Build outline. `before` is the scene-list note before row ids were added.
    Built {
        result: Box<PlanBuildResult>,
        note_rel: Option<String>,
        before: Option<String>,
    },
    /// Rows imported from the outline into the scene-list note.
    Imported { rel: Option<String>, before: String },
    /// Flash: the step 1 sentence copied into the piece's synopsis line.
    Flash {
        rel: String,
        line: String,
        before: Option<String>,
        sentence_rel: Option<String>,
    },
    /// Scenario C: a new version.
    NewVersion { result: Box<PlanNewVersionResult> },
    /// Plan state only; no document text changed.
    State,
}

impl PlanApplied {
    /// Replica paths this action wrote.
    pub fn touched(&self) -> Vec<String> {
        match self {
            PlanApplied::Created { rels } => rels.clone(),
            PlanApplied::Built { result, .. } => {
                let mut out: Vec<String> = result.scenes.iter().map(|s| s.rel.clone()).collect();
                out.extend(result.scene_list_rel.clone());
                out
            }
            PlanApplied::Imported { rel, .. } => rel.iter().cloned().collect(),
            PlanApplied::Flash { rel, .. } => vec![rel.clone()],
            PlanApplied::NewVersion { result } => {
                let mut out = result.created.clone();
                out.extend(result.copied_notes.iter().map(|(_, dst)| dst.clone()));
                out.extend(result.copied_docs.iter().map(|doc| doc.rel.clone()));
                out
            }
            PlanApplied::State => Vec::new(),
        }
    }
}

fn scene_note(open: &OpenUniverse, book_id: &str) -> Result<Option<String>> {
    Ok(crate::plan::status(open, book_id)?
        .steps
        .into_iter()
        .find(|s| s.id == "scenes")
        .and_then(|s| s.note_rel))
}

fn text_of(open: &OpenUniverse, rel: &str) -> Option<String> {
    crate::nwd::read_nwd(open, rel).ok().map(|d| d.text)
}

pub fn start(
    open: &mut OpenUniverse,
    spec: &PlanStart,
    force: bool,
) -> Result<(PlanStatus, PlanApplied)> {
    let Some(overlay) = spec.overlay.as_ref().filter(|_| !spec.shipped) else {
        let (status, rels) = crate::plan::start(open, spec, force)?;
        return Ok((status, PlanApplied::Created { rels }));
    };
    // The writer's saved version of the pack (WM19): which steps start on,
    // then names, steps they added, aims, checks, order, targets, and
    // ignored checks, each through the writer's own command.
    let mut resolved = spec.clone();
    if resolved.steps.is_none() {
        let pack = crate::plan_pack::pack(
            spec.method
                .as_deref()
                .unwrap_or(aa_ipc::PLAN_METHOD_SNOWFLAKE),
        );
        let work = crate::work::load(open, &spec.book_id)?;
        let mut on: Vec<String> = (pack.default_steps)(work.form)
            .into_iter()
            .map(str::to_string)
            .filter(|id| !overlay.off.contains(id))
            .collect();
        for id in &overlay.on {
            if pack.step(id).is_some() && !on.contains(id) {
                on.push(id.clone());
            }
        }
        resolved.steps = Some(on);
    }
    let (_, mut rels) = crate::plan::start(open, &resolved, force)?;
    let book = spec.book_id.as_str();
    for (id, label) in &overlay.labels {
        let _ = crate::plan::rename_step(open, book, id, Some(label));
    }
    let mut added_ids: Vec<(String, String)> = Vec::new();
    for step in &overlay.added {
        let (st, rel) = crate::plan::add_step(open, book, &step.label, force)?;
        rels.push(rel);
        if let Some(row) = st
            .steps
            .iter()
            .rev()
            .find(|s| s.custom && s.label == step.label)
        {
            added_ids.push((format!("+{}", step.label), row.id.clone()));
            if step.aim.is_some() || !step.tests.is_empty() {
                crate::plan::edit_step(
                    open,
                    book,
                    &row.id,
                    step.aim.as_deref(),
                    (!step.tests.is_empty()).then_some(step.tests.as_slice()),
                )?;
            }
        }
    }
    for (id, aim) in &overlay.aims {
        let _ = crate::plan::edit_step(open, book, id, Some(aim), None);
    }
    for (id, tests) in &overlay.tests {
        let _ = crate::plan::edit_step(open, book, id, None, Some(tests));
    }
    if !overlay.order.is_empty() {
        let order: Vec<String> = overlay
            .order
            .iter()
            .map(|k| {
                added_ids
                    .iter()
                    .find(|(key, _)| key == k)
                    .map(|(_, id)| id.clone())
                    .unwrap_or_else(|| k.clone())
            })
            .collect();
        crate::plan::reorder_steps(open, book, &order)?;
    }
    if !overlay.targets.is_empty() {
        let targets = overlay
            .targets
            .iter()
            .map(|(k, v)| (k.clone(), Some(*v)))
            .collect();
        crate::plan::set_targets(open, book, &targets)?;
    }
    for check in &overlay.ignored_checks {
        let _ = crate::plan::ignore_check(open, book, check, true);
    }
    let status = crate::plan::status(open, book)?;
    Ok((status, PlanApplied::Created { rels }))
}

pub fn add_step(
    open: &mut OpenUniverse,
    book_id: &str,
    label: &str,
    force: bool,
) -> Result<(PlanStatus, PlanApplied)> {
    let (status, rel) = crate::plan::add_step(open, book_id, label, force)?;
    Ok((status, PlanApplied::Created { rels: vec![rel] }))
}

pub fn build(
    open: &mut OpenUniverse,
    book_id: &str,
    row_ids: Option<&[String]>,
    force: bool,
) -> Result<(PlanBuildResult, PlanApplied)> {
    let note_rel = scene_note(open, book_id)?;
    let before = note_rel.as_deref().and_then(|r| text_of(open, r));
    let result = crate::plan_build::build(open, book_id, row_ids, force)?;
    Ok((
        result.clone(),
        PlanApplied::Built {
            result: Box::new(result),
            note_rel,
            before,
        },
    ))
}

pub fn import_outline(open: &mut OpenUniverse, book_id: &str) -> Result<(usize, PlanApplied)> {
    let rel = scene_note(open, book_id)?;
    let before = rel
        .as_deref()
        .and_then(|r| text_of(open, r))
        .unwrap_or_default();
    let added = crate::plan_draft::import_outline(open, book_id)?;
    Ok((added, PlanApplied::Imported { rel, before }))
}

pub fn flash_synopsis(
    open: &mut OpenUniverse,
    book_id: &str,
    force: bool,
) -> Result<(String, PlanApplied)> {
    let sentence_rel = crate::plan::status(open, book_id)?
        .steps
        .into_iter()
        .find(|s| s.id == "sentence")
        .and_then(|s| s.note_rel);
    let piece = crate::book_tree(open, book_id).ok().and_then(|tree| {
        tree.into_iter().find_map(|i| {
            (i.class == "NOVEL" && i.heading.as_deref() == Some("H3"))
                .then_some(i.rel)
                .flatten()
        })
    });
    let piece_before = piece.and_then(|rel| text_of(open, &rel).map(|t| (rel, t)));
    let (rel, line) = crate::plan_build::flash_synopsis(open, book_id, force)?;
    let before = piece_before.filter(|(r, _)| *r == rel).map(|(_, t)| t);
    Ok((
        rel.clone(),
        PlanApplied::Flash {
            rel,
            line,
            before,
            sentence_rel,
        },
    ))
}

pub fn new_version(
    open: &mut OpenUniverse,
    spec: &PlanNewVersion,
) -> Result<(PlanNewVersionResult, PlanApplied)> {
    let result = crate::plan_version::new_version(open, spec)?;
    Ok((
        result.clone(),
        PlanApplied::NewVersion {
            result: Box::new(result),
        },
    ))
}

/// One plan-state change, run through the writer's own command.
pub fn state_change(
    open: &mut OpenUniverse,
    book_id: &str,
    change: &PlanStateChange,
) -> Result<PlanStatus> {
    match change {
        PlanStateChange::SetStep { step, state } => {
            crate::plan::set_step(open, book_id, step, *state)
        }
        PlanStateChange::StillFine { step } => crate::plan::still_fine(open, book_id, step),
        PlanStateChange::IgnoreCheck { check, ignore } => {
            crate::plan::ignore_check(open, book_id, check, *ignore)
        }
        PlanStateChange::RenameStep { step, label } => {
            crate::plan::rename_step(open, book_id, step, label.as_deref())
        }
        PlanStateChange::ReorderSteps { order } => crate::plan::reorder_steps(open, book_id, order),
        PlanStateChange::SetTargets { targets } => crate::plan::set_targets(open, book_id, targets),
        PlanStateChange::LinkRow { row_id, handle } => {
            crate::plan_draft::link_row(open, book_id, row_id, handle.as_deref())?;
            crate::plan::status(open, book_id)
        }
        PlanStateChange::SetCast { ids } => crate::plan::set_cast(open, book_id, ids),
        PlanStateChange::SetShape { preset } => {
            crate::plan::set_shape(open, book_id, preset.as_deref())
        }
        PlanStateChange::EditStep { step, aim, tests } => {
            crate::plan::edit_step(open, book_id, step, aim.as_deref(), tests.as_deref())
        }
    }
}
