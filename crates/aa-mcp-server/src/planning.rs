//! Planning reads and immediate plan-state writes (docs/snowflake-design.md
//! § MCP). Each runs the same universe function as the writer's command, so
//! an outside agent and the Plan view leave the same `work.json`. Actions
//! that create or copy text are structure records instead (see `lib.rs`).

use std::collections::BTreeMap;

use aa_ipc::PlanStepState;
use serde::{Deserialize, Serialize};
use universe::OpenUniverse;

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanArgs {
    pub book_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<PlanStepState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<BTreeMap<String, Option<u64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aim: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests: Option<Vec<aa_ipc::PlanTest>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

fn parse(args: &str) -> Result<PlanArgs, String> {
    serde_json::from_str(args).map_err(|err| err.to_string())
}

fn json<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|err| err.to_string())
}

fn need<'a, T>(value: &'a Option<T>, name: &str) -> Result<&'a T, String> {
    value.as_ref().ok_or_else(|| format!("{name} is required"))
}

fn err(e: universe::Error) -> String {
    e.to_string()
}

/// A Planning read's arguments for the engine command of the same name. The keys are the
/// command's own (`bookId`, `step`, `method`, `rowIds`); a missing `step` is refused here.
pub fn read_args(tool: &str, args: &str) -> Result<serde_json::Value, String> {
    let a = parse(args)?;
    if matches!(tool, "plan_tests" | "plan_method" | "plan_what_changed") {
        need(&a.step, "step")?;
    }
    serde_json::to_value(&a).map_err(|err| err.to_string())
}

pub fn read_json(open: &OpenUniverse, tool: &str, args: &str) -> Result<String, String> {
    let a = parse(args)?;
    let book = a.book_id.as_str();
    match tool {
        "plan_get" => json(&universe::plan_status(open, book).map_err(err)?),
        "plan_scopes" => json(&universe::plan_scopes(open, book).map_err(err)?),
        "plan_preview" => {
            json(&universe::plan_preview(open, book, a.method.as_deref()).map_err(err)?)
        }
        "plan_tests" => {
            let step = need(&a.step, "step")?;
            json(&universe::plan_tests(open, book, step).map_err(err)?)
        }
        "plan_scene_list" => json(&universe::plan_scene_list(open, book).map_err(err)?),
        "plan_method" => {
            let step = need(&a.step, "step")?;
            json(&universe::plan_method(open, book, step).map_err(err)?)
        }
        "plan_build_preview" => {
            json(&universe::plan_build_preview(open, book, a.row_ids.as_deref()).map_err(err)?)
        }
        "plan_what_changed" => {
            let step = need(&a.step, "step")?;
            json(&universe::plan_what_changed(open, book, step).map_err(err)?)
        }
        "plan_row_links" => json(&universe::plan_row_links(open, book).map_err(err)?),
        "plan_left_behind" => json(&universe::plan_left_behind(open, book).map_err(err)?),
        "plan_draft_outline" => json(&universe::plan_draft_outline(open, book).map_err(err)?),
        _ => Err(format!("{tool} is not available")),
    }
}

pub fn write_json(open: &mut OpenUniverse, tool: &str, args: &str) -> Result<String, String> {
    let a = parse(args)?;
    let book = a.book_id.as_str();
    let status = match tool {
        "plan_set_step" => {
            let step = need(&a.step, "step")?;
            let state = *need(&a.state, "state")?;
            universe::plan_set_step(open, book, step, state)
        }
        "plan_still_fine" => universe::plan_still_fine(open, book, need(&a.step, "step")?),
        "plan_ignore_check" => {
            let check = need(&a.check, "check")?;
            universe::plan_ignore_check(open, book, check, a.ignore.unwrap_or(true))
        }
        "plan_rename_step" => {
            universe::plan_rename_step(open, book, need(&a.step, "step")?, a.label.as_deref())
        }
        "plan_reorder_steps" => universe::plan_reorder_steps(open, book, need(&a.order, "order")?),
        "plan_set_targets" => universe::plan_set_targets(open, book, need(&a.targets, "targets")?),
        "plan_link_row" => {
            let row = need(&a.row_id, "rowId")?;
            universe::plan_link_row(open, book, row, a.handle.as_deref())
                .and_then(|()| universe::plan_status(open, book))
        }
        "plan_set_cast" => universe::plan_set_cast(open, book, need(&a.ids, "ids")?),
        "plan_set_shape" => universe::plan_set_shape(open, book, a.preset.as_deref()),
        "plan_edit_step" => universe::plan_edit_step(
            open,
            book,
            need(&a.step, "step")?,
            a.aim.as_deref(),
            a.tests.as_deref(),
        ),
        _ => return Err(format!("{tool} is not available")),
    };
    json(&status.map_err(err)?)
}

/// The plan-state change a write tool asks for, so Propose can queue it.
pub fn change_for(tool: &str, args: &str) -> Result<(String, aa_ipc::PlanStateChange), String> {
    use aa_ipc::PlanStateChange as C;
    let a = parse(args)?;
    let change = match tool {
        "plan_set_step" => C::SetStep {
            step: need(&a.step, "step")?.clone(),
            state: *need(&a.state, "state")?,
        },
        "plan_still_fine" => C::StillFine {
            step: need(&a.step, "step")?.clone(),
        },
        "plan_ignore_check" => C::IgnoreCheck {
            check: need(&a.check, "check")?.clone(),
            ignore: a.ignore.unwrap_or(true),
        },
        "plan_rename_step" => C::RenameStep {
            step: need(&a.step, "step")?.clone(),
            label: a.label.clone(),
        },
        "plan_reorder_steps" => C::ReorderSteps {
            order: need(&a.order, "order")?.clone(),
        },
        "plan_set_targets" => C::SetTargets {
            targets: need(&a.targets, "targets")?.clone(),
        },
        "plan_link_row" => C::LinkRow {
            row_id: need(&a.row_id, "rowId")?.clone(),
            handle: a.handle.clone(),
        },
        "plan_set_cast" => C::SetCast {
            ids: need(&a.ids, "ids")?.clone(),
        },
        "plan_set_shape" => C::SetShape {
            preset: a.preset.clone(),
        },
        "plan_edit_step" => C::EditStep {
            step: need(&a.step, "step")?.clone(),
            aim: a.aim.clone(),
            tests: a.tests.clone(),
        },
        _ => return Err(format!("{tool} is not available")),
    };
    Ok((a.book_id, change))
}

/// A one-line Inbox summary for a queued plan-state change.
pub fn summary_for(change: &aa_ipc::PlanStateChange) -> String {
    use aa_ipc::PlanStateChange as C;
    match change {
        C::SetStep { step, state } => {
            let state = serde_json::to_value(state)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            format!("Mark plan step {step} {state}")
        }
        C::StillFine { step } => format!("Clear the Review mark on {step}"),
        C::IgnoreCheck {
            check,
            ignore: true,
        } => format!("Ignore the check {check}"),
        C::IgnoreCheck {
            check,
            ignore: false,
        } => format!("Restore the check {check}"),
        C::RenameStep {
            step,
            label: Some(l),
        } => format!("Rename plan step {step} to {l}"),
        C::RenameStep { step, label: None } => format!("Restore the name of plan step {step}"),
        C::ReorderSteps { .. } => "Reorder the plan steps".into(),
        C::SetTargets { .. } => "Change plan targets".into(),
        C::LinkRow {
            row_id,
            handle: Some(_),
        } => format!("Link scene-list row {row_id}"),
        C::LinkRow {
            row_id,
            handle: None,
        } => format!("Unlink scene-list row {row_id}"),
        C::SetCast { ids } => format!("Set the plan cast ({} characters)", ids.len()),
        C::SetShape { preset: Some(p) } => format!("Mark the {p} shape on the scene list"),
        C::SetShape { preset: None } => "Clear the shape preset".into(),
        C::EditStep { step, .. } => format!("Change the aim or checks of plan step {step}"),
    }
}
