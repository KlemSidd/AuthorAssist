//! The Snowflake plan (`docs/snowflake-design.md`).
//!
//! State lives in `work.json` `plan`; story steps keep their text in plan
//! notes: NOTE items in a `Plan` folder under the book's PLOT root, marked
//! with the `plan` node role. Nothing under the Novel root is touched.
//!
//! The plan never gates the writer (SD10): no step waits for another, and
//! Review is derived from hashes, never stored.

use std::collections::BTreeMap;

use aa_ipc::{
    BookRef, NodeMeta, NodeRole, PlanMeta, PlanStart, PlanStatus, PlanStep, PlanStepState,
    PlanStepStatus, WorkMeta, PLAN_METHOD_SNOWFLAKE,
};
use nw_format::{ItemClass, ItemLayout, ItemSpec, ItemType, NwProject};

use crate::error::{Error, Result};
use crate::nwd::{content_hash, honor_book_lock};
use crate::open::{rfc3339_now, OpenUniverse};
use crate::work::{self, find_book, find_scope};

/// Name of the folder that holds plan notes, under the PLOT root.
pub const PLAN_FOLDER: &str = "Plan";

/// A built-in Snowflake step.
#[derive(Debug, Clone, Copy)]
pub struct StepDef {
    pub id: &'static str,
    pub number: u32,
    pub label: &'static str,
    /// The step keeps its text in a plan note.
    pub note: bool,
    /// The step's content lives on Compendium character sheets.
    pub characters: bool,
    /// Steps whose change marks this one for Review.
    pub upstream: &'static [&'static str],
    /// The method's time estimate, a gentle guide.
    pub hours: Option<f32>,
    pub optional: bool,
    /// The helper line seeded under the note heading.
    pub helper: &'static str,
}

pub const STEPS: &[StepDef] = &[
    StepDef {
        id: "sentence",
        number: 1,
        label: "One sentence",
        note: true,
        characters: false,
        upstream: &[],
        hours: Some(1.0),
        optional: false,
        helper: "The whole story in one sentence, ideally under 15 words.",
    },
    StepDef {
        id: "paragraph",
        number: 2,
        label: "One paragraph",
        note: true,
        characters: false,
        upstream: &["sentence"],
        hours: Some(1.0),
        optional: false,
        helper: "Setup, the disasters, and the ending. About five sentences.",
    },
    StepDef {
        id: "characters",
        number: 3,
        label: "Characters",
        note: false,
        characters: true,
        upstream: &["paragraph"],
        hours: Some(1.0),
        optional: false,
        helper: "",
    },
    StepDef {
        id: "page",
        number: 4,
        label: "One-page synopsis",
        note: true,
        characters: false,
        upstream: &["paragraph", "characters"],
        hours: Some(4.0),
        optional: false,
        helper: "Each sentence of the paragraph grown into a paragraph.",
    },
    StepDef {
        id: "character-synopses",
        number: 5,
        label: "Character synopses",
        note: false,
        characters: true,
        upstream: &["characters", "page"],
        hours: Some(12.0),
        optional: false,
        helper: "",
    },
    StepDef {
        id: "four-pages",
        number: 6,
        label: "Four-page synopsis",
        note: true,
        characters: false,
        upstream: &["page", "character-synopses"],
        hours: Some(40.0),
        optional: false,
        helper: "Each paragraph of the one-page synopsis grown to about a page.",
    },
    StepDef {
        id: "charts",
        number: 7,
        label: "Character charts",
        note: false,
        characters: true,
        upstream: &["characters", "character-synopses"],
        hours: Some(40.0),
        optional: false,
        helper: "",
    },
    StepDef {
        id: "scenes",
        number: 8,
        label: "Scene list",
        note: true,
        characters: false,
        upstream: &["four-pages"],
        hours: Some(40.0),
        optional: false,
        helper: "One row per scene: a ### heading, @pov:, and %Synopsis:.",
    },
    StepDef {
        id: "narratives",
        number: 9,
        label: "Scene narratives",
        note: true,
        characters: false,
        upstream: &["scenes"],
        hours: Some(40.0),
        optional: true,
        helper: "A few paragraphs per scene, with its essential conflict.",
    },
    StepDef {
        id: "draft",
        number: 10,
        label: "Build outline & draft",
        note: false,
        characters: false,
        upstream: &["scenes"],
        hours: None,
        optional: false,
        helper: "",
    },
];

pub fn step_def(id: &str) -> Option<&'static StepDef> {
    STEPS.iter().find(|s| s.id == id)
}

fn note_name(def: &StepDef) -> String {
    format!("{} · {}", def.number, def.label)
}

fn note_body(label: &str, helper: &str) -> String {
    if helper.is_empty() {
        format!("# {label}\n\n")
    } else {
        format!("# {label}\n\n%Synopsis: {helper}\n\n")
    }
}

fn editable() -> bool {
    !cfg!(target_os = "android")
}

/// The stored work record, or a novel record when the book has none.
fn stored_or_default(open: &OpenUniverse, book_id: &str) -> Result<WorkMeta> {
    Ok(work::load_stored(open, book_id)?.unwrap_or_else(work::default_novel))
}

fn require_plan(work: &mut WorkMeta) -> Result<&mut PlanMeta> {
    work.plan
        .as_mut()
        .ok_or_else(|| Error::InvalidWork("this work has no plan".into()))
}

/// The handle of the plan note for `step`, if any.
pub fn note_handle(work: &WorkMeta, step: &str) -> Option<String> {
    work.nodes
        .iter()
        .find(|(_, n)| n.role == Some(NodeRole::Plan) && n.plan_step.as_deref() == Some(step))
        .map(|(h, _)| h.clone())
}

fn note_rel(book: &BookRef, handle: &str) -> String {
    format!("{}/content/{handle}.nwd", book.path.trim_end_matches('/'))
}

/// The plan folder's name for a scope: "Plan", or "Plan · <season>" for a
/// group's own plan.
fn plan_folder_name(project: &NwProject, scope_id: &str) -> Result<String> {
    match work::split_scope(scope_id).1 {
        None => Ok(PLAN_FOLDER.to_string()),
        Some(group) => {
            let item = project
                .tree
                .item(group)
                .ok_or_else(|| Error::InvalidWork(format!("no group {group} in this work")))?;
            Ok(format!("{PLAN_FOLDER} · {}", item.name))
        }
    }
}

/// Seasons of a serial and stories of a collection written as one project.
fn groups_plannable(work: &WorkMeta) -> bool {
    work.levels.group.use_
        && !work.is_compiled()
        && matches!(
            work.form,
            aa_ipc::WorkForm::Serial | aa_ipc::WorkForm::Collection
        )
}

/// A group plan needs a group folder directly under the Novel root, in a
/// work that uses its group level (a serial's seasons, a written-as-one
/// collection's stories).
fn check_group(project: &NwProject, work: &WorkMeta, scope_id: &str) -> Result<()> {
    let Some(group) = work::split_scope(scope_id).1 else {
        return Ok(());
    };
    if !groups_plannable(work) {
        return Err(Error::InvalidWork(
            "only a serial's seasons and a written-as-one collection's stories have plans of their own".into(),
        ));
    }
    let item = project
        .tree
        .item(group)
        .ok_or_else(|| Error::InvalidWork(format!("no group {group} in this work")))?;
    let under_root = item
        .parent
        .as_deref()
        .and_then(|p| project.tree.item(p))
        .is_some_and(|p| p.item_type == ItemType::Root && p.class == ItemClass::Novel);
    if item.item_type != ItemType::Folder || !under_root {
        return Err(Error::InvalidWork(format!(
            "{} is not a {} folder",
            item.name,
            work.levels.group.label.to_lowercase()
        )));
    }
    Ok(())
}

/// The plan folder under the PLOT root, created (with the root) if missing.
fn ensure_plan_folder(project: &mut NwProject, folder_name: &str) -> Result<String> {
    let plot_root = match project
        .tree
        .items
        .iter()
        .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Plot)
    {
        Some(item) => item.handle.clone(),
        None => {
            project
                .create_item(ItemSpec {
                    parent: None,
                    item_type: ItemType::Root,
                    class: ItemClass::Plot,
                    layout: None,
                    name: "Plot".into(),
                    heading: None,
                })?
                .handle
        }
    };
    let folder = match project.tree.items.iter().find(|i| {
        i.item_type == ItemType::Folder
            && i.parent.as_deref() == Some(plot_root.as_str())
            && i.name == folder_name
    }) {
        Some(item) => item.handle.clone(),
        None => {
            project
                .create_item(ItemSpec {
                    parent: Some(plot_root.clone()),
                    item_type: ItemType::Folder,
                    class: ItemClass::Plot,
                    layout: None,
                    name: folder_name.into(),
                    heading: None,
                })?
                .handle
        }
    };

    Ok(folder)
}

/// Start a plan: seed the Plan folder and one note per enabled story step,
/// and write the `plan` block. Notes found in an existing Plan folder under
/// the same names are picked back up. Returns the status and the notes it
/// created (for boilerplate attribution). The caller holds `write_mu`.
pub fn start(
    open: &mut OpenUniverse,
    spec: &PlanStart,
    force: bool,
) -> Result<(PlanStatus, Vec<String>)> {
    let book = find_scope(&open.universe, &spec.book_id)?;
    let mut work = stored_or_default(open, &book.id)?;
    if work.plan.is_some() {
        return Err(Error::InvalidWork("this work already has a plan".into()));
    }
    if work.is_compiled() {
        return Err(Error::InvalidWork(
            "a compiled collection has no plan of its own; plan each member work".into(),
        ));
    }
    let pack = crate::plan_pack::pack(spec.method.as_deref().unwrap_or(PLAN_METHOD_SNOWFLAKE));
    let enabled: Vec<String> = match &spec.steps {
        Some(list) => list.clone(),
        None => (pack.default_steps)(work.form)
            .into_iter()
            .map(str::to_string)
            .collect(),
    };
    for id in &enabled {
        if pack.step(id).is_none() {
            return Err(Error::InvalidWork(format!("unknown plan step {id}")));
        }
    }
    let root = open.jail.resolve(&book.path)?;
    honor_book_lock(open, &book.slug, &root, force)?;
    let mut project = NwProject::open_outline(&root)?;
    check_group(&project, &work, &book.id)?;
    let folder_name = plan_folder_name(&project, &book.id)?;
    let folder = ensure_plan_folder(&mut project, &folder_name)?;

    let mut created = Vec::new();
    for def in pack
        .steps
        .iter()
        .filter(|d| d.note && enabled.iter().any(|e| e == d.id))
    {
        let name = note_name(def);
        let existing = project
            .tree
            .items
            .iter()
            .find(|i| {
                i.item_type == ItemType::File
                    && i.parent.as_deref() == Some(folder.as_str())
                    && i.name == name
            })
            .map(|i| i.handle.clone());
        let handle = match existing {
            Some(h) => h,
            None => {
                let item = project.create_item(ItemSpec {
                    parent: Some(folder.clone()),
                    item_type: ItemType::File,
                    class: ItemClass::Plot,
                    layout: Some(ItemLayout::Note),
                    name,
                    heading: Some("H1".into()),
                })?;
                project.write_nwd(&item.handle, &note_body(def.label, def.helper))?;
                created.push(note_rel(&book, &item.handle));
                item.handle
            }
        };
        work.nodes.insert(
            handle,
            NodeMeta {
                role: Some(NodeRole::Plan),
                plan_step: Some(def.id.to_string()),
                ..NodeMeta::default()
            },
        );
    }

    let mut steps = BTreeMap::new();
    for def in pack.steps {
        let on = enabled.iter().any(|e| e == def.id);
        let mut step = PlanStep {
            state: if on {
                PlanStepState::Todo
            } else {
                PlanStepState::Off
            },
            ..PlanStep::default()
        };
        if def.id == "characters" {
            step.compendium_ids = spec.compendium_ids.clone();
        }
        steps.insert(def.id.to_string(), step);
    }
    work.plan = Some(PlanMeta {
        method: pack.id.to_string(),
        sizing: Some(crate::plan_sizing::sizing_for(&work)),
        targets: BTreeMap::new(),
        ignored_checks: Vec::new(),
        order: Vec::new(),
        steps,
        started_at: Some(rfc3339_now()),
        pack_version: Some(pack.version),
        user_version: spec
            .overlay
            .as_ref()
            .filter(|_| !spec.shipped)
            .and(spec.user_version.clone()),
        shape: spec
            .shape
            .clone()
            .filter(|p| crate::plan_shape::preset(p).is_some()),
        extra: serde_json::Map::new(),
    });
    let _ = crate::index::rebuild_book_index(open, &book.id);
    work::save(open, &book.id, work)?;
    if spec.from_outline && enabled.iter().any(|e| e == "scenes") {
        crate::plan_draft::import_outline(open, &book.id)?;
    }
    Ok((status(open, &book.id)?, created))
}

/// Set a step's state. `done` records the step's hash and the hashes of its
/// upstream steps, which later Review marks compare against. Marking done
/// unlocks nothing (SD10). The caller holds `write_mu`.
pub fn set_step(
    open: &mut OpenUniverse,
    book_id: &str,
    step: &str,
    state: PlanStepState,
) -> Result<PlanStatus> {
    let book = find_scope(&open.universe, book_id)?;
    let mut work = stored_or_default(open, &book.id)?;
    {
        let plan = require_plan(&mut work)?;
        if !plan.steps.contains_key(step) {
            return Err(Error::InvalidWork(format!("unknown plan step {step}")));
        }
    }
    let snapshot = work.clone();
    let (hash, based_on) = if state == PlanStepState::Done {
        let hash = step_hash(open, &book, &snapshot, step)?;
        let mut based = BTreeMap::new();
        for up in upstream(&snapshot, step) {
            if let Some(h) = step_hash(open, &book, &snapshot, &up)? {
                based.insert(up, h);
            }
        }
        (hash, based)
    } else {
        (None, BTreeMap::new())
    };
    let plan = require_plan(&mut work)?;
    let entry = plan.steps.entry(step.to_string()).or_default();
    entry.state = state;
    if state == PlanStepState::Done {
        entry.hash = hash;
        entry.based_on = based_on;
        entry.done_at = Some(rfc3339_now());
    }
    work::save(open, &book.id, work)?;
    status(open, &book.id)
}

/// What a plan for this work would start with: the sizing defaults.
pub fn preview(
    open: &OpenUniverse,
    book_id: &str,
    method: Option<&str>,
) -> Result<aa_ipc::PlanPreview> {
    let book = find_scope(&open.universe, book_id)?;
    let work = work::load(open, &book.id)?;
    let pack = crate::plan_pack::pack(method.unwrap_or(PLAN_METHOD_SNOWFLAKE));
    // Notes already in this scope's plan folder (WM21).
    let existing: Vec<String> = {
        let root = open.jail.resolve(&book.path)?;
        let project = NwProject::open_outline(&root)?;
        let folder = plan_folder_name(&project, &book.id).ok().and_then(|name| {
            let plot = project
                .tree
                .items
                .iter()
                .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Plot)?;
            project
                .tree
                .items
                .iter()
                .find(|i| {
                    i.item_type == ItemType::Folder
                        && i.parent.as_deref() == Some(plot.handle.as_str())
                        && i.name == name
                })
                .map(|i| i.handle.clone())
        });
        match folder {
            Some(f) => project
                .tree
                .items
                .iter()
                .filter(|i| {
                    i.item_type == ItemType::File && i.parent.as_deref() == Some(f.as_str())
                })
                .map(|i| i.name.clone())
                .collect(),
            None => Vec::new(),
        }
    };
    let names: Vec<String> = pack
        .steps
        .iter()
        .filter(|d| d.note)
        .map(note_name)
        .collect();
    let (pickup, left_as_notes): (Vec<String>, Vec<String>) =
        existing.into_iter().partition(|n| names.contains(n));
    let defaults = (pack.default_steps)(work.form);
    let sizing = crate::plan_sizing::sizing_for(&work);
    let draft = crate::plan_draft::draft_summary(open, &book.id)?;
    Ok(aa_ipc::PlanPreview {
        book_id: book.id,
        targets: (pack.sized_targets)(&sizing),
        sizing,
        steps: pack
            .steps
            .iter()
            .map(|d| aa_ipc::PlanStepPreview {
                id: d.id.to_string(),
                number: d.number,
                label: d.label.to_string(),
                on: defaults.contains(&d.id),
                optional: d.optional,
                hours: d.hours,
            })
            .collect(),
        compiled: work.is_compiled(),
        started: work.plan.is_some(),
        draft,
        method: pack.id.to_string(),
        packs: crate::plan_pack::PACKS
            .iter()
            .copied()
            .chain(std::iter::once(&crate::plan_pack::CUSTOM))
            .map(crate::plan_pack::info)
            .collect(),
        pickup,
        left_as_notes,
        user_version: None,
        shapes: crate::plan_shape::infos(),
    })
}

/// Set or clear target overrides. Targets are warnings; any value is
/// allowed. The caller holds `write_mu`.
pub fn set_targets(
    open: &mut OpenUniverse,
    book_id: &str,
    targets: &BTreeMap<String, Option<u64>>,
) -> Result<PlanStatus> {
    let book = find_scope(&open.universe, book_id)?;
    let mut work = stored_or_default(open, &book.id)?;
    let plan = require_plan(&mut work)?;
    for (key, value) in targets {
        if key.is_empty() || key.len() > 64 || key.chars().any(char::is_control) {
            return Err(Error::InvalidWork(format!("bad target id {key:?}")));
        }
        match value {
            Some(v) => {
                plan.targets.insert(key.clone(), *v);
            }
            None => {
                plan.targets.remove(key);
            }
        }
    }
    work::save(open, &book.id, work)?;
    status(open, &book.id)
}

fn valid_label(label: &str) -> Result<String> {
    let t = label.trim();
    if t.is_empty() || t.chars().count() > aa_ipc::PLAN_LABEL_MAX || t.chars().any(char::is_control)
    {
        return Err(Error::InvalidWork(format!(
            "a step name must be 1 to {} characters on one line",
            aa_ipc::PLAN_LABEL_MAX
        )));
    }
    Ok(t.to_string())
}

/// Add a step the writer names, with its own plan note. Returns the status
/// and the created note's rel (for boilerplate attribution). The caller
/// holds `write_mu`.
pub fn add_step(
    open: &mut OpenUniverse,
    book_id: &str,
    label: &str,
    force: bool,
) -> Result<(PlanStatus, String)> {
    let book = find_scope(&open.universe, book_id)?;
    let label = valid_label(label)?;
    let mut work = stored_or_default(open, &book.id)?;
    let existing: Vec<String> = require_plan(&mut work)?.steps.keys().cloned().collect();
    let base = crate::id::slugify(&label).unwrap_or_else(|_| "step".into());
    let mut id = format!("x-{base}");
    let mut n = 2;
    while existing.contains(&id) {
        id = format!("x-{base}-{n}");
        n += 1;
    }
    let root = open.jail.resolve(&book.path)?;
    honor_book_lock(open, &book.slug, &root, force)?;
    let mut project = NwProject::open_outline(&root)?;
    let folder_name = plan_folder_name(&project, &book.id)?;
    let folder = ensure_plan_folder(&mut project, &folder_name)?;
    let item = project.create_item(ItemSpec {
        parent: Some(folder),
        item_type: ItemType::File,
        class: ItemClass::Plot,
        layout: Some(ItemLayout::Note),
        name: label.clone(),
        heading: Some("H1".into()),
    })?;
    project.write_nwd(&item.handle, &note_body(&label, ""))?;
    let rel = note_rel(&book, &item.handle);
    work.nodes.insert(
        item.handle.clone(),
        NodeMeta {
            role: Some(NodeRole::Plan),
            plan_step: Some(id.clone()),
            ..NodeMeta::default()
        },
    );
    let plan = require_plan(&mut work)?;
    if !plan.order.is_empty() {
        plan.order.push(id.clone());
    }
    plan.steps.insert(
        id,
        PlanStep {
            label: Some(label),
            custom: true,
            ..PlanStep::default()
        },
    );
    let _ = crate::index::rebuild_book_index(open, &book.id);
    work::save(open, &book.id, work)?;
    Ok((status(open, &book.id)?, rel))
}

/// Rename a step; `None` restores a built-in step's name. The note's file
/// is not renamed. The caller holds `write_mu`.
pub fn rename_step(
    open: &mut OpenUniverse,
    book_id: &str,
    step: &str,
    label: Option<&str>,
) -> Result<PlanStatus> {
    let book = find_scope(&open.universe, book_id)?;
    let label = label.map(valid_label).transpose()?;
    let mut work = stored_or_default(open, &book.id)?;
    let plan = require_plan(&mut work)?;
    let entry = plan
        .steps
        .get_mut(step)
        .ok_or_else(|| Error::InvalidWork(format!("unknown plan step {step}")))?;
    if label.is_none() && entry.custom {
        return Err(Error::InvalidWork("a step you added needs a name".into()));
    }
    entry.label = label;
    work::save(open, &book.id, work)?;
    status(open, &book.id)
}

/// The pack info with the shape preset's Turn column added (SH1).
fn shaped(mut info: aa_ipc::PlanPackInfo, shape: Option<&str>) -> aa_ipc::PlanPackInfo {
    if let Some(p) = shape.and_then(crate::plan_shape::preset) {
        info.columns.insert(
            0,
            aa_ipc::PlanColumnInfo {
                key: "turn".into(),
                label: "Turn".into(),
                choices: p.turns.iter().map(|t| t.to_string()).collect(),
            },
        );
    }
    info
}

/// Mark a shape preset on the plan's scene list, or clear it (SH1). Any
/// method may carry one. The caller holds `write_mu`.
pub fn set_shape(
    open: &mut OpenUniverse,
    book_id: &str,
    preset: Option<&str>,
) -> Result<PlanStatus> {
    if let Some(p) = preset {
        if crate::plan_shape::preset(p).is_none() {
            return Err(Error::InvalidWork(format!("unknown shape {p}")));
        }
    }
    let book = find_scope(&open.universe, book_id)?;
    let mut work = stored_or_default(open, &book.id)?;
    let plan = require_plan(&mut work)?;
    plan.shape = preset.map(str::to_string);
    work::save(open, &book.id, work)?;
    status(open, &book.id)
}

/// Longest aim the writer can store on a step.
pub const AIM_MAX: usize = 300;

/// The check kinds a writer can pick (WM7). Anything else is refused on
/// write and skipped, with a note, when read from a file.
pub const TEST_KINDS: [&str; 6] = ["words", "sentences", "nonEmpty", "column", "names", "swain"];

/// Set or clear the writer's aim for a step, and the checks they picked
/// for it (docs/writing-methods.md WM7, WM10). The caller holds `write_mu`.
pub fn edit_step(
    open: &mut OpenUniverse,
    book_id: &str,
    step: &str,
    aim: Option<&str>,
    tests: Option<&[aa_ipc::PlanTest]>,
) -> Result<PlanStatus> {
    let book = find_scope(&open.universe, book_id)?;
    let aim = match aim {
        None => None,
        Some(text) => {
            let text = text.trim();
            if text.chars().count() > AIM_MAX {
                return Err(Error::InvalidWork(format!(
                    "an aim is at most {AIM_MAX} characters"
                )));
            }
            if text.chars().any(|c| c.is_control() && c != '\n') {
                return Err(Error::InvalidWork("an aim is plain text".into()));
            }
            Some((!text.is_empty()).then(|| text.to_string()))
        }
    };
    if let Some(tests) = tests {
        if tests.len() > 12 {
            return Err(Error::InvalidWork("at most 12 checks on a step".into()));
        }
        for t in tests {
            if !TEST_KINDS.contains(&t.kind.as_str()) {
                return Err(Error::InvalidWork(format!("unknown check {}", t.kind)));
            }
            if t.kind == "column"
                && !t.key.as_deref().is_some_and(|k| {
                    !k.is_empty() && k.len() <= 40 && !k.contains(char::is_whitespace)
                })
            {
                return Err(Error::InvalidWork("a column check names one column".into()));
            }
        }
    }
    let mut work = stored_or_default(open, &book.id)?;
    let plan = require_plan(&mut work)?;
    let entry = plan
        .steps
        .get_mut(step)
        .ok_or_else(|| Error::InvalidWork(format!("unknown plan step {step}")))?;
    if let Some(aim) = aim {
        entry.aim = aim;
    }
    if let Some(tests) = tests {
        entry.tests = tests.to_vec();
    }
    work::save(open, &book.id, work)?;
    status(open, &book.id)
}

/// Set the writer's step order. Unknown ids are dropped; steps left out
/// follow in the built-in order. The caller holds `write_mu`.
pub fn reorder_steps(
    open: &mut OpenUniverse,
    book_id: &str,
    order: &[String],
) -> Result<PlanStatus> {
    let book = find_scope(&open.universe, book_id)?;
    let mut work = stored_or_default(open, &book.id)?;
    let plan = require_plan(&mut work)?;
    let mut next = Vec::new();
    for id in order {
        if plan.steps.contains_key(id) && !next.contains(id) {
            next.push(id.clone());
        }
    }
    plan.order = next;
    work::save(open, &book.id, work)?;
    status(open, &book.id)
}

/// Ignore (or restore) one check for this work. The caller holds `write_mu`.
pub fn ignore_check(
    open: &mut OpenUniverse,
    book_id: &str,
    check: &str,
    ignore: bool,
) -> Result<PlanStatus> {
    let book = find_scope(&open.universe, book_id)?;
    if check.is_empty() || check.len() > 64 || check.chars().any(char::is_control) {
        return Err(Error::InvalidWork(format!("bad check id {check:?}")));
    }
    let mut work = stored_or_default(open, &book.id)?;
    let plan = require_plan(&mut work)?;
    plan.ignored_checks.retain(|c| c != check);
    if ignore {
        plan.ignored_checks.push(check.to_string());
        plan.ignored_checks.sort();
    }
    work::save(open, &book.id, work)?;
    status(open, &book.id)
}

/// Clear a Review mark: record the current upstream hashes without marking
/// the step done again. The caller holds `write_mu`.
pub fn still_fine(open: &mut OpenUniverse, book_id: &str, step: &str) -> Result<PlanStatus> {
    let book = find_scope(&open.universe, book_id)?;
    let mut work = stored_or_default(open, &book.id)?;
    let snapshot = work.clone();
    let ups: Vec<String> = require_plan(&mut work)?
        .steps
        .get(step)
        .ok_or_else(|| Error::InvalidWork(format!("unknown plan step {step}")))?
        .based_on
        .keys()
        .cloned()
        .collect();
    let mut based = BTreeMap::new();
    for up in ups {
        if let Some(h) = step_hash(open, &book, &snapshot, &up)? {
            based.insert(up, h);
        }
    }
    let plan = require_plan(&mut work)?;
    if let Some(entry) = plan.steps.get_mut(step) {
        entry.based_on = based;
    }
    work::save(open, &book.id, work)?;
    status(open, &book.id)
}

/// Drop the plan: clear the `plan` block and the plan roles. Every note,
/// Compendium field, and scene stays. Starting again picks the built-in
/// notes back up by name. The caller holds `write_mu`.
pub fn remove(open: &mut OpenUniverse, book_id: &str) -> Result<PlanStatus> {
    let book = find_scope(&open.universe, book_id)?;
    let mut work = stored_or_default(open, &book.id)?;
    require_plan(&mut work)?;
    work.plan = None;
    for node in work.nodes.values_mut() {
        if node.role == Some(NodeRole::Plan) {
            node.role = None;
        }
        node.plan_step = None;
    }
    work::save(open, &book.id, work)?;
    status(open, &book.id)
}

/// The plan with derived Review marks, in display order.
pub fn status(open: &OpenUniverse, book_id: &str) -> Result<PlanStatus> {
    let book = find_scope(&open.universe, book_id)?;
    let version = version_ref(open, &book);
    let work = work::load(open, &book.id)?;
    let Some(plan) = work.plan.clone() else {
        return Ok(PlanStatus {
            book_id: book.id,
            plan: None,
            steps: Vec::new(),
            done: 0,
            total: 0,
            sizing: None,
            targets: BTreeMap::new(),
            cast: Vec::new(),
            version_of: version,
            editable: editable(),
            pack: crate::plan_pack::info(crate::plan_pack::pack_of(&work)),
            shapes: crate::plan_shape::infos(),
            kept: Vec::new(),
        });
    };
    let pack = crate::plan_pack::pack(&plan.method);
    let plan_shape = plan.shape.clone();
    let mut hashes: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut steps = Vec::new();
    for id in display_order(&plan) {
        let stored = plan.steps.get(&id).cloned().unwrap_or_default();
        let def = pack.step(&id);
        let mut review_of = Vec::new();
        if stored.state == PlanStepState::Done {
            for (up, then) in &stored.based_on {
                let now = match hashes.get(up) {
                    Some(h) => h.clone(),
                    None => {
                        let h = step_hash(open, &book, &work, up)?;
                        hashes.insert(up.clone(), h.clone());
                        h
                    }
                };
                if now.as_deref() != Some(then.as_str()) {
                    review_of.push(up.clone());
                }
            }
        }
        let handle = note_handle(&work, &id);
        steps.push(PlanStepStatus {
            number: def.map(|d| d.number),
            label: stored
                .label
                .clone()
                .or_else(|| def.map(|d| d.label.to_string()))
                .unwrap_or_else(|| id.clone()),
            state: stored.state,
            custom: stored.custom,
            review: !review_of.is_empty(),
            review_of,
            note_rel: handle.as_deref().map(|h| note_rel(&book, h)),
            note_handle: handle,
            hours: def.and_then(|d| d.hours),
            optional: def.is_some_and(|d| d.optional),
            aim: stored.aim.clone(),
            tests: stored.tests.clone(),
            goal: def.map(|_| (pack.reference)(&id).0.to_string()),
            id,
        });
    }
    let cast_members = cast(open, &book, &plan);
    let done = steps
        .iter()
        .filter(|s| s.state == PlanStepState::Done)
        .count() as u32;
    let total = steps
        .iter()
        .filter(|s| s.state != PlanStepState::Off)
        .count() as u32;
    Ok(PlanStatus {
        book_id: book.id,
        plan: Some(plan),
        steps,
        done,
        total,
        sizing: Some(crate::plan_sizing::sizing_for(&work)),
        targets: crate::plan_sizing::effective_targets(&work),
        cast: cast_members,
        version_of: version,
        editable: editable(),
        pack: shaped(crate::plan_pack::info(pack), plan_shape.as_deref()),
        shapes: crate::plan_shape::infos(),
        kept: Vec::new(),
    })
}

fn version_ref(open: &OpenUniverse, book: &BookRef) -> Option<aa_ipc::PlanWorkRef> {
    let src = book.version_of()?;
    let source = find_book(&open.universe, src).ok()?;
    Some(aa_ipc::PlanWorkRef {
        book_id: source.id.clone(),
        title: source.title.clone(),
    })
}

/// The step 3 cast with how far each sheet is filled in for this work.
fn cast(open: &OpenUniverse, book: &BookRef, plan: &PlanMeta) -> Vec<aa_ipc::PlanCastMember> {
    let pack = crate::plan_pack::pack(&plan.method);
    let counted: Vec<&str> = pack.counted_fields().map(|f| f.key).collect();
    let ids = plan
        .steps
        .get("characters")
        .map(|s| s.compendium_ids.clone())
        .unwrap_or_default();
    ids.into_iter()
        .map(|id| match crate::compendium::read(open, &id) {
            Ok(read) => {
                let block = read
                    .entry
                    .fields
                    .as_ref()
                    .and_then(|f| f.get(pack.field_key))
                    .and_then(|s| s.get(work::split_scope(&book.id).0))
                    .cloned();
                let filled = counted
                    .iter()
                    .filter(|k| {
                        block
                            .as_ref()
                            .and_then(|b| b.get(**k))
                            .and_then(|v| v.as_str())
                            .is_some_and(|v| !v.trim().is_empty())
                    })
                    .count() as u32;
                // WM14: a sheet can be complete by its state alone, such as an
                // arc of "no false belief".
                let complete_by_state = pack.complete_if.is_some_and(|(key, values)| {
                    block
                        .as_ref()
                        .and_then(|b| b.get(key))
                        .and_then(|v| v.as_str())
                        .is_some_and(|v| values.iter().any(|x| x.eq_ignore_ascii_case(v.trim())))
                });
                let fill = if complete_by_state
                    || (!counted.is_empty() && filled as usize == counted.len())
                {
                    aa_ipc::PlanCastFill::Complete
                } else if filled > 0 {
                    aa_ipc::PlanCastFill::Partial
                } else {
                    aa_ipc::PlanCastFill::Empty
                };
                aa_ipc::PlanCastMember {
                    name: read.entry.name,
                    id,
                    missing: false,
                    fill,
                    filled,
                }
            }
            Err(_) => aa_ipc::PlanCastMember {
                name: id.clone(),
                id,
                missing: true,
                fill: aa_ipc::PlanCastFill::Empty,
                filled: 0,
            },
        })
        .collect()
}

/// Set the step 3 cast. Duplicates are dropped; entries are not checked so
/// a sheet created later can be listed first. The caller holds `write_mu`.
pub fn set_cast(open: &mut OpenUniverse, book_id: &str, ids: &[String]) -> Result<PlanStatus> {
    let book = find_scope(&open.universe, book_id)?;
    let mut work = stored_or_default(open, &book.id)?;
    let plan = require_plan(&mut work)?;
    let mut next: Vec<String> = Vec::new();
    for id in ids {
        let id = id.trim();
        if id.is_empty() || id.len() > 128 || id.chars().any(char::is_control) {
            return Err(Error::InvalidWork(format!("bad Compendium id {id:?}")));
        }
        if !next.iter().any(|n| n == id) {
            next.push(id.to_string());
        }
    }
    plan.steps
        .entry("characters".to_string())
        .or_default()
        .compendium_ids = next;
    work::save(open, &book.id, work)?;
    status(open, &book.id)
}

/// Write the scene list from rows (the grid's edits): the note keeps its
/// heading and helper lines; rows without an id get one. Returns the note.
/// The caller holds `write_mu`.
pub fn set_scene_rows(
    open: &mut OpenUniverse,
    book_id: &str,
    rows: &[aa_ipc::PlanSceneRow],
) -> Result<aa_ipc::NwdRead> {
    let book = find_scope(&open.universe, book_id)?;
    let work = work::load(open, &book.id)?;
    let handle = note_handle(&work, "scenes")
        .ok_or_else(|| Error::InvalidWork("this plan has no scene list".into()))?;
    let rel = note_rel(&book, &handle);
    let current = crate::nwd::read_nwd(open, &rel)?;
    let pre = crate::plan_text::scene_list_preamble(&current.text);
    let mut rows = rows.to_vec();
    let mut taken: Vec<String> = rows.iter().filter_map(|r| r.row_id.clone()).collect();
    for row in &mut rows {
        row.title = row.title.replace(['\n', '\r'], " ").trim().to_string();
        if row.title.is_empty() {
            row.title = "Untitled scene".into();
        }
        if row.row_id.is_none() {
            let base = crate::id::new_ulid()?.to_lowercase();
            let mut id = format!("r{}", base.chars().rev().take(8).collect::<String>());
            if taken.contains(&id) {
                id = format!("r{base}");
            }
            taken.push(id.clone());
            row.row_id = Some(id);
        }
    }
    let text = crate::plan_text::render_scene_list(&current.text, &pre, &rows);
    crate::nwd::write_nwd(open, &rel, &text, &current.hash, false)?;
    crate::nwd::read_nwd(open, &rel)
}

/// What changed upstream of a step under Review: each changed step's text
/// when this step was marked done (from git history, when it has it) and
/// now, plus this step's note. Data only.
pub fn what_changed(
    open: &OpenUniverse,
    book_id: &str,
    step: &str,
) -> Result<aa_ipc::PlanWhatChanged> {
    let book = find_scope(&open.universe, book_id)?;
    let st = status(open, &book.id)?;
    let work = work::load(open, &book.id)?;
    let row = st
        .steps
        .iter()
        .find(|s| s.id == step)
        .ok_or_else(|| Error::InvalidWork(format!("unknown plan step {step}")))?;
    let stored = work
        .plan
        .as_ref()
        .and_then(|p| p.steps.get(step))
        .cloned()
        .unwrap_or_default();
    let mut upstream = Vec::new();
    for up in &row.review_of {
        let label = st
            .steps
            .iter()
            .find(|s| s.id == *up)
            .map(|s| s.label.clone())
            .unwrap_or_else(|| up.clone());
        let now = note_text(open, &book, &work, up).unwrap_or_default();
        let before = match (note_handle(&work, up), stored.based_on.get(up)) {
            (Some(h), Some(then)) => {
                let rel = note_rel(&book, &h);
                git_sync::file_history(open.root(), &rel, 200)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|raw| nw_format::NwdDocument::parse(&raw, None).body)
                    .find(|body| content_hash(body) == *then)
            }
            _ => None,
        };
        upstream.push(aa_ipc::PlanUpstreamChange {
            step: up.clone(),
            label,
            before,
            now,
        });
    }
    Ok(aa_ipc::PlanWhatChanged {
        step: step.to_string(),
        label: row.label.clone(),
        upstream,
        downstream: note_text(open, &book, &work, step).unwrap_or_default(),
    })
}

/// The plans a work can have: its own, then (when it uses its group
/// level, as a serial's seasons or a written-as-one collection's stories)
/// one per group folder under the Novel root, in outline order.
pub fn scopes(open: &OpenUniverse, book_id: &str) -> Result<Vec<aa_ipc::PlanScope>> {
    let book = find_book(&open.universe, book_id)?.clone();
    let raw = work::load_raw(open, &book.id)?;
    let view = raw.clone().unwrap_or_else(work::default_novel);
    let mut out = vec![aa_ipc::PlanScope {
        scope: book.id.clone(),
        label: book.title.clone(),
        planned: view.plan.is_some(),
    }];
    if !groups_plannable(&view) {
        return Ok(out);
    }
    let planned = work::group_plans(open, &book.id)?;
    let root = open.jail.resolve(&book.path)?;
    let project = NwProject::open_outline(&root)?;
    let Some(novel) = project
        .tree
        .items
        .iter()
        .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Novel)
    else {
        return Ok(out);
    };
    let mut groups: Vec<_> = project
        .tree
        .items
        .iter()
        .filter(|i| {
            i.item_type == ItemType::Folder && i.parent.as_deref() == Some(novel.handle.as_str())
        })
        .collect();
    groups.sort_by_key(|i| i.order);
    for g in groups {
        out.push(aa_ipc::PlanScope {
            scope: format!("{}{}{}", book.id, work::SCOPE_SEP, g.handle),
            label: g.name.clone(),
            planned: planned.contains(&g.handle),
        });
    }
    Ok(out)
}

/// Whether `handle` is the Novel root or sits under it. A missing outline
/// fails closed: the item is treated as manuscript.
pub fn under_novel_root(project_dir: &std::path::Path, handle: &str) -> bool {
    let Ok(project) = NwProject::open_outline(project_dir) else {
        return true;
    };
    let Some(novel) = project
        .tree
        .items
        .iter()
        .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Novel)
    else {
        return true;
    };
    if handle == novel.handle {
        return true;
    }
    let mut cur = handle;
    for _ in 0..64 {
        let Some(item) = project.tree.items.iter().find(|item| item.handle == cur) else {
            return true;
        };
        match item.parent.as_deref() {
            Some(parent) if parent == novel.handle => return true,
            Some(parent) => cur = parent,
            None => return false,
        }
    }
    true
}

/// Whether `rel` (`books/<slug>/content/<handle>.nwd`) is a `plan`-role note.
/// An item under the Novel root is never a plan note, whatever `work.json` says.
pub fn is_plan_note(open: &OpenUniverse, rel: &str) -> bool {
    let Ok((slug, handle)) = crate::nwd::parse_book_nwd_rel(rel) else {
        return false;
    };
    let Ok(book) = find_book(&open.universe, &slug) else {
        return false;
    };
    // Every scope's notes: a season's plan notes are plan notes too.
    let Ok(Some(work)) = work::load_raw(open, &book.id) else {
        return false;
    };
    if !work
        .nodes
        .get(&handle)
        .is_some_and(|n| n.role == Some(NodeRole::Plan))
    {
        return false;
    }
    let Ok(root) = open.jail.resolve(&book.path) else {
        return false;
    };
    !under_novel_root(&root, &handle)
}

/// Compendium character names, aliases, and tags (for the step tests).
pub(crate) fn character_names(open: &OpenUniverse) -> Vec<String> {
    let mut out = Vec::new();
    for meta in crate::compendium::list(open).unwrap_or_default() {
        if meta.type_ != "character" {
            continue;
        }
        out.push(meta.name.clone());
        if let Ok(read) = crate::compendium::read(open, &meta.id) {
            out.extend(read.entry.aliases);
            out.extend(read.entry.tags);
        }
    }
    out.retain(|n| !n.trim().is_empty());
    out
}

fn note_text(open: &OpenUniverse, book: &BookRef, work: &WorkMeta, step: &str) -> Option<String> {
    let handle = note_handle(work, step)?;
    crate::nwd::read_nwd(open, &note_rel(book, &handle))
        .ok()
        .map(|d| d.text)
}

/// The local step tests for one step (the same tests the Plan view shows).
pub fn tests(open: &OpenUniverse, book_id: &str, step: &str) -> Result<Vec<aa_ipc::PlanCheck>> {
    let book = find_scope(&open.universe, book_id)?;
    let st = status(open, &book.id)?;
    let work = work::load(open, &book.id)?;
    let plan = work
        .plan
        .clone()
        .ok_or_else(|| Error::InvalidWork("this work has no plan".into()))?;
    let row = st
        .steps
        .iter()
        .find(|s| s.id == step)
        .ok_or_else(|| Error::InvalidWork(format!("unknown plan step {step}")))?;
    let mut texts = BTreeMap::new();
    for s in &st.steps {
        if let Some(t) = note_text(open, &book, &work, &s.id) {
            texts.insert(s.id.clone(), t);
        }
    }
    let labels: BTreeMap<String, String> = st
        .steps
        .iter()
        .map(|s| (s.id.clone(), s.label.clone()))
        .collect();
    let names = character_names(open);
    let text = texts.get(step).cloned().unwrap_or_default();
    let pack = crate::plan_pack::pack(&plan.method);
    let mut out = (pack.checks)(
        step,
        &text,
        &crate::plan_text::CheckContext {
            targets: &st.targets,
            names: &names,
            step_texts: &texts,
            review_of: &row.review_of,
            labels: &labels,
            ignored: &plan.ignored_checks,
        },
    );
    // A shape preset marks turns on any method's scene list (SH1).
    if let (Some(shape), "scenes") = (plan.shape.as_deref(), step) {
        let rows = crate::plan_text::scene_rows(&text);
        out.extend(crate::plan_shape::turn_checks(
            shape,
            &rows,
            &plan.ignored_checks,
        ));
    }
    if !row.tests.is_empty() {
        let rows = texts
            .get("scenes")
            .map(|t| crate::plan_text::scene_rows(t))
            .unwrap_or_default();
        out.extend(crate::plan_text::picked_checks(
            &row.tests,
            &text,
            &rows,
            &names,
            &plan.ignored_checks,
        ));
    }
    Ok(out)
}

/// The scene-list note's rows. Empty when the work has no scene list.
pub fn scene_list(open: &OpenUniverse, book_id: &str) -> Result<Vec<aa_ipc::PlanSceneRow>> {
    let book = find_scope(&open.universe, book_id)?;
    let work = work::load(open, &book.id)?;
    Ok(note_text(open, &book, &work, "scenes")
        .map(|t| crate::plan_text::scene_rows(&t))
        .unwrap_or_default())
}

/// The method's reference for a step, phrased as suggestions, with the
/// writer's choices for this work.
pub fn method(open: &OpenUniverse, book_id: &str, step: &str) -> Result<aa_ipc::PlanMethodRef> {
    let book = find_scope(&open.universe, book_id)?;
    let work = work::load(open, &book.id)?;
    let targets = crate::plan_sizing::effective_targets(&work);
    let prefix = format!("{step}.");
    let plan = work.plan.as_ref();
    let label = plan
        .and_then(|p| p.steps.get(step))
        .and_then(|s| s.label.clone())
        .or_else(|| {
            crate::plan_pack::pack_of(&work)
                .step(step)
                .map(|d| d.label.to_string())
        })
        .unwrap_or_else(|| step.to_string());
    let (goal, suggests, questions) = (crate::plan_pack::pack_of(&work).reference)(step);
    let mut suggests: Vec<String> = suggests.iter().map(|s| s.to_string()).collect();
    if let Some(p) = plan
        .and_then(|p| p.shape.as_deref())
        .and_then(crate::plan_shape::preset)
        .filter(|_| step == "scenes")
    {
        suggests.push(format!(
            "The {} shape suggests these turns: {}. {}",
            p.label,
            p.turns.join(", "),
            p.help
        ));
    }
    Ok(aa_ipc::PlanMethodRef {
        step: step.to_string(),
        label,
        goal: goal.to_string(),
        suggests,
        questions: questions.iter().map(|s| s.to_string()).collect(),
        targets: targets
            .into_iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .collect(),
        ignored_checks: plan.map(|p| p.ignored_checks.clone()).unwrap_or_default(),
        sizing_note: "Sizing by form and length is an AuthorAssist adaptation; the method was written for novels. Every target is a suggestion.".into(),
        aim: plan
            .and_then(|p| p.steps.get(step))
            .and_then(|s| s.aim.clone()),
        method: crate::plan_pack::pack_of(&work).label.to_string(),
    })
}

/// The writer's order first, then remaining built-in steps, then remaining
/// custom steps.
pub fn display_order(plan: &PlanMeta) -> Vec<String> {
    let mut out: Vec<String> = plan
        .order
        .iter()
        .filter(|id| plan.steps.contains_key(*id))
        .cloned()
        .collect();
    for def in crate::plan_pack::pack(&plan.method).steps {
        if plan.steps.contains_key(def.id) && !out.iter().any(|o| o == def.id) {
            out.push(def.id.to_string());
        }
    }
    for id in plan.steps.keys() {
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

/// Upstream steps that exist and are not off. An off upstream is replaced
/// by its own upstream. A custom step depends on the step before it.
pub fn upstream(work: &WorkMeta, step: &str) -> Vec<String> {
    let Some(plan) = work.plan.as_ref() else {
        return Vec::new();
    };
    let live = |id: &str| {
        plan.steps
            .get(id)
            .is_some_and(|s| s.state != PlanStepState::Off)
    };
    let pack = crate::plan_pack::pack(&plan.method);
    let mut out = Vec::new();
    let mut queue: Vec<String> = match pack.step(step) {
        Some(def) => def.upstream.iter().map(|s| s.to_string()).collect(),
        None => {
            let order = display_order(plan);
            let pos = order.iter().position(|s| s == step).unwrap_or(0);
            order
                .iter()
                .take(pos)
                .rev()
                .find(|s| live(s))
                .cloned()
                .into_iter()
                .collect()
        }
    };
    let mut seen = std::collections::HashSet::new();
    while let Some(id) = queue.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        if live(&id) {
            if !out.contains(&id) {
                out.push(id);
            }
        } else if let Some(def) = pack.step(&id) {
            queue.extend(def.upstream.iter().map(|s| s.to_string()));
        }
    }
    out.sort();
    out
}

/// The content hash of a step: its plan note's body, or for a character
/// step its cast's Snowflake fields for this work plus their sheets.
/// `None` when the step has no content to hash.
pub fn step_hash(
    open: &OpenUniverse,
    book: &BookRef,
    work: &WorkMeta,
    step: &str,
) -> Result<Option<String>> {
    if let Some(handle) = note_handle(work, step) {
        let rel = note_rel(book, &handle);
        return match crate::nwd::read_nwd(open, &rel) {
            Ok(doc) => Ok(Some(doc.hash)),
            Err(_) => Ok(None),
        };
    }
    if crate::plan_pack::pack_of(work)
        .step(step)
        .is_some_and(|d| d.characters)
    {
        let ids = work
            .plan
            .as_ref()
            .and_then(|p| p.steps.get("characters"))
            .map(|s| s.compendium_ids.clone())
            .unwrap_or_default();
        let mut text = String::new();
        for id in ids {
            text.push_str(&id);
            text.push('\n');
            if let Ok(read) = crate::compendium::read(open, &id) {
                let fields = read
                    .entry
                    .fields
                    .as_ref()
                    .and_then(|f| f.get(crate::plan_pack::pack_of(work).field_key))
                    .and_then(|s| s.get(work::split_scope(&book.id).0))
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                text.push_str(&fields);
                text.push('\n');
                text.push_str(&read.nwd);
                text.push('\n');
            }
        }
        return Ok(Some(content_hash(&text)));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::open::{close, create};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-plan-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn universe_with_book() -> (OpenUniverse, String, PathBuf) {
        let dir = tmp();
        let mut open = create(&dir, "Plan test").unwrap();
        let book = create_book(&mut open, "The Tide Breaks", "the-tide-breaks").unwrap();
        (open, book.id, dir)
    }

    fn novel_tree(open: &OpenUniverse, book_id: &str) -> Vec<(String, String)> {
        crate::items::tree(open, book_id)
            .unwrap()
            .into_iter()
            .filter(|i| i.class == "NOVEL")
            .map(|i| (i.handle, i.name))
            .collect()
    }

    fn write_note(open: &mut OpenUniverse, rel: &str, text: &str) {
        let hash = crate::nwd::read_nwd(open, rel).unwrap().hash;
        crate::nwd::write_nwd(open, rel, text, &hash, false).unwrap();
    }

    #[test]
    fn start_seeds_plan_notes_and_leaves_the_novel_alone() {
        let (mut open, book, dir) = universe_with_book();
        let before = novel_tree(&open, &book);
        let (status, created) = start(
            &mut open,
            &PlanStart {
                book_id: book.clone(),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        assert_eq!(novel_tree(&open, &book), before);
        // sentence, paragraph, page, four-pages, scenes (narratives is optional)
        assert_eq!(created.len(), 5);
        let sentence = status.steps.iter().find(|s| s.id == "sentence").unwrap();
        let rel = sentence.note_rel.clone().unwrap();
        let text = crate::nwd::read_nwd(&open, &rel).unwrap().text;
        assert!(text.starts_with("# One sentence\n\n%Synopsis:"), "{text}");
        let narratives = status.steps.iter().find(|s| s.id == "narratives").unwrap();
        assert_eq!(narratives.state, PlanStepState::Off);
        assert_eq!(status.total, 9);
        let tree = crate::items::tree(&open, &book).unwrap();
        let folder = tree.iter().find(|i| i.name == PLAN_FOLDER).unwrap();
        assert_eq!(folder.class, "PLOT");
        let path = find_book(&open.universe, &book).unwrap().path.clone();
        assert!(NwProject::open(open.jail.resolve(path).unwrap()).is_ok());
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn review_follows_upstream_changes_and_never_gates() {
        let (mut open, book, dir) = universe_with_book();
        let (started, _) = start(
            &mut open,
            &PlanStart {
                book_id: book.clone(),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        let rel = |id: &str| {
            started
                .steps
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .note_rel
                .clone()
                .unwrap()
        };
        // Step 2 can be marked done before step 1 (SD10).
        let s = set_step(&mut open, &book, "paragraph", PlanStepState::Done).unwrap();
        assert!(!s.steps.iter().find(|s| s.id == "paragraph").unwrap().review);
        write_note(
            &mut open,
            &rel("sentence"),
            "# One sentence\n\nA navigator hears drowned ships.\n",
        );
        let s = status(&open, &book).unwrap();
        let paragraph = s.steps.iter().find(|s| s.id == "paragraph").unwrap();
        assert!(paragraph.review);
        assert_eq!(paragraph.review_of, vec!["sentence".to_string()]);
        let s = set_step(&mut open, &book, "paragraph", PlanStepState::Done).unwrap();
        assert!(!s.steps.iter().find(|s| s.id == "paragraph").unwrap().review);
        assert_eq!(s.done, 1);
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn upstream_skips_off_steps() {
        let (mut open, book, dir) = universe_with_book();
        start(
            &mut open,
            &PlanStart {
                book_id: book.clone(),
                steps: Some(vec![
                    "sentence".into(),
                    "paragraph".into(),
                    "characters".into(),
                    "scenes".into(),
                ]),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        let work = work::load(&open, &book).unwrap();
        // four-pages, page, and character-synopses are off, so scenes rests
        // on paragraph and characters.
        assert_eq!(
            upstream(&work, "scenes"),
            vec!["characters".to_string(), "paragraph".to_string()]
        );
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_short_story_is_sized_down_and_overrides_win() {
        let dir = tmp();
        let mut open = create(&dir, "Plan test").unwrap();
        let book = crate::book::create_work(
            &mut open,
            "The Wreck-Singer's Daughter",
            "wreck-singer",
            aa_ipc::WorkPreset::ShortStory,
        )
        .unwrap();
        let (status, created) = start(
            &mut open,
            &PlanStart {
                book_id: book.id.clone(),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        // sentence, paragraph, scenes
        assert_eq!(created.len(), 3);
        let state = |s: &PlanStatus, id: &str| s.steps.iter().find(|x| x.id == id).unwrap().state;
        assert_eq!(state(&status, "page"), PlanStepState::Off);
        assert_eq!(status.targets["scenes.rows.max"], 8);
        assert_eq!(status.targets["paragraph.disasters.max"], 2);
        let p = preview(&open, &book.id, None).unwrap();
        assert!(p.started);
        assert!(!p.compiled);
        let on: Vec<&str> = p
            .steps
            .iter()
            .filter(|s| s.on)
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(
            on,
            vec!["sentence", "paragraph", "characters", "scenes", "draft"]
        );
        let mut over = BTreeMap::new();
        over.insert("scenes.rows.max".to_string(), Some(12));
        let s = set_targets(&mut open, &book.id, &over).unwrap();
        assert_eq!(s.targets["scenes.rows.max"], 12);
        over.insert("scenes.rows.max".to_string(), None);
        let s = set_targets(&mut open, &book.id, &over).unwrap();
        assert_eq!(s.targets["scenes.rows.max"], 8);
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn writer_controls_keep_every_note() {
        let (mut open, book, dir) = universe_with_book();
        start(
            &mut open,
            &PlanStart {
                book_id: book.clone(),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        let (s, rel) = add_step(&mut open, &book, "Theme", false).unwrap();
        assert!(crate::nwd::read_nwd(&open, &rel)
            .unwrap()
            .text
            .starts_with("# Theme"));
        let theme = s.steps.iter().find(|x| x.id == "x-theme").unwrap();
        assert!(theme.custom);
        assert_eq!(theme.label, "Theme");
        let (s, _) = add_step(&mut open, &book, "Theme", false).unwrap();
        assert!(s.steps.iter().any(|x| x.id == "x-theme-2"));

        let s = reorder_steps(
            &mut open,
            &book,
            &["x-theme".into(), "sentence".into(), "nope".into()],
        )
        .unwrap();
        assert_eq!(s.steps[0].id, "x-theme");
        assert_eq!(s.steps[1].id, "sentence");
        let s = rename_step(&mut open, &book, "sentence", Some("Logline")).unwrap();
        assert_eq!(s.steps[1].label, "Logline");
        let s = rename_step(&mut open, &book, "sentence", None).unwrap();
        assert_eq!(s.steps[1].label, "One sentence");
        assert!(rename_step(&mut open, &book, "x-theme", None).is_err());

        let s = ignore_check(&mut open, &book, "sentence.no-names", true).unwrap();
        assert_eq!(
            s.plan.as_ref().unwrap().ignored_checks,
            vec!["sentence.no-names".to_string()]
        );
        let s = ignore_check(&mut open, &book, "sentence.no-names", false).unwrap();
        assert!(s.plan.as_ref().unwrap().ignored_checks.is_empty());

        // Still fine clears Review without marking the step done again.
        set_step(&mut open, &book, "paragraph", PlanStepState::Done).unwrap();
        let sentence_rel = s
            .steps
            .iter()
            .find(|x| x.id == "sentence")
            .unwrap()
            .note_rel
            .clone()
            .unwrap();
        write_note(&mut open, &sentence_rel, "# One sentence\n\nChanged.\n");
        let review = |s: &PlanStatus| s.steps.iter().find(|x| x.id == "paragraph").unwrap().review;
        assert!(review(&status(&open, &book).unwrap()));
        let done_at = work::load(&open, &book).unwrap().plan.unwrap().steps["paragraph"]
            .done_at
            .clone();
        let s = still_fine(&mut open, &book, "paragraph").unwrap();
        assert!(!review(&s));
        assert_eq!(
            work::load(&open, &book).unwrap().plan.unwrap().steps["paragraph"].done_at,
            done_at
        );

        // Remove keeps every note; starting again picks the built-in notes back up.
        let notes_before: Vec<String> = crate::items::tree(&open, &book)
            .unwrap()
            .into_iter()
            .filter(|i| i.class == "PLOT" && i.item_type == "FILE")
            .map(|i| i.handle)
            .collect();
        let s = remove(&mut open, &book).unwrap();
        assert!(s.plan.is_none());
        let notes_after: Vec<String> = crate::items::tree(&open, &book)
            .unwrap()
            .into_iter()
            .filter(|i| i.class == "PLOT" && i.item_type == "FILE")
            .map(|i| i.handle)
            .collect();
        assert_eq!(notes_before, notes_after);
        assert_eq!(
            crate::nwd::read_nwd(&open, &sentence_rel).unwrap().text,
            "# One sentence\n\nChanged.\n"
        );
        let (s, created) = start(
            &mut open,
            &PlanStart {
                book_id: book.clone(),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        assert!(created.is_empty());
        assert_eq!(
            s.steps
                .iter()
                .find(|x| x.id == "sentence")
                .unwrap()
                .note_rel
                .as_deref(),
            Some(sentence_rel.as_str())
        );
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_cast_reports_how_far_each_sheet_is_filled_for_this_work() {
        let (mut open, book, dir) = universe_with_book();
        start(
            &mut open,
            &PlanStart {
                book_id: book.clone(),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        let mara = crate::compendium::create(&mut open, "character", "Mara Sen").unwrap();
        let voss = crate::compendium::create(&mut open, "character", "Admiral Voss").unwrap();
        let mut entry = mara.entry.clone();
        let mut fields = entry.fields.clone().unwrap_or_default();
        fields.insert(
            "snowflake".into(),
            serde_json::json!({
                book.clone(): {
                    "storySentence": "A navigator hears wrecks.",
                    "motivation": "To be free",
                    "goal": "Pay the debt",
                    "conflict": "The guild"
                },
                "another-book": { "goal": "unrelated" }
            }),
        );
        entry.fields = Some(fields);
        crate::compendium::write_fields(&mut open, entry, &mara.entry_hash).unwrap();
        let mut ventry = voss.entry.clone();
        let mut vf = ventry.fields.clone().unwrap_or_default();
        vf.insert(
            "snowflake".into(),
            serde_json::json!({ book.clone(): { "goal": "The chart" } }),
        );
        ventry.fields = Some(vf);
        crate::compendium::write_fields(&mut open, ventry, &voss.entry_hash).unwrap();

        let s = set_cast(
            &mut open,
            &book,
            &[
                mara.entry.id.clone(),
                voss.entry.id.clone(),
                mara.entry.id.clone(),
                "ghost".into(),
            ],
        )
        .unwrap();
        let fills: Vec<(String, aa_ipc::PlanCastFill, bool)> = s
            .cast
            .iter()
            .map(|c| (c.name.clone(), c.fill, c.missing))
            .collect();
        assert_eq!(
            fills,
            vec![
                ("Mara Sen".into(), aa_ipc::PlanCastFill::Complete, false),
                ("Admiral Voss".into(), aa_ipc::PlanCastFill::Partial, false),
                ("ghost".into(), aa_ipc::PlanCastFill::Empty, true),
            ]
        );
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_changed_reads_the_earlier_text_from_git_history() {
        let (mut open, book, dir) = universe_with_book();
        let (started, _) = start(
            &mut open,
            &PlanStart {
                book_id: book.clone(),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        let sentence = started
            .steps
            .iter()
            .find(|s| s.id == "sentence")
            .unwrap()
            .note_rel
            .clone()
            .unwrap();
        write_note(
            &mut open,
            &sentence,
            "# One sentence\n\nThe first version.\n",
        );
        set_step(&mut open, &book, "paragraph", PlanStepState::Done).unwrap();
        git_sync::init(open.root()).unwrap();
        git_sync::set_identity(open.root(), "Test", "test@example.invalid").unwrap();
        git_sync::snapshot(open.root(), "2026-12-03T00:00:00Z").unwrap();
        write_note(
            &mut open,
            &sentence,
            "# One sentence\n\nThe second version.\n",
        );

        let changed = what_changed(&open, &book, "paragraph").unwrap();
        let up = &changed.upstream[0];
        assert_eq!(up.step, "sentence");
        assert!(
            up.before.as_deref().unwrap().contains("The first version."),
            "{up:?}"
        );
        assert!(up.now.contains("The second version."));
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_second_start_is_refused_and_a_book_without_a_plan_reads_empty() {
        let (mut open, book, dir) = universe_with_book();
        let s = status(&open, &book).unwrap();
        assert!(s.plan.is_none());
        assert!(work::load_stored(&open, &book).unwrap().is_none());
        let spec = PlanStart {
            book_id: book.clone(),
            ..PlanStart::default()
        };
        start(&mut open, &spec, false).unwrap();
        assert!(start(&mut open, &spec, false).is_err());
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
