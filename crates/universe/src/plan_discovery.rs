//! The Discovery pack (docs/writing-methods.md § Sketch: discovery,
//! DS1–DS4, WM12). For a writer who will not outline: a log kept while
//! drafting, and tentpoles that start off and empty. No step is required
//! before the writer types a scene, and no check asks for an ending.

use std::collections::BTreeMap;

use aa_ipc::{PlanCheck, PlanCheckLevel, PlanSizing, WorkForm};

use crate::plan::StepDef;
use crate::plan_text::{check, mark_ignored, prose_of, scene_rows, word_count, CheckContext};

pub const STEPS: &[StepDef] = &[
    StepDef {
        id: "log",
        number: 1,
        label: "Discovery log",
        note: true,
        characters: false,
        upstream: &[],
        hours: None,
        optional: false,
        helper:
            "What you noticed, what surprised you, what you are curious about next. In your words.",
    },
    StepDef {
        // The scene-list step id, so a writer who turns tentpoles on gets
        // the grid and can build just those rows.
        id: "scenes",
        number: 2,
        label: "Tentpoles",
        note: true,
        characters: false,
        upstream: &[],
        hours: None,
        optional: true,
        helper: "Only the scenes you already know, if any. Any number, including none.",
    },
];

/// The log alone; tentpoles are off, empty, and unnamed (WM12).
pub fn default_steps(_form: WorkForm) -> Vec<&'static str> {
    vec!["log"]
}

/// No targets: Discovery suggests no number of anything.
pub fn sized_targets(_sizing: &PlanSizing) -> BTreeMap<String, u64> {
    BTreeMap::new()
}

/// Notes only. Nothing here warns about a missing ending or outline.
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
    match step {
        "scenes" => {
            let n = scene_rows(text).len();
            out.push(check(
                "tentpoles.count",
                PlanCheckLevel::Info,
                match n {
                    0 => "No tentpoles. That is fine.".into(),
                    1 => "1 tentpole".into(),
                    n => format!("{n} tentpoles"),
                },
            ));
        }
        _ => {
            if word_count(&prose_of(text)) == 0 {
                out.push(check(
                    "empty",
                    PlanCheckLevel::Info,
                    "Nothing logged yet.".into(),
                ));
            }
        }
    }
    mark_ignored(out, ctx.ignored)
}

/// The method as reference: what it suggests, never rules.
pub fn reference(step: &str) -> crate::plan_pack::Reference {
    match step {
        "log" => (
            "A log you keep while drafting: the situation, what surprised you, what you decided, what you are curious about.",
            &[
                "The method suggests starting from a situation and watching what the people in it do.",
                "It suggests writing down what the draft just showed you, not what should come next.",
                "It suggests no particular number of entries, and no outline.",
            ],
            &[
                "What surprised you in the last stretch?",
                "What are you curious about now?",
            ],
        ),
        "scenes" => (
            "Scenes you already know, if any. The path between them stays blank until the draft fills it.",
            &["The method suggests no particular number of tentpoles, including none."],
            &["Which scenes do you already see clearly?"],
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

    use aa_ipc::{PlanCheckLevel, PlanStart, PlanStepState};

    use crate::open::{close, create};

    #[test]
    fn discovery_starts_with_a_log_and_tentpoles_off_and_never_warns() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-discovery-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Discovery").unwrap();
        let book = crate::book::create_book(&mut open, "Wake", "wake")
            .unwrap()
            .id;
        let (status, _) = crate::plan_apply::start(
            &mut open,
            &PlanStart {
                book_id: book.clone(),
                method: Some("discovery".into()),
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        let state = |id: &str| status.steps.iter().find(|s| s.id == id).unwrap().state;
        assert_eq!(state("log"), PlanStepState::Todo);
        assert_eq!(state("scenes"), PlanStepState::Off);
        assert!(status.targets.is_empty());
        for step in ["log", "scenes"] {
            let checks = crate::plan::tests(&open, &book, step).unwrap();
            assert!(
                checks.iter().all(|c| c.level != PlanCheckLevel::Warn),
                "{step}: {checks:?}"
            );
        }
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
