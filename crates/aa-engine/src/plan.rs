//! Snowflake plan commands (`docs/snowflake-design.md`).
//!
//! These are the writer's own commands. They write `work.json` `plan` and
//! seed plan notes under the PLOT root; nothing under the Novel root changes.
//! No step waits for another (SD10). Android shows the plan read-only.

use crate::host::{Engine, State};
use aa_engine_macros::command;
use aa_ipc::{
    AttributionOp, AttributionSource, PlanBuildPreview, PlanBuildResult, PlanCheck, PlanMethodRef,
    PlanPreview, PlanSceneRow, PlanStart, PlanStatus, PlanStepState, PlanTargets,
};
use universe::{OpenUniverse, PlanApplied};

use crate::error::InvokeError;
use crate::state::AppState;

fn lock_err(e: impl std::fmt::Display) -> InvokeError {
    InvokeError {
        code: "lock".into(),
        message: e.to_string(),
    }
}

fn read_only() -> Result<(), InvokeError> {
    if cfg!(target_os = "android") {
        return Err(InvokeError {
            code: "read-only".into(),
            message: "The plan is read-only on Android.".into(),
        });
    }
    Ok(())
}

fn plan_write<T>(
    app: &Engine,
    state: &State<AppState>,
    book_id: &str,
    f: impl FnOnce(&mut OpenUniverse) -> universe::Result<T>,
) -> Result<T, InvokeError> {
    read_only()?;
    let out = {
        let _write = state.lock_window_write()?;
        let mut guard = state.open.lock().map_err(lock_err)?;
        let open = guard.as_mut().ok_or(universe::Error::NoUniverseOpen)?;
        f(open)?
    };
    let _ = app.emit("work:changed", book_id);
    Ok(out)
}

/// The work's plan with derived Review marks. Empty when it has none.
#[command]
pub fn plan_get(state: State<AppState>, book_id: String) -> Result<PlanStatus, InvokeError> {
    let guard = state.open.lock().map_err(lock_err)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::plan_status(open, &book_id)?)
}

/// The plans this work can have: its own, and one per season or story
/// folder when it uses its group level.
#[command]
pub fn plan_scopes(
    state: State<AppState>,
    book_id: String,
) -> Result<Vec<aa_ipc::PlanScope>, InvokeError> {
    let guard = state.open.lock().map_err(lock_err)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(universe::plan_scopes(open, &book_id)?)
}

/// What a plan for this work would start with (the Start dialog).
#[command]
pub fn plan_preview(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    method: Option<String>,
) -> Result<PlanPreview, InvokeError> {
    let mut preview = {
        let guard = state.open.lock().map_err(lock_err)?;
        let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
        universe::plan_preview(open, &book_id, method.as_deref())?
    };
    if let Ok(dir) = app.path().app_config_dir() {
        preview.user_version =
            crate::pack_versions::user_version(&dir, &preview.method).map(|u| u.saved_at);
    }
    Ok(preview)
}

/// Start a plan: seed the Plan folder and notes, write `work.json` `plan`.
#[command]
pub fn plan_start(
    app: Engine,
    state: State<AppState>,
    spec: PlanStart,
    clear_lock: Option<bool>,
) -> Result<PlanStatus, InvokeError> {
    let mut spec = spec;
    // The writer's saved version of the pack comes from app-data only.
    if let Ok(dir) = app.path().app_config_dir() {
        crate::pack_versions::fill(&dir, &mut spec);
    } else {
        spec.overlay = None;
    }
    let book_id = spec.book_id.clone();
    plan_write(&app, &state, &book_id, |open| {
        let (status, applied) =
            universe::plan_apply_start(open, &spec, clear_lock.unwrap_or(false))?;
        attribute(&app, open, &applied);
        Ok(status)
    })
}

/// Set one step's state. `done` records hashes for later Review marks.
#[command]
pub fn plan_set_step(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    step: String,
    step_state: PlanStepState,
) -> Result<PlanStatus, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_set_step(open, &book_id, &step, step_state)
    })
}

/// Set or clear the writer's target overrides. Targets are warnings.
#[command]
pub fn plan_set_targets(
    app: Engine,
    state: State<AppState>,
    spec: PlanTargets,
) -> Result<PlanStatus, InvokeError> {
    let book_id = spec.book_id.clone();
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_set_targets(open, &spec.book_id, &spec.targets)
    })
}

/// Add a step the writer names, with its own plan note.
#[command]
pub fn plan_add_step(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    label: String,
    clear_lock: Option<bool>,
) -> Result<PlanStatus, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        let (status, applied) =
            universe::plan_apply_add_step(open, &book_id, &label, clear_lock.unwrap_or(false))?;
        attribute(&app, open, &applied);
        Ok(status)
    })
}

/// Rename a step; no label restores a built-in step's name.
#[command]
pub fn plan_rename_step(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    step: String,
    label: Option<String>,
) -> Result<PlanStatus, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_rename_step(open, &book_id, &step, label.as_deref())
    })
}

/// The writer's aim and checks for one step (docs/writing-methods.md WM7,
/// WM10). Checks are warnings and come from a closed list.
#[command]
pub fn plan_edit_step(
    app: Engine,
    state: State<AppState>,
    spec: aa_ipc::PlanStepEdit,
) -> Result<PlanStatus, InvokeError> {
    let book_id = spec.book_id.clone();
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_edit_step(
            open,
            &spec.book_id,
            &spec.step,
            spec.aim.as_deref(),
            spec.tests.as_deref(),
        )
    })
}

/// Mark a shape preset on the scene list, or clear it (docs/writing-
/// methods.md SH1). Any method may carry one.
#[command]
pub fn plan_set_shape(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    preset: Option<String>,
) -> Result<PlanStatus, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_set_shape(open, &book_id, preset.as_deref())
    })
}

/// The writer's step order.
#[command]
pub fn plan_reorder_steps(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    order: Vec<String>,
) -> Result<PlanStatus, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_reorder_steps(open, &book_id, &order)
    })
}

/// Ignore or restore one check for this work.
#[command]
pub fn plan_ignore_check(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    check: String,
    ignore: bool,
) -> Result<PlanStatus, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_ignore_check(open, &book_id, &check, ignore)
    })
}

/// Clear a Review mark without marking the step done again.
#[command]
pub fn plan_still_fine(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    step: String,
) -> Result<PlanStatus, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_still_fine(open, &book_id, &step)
    })
}

/// Drop the plan. Notes, Compendium fields, and scenes stay.
#[command]
pub fn plan_remove(
    app: Engine,
    state: State<AppState>,
    book_id: String,
) -> Result<PlanStatus, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_remove(open, &book_id)
    })
}

/// Set the step 3 cast (Compendium ids).
#[command]
pub fn plan_set_cast(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    ids: Vec<String>,
) -> Result<PlanStatus, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_set_cast(open, &book_id, &ids)
    })
}

fn plan_read<T>(
    state: &State<AppState>,
    f: impl FnOnce(&OpenUniverse) -> universe::Result<T>,
) -> Result<T, InvokeError> {
    let guard = state.open.lock().map_err(lock_err)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(f(open)?)
}

/// The local checks for one step, the same the coach and MCP see.
#[command]
pub fn plan_tests(
    state: State<AppState>,
    book_id: String,
    step: String,
) -> Result<Vec<PlanCheck>, InvokeError> {
    plan_read(&state, |open| universe::plan_tests(open, &book_id, &step))
}

/// The scene-list note's rows.
#[command]
pub fn plan_scene_list(
    state: State<AppState>,
    book_id: String,
) -> Result<Vec<PlanSceneRow>, InvokeError> {
    plan_read(&state, |open| universe::plan_scene_list(open, &book_id))
}

/// The method's reference for a step, with the writer's choices.
#[command]
pub fn plan_method(
    state: State<AppState>,
    book_id: String,
    step: String,
) -> Result<PlanMethodRef, InvokeError> {
    plan_read(&state, |open| universe::plan_method(open, &book_id, &step))
}

/// What Build outline would create for these rows (all when absent).
#[command]
pub fn plan_build_preview(
    state: State<AppState>,
    book_id: String,
    row_ids: Option<Vec<String>>,
) -> Result<PlanBuildPreview, InvokeError> {
    plan_read(&state, |open| {
        universe::plan_build_preview(open, &book_id, row_ids.as_deref())
    })
}

/// Build chapters and scenes from scene-list rows. No model call. Headings
/// are `boilerplate`; the lines copied from a row keep the source of the
/// plan text they came from.
#[command]
pub fn plan_build_outline(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    row_ids: Option<Vec<String>>,
    clear_lock: Option<bool>,
) -> Result<PlanBuildResult, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        let (result, applied) = universe::plan_apply_build(
            open,
            &book_id,
            row_ids.as_deref(),
            clear_lock.unwrap_or(false),
        )?;
        attribute(&app, open, &applied);
        Ok(result)
    })
}

/// Undo a build: move the items it created to Trash.
#[command]
pub fn plan_unbuild(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    handles: Vec<String>,
    clear_lock: Option<bool>,
) -> Result<PlanStatus, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_unbuild(open, &book_id, &handles, clear_lock.unwrap_or(false))
    })
}

/// Flash: copy the step 1 sentence into the piece's `%Synopsis:` line.
#[command]
pub fn plan_flash_synopsis(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    clear_lock: Option<bool>,
) -> Result<String, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        let (rel, applied) =
            universe::plan_apply_flash(open, &book_id, clear_lock.unwrap_or(false))?;
        attribute(&app, open, &applied);
        Ok(rel)
    })
}

/// The grid's edits: write the scene list from rows. Returns the note so
/// the open editor can take the new text. The writer's edit is `user`.
#[command]
pub fn plan_set_scene_rows(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    rows: Vec<PlanSceneRow>,
) -> Result<aa_ipc::NwdRead, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        let rel = universe::plan_status(open, &book_id)?
            .steps
            .into_iter()
            .find(|s| s.id == "scenes")
            .and_then(|s| s.note_rel);
        let before = rel
            .as_deref()
            .and_then(|r| universe::read_nwd(open, r).ok())
            .map(|d| d.text)
            .unwrap_or_default();
        let read = universe::plan_set_scene_rows(open, &book_id, &rows)?;
        crate::attr::mark_copy(
            &app,
            open,
            &read.rel,
            &before,
            &read.text,
            AttributionSource::User,
        );
        state.own_writes.note(&read.rel);
        Ok(read)
    })
}

/// What changed upstream of a step under Review (from git history when it
/// has it). Data only, no model call.
#[command]
pub fn plan_what_changed(
    state: State<AppState>,
    book_id: String,
    step: String,
) -> Result<aa_ipc::PlanWhatChanged, InvokeError> {
    plan_read(&state, |open| {
        universe::plan_what_changed(open, &book_id, &step)
    })
}

/// Add a row for each scene the scene list doesn't have yet, linked to it.
#[command]
pub fn plan_import_outline(
    app: Engine,
    state: State<AppState>,
    book_id: String,
) -> Result<u32, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        let (added, applied) = universe::plan_apply_import(open, &book_id)?;
        for rel in applied.touched() {
            state.own_writes.note(&rel);
        }
        attribute(&app, open, &applied);
        Ok(added as u32)
    })
}

/// How each scene-list row relates to the draft.
#[command]
pub fn plan_row_links(
    state: State<AppState>,
    book_id: String,
) -> Result<Vec<aa_ipc::PlanRowLink>, InvokeError> {
    plan_read(&state, |open| universe::plan_row_links(open, &book_id))
}

/// Link a row to an existing scene, or unlink it.
#[command]
pub fn plan_link_row(
    app: Engine,
    state: State<AppState>,
    book_id: String,
    row_id: String,
    handle: Option<String>,
) -> Result<PlanStatus, InvokeError> {
    plan_write(&app, &state, &book_id, |open| {
        universe::plan_link_row(open, &book_id, &row_id, handle.as_deref())?;
        universe::plan_status(open, &book_id)
    })
}

/// Scenario C: a new version of a work in progress, with its own plan. The
/// source is only read. Copied plan notes keep their sources.
#[command]
pub fn plan_new_version(
    app: Engine,
    state: State<AppState>,
    spec: aa_ipc::PlanNewVersion,
) -> Result<aa_ipc::PlanNewVersionResult, InvokeError> {
    let source = spec.source_book_id.clone();
    let result = plan_write(&app, &state, &source, |open| {
        let (result, applied) = universe::plan_apply_new_version(open, &spec)?;
        attribute(&app, open, &applied);
        Ok(result)
    })?;
    let _ = app.emit("universe:changed", ());
    Ok(result)
}

/// Scenario C: the first draft's scenes no row reuses yet.
#[command]
pub fn plan_left_behind(
    state: State<AppState>,
    book_id: String,
) -> Result<Vec<aa_ipc::PlanDraftScene>, InvokeError> {
    plan_read(&state, |open| universe::plan_left_behind(open, &book_id))
}

/// The first draft's scenes, for reusing them in rows.
#[command]
pub fn plan_draft_outline(
    state: State<AppState>,
    book_id: String,
) -> Result<Vec<aa_ipc::PlanDraftScene>, InvokeError> {
    plan_read(&state, |open| universe::plan_draft_outline(open, &book_id))
}

/// Attribute what a plan action wrote. The writer's command and Accept of an
/// agent's structure record both call this, so the spans match.
pub(crate) fn attribute(app: &Engine, open: &OpenUniverse, applied: &PlanApplied) {
    match applied {
        PlanApplied::Created { rels } => {
            for rel in rels {
                if let Ok(doc) = universe::read_nwd(open, rel) {
                    crate::attr::mark_boilerplate(app, open, rel, &doc.text);
                }
            }
        }
        PlanApplied::Built {
            result,
            note_rel,
            before,
        } => attribute_build(app, open, result, note_rel.as_deref(), before.as_deref()),
        PlanApplied::Imported { rel, before } => {
            if let Some(rel) = rel {
                if let Ok(doc) = universe::read_nwd(open, rel) {
                    // The rows copy the draft's own headings, POV tags, and synopses.
                    crate::attr::mark_copy(
                        app,
                        open,
                        rel,
                        before,
                        &doc.text,
                        AttributionSource::User,
                    );
                }
            }
        }
        PlanApplied::Flash {
            rel,
            line,
            before,
            sentence_rel,
        } => {
            let Ok(after) = universe::read_nwd(open, rel).map(|d| d.text) else {
                return;
            };
            let source = sentence_rel
                .as_deref()
                .map(|r| {
                    let text = universe::read_nwd(open, r)
                        .map(|d| d.text)
                        .unwrap_or_default();
                    let body = universe::plan_prose_of(&text);
                    let first = body.split_whitespace().next().unwrap_or("");
                    let off = text
                        .find(first)
                        .map(|b| text.get(..b).map(|t| t.chars().count()).unwrap_or(0))
                        .unwrap_or(0);
                    crate::attr::source_at(app, open, r, off as u64)
                })
                .unwrap_or(AttributionSource::User);
            let before_text = before
                .clone()
                .unwrap_or_else(|| after.replace(&format!("{line}\n"), ""));
            crate::attr::mark_copy(app, open, rel, &before_text, &after, source);
        }
        PlanApplied::NewVersion { result } => {
            for rel in &result.created {
                if let Ok(doc) = universe::read_nwd(open, rel) {
                    crate::attr::mark_boilerplate(app, open, rel, &doc.text);
                }
            }
            for (src, dst) in &result.copied_notes {
                if let Ok(doc) = universe::read_nwd(open, dst) {
                    crate::attr::mark_boilerplate(app, open, dst, "");
                    crate::attr::copy_spans(app, open, src, dst, "", &doc.text);
                }
            }
            // The copied manuscript: each span keeps its source, and the copy
            // is recorded, as Build outline records a `carry: text` copy. The
            // title page's new title is boilerplate.
            for doc in &result.copied_docs {
                crate::attr::copy_spans(app, open, &doc.source_rel, &doc.rel, "", &doc.copied);
                if doc.text != doc.copied {
                    crate::attr::mark_copy(
                        app,
                        open,
                        &doc.rel,
                        &doc.copied,
                        &doc.text,
                        AttributionSource::Boilerplate,
                    );
                }
            }
            if let Some(rel) = result
                .status
                .steps
                .iter()
                .find(|s| s.id == "scenes")
                .and_then(|s| s.note_rel.clone())
            {
                if universe::read_nwd(open, &rel).is_ok() {
                    crate::attr::mark_rels(
                        app,
                        open,
                        &[rel],
                        AttributionSource::User,
                        AttributionOp::Create,
                    );
                }
            }
        }
        PlanApplied::State => {}
    }
}

/// Headings are `boilerplate`; the lines copied from a row keep the source
/// of the plan text they came from.
fn attribute_build(
    app: &Engine,
    open: &OpenUniverse,
    result: &PlanBuildResult,
    note_rel: Option<&str>,
    before: Option<&str>,
) {
    let note_text = match (&result.scene_list_rel, before) {
        (Some(rel), Some(before)) => match universe::read_nwd(open, rel) {
            Ok(doc) => {
                if let (Ok(store), Ok(file)) = (
                    crate::attr::store(app, open),
                    crate::attr::file_ref(open, rel),
                ) {
                    let _ = store.rebase(&file, before, &doc.text);
                }
                Some(doc.text)
            }
            Err(_) => Some(before.to_string()),
        },
        _ => before.map(str::to_string),
    };
    for scene in &result.scenes {
        crate::attr::mark_boilerplate(app, open, &scene.rel, &scene.head);
        if scene.copied.is_empty() {
            if let Some(src) = &scene.carried_from {
                crate::attr::copy_spans(app, open, src, &scene.rel, &scene.head, &scene.carried);
            } else {
                crate::attr::mark_rels(
                    app,
                    open,
                    std::slice::from_ref(&scene.rel),
                    AttributionSource::Boilerplate,
                    AttributionOp::Create,
                );
            }
            continue;
        }
        let source = match (note_rel, &note_text) {
            (Some(rel), Some(text)) => {
                let first = scene.copied.lines().next().unwrap_or("");
                match text.find(first) {
                    Some(byte) => crate::attr::source_at(
                        app,
                        open,
                        rel,
                        text.get(..byte).map(|t| t.chars().count()).unwrap_or(0) as u64,
                    ),
                    None => AttributionSource::User,
                }
            }
            _ => AttributionSource::User,
        };
        let full = format!("{}{}", scene.head, scene.copied);
        crate::attr::mark_copy(app, open, &scene.rel, &scene.head, &full, source);
        if let Some(src) = &scene.carried_from {
            crate::attr::copy_spans(app, open, src, &scene.rel, &full, &scene.carried);
        }
    }
}
