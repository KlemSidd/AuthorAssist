//! Planning method packs (docs/writing-methods.md WM6–WM9, WM11).
//!
//! One plan, many methods. A pack is compiled data the plan code asks
//! instead of naming a method: its steps, how it sizes by form, its named
//! checks, its scene-list columns, and the character fields it keeps on a
//! Compendium sheet. Coach skills and Plan Check text live with the agent
//! (`aa-agent`), keyed by the same id. Nothing here loads from the replica.

use std::collections::BTreeMap;

use aa_ipc::{PlanCheck, PlanSizing, WorkForm, WorkMeta};

use crate::plan_text::CheckContext;

pub use crate::plan::StepDef;

/// A `%Plan.<key>:` column the pack's scene list uses (WM8). Empty
/// `choices` is free text.
#[derive(Debug, Clone, Copy)]
pub struct ColumnDef {
    pub key: &'static str,
    pub label: &'static str,
    pub choices: &'static [&'static str],
}

/// A character field the pack keeps under `fields.<field_key>.<bookId>`
/// (WM9). `counts` fields decide whether a sheet is complete.
#[derive(Debug, Clone, Copy)]
pub struct FieldDef {
    pub key: &'static str,
    pub label: &'static str,
    pub long: bool,
    pub hint: &'static str,
    pub counts: bool,
    /// A choice list; empty is free text.
    pub choices: &'static [&'static str],
}

/// Goal, the method's suggestions, and useful questions for a step.
pub type Reference = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

/// A compiled planning method.
pub struct PlanPack {
    /// Stored as `plan.method`.
    pub id: &'static str,
    /// Bumped when the shipped steps, checks, default targets, or columns
    /// change (WM11). A skill-text edit alone does not bump it.
    pub version: u32,
    pub label: &'static str,
    pub steps: &'static [StepDef],
    pub default_steps: fn(WorkForm) -> Vec<&'static str>,
    pub sized_targets: fn(&PlanSizing) -> BTreeMap<String, u64>,
    /// Named checks for one step's note. Warnings only.
    pub checks: fn(&str, &str, &CheckContext) -> Vec<PlanCheck>,
    pub reference: fn(&str) -> Reference,
    pub columns: &'static [ColumnDef],
    /// Compendium `fields` key for this pack's character fields.
    pub field_key: &'static str,
    pub fields: &'static [FieldDef],
    /// A field whose value alone makes a sheet complete, such as an arc of
    /// "no false belief" (WM14).
    pub complete_if: Option<(&'static str, &'static [&'static str])>,
}

impl PlanPack {
    pub fn step(&self, id: &str) -> Option<&'static StepDef> {
        self.steps.iter().find(|s| s.id == id)
    }

    /// The fields that decide whether a sheet is complete.
    pub fn counted_fields(&self) -> impl Iterator<Item = &'static FieldDef> {
        self.fields.iter().filter(|f| f.counts)
    }
}

/// Snowflake (docs/snowflake-design.md): pack #1.
pub static SNOWFLAKE: PlanPack = PlanPack {
    id: aa_ipc::PLAN_METHOD_SNOWFLAKE,
    version: 1,
    label: "Snowflake",
    steps: crate::plan::STEPS,
    default_steps: crate::plan_sizing::default_steps,
    sized_targets: crate::plan_sizing::sized_targets,
    checks: crate::plan_text::step_checks,
    reference: crate::plan_method::reference,
    columns: &[],
    complete_if: None,
    field_key: "snowflake",
    fields: &[
        FieldDef {
            key: "role",
            label: "Role",
            long: false,
            hint: "hero, villain, mentor…",
            counts: false,
            choices: &[],
        },
        FieldDef {
            key: "storySentence",
            label: "Storyline in one sentence",
            long: true,
            hint: "",
            counts: true,
            choices: &[],
        },
        FieldDef {
            key: "motivation",
            label: "Motivation (abstract)",
            long: false,
            hint: "What they want in the large",
            counts: true,
            choices: &[],
        },
        FieldDef {
            key: "goal",
            label: "Goal (concrete)",
            long: false,
            hint: "What they want this time",
            counts: true,
            choices: &[],
        },
        FieldDef {
            key: "conflict",
            label: "Conflict",
            long: false,
            hint: "What stops them",
            counts: true,
            choices: &[],
        },
        FieldDef {
            key: "epiphany",
            label: "Epiphany",
            long: true,
            hint: "What they learn. Leave empty if they don't change.",
            counts: false,
            choices: &[],
        },
    ],
};

/// Revision map (docs/writing-methods.md § Sketch: revision map).
pub static REVISION: PlanPack = PlanPack {
    id: "revision",
    version: 1,
    label: "Revision",
    steps: crate::plan_revision::STEPS,
    default_steps: crate::plan_revision::default_steps,
    sized_targets: crate::plan_revision::sized_targets,
    checks: crate::plan_revision::checks,
    reference: crate::plan_revision::reference,
    columns: &[
        ColumnDef {
            key: "mark",
            label: "Mark",
            choices: &["keep", "cut", "move", "unsure"],
        },
        ColumnDef {
            key: "changes",
            label: "What changes",
            choices: &[],
        },
    ],
    field_key: "revision",
    fields: &[],
    complete_if: None,
};

/// Misbelief (docs/writing-methods.md § Sketch: misbelief).
pub static MISBELIEF: PlanPack = PlanPack {
    id: "misbelief",
    version: 1,
    label: "Misbelief",
    steps: crate::plan_misbelief::STEPS,
    default_steps: crate::plan_misbelief::default_steps,
    sized_targets: crate::plan_misbelief::sized_targets,
    checks: crate::plan_misbelief::checks,
    reference: crate::plan_misbelief::reference,
    columns: &[ColumnDef {
        key: "pressure",
        label: "What it does to the belief",
        choices: &[],
    }],
    field_key: "misbelief",
    fields: &[
        FieldDef {
            key: "belief",
            label: "The false belief",
            long: true,
            hint: "What they believe that the story will press. Leave empty if this is not a belief story.",
            counts: true,
            choices: &[],
        },
        FieldDef {
            key: "origin",
            label: "Where it came from",
            long: true,
            hint: "The moment it took hold",
            counts: false,
            choices: &[],
        },
        FieldDef {
            key: "want",
            label: "What they want",
            long: false,
            hint: "Concrete and outside them",
            counts: true,
            choices: &[],
        },
        FieldDef {
            key: "cost",
            label: "What the belief costs them",
            long: false,
            hint: "",
            counts: true,
            choices: &[],
        },
        FieldDef {
            key: "changeMind",
            label: "What would change their mind",
            long: false,
            hint: "",
            counts: false,
            choices: &[],
        },
        FieldDef {
            key: "arc",
            label: "Arc",
            long: false,
            hint: "",
            counts: false,
            choices: &[
                "changes",
                "hardens",
                "already knows the truth",
                "no false belief",
            ],
        },
    ],
    complete_if: Some(("arc", &["already knows the truth", "no false belief"])),
};

/// Discovery (docs/writing-methods.md § Sketch: discovery).
pub static DISCOVERY: PlanPack = PlanPack {
    id: "discovery",
    version: 1,
    label: "Discovery",
    steps: crate::plan_discovery::STEPS,
    default_steps: crate::plan_discovery::default_steps,
    sized_targets: crate::plan_discovery::sized_targets,
    checks: crate::plan_discovery::checks,
    reference: crate::plan_discovery::reference,
    columns: &[],
    field_key: "discovery",
    fields: &[],
    complete_if: None,
};

/// Shape (docs/writing-methods.md § Sketch: shape). Its turn column comes
/// from the plan's preset, so the pack declares none of its own.
pub static SHAPE: PlanPack = PlanPack {
    id: "shape",
    version: 1,
    label: "Shape",
    steps: crate::plan_shape::STEPS,
    default_steps: crate::plan_shape::default_steps,
    sized_targets: crate::plan_shape::sized_targets,
    checks: crate::plan_shape::checks,
    reference: crate::plan_shape::reference,
    columns: &[],
    field_key: "shape",
    fields: &[],
    complete_if: None,
};

fn no_steps(_: WorkForm) -> Vec<&'static str> {
    Vec::new()
}

fn no_targets(_: &PlanSizing) -> BTreeMap<String, u64> {
    BTreeMap::new()
}

fn custom_reference(_: &str) -> Reference {
    (
        "A step the writer named. Its aim is the writer's own.",
        &[],
        &["What do you want from this step?"],
    )
}

/// A ladder with no shipped pack under it (`plan.method` `custom`, or a
/// method this build does not know). Every step is the writer's.
pub static CUSTOM: PlanPack = PlanPack {
    id: "custom",
    version: 1,
    label: "Your own method",
    steps: &[],
    default_steps: no_steps,
    sized_targets: no_targets,
    checks: crate::plan_text::generic_checks,
    reference: custom_reference,
    columns: &[],
    field_key: "plan",
    fields: &[],
    complete_if: None,
};

/// Every pack this build ships, in the Start dialog's order.
pub static PACKS: &[&PlanPack] = &[&SNOWFLAKE, &REVISION, &MISBELIEF, &DISCOVERY, &SHAPE];

/// The pack for a method id. An unknown id is a custom ladder; its data
/// round-trips untouched.
pub fn pack(id: &str) -> &'static PlanPack {
    PACKS
        .iter()
        .copied()
        .find(|p| p.id == id)
        .unwrap_or(&CUSTOM)
}

/// The pack a work's plan uses; Snowflake when the work has no plan yet.
pub fn pack_of(work: &WorkMeta) -> &'static PlanPack {
    match work.plan.as_ref() {
        Some(plan) => pack(&plan.method),
        None => &SNOWFLAKE,
    }
}

/// What the UI and outside clients see of a pack.
pub fn info(p: &PlanPack) -> aa_ipc::PlanPackInfo {
    aa_ipc::PlanPackInfo {
        id: p.id.to_string(),
        version: p.version,
        label: p.label.to_string(),
        columns: p
            .columns
            .iter()
            .map(|c| aa_ipc::PlanColumnInfo {
                key: c.key.to_string(),
                label: c.label.to_string(),
                choices: c.choices.iter().map(|s| s.to_string()).collect(),
            })
            .collect(),
        field_key: p.field_key.to_string(),
        fields: p
            .fields
            .iter()
            .map(|f| aa_ipc::PlanFieldInfo {
                key: f.key.to_string(),
                label: f.label.to_string(),
                long: f.long,
                hint: f.hint.to_string(),
                counts: f.counts,
                choices: f.choices.iter().map(|c| c.to_string()).collect(),
            })
            .collect(),
    }
}

/// The ladder of a work's plan as the writer's saved version of its pack
/// (Save as my default). Copies names, which steps are on, order, steps
/// they added, targets, ignored checks, aims, and checks. Never note text,
/// scene rows, or a step's progress.
pub fn overlay_of(plan: &aa_ipc::PlanMeta) -> aa_ipc::PackOverlay {
    let p = pack(&plan.method);
    let defaults: Vec<&str> = plan
        .sizing
        .as_ref()
        .map(|s| (p.default_steps)(s.form))
        .unwrap_or_default();
    let mut out = aa_ipc::PackOverlay::default();
    let key_of = |id: &str| -> String {
        match plan.steps.get(id) {
            Some(st) if st.custom => format!("+{}", st.label.clone().unwrap_or_default()),
            _ => id.to_string(),
        }
    };
    for (id, st) in &plan.steps {
        if st.custom {
            out.added.push(aa_ipc::PackAddedStep {
                label: st.label.clone().unwrap_or_else(|| id.clone()),
                aim: st.aim.clone(),
                tests: st.tests.clone(),
            });
            continue;
        }
        if p.step(id).is_none() {
            continue;
        }
        if let Some(label) = &st.label {
            out.labels.insert(id.clone(), label.clone());
        }
        let is_on = st.state != aa_ipc::PlanStepState::Off;
        let default_on = defaults.contains(&id.as_str());
        if is_on && !default_on {
            out.on.push(id.clone());
        } else if !is_on && default_on {
            out.off.push(id.clone());
        }
        if let Some(aim) = &st.aim {
            out.aims.insert(id.clone(), aim.clone());
        }
        if !st.tests.is_empty() {
            out.tests.insert(id.clone(), st.tests.clone());
        }
    }
    out.order = plan.order.iter().map(|id| key_of(id)).collect();
    out.targets = plan.targets.clone();
    out.ignored_checks = plan.ignored_checks.clone();
    out
}

/// Carry the writer's version onto a newer shipped pack (docs/writing-
/// methods.md § Migration). Their values stay; a step the new pack drops
/// stays as a step they own when they had made it theirs (renamed, given
/// an aim or checks) and is dropped otherwise; a step the new pack adds is
/// not inserted, only reported. Returns false, changing nothing, when the
/// version is not behind.
pub fn migrate(user: &mut aa_ipc::PackUserVersion) -> bool {
    let p = pack(&user.based_on);
    if user.based_on_version >= p.version {
        return false;
    }
    let mut notices = Vec::new();
    let o = &mut user.overlay;
    let mentioned: std::collections::BTreeSet<String> = o
        .labels
        .keys()
        .chain(o.on.iter())
        .chain(o.off.iter())
        .chain(o.aims.keys())
        .chain(o.tests.keys())
        .cloned()
        .collect();
    for id in &mentioned {
        if p.step(id).is_some() {
            continue;
        }
        let owned =
            o.labels.contains_key(id) || o.aims.contains_key(id) || o.tests.contains_key(id);
        if owned {
            let label = o.labels.remove(id).unwrap_or_else(|| id.clone());
            o.added.push(aa_ipc::PackAddedStep {
                label: label.clone(),
                aim: o.aims.remove(id),
                tests: o.tests.remove(id).unwrap_or_default(),
            });
            for k in o.order.iter_mut() {
                if k == id {
                    *k = format!("+{label}");
                }
            }
            notices.push(format!(
                "The shipped method no longer has \"{label}\"; it stays in your version as a step of your own."
            ));
        } else {
            o.aims.remove(id);
            o.tests.remove(id);
        }
        o.on.retain(|s| s != id);
        o.off.retain(|s| s != id);
        o.order.retain(|s| s != id);
    }
    for def in p.steps {
        let known = mentioned.contains(def.id) || o.order.iter().any(|k| k == def.id);
        if !known && !o.order.is_empty() {
            notices.push(format!(
                "The shipped method has a new step, \"{}\"; your version left it out of your order. You can add it.",
                def.label
            ));
        }
    }
    user.based_on_version = p.version;
    user.notices = notices;
    true
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use super::*;
    use crate::open::{close, create};

    fn tmp() -> std::path::PathBuf {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-plan-pack-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn snowflake_is_pack_one_and_unknown_methods_are_custom() {
        assert_eq!(pack("snowflake").id, "snowflake");
        assert_eq!(pack("snowflake").version, 1);
        assert_eq!(pack("snowflake").steps.len(), 10);
        assert_eq!(pack("misbelief-from-the-future").id, "custom");
        assert!(pack("custom").steps.is_empty());
        let counted: Vec<&str> = SNOWFLAKE.counted_fields().map(|f| f.key).collect();
        assert_eq!(counted, aa_ipc::PLAN_CAST_FIELDS.to_vec());
    }

    #[test]
    fn a_plan_records_its_pack_and_version_and_status_reports_it() {
        let dir = tmp();
        let mut open = create(&dir, "Packs").unwrap();
        let book = crate::book::create_book(&mut open, "Wake", "wake")
            .unwrap()
            .id;
        let (status, _) = crate::plan::start(
            &mut open,
            &aa_ipc::PlanStart {
                book_id: book.clone(),
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        let plan = status.plan.unwrap();
        assert_eq!(plan.method, "snowflake");
        assert_eq!(plan.pack_version, Some(1));
        assert_eq!(status.pack.id, "snowflake");
        assert_eq!(status.pack.field_key, "snowflake");
        assert_eq!(status.pack.fields.len(), 6);

        // A custom ladder starts with no built-in steps; the writer adds them.
        let other = crate::book::create_book(&mut open, "Tide", "tide")
            .unwrap()
            .id;
        let (status, created) = crate::plan::start(
            &mut open,
            &aa_ipc::PlanStart {
                book_id: other.clone(),
                method: Some("custom".into()),
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        assert!(created.is_empty());
        assert_eq!(status.pack.id, "custom");
        assert!(status.steps.is_empty());
        let (status, _) = crate::plan::add_step(&mut open, &other, "Theme", false).unwrap();
        let theme = status.steps.iter().find(|s| s.label == "Theme").unwrap();
        let checks = crate::plan::tests(&open, &other, &theme.id).unwrap();
        assert!(checks.iter().any(|c| c.id == "empty"), "{checks:?}");

        // WM7, WM10: the writer's aim and checks from the closed list.
        let tests = vec![
            aa_ipc::PlanTest {
                kind: "words".into(),
                min: Some(5),
                max: None,
                key: None,
            },
            aa_ipc::PlanTest {
                kind: "nonEmpty".into(),
                min: None,
                max: None,
                key: None,
            },
        ];
        let st = crate::plan::edit_step(
            &mut open,
            &other,
            &theme.id,
            Some("  What the harbor costs  "),
            Some(&tests),
        )
        .unwrap();
        let row = st.steps.iter().find(|s| s.id == theme.id).unwrap();
        assert_eq!(row.aim.as_deref(), Some("What the harbor costs"));
        assert_eq!(row.tests.len(), 2);
        let checks = crate::plan::tests(&open, &other, &theme.id).unwrap();
        assert!(checks
            .iter()
            .any(|c| c.id == "pick.words" && c.level == aa_ipc::PlanCheckLevel::Warn));
        assert!(checks
            .iter()
            .any(|c| c.id == "pick.nonEmpty" && c.level == aa_ipc::PlanCheckLevel::Warn));
        let bad = aa_ipc::PlanTest {
            kind: "script".into(),
            min: None,
            max: None,
            key: None,
        };
        assert!(crate::plan::edit_step(&mut open, &other, &theme.id, None, Some(&[bad])).is_err());
        assert!(
            crate::plan::edit_step(&mut open, &other, &theme.id, Some(&"x".repeat(301)), None)
                .is_err()
        );
        let st = crate::plan::edit_step(&mut open, &other, &theme.id, Some(""), None).unwrap();
        assert!(st
            .steps
            .iter()
            .find(|s| s.id == theme.id)
            .unwrap()
            .aim
            .is_none());

        // WM21: after Remove plan, starting again says which notes it picks
        // back up; another method leaves them as ordinary plan notes.
        crate::plan::remove(&mut open, &book).unwrap();
        let again = crate::plan::preview(&open, &book, None).unwrap();
        assert!(
            again.pickup.iter().any(|n| n == "1 · One sentence"),
            "{:?}",
            again.pickup
        );
        assert!(again.left_as_notes.is_empty());
        let custom = crate::plan::preview(&open, &book, Some("custom")).unwrap();
        assert!(custom.pickup.is_empty());
        assert!(custom.left_as_notes.iter().any(|n| n == "1 · One sentence"));
        assert!(custom.packs.iter().any(|p| p.id == "snowflake"));
        assert!(custom.packs.iter().any(|p| p.id == "custom"));
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod version_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use super::*;
    use crate::open::{close, create};
    use aa_ipc::{PackUserVersion, PlanStart, PlanStepState};

    #[test]
    fn a_saved_version_starts_the_next_plan_with_the_writers_ladder_only() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-pack-version-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Versions").unwrap();
        let a = crate::book::create_book(&mut open, "Wake", "wake")
            .unwrap()
            .id;
        let start = |open: &mut crate::open::OpenUniverse, book: &str, overlay| {
            crate::plan_apply::start(
                open,
                &PlanStart {
                    book_id: book.into(),
                    overlay,
                    user_version: Some("2026-12-04T00:00:00Z".into()),
                    ..PlanStart::default()
                },
                false,
            )
            .unwrap()
        };
        start(&mut open, &a, None);
        crate::plan::rename_step(&mut open, &a, "sentence", Some("Logline")).unwrap();
        crate::plan::set_step(&mut open, &a, "charts", PlanStepState::Off).unwrap();
        crate::plan::add_step(&mut open, &a, "Theme", false).unwrap();
        crate::plan::ignore_check(&mut open, &a, "sentence.length", true).unwrap();
        crate::plan::edit_step(&mut open, &a, "paragraph", Some("Three turns"), None).unwrap();
        // Progress and note text are not part of a saved version.
        crate::plan::set_step(&mut open, &a, "page", PlanStepState::Done).unwrap();
        let plan = crate::plan::status(&open, &a).unwrap().plan.unwrap();
        let overlay = overlay_of(&plan);
        assert_eq!(
            overlay.labels.get("sentence").map(String::as_str),
            Some("Logline")
        );
        assert!(overlay.off.contains(&"charts".to_string()));
        assert_eq!(overlay.added.len(), 1);
        assert_eq!(
            overlay.aims.get("paragraph").map(String::as_str),
            Some("Three turns")
        );

        let b = crate::book::create_book(&mut open, "Tide", "tide")
            .unwrap()
            .id;
        let (st, applied) = start(&mut open, &b, Some(overlay));
        let label = |id: &str| {
            st.steps
                .iter()
                .find(|s| s.id == id)
                .map(|s| s.label.clone())
        };
        assert_eq!(label("sentence").as_deref(), Some("Logline"));
        assert_eq!(
            st.steps.iter().find(|s| s.id == "charts").unwrap().state,
            PlanStepState::Off
        );
        let theme = st.steps.iter().find(|s| s.label == "Theme").unwrap();
        assert!(theme.custom);
        assert_eq!(
            st.steps.iter().find(|s| s.id == "page").unwrap().state,
            PlanStepState::Todo,
            "progress is not copied"
        );
        assert!(st
            .plan
            .as_ref()
            .unwrap()
            .ignored_checks
            .contains(&"sentence.length".into()));
        assert_eq!(
            st.plan.as_ref().unwrap().user_version.as_deref(),
            Some("2026-12-04T00:00:00Z")
        );
        let crate::plan_apply::PlanApplied::Created { rels } = applied else {
            panic!("start creates notes");
        };
        assert!(rels
            .iter()
            .any(|r| r.contains(&theme.note_handle.clone().unwrap())));
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn migration_keeps_the_writers_values_and_owns_dropped_steps() {
        let mut user = PackUserVersion {
            based_on: "snowflake".into(),
            based_on_version: 0,
            saved_at: "2026-12-04T00:00:00Z".into(),
            overlay: aa_ipc::PackOverlay {
                labels: [
                    ("sentence".to_string(), "Logline".to_string()),
                    ("retired".to_string(), "Mood board".to_string()),
                ]
                .into(),
                off: vec!["gone".into()],
                order: vec!["retired".into(), "sentence".into()],
                ..Default::default()
            },
            notices: Vec::new(),
        };
        assert!(migrate(&mut user));
        assert_eq!(user.based_on_version, SNOWFLAKE.version);
        assert_eq!(
            user.overlay.labels.get("sentence").map(String::as_str),
            Some("Logline")
        );
        assert!(user.overlay.added.iter().any(|s| s.label == "Mood board"));
        assert!(user.overlay.order.contains(&"+Mood board".to_string()));
        assert!(!user.overlay.off.contains(&"gone".to_string()));
        assert!(user.notices.iter().any(|n| n.contains("Mood board")));
        assert!(!migrate(&mut user), "an up-to-date version is left alone");
    }
}
