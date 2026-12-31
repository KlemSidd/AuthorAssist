//! The Snowflake plan block in `books/<slug>/work.json` (design
//! `docs/snowflake-design.md` § Where everything lives).
//!
//! A plan is scaffolding, never a gate (SD10). Step states are labels the
//! writer (or an agent the writer allowed) sets; nothing refuses a step
//! because another is not done. Review is derived from hashes and never
//! stored. Every struct keeps keys this build does not know.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{AgentAreas, WorkForm};

/// The only method today. Stored so a later method can sit beside it.
pub const PLAN_METHOD_SNOWFLAKE: &str = "snowflake";
/// Step labels are writer data, capped like level labels.
pub const PLAN_LABEL_MAX: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PlanStepState {
    #[default]
    Todo,
    Active,
    Done,
    Skipped,
    /// Not part of this work's plan. The writer can turn it back on.
    Off,
}

/// The form and word count that set default steps and test targets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanSizing {
    pub form: WorkForm,
    pub basis_words: u64,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// One step's stored state.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanStep {
    #[serde(default)]
    pub state: PlanStepState,
    /// Writer's name for the step. Absent means the built-in name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// A step the writer added (ids start with `x-`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
    /// Hash of this step's content when it was last marked done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    /// Upstream step id → that step's hash when this one was marked done
    /// (or confirmed Still fine).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub based_on: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_at: Option<String>,
    /// Compendium entries in a character step's cast.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compendium_ids: Vec<String>,
    /// The writer's aim for this step, in their words
    /// (docs/writing-methods.md WM10). Quoted to the coach as content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aim: Option<String>,
    /// Checks the writer picked from the closed list (WM7). Warnings only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<PlanTest>,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// One check from the closed list (docs/writing-methods.md WM7). `kind`
/// is `words`, `sentences` (args `min`, `max`), `nonEmpty`, `column` (arg
/// `key`: every scene-list row has that `%Plan` column), `names` (POVs
/// on the scene list are Compendium characters), or `swain` (each row is a
/// scene or a sequel, by `%Plan` columns). An unknown kind is
/// reported and skipped; nothing here is evaluated as code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlanTest {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub min: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub key: Option<String>,
}

/// `plan_edit_step` input: the writer's aim and checks for one step.
/// `aim` absent leaves it; an empty aim clears it. `tests` absent leaves
/// them.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanStepEdit {
    pub book_id: String,
    pub step: String,
    #[serde(default)]
    pub aim: Option<String>,
    #[serde(default)]
    pub tests: Option<Vec<PlanTest>>,
}

/// `work.json` `plan`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanMeta {
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sizing: Option<PlanSizing>,
    /// Writer overrides of sizing targets, by target id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub targets: BTreeMap<String, u64>,
    /// Check ids the writer chose to ignore for this work.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignored_checks: Vec<String>,
    /// Step ids in the writer's order. Steps missing here follow in the
    /// built-in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    #[serde(default)]
    pub steps: BTreeMap<String, PlanStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    /// The method pack's version this plan started from
    /// (docs/writing-methods.md WM11). `None` reads as version 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_version: Option<u32>,
    /// When the writer's saved version this plan started from was saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_version: Option<String>,
    /// A shape preset marked on the scene list (docs/writing-methods.md
    /// SH1): `three-act`, `commercial-turns`, `seven-point`,
    /// `transformation`, `five-parts`, or `four-part`. Any method may carry one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// `plan_start` input.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanStart {
    pub book_id: String,
    /// The method pack (docs/writing-methods.md). Absent means Snowflake.
    #[serde(default)]
    pub method: Option<String>,
    /// Step ids to turn on. Absent means the sizing defaults.
    #[serde(default)]
    pub steps: Option<Vec<String>>,
    /// The step 3 cast.
    #[serde(default)]
    pub compendium_ids: Vec<String>,
    /// Start from the outline: fill the scene list from the work's scenes,
    /// each row linked to its scene (scenario D).
    #[serde(default)]
    pub from_outline: bool,
    /// Start from the pack as shipped, not the writer's saved version.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shipped: bool,
    /// The writer's saved version, filled in by Rust from app-data. Never
    /// taken from an agent or from the universe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay: Option<PackOverlay>,
    /// When the overlay was saved (recorded on the plan, WM11).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_version: Option<String>,
    /// A shape preset to mark on the scene list (SH1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
}

/// One step as the ladder shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanStepStatus {
    pub id: String,
    /// Built-in number (1–10), absent for a custom step.
    pub number: Option<u32>,
    pub label: String,
    pub state: PlanStepState,
    pub custom: bool,
    /// An upstream step changed since this one was marked done.
    pub review: bool,
    /// Upstream steps whose content changed.
    pub review_of: Vec<String>,
    /// The step's plan note, when it has one.
    pub note_rel: Option<String>,
    pub note_handle: Option<String>,
    /// Hours the method suggests (a gentle guide, hideable).
    pub hours: Option<f32>,
    pub optional: bool,
    /// The writer's aim for this step (WM10).
    #[serde(default)]
    pub aim: Option<String>,
    /// Checks the writer picked for this step (WM7).
    #[serde(default)]
    pub tests: Vec<PlanTest>,
    /// What the method's step is for, in one line (the pack's reference).
    #[serde(default)]
    pub goal: Option<String>,
}

/// How far a character in the step 3 cast is filled in for this work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PlanCastFill {
    Empty,
    Partial,
    Complete,
}

/// One character in the step 3 cast.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanCastMember {
    pub id: String,
    pub name: String,
    /// The entry no longer exists.
    pub missing: bool,
    pub fill: PlanCastFill,
    /// Step 3 fields that have a value, of [`PLAN_CAST_FIELDS`].
    pub filled: u32,
}

/// The step 3 fields that count toward a complete sheet. Epiphany may be
/// left empty on purpose, so it does not count.
pub const PLAN_CAST_FIELDS: [&str; 4] = ["storySentence", "motivation", "goal", "conflict"];

/// `plan_get` reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanStatus {
    pub book_id: String,
    /// `None` when the work has no plan.
    pub plan: Option<PlanMeta>,
    /// Steps in display order, `off` steps included.
    pub steps: Vec<PlanStepStatus>,
    pub done: u32,
    /// Steps that are not `off`.
    pub total: u32,
    /// Sizing in effect: the work's form and target length now.
    pub sizing: Option<PlanSizing>,
    /// Effective targets: the writer's overrides, then the sizing. Every
    /// target is a warning, never a limit.
    pub targets: BTreeMap<String, u64>,
    /// The step 3 cast, with how far each sheet is filled in.
    pub cast: Vec<PlanCastMember>,
    /// The work this one is a new version of (scenario C).
    pub version_of: Option<PlanWorkRef>,
    pub editable: bool,
    /// The plan's method pack (Snowflake when the work has no plan yet).
    #[serde(default)]
    pub pack: PlanPackInfo,
    /// The shape presets a plan can mark (SH1).
    #[serde(default)]
    pub shapes: Vec<PlanShapeInfo>,
    /// Scenes Undo build left in place because they hold prose.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}

/// A work by id and title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanWorkRef {
    pub book_id: String,
    pub title: String,
}

/// `plan_set_targets` input: a value sets an override, `None` clears it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanTargets {
    pub book_id: String,
    pub targets: BTreeMap<String, Option<u64>>,
}

/// One step as the Start dialog offers it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanStepPreview {
    pub id: String,
    pub number: u32,
    pub label: String,
    /// On by default for this work's sizing.
    pub on: bool,
    pub optional: bool,
    pub hours: Option<f32>,
}

/// `plan_preview` reply: what a plan for this work would start with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanPreview {
    pub book_id: String,
    pub sizing: PlanSizing,
    pub steps: Vec<PlanStepPreview>,
    pub targets: BTreeMap<String, u64>,
    /// A compiled collection has no plan of its own.
    pub compiled: bool,
    /// The work already has a plan.
    pub started: bool,
    /// What the work's draft already has, when it has scenes.
    pub draft: Option<PlanDraftSummary>,
    /// The method this preview is for.
    #[serde(default)]
    pub method: String,
    /// Every method this build offers, in the Start dialog's order.
    #[serde(default)]
    pub packs: Vec<PlanPackInfo>,
    /// Notes already in this plan's folder that starting would pick back
    /// up (same step names), and the others, which stay ordinary plan notes
    /// (docs/writing-methods.md WM21).
    #[serde(default)]
    pub pickup: Vec<String>,
    #[serde(default)]
    pub left_as_notes: Vec<String>,
    /// When the writer's saved version of this method was saved, if any.
    #[serde(default)]
    pub user_version: Option<String>,
    /// The shape presets a plan can mark (SH1).
    #[serde(default)]
    pub shapes: Vec<PlanShapeInfo>,
}

/// A work in progress at a glance (Start dialog, scenario D).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanDraftSummary {
    pub scenes: u32,
    pub chapters: u32,
    pub words: u64,
    pub with_synopsis: u32,
    pub with_pov: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PlanCheckLevel {
    Ok,
    Warn,
    Info,
}

/// One local step test. A suggestion from the method, never a gate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanCheck {
    /// Stable id, for "Ignore for this work".
    pub id: String,
    pub level: PlanCheckLevel,
    pub text: String,
    /// The writer chose to ignore this check for this work.
    pub ignored: bool,
}

/// One row of a scene-list note: a `###` heading and its lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanSceneRow {
    /// `%Plan.row:` id, when the row has one.
    pub row_id: Option<String>,
    /// The `##` group the row sits in.
    pub chapter: Option<String>,
    pub title: String,
    pub pov: Option<String>,
    /// What happens (`%Synopsis:`).
    pub synopsis: Option<String>,
    /// `%Plan.<name>:` values by lowercase name, `row` excluded.
    pub plan: BTreeMap<String, String>,
    /// Lines the row keeps that no column reads.
    pub notes: Vec<String>,
}

/// The method's reference for a step, phrased as suggestions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanMethodRef {
    pub step: String,
    pub label: String,
    pub goal: String,
    /// What the method suggests, as plain sentences.
    pub suggests: Vec<String>,
    /// Questions writers often find useful at this step.
    pub questions: Vec<String>,
    /// Targets for this step in effect for the work (overrides, then sizing).
    pub targets: BTreeMap<String, u64>,
    /// The writer's choices: checks ignored for this work.
    pub ignored_checks: Vec<String>,
    /// Sizing is an AuthorAssist adaptation; the method was written for novels.
    pub sizing_note: String,
    /// The writer's aim for this step, in their words (WM10).
    #[serde(default)]
    pub aim: Option<String>,
    /// The method's name (`plan.method` resolved to its pack).
    #[serde(default)]
    pub method: String,
}

/// One item Build outline would create or reuse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanBuildItem {
    /// `chapter` (an H2 unit) or `scene` (an H3).
    pub kind: String,
    pub title: String,
    /// The scene's chapter, or the chapter itself.
    pub chapter: Option<String>,
    pub row_id: Option<String>,
    /// Reuses an existing chapter (the untouched seed chapter, or one of
    /// the same name) instead of creating one.
    pub reuse: bool,
    /// The new scene's text: heading, `@pov:`, `%Synopsis:`.
    pub body: Option<String>,
}

/// A scene-list row Build outline leaves alone, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanBuildSkip {
    pub row_id: Option<String>,
    pub title: String,
    pub reason: String,
}

/// `plan_build_preview` reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanBuildPreview {
    pub book_id: String,
    pub items: Vec<PlanBuildItem>,
    pub skipped: Vec<PlanBuildSkip>,
    /// Suggestions, never blockers.
    pub warnings: Vec<String>,
    pub chapters: u32,
    pub scenes: u32,
}

/// One scene Build outline created, for attribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanBuiltScene {
    pub rel: String,
    pub handle: String,
    pub row_id: String,
    /// The heading part of the body (attributed `boilerplate`).
    pub head: String,
    /// The lines copied from the scene-list row, after the heading.
    pub copied: String,
    /// Scene text reused from the first draft (scenario C, carry text):
    /// the source scene and the text copied after the row's lines.
    pub carried_from: Option<String>,
    pub carried: String,
}

/// `plan_build_outline` reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanBuildResult {
    pub status: PlanStatus,
    /// Every item created (chapters and scenes), for Undo build.
    pub created: Vec<String>,
    pub scenes: Vec<PlanBuiltScene>,
    /// The scene-list note, when row ids were added to it.
    pub scene_list_rel: Option<String>,
}

/// One upstream step that changed since a step was marked done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanUpstreamChange {
    pub step: String,
    pub label: String,
    /// The text when the later step was marked done, from git history.
    /// `None` when history does not have it.
    pub before: Option<String>,
    pub now: String,
}

/// `plan_what_changed` reply. Data only; no model call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanWhatChanged {
    pub step: String,
    pub label: String,
    pub upstream: Vec<PlanUpstreamChange>,
    /// The step's own note now.
    pub downstream: String,
}

/// How a scene-list row relates to the draft (scenario D).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum PlanRowState {
    /// Linked to a scene in the outline.
    Linked,
    /// Not built and not linked.
    New,
    /// Linked, but its scene sits in a different place in the outline.
    OrderDiffers,
    /// Its linked scene is in Trash.
    InTrash,
}

/// One row's link to the draft.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanRowLink {
    pub row_id: String,
    pub state: PlanRowState,
    pub handle: Option<String>,
    pub name: Option<String>,
    pub words: Option<u64>,
}

/// One scene of the draft as the coach reads it first: no prose.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanDraftScene {
    pub chapter: Option<String>,
    pub title: String,
    pub rel: String,
    pub words: u64,
    pub pov: Option<String>,
    pub synopsis: Option<String>,
    /// The scene-list row linked to this scene, if any.
    pub row_id: Option<String>,
}

/// `plan_new_version` input (scenario C, start fresh).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanNewVersion {
    pub source_book_id: String,
    pub title: String,
    /// Copy the step 3 cast and its fields for the source work.
    #[serde(default)]
    pub cast: bool,
    /// Copy the source's plan notes (only when it has a plan).
    #[serde(default)]
    pub plan: bool,
    /// Start the scene list from the source outline (rows reference scenes).
    #[serde(default)]
    pub scene_list: bool,
}

/// `plan_new_version` reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PlanNewVersionResult {
    pub book: crate::BookRef,
    pub status: PlanStatus,
    /// New plan notes, for boilerplate attribution.
    pub created: Vec<String>,
    /// Plan notes copied from the source, `[source rel, new rel]`.
    pub copied_notes: Vec<(String, String)>,
    /// The source's manuscript documents copied into the new version.
    #[serde(default)]
    pub copied_docs: Vec<PlanCopiedDoc>,
}

/// One manuscript document Start fresh copied into a new version. `copied`
/// is the source text as copied; `text` is what the new file holds (the
/// title page carries the new title).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlanCopiedDoc {
    pub source_rel: String,
    pub rel: String,
    pub copied: String,
    pub text: String,
}

/// Where a new work goes in the series (scenario B): a shelf and a place in
/// story order. `after` and `before` name works; neither means the end.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct WorkPlace {
    #[serde(default)]
    pub series_id: Option<String>,
    #[serde(default)]
    pub after: Option<String>,
    #[serde(default)]
    pub before: Option<String>,
}

/// One plan-state change an agent asks for (docs/snowflake-design.md
/// § Agent permissions). At Propose it waits in the Inbox as a structure
/// record; at Act it is applied on enqueue. Each runs the writer's command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "change",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(
    tag = "change",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PlanStateChange {
    SetStep {
        step: String,
        state: PlanStepState,
    },
    StillFine {
        step: String,
    },
    IgnoreCheck {
        check: String,
        ignore: bool,
    },
    RenameStep {
        step: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        label: Option<String>,
    },
    ReorderSteps {
        order: Vec<String>,
    },
    SetTargets {
        targets: BTreeMap<String, Option<u64>>,
    },
    LinkRow {
        row_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        handle: Option<String>,
    },
    SetCast {
        ids: Vec<String>,
    },
    /// The shape preset marked on the scene list, or none (SH1).
    SetShape {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        preset: Option<String>,
    },
    /// The writer's aim and checks for one step (WM7, WM10).
    EditStep {
        step: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        aim: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        tests: Option<Vec<PlanTest>>,
    },
}

/// What an agent may do in one area (SD12). Rank order: off < read <
/// propose < act. A per-message switch can lower it, never raise it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize, TS,
)]
#[serde(rename_all = "lowercase")]
pub enum AgentLevel {
    Off,
    #[default]
    Read,
    Propose,
    Act,
}

/// The levels in force for one work, for the panel's message switches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentLevels {
    /// The panel's Planning level.
    pub panel: AgentLevel,
    /// The Planning level for MCP connections.
    pub mcp: AgentLevel,
    /// The panel's level for every area it has.
    pub areas: AgentAreas,
}

/// One agent action applied at Act, shown in Activity with Undo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct AgentActivity {
    pub id: String,
    pub at: String,
    pub universe_id: String,
    /// `Planning` or `Compendium`. Rows from before #414 are all Planning.
    #[serde(default = "planning_area")]
    pub area: String,
    /// The work it changed. None for a Compendium change.
    pub book_id: Option<String>,
    /// The Compendium pages it changed.
    #[serde(default)]
    pub pages: Vec<ActivityPage>,
    /// `panel` or `mcp`.
    pub surface: String,
    /// The session or connection that asked.
    pub who: String,
    pub summary: String,
    /// The patch record it applied, when there was one.
    pub patch_id: Option<String>,
    pub undone: bool,
    /// Works where Undo left a note the change had created, because the writer
    /// edited it.
    #[serde(default)]
    pub kept_notes: Vec<KeptNote>,
}

fn planning_area() -> String {
    "Planning".into()
}

/// One Compendium page an agent changed at Act.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ActivityPage {
    pub id: String,
    pub name: String,
    /// The change made the page.
    pub created: bool,
}

/// A note Undo did not move to Trash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeptNote {
    pub book_id: String,
    pub name: String,
}

/// One plan a work can have: the work's own, or one season of a serial or
/// one story of a written-as-one collection (`<bookId>#<groupHandle>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlanScope {
    /// Pass as `bookId` to every plan command.
    pub scope: String,
    pub label: String,
    /// Whether this scope already has a plan.
    pub planned: bool,
}

/// A planning method pack as the UI and outside clients see it
/// (docs/writing-methods.md WM6–WM9).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlanPackInfo {
    /// The `plan.method` id.
    pub id: String,
    pub version: u32,
    pub label: String,
    /// Scene-list columns this pack defines.
    pub columns: Vec<PlanColumnInfo>,
    /// Compendium `fields` key for this pack's character fields.
    pub field_key: String,
    pub fields: Vec<PlanFieldInfo>,
}

/// A `%Plan.<key>:` column. Empty `choices` is free text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlanColumnInfo {
    pub key: String,
    pub label: String,
    pub choices: Vec<String>,
}

/// A character field kept under `fields.<fieldKey>.<bookId>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlanFieldInfo {
    pub key: String,
    pub label: String,
    pub long: bool,
    pub hint: String,
    /// Counts toward a complete sheet.
    pub counts: bool,
    /// A choice list; empty is free text.
    #[serde(default)]
    pub choices: Vec<String>,
}

/// The writer's saved defaults for a pack, on top of the shipped pack
/// (docs/writing-methods.md § A shipped pack and the writer's version,
/// WM19). The ladder only: never note text, rows, or progress.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PackOverlay {
    /// The writer's names for shipped steps.
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    /// Shipped steps that start on. Absent from both lists: the shipped default.
    #[serde(default)]
    pub on: Vec<String>,
    /// Shipped steps that start off.
    #[serde(default)]
    pub off: Vec<String>,
    /// The writer's step order (shipped ids and added step labels as `+<label>`).
    #[serde(default)]
    pub order: Vec<String>,
    /// Steps the writer added.
    #[serde(default)]
    pub added: Vec<PackAddedStep>,
    #[serde(default)]
    pub targets: BTreeMap<String, u64>,
    #[serde(default)]
    pub ignored_checks: Vec<String>,
    #[serde(default)]
    pub aims: BTreeMap<String, String>,
    #[serde(default)]
    pub tests: BTreeMap<String, Vec<PlanTest>>,
}

/// A step the writer added to their version of a pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PackAddedStep {
    pub label: String,
    #[serde(default)]
    pub aim: Option<String>,
    #[serde(default)]
    pub tests: Vec<PlanTest>,
}

/// The writer's version of one shipped pack, kept in app-data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PackUserVersion {
    pub based_on: String,
    /// The shipped version the overlay was last migrated to.
    pub based_on_version: u32,
    pub saved_at: String,
    pub overlay: PackOverlay,
    /// What the last migration could not carry over, for Settings.
    #[serde(default)]
    pub notices: Vec<String>,
}

/// A shipped pack and the writer's version of it, for Settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct PackVersionInfo {
    pub pack: PlanPackInfo,
    pub user: Option<PackUserVersion>,
}

/// A shape preset as the UI shows it (docs/writing-methods.md SH5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlanShapeInfo {
    pub id: String,
    pub label: String,
    /// One line we wrote, never a book's text.
    pub help: String,
    pub turns: Vec<String>,
}
