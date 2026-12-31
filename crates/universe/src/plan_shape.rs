//! The Shape pack and its presets (docs/writing-methods.md § Sketch:
//! shape, SH1–SH5, WM15). One catalog of turns, not six products. A preset
//! names turns, in our own words, that the writer can mark on scene-list
//! rows; any method's plan can carry one. No percentages, no page targets,
//! and a missing turn is a warning the writer can ignore, never a gate.

use std::collections::BTreeMap;

use aa_ipc::{PlanCheck, PlanCheckLevel, PlanSceneRow, PlanSizing, WorkForm};

use crate::plan::StepDef;
use crate::plan_text::{check, mark_ignored, scene_rows, CheckContext};

/// One preset: its id, its name on controls, a one-line description we
/// wrote, and its turns in narrative order.
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub turns: &'static [&'static str],
    /// The order the coach asks about the turns, when it differs.
    pub ask_order: &'static [&'static str],
}

pub const PRESETS: &[Preset] = &[
    Preset {
        id: "three-act",
        label: "Three acts",
        help: "A short opening movement, a long middle, a short close, with a turn at each break and an optional midpoint.",
        turns: &["Opening", "First turn", "Midpoint", "Second turn", "Ending"],
        ask_order: &[],
    },
    Preset {
        id: "commercial-turns",
        label: "Commercial turns",
        help: "Our short restatement of a screenplay beat sheet: a before picture, a disruption, a commitment, a middle reversal, a loss, a last attempt, and an after picture.",
        turns: &[
            "Opening picture",
            "Disruption",
            "Commitment",
            "Middle reversal",
            "Loss",
            "Last attempt",
            "Closing picture",
        ],
        ask_order: &[],
    },
    Preset {
        id: "seven-point",
        label: "Seven points",
        help: "Built backward: the end state first, then an opening that contrasts with it, then the pivot between, then the turns and pressures that bridge them.",
        turns: &[
            "Opening contrast",
            "First turn",
            "First pressure",
            "Pivot",
            "Second pressure",
            "Last turn",
            "End state",
        ],
        ask_order: &[
            "End state",
            "Opening contrast",
            "Pivot",
            "First turn",
            "Last turn",
            "First pressure",
            "Second pressure",
        ],
    },
    Preset {
        id: "transformation",
        label: "Transformation",
        help: "Three question families: leaving a familiar world, an ordeal that changes the person, and a return with something the old world can use. Split them into more marks if you like.",
        turns: &["Leaving", "Ordeal", "Return"],
        ask_order: &[],
    },
    Preset {
        id: "five-parts",
        label: "Five parts",
        help: "Introduction, rising action, the turn (the middle change of direction, not the biggest spectacle), the fall, and the resolution. The fall has work of its own to do.",
        turns: &["Introduction", "Rising action", "Turn", "Fall", "Resolution"],
        ask_order: &[],
    },
    Preset {
        id: "four-part",
        label: "Four-part contrast",
        help: "Introduce, develop, then a third part that makes the reader see the first two differently, then settle. A disaster is not required.",
        turns: &["Introduce", "Develop", "Recontextualize", "Settle"],
        ask_order: &[],
    },
];

/// Every preset, as the UI shows it.
pub fn infos() -> Vec<aa_ipc::PlanShapeInfo> {
    PRESETS
        .iter()
        .map(|p| aa_ipc::PlanShapeInfo {
            id: p.id.to_string(),
            label: p.label.to_string(),
            help: p.help.to_string(),
            turns: p.turns.iter().map(|t| t.to_string()).collect(),
        })
        .collect()
}

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

pub const STEPS: &[StepDef] = &[StepDef {
    // The scene-list step id: one scene list, whatever the method.
    id: "scenes",
    number: 1,
    label: "Turn list",
    note: true,
    characters: false,
    upstream: &[],
    hours: None,
    optional: false,
    helper: "One row per scene; mark the rows that carry a turn.",
}];

pub fn default_steps(_form: WorkForm) -> Vec<&'static str> {
    vec!["scenes"]
}

/// No targets: no shares, no pages (SH2).
pub fn sized_targets(_sizing: &PlanSizing) -> BTreeMap<String, u64> {
    BTreeMap::new()
}

/// A check id for one turn, so the writer can ignore just that one.
pub fn turn_check_id(turn: &str) -> String {
    let slug: String = turn
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    format!("shape.turn.{slug}")
}

/// Turns of the preset that no row carries. Warnings, each ignorable on
/// its own; nothing here looks for a disaster.
pub fn turn_checks(preset_id: &str, rows: &[PlanSceneRow], ignored: &[String]) -> Vec<PlanCheck> {
    let Some(p) = preset(preset_id) else {
        return vec![check(
            "shape.unknown",
            PlanCheckLevel::Info,
            format!("This build does not know the shape \"{preset_id}\"."),
        )];
    };
    let marked: Vec<&str> = rows
        .iter()
        .filter_map(|r| r.plan.get("turn").map(|t| t.trim()))
        .collect();
    let mut out = Vec::new();
    let missing: Vec<&str> = p
        .turns
        .iter()
        .copied()
        .filter(|t| !marked.iter().any(|m| m.eq_ignore_ascii_case(t)))
        .collect();
    if missing.is_empty() {
        out.push(check(
            "shape.turns",
            PlanCheckLevel::Ok,
            format!("Every {} turn has a row", p.label),
        ));
    }
    for t in missing {
        out.push(check(
            &turn_check_id(t),
            PlanCheckLevel::Warn,
            format!(
                "No row is the {t} turn yet. The {} shape suggests one.",
                p.label
            ),
        ));
    }
    mark_ignored(out, ignored)
}

/// The Shape method's own checks: the turns of its preset, on the turn list.
pub fn checks(step: &str, text: &str, ctx: &CheckContext) -> Vec<PlanCheck> {
    let mut out = Vec::new();
    for up in ctx.review_of {
        let label = ctx.labels.get(up).cloned().unwrap_or_else(|| up.clone());
        out.push(check(
            "upstream.changed",
            PlanCheckLevel::Warn,
            format!("{label} changed since you marked this done."),
        ));
    }
    if step == "scenes" && scene_rows(text).is_empty() {
        out.push(check(
            "empty",
            PlanCheckLevel::Info,
            "No rows yet. An empty turn list is allowed.".into(),
        ));
    }
    mark_ignored(out, ctx.ignored)
}

pub fn reference(step: &str) -> crate::plan_pack::Reference {
    match step {
        "scenes" => (
            "One row per scene, with the rows that carry a turn marked by the preset's name for it.",
            &[
                "The method suggests choosing a preset, or none, and marking the rows that carry each turn.",
                "It suggests no percentages and no page targets; a turn can sit wherever the story puts it.",
            ],
            &["Which scene turns the story?", "What is different after it?"],
        ),
        _ => (
            "A step you added. Its aim is your own.",
            &[],
            &["What do you want from this step?"],
        ),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use std::collections::BTreeMap;

    use aa_ipc::{PlanCheckLevel, PlanSceneRow, PlanStart};

    use crate::open::{close, create};

    fn row(title: &str, turn: Option<&str>) -> PlanSceneRow {
        let mut plan = BTreeMap::new();
        if let Some(t) = turn {
            plan.insert("turn".to_string(), t.to_string());
        }
        PlanSceneRow {
            row_id: None,
            chapter: None,
            title: title.into(),
            pov: None,
            synopsis: Some("Something happens.".into()),
            plan,
            notes: Vec::new(),
        }
    }

    #[test]
    fn a_shape_marks_turns_on_any_methods_scene_list_and_only_warns() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-shape-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Shape").unwrap();
        let book = crate::book::create_book(&mut open, "Wake", "wake")
            .unwrap()
            .id;
        let (status, _) = crate::plan_apply::start(
            &mut open,
            &PlanStart {
                book_id: book.clone(),
                method: Some("shape".into()),
                shape: Some("four-part".into()),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        assert_eq!(status.pack.id, "shape");
        let turn = &status.pack.columns[0];
        assert_eq!(turn.key, "turn");
        assert_eq!(
            turn.choices,
            vec!["Introduce", "Develop", "Recontextualize", "Settle"]
        );
        assert!(status.targets.is_empty(), "no shares, no pages");

        crate::plan::set_scene_rows(
            &mut open,
            &book,
            &[
                row("Harbor", Some("Introduce")),
                row("Market", None),
                row("Gate", Some("Recontextualize")),
            ],
        )
        .unwrap();
        let checks = crate::plan::tests(&open, &book, "scenes").unwrap();
        let warned: Vec<&str> = checks
            .iter()
            .filter(|c| c.level == PlanCheckLevel::Warn)
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(warned, vec!["shape.turn.develop", "shape.turn.settle"]);
        assert!(!checks
            .iter()
            .any(|c| c.text.to_lowercase().contains("disaster")));
        // Each missing turn can be ignored on its own.
        crate::plan::ignore_check(&mut open, &book, "shape.turn.settle", true).unwrap();
        let checks = crate::plan::tests(&open, &book, "scenes").unwrap();
        assert!(checks
            .iter()
            .any(|c| c.id == "shape.turn.settle" && c.ignored));

        // A Snowflake plan can carry a shape too, and drop it.
        let other = crate::book::create_book(&mut open, "Tide", "tide")
            .unwrap()
            .id;
        crate::plan::start(
            &mut open,
            &PlanStart {
                book_id: other.clone(),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        let st = crate::plan::set_shape(&mut open, &other, Some("seven-point")).unwrap();
        assert_eq!(st.pack.id, "snowflake");
        assert_eq!(st.pack.columns[0].key, "turn");
        let method = crate::plan::method(&open, &other, "scenes").unwrap();
        assert!(method.suggests.iter().any(|s| s.contains("Seven points")));
        assert!(crate::plan::set_shape(&mut open, &other, Some("save-the-cat")).is_err());
        let st = crate::plan::set_shape(&mut open, &other, None).unwrap();
        assert!(st.pack.columns.is_empty());
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
