//! Sizing the Snowflake method by form and target length
//! (`docs/snowflake-design.md` § Every form: sizing the method).
//!
//! Ingermanson wrote the method for novels. AuthorAssist keeps its shape for
//! every form and sizes it: shorter works turn some steps off and get
//! smaller targets. Sizing only sets defaults; every target is a warning and
//! the writer's overrides win.

use std::collections::BTreeMap;

use aa_ipc::{PlanSizing, WorkForm, WorkMeta};

/// A min/max pair for one target.
type Range = (u64, u64);

/// The defaults for one form.
#[derive(Debug, Clone, Copy)]
pub struct Band {
    /// Words the targets are written for.
    pub default_basis: u64,
    /// The basis scales targets only between these edges.
    pub basis_range: Range,
    pub steps: &'static [&'static str],
    pub paragraph_sentences: Range,
    pub disasters: Range,
    /// `None`: as many as the story needs.
    pub major_characters: Option<Range>,
    pub page_words: Option<Range>,
    pub four_pages_words: Option<Range>,
    pub scene_rows: Option<Range>,
}

const FULL: &[&str] = &[
    "sentence",
    "paragraph",
    "characters",
    "page",
    "character-synopses",
    "four-pages",
    "charts",
    "scenes",
    "draft",
];

const NOVEL: Band = Band {
    default_basis: 90_000,
    basis_range: (40_000, 200_000),
    steps: FULL,
    paragraph_sentences: (4, 6),
    disasters: (3, 3),
    major_characters: None,
    page_words: Some((300, 900)),
    four_pages_words: Some((1_500, 3_000)),
    scene_rows: Some((50, 150)),
};

pub fn band(form: WorkForm) -> Band {
    match form {
        WorkForm::Novel | WorkForm::Custom | WorkForm::Serial | WorkForm::Collection => NOVEL,
        WorkForm::Novella => Band {
            default_basis: 30_000,
            basis_range: (17_500, 40_000),
            steps: FULL,
            paragraph_sentences: (4, 6),
            disasters: (3, 3),
            major_characters: Some((2, 4)),
            page_words: Some((300, 900)),
            four_pages_words: Some((800, 1_500)),
            scene_rows: Some((15, 45)),
        },
        WorkForm::Novelette => Band {
            default_basis: 12_000,
            basis_range: (7_500, 17_500),
            steps: &[
                "sentence",
                "paragraph",
                "characters",
                "page",
                "scenes",
                "draft",
            ],
            paragraph_sentences: (3, 6),
            disasters: (2, 3),
            major_characters: Some((1, 3)),
            page_words: Some((150, 450)),
            four_pages_words: None,
            scene_rows: Some((6, 20)),
        },
        WorkForm::ShortStory => Band {
            default_basis: 5_000,
            basis_range: (1_000, 7_500),
            steps: &["sentence", "paragraph", "characters", "scenes", "draft"],
            paragraph_sentences: (3, 5),
            disasters: (1, 2),
            major_characters: Some((1, 3)),
            page_words: None,
            four_pages_words: None,
            scene_rows: Some((3, 8)),
        },
        WorkForm::Flash => Band {
            default_basis: 750,
            basis_range: (100, 1_000),
            steps: &["sentence", "paragraph", "draft"],
            paragraph_sentences: (2, 4),
            disasters: (1, 1),
            major_characters: Some((0, 1)),
            page_words: None,
            four_pages_words: None,
            scene_rows: None,
        },
    }
}

/// The sizing for a work as it stands: its form and target length.
pub fn sizing_for(work: &WorkMeta) -> PlanSizing {
    let b = band(work.form);
    PlanSizing {
        form: work.form,
        basis_words: work.target_words.unwrap_or(b.default_basis),
        extra: serde_json::Map::new(),
    }
}

/// Default steps for a form.
pub fn default_steps(form: WorkForm) -> Vec<&'static str> {
    band(form).steps.to_vec()
}

fn scale(range: Range, factor: f64) -> Range {
    let s = |v: u64| ((v as f64) * factor).round().max(1.0) as u64;
    (s(range.0), s(range.1).max(s(range.0)))
}

/// Targets from sizing alone. Word and row targets scale with the basis,
/// clamped to the form's band edges.
pub fn sized_targets(sizing: &PlanSizing) -> BTreeMap<String, u64> {
    let b = band(sizing.form);
    let basis = sizing.basis_words.clamp(b.basis_range.0, b.basis_range.1) as f64;
    let factor = basis / b.default_basis as f64;
    let mut out = BTreeMap::new();
    let mut put = |key: &str, (lo, hi): Range| {
        out.insert(format!("{key}.min"), lo);
        out.insert(format!("{key}.max"), hi);
    };
    put("paragraph.sentences", b.paragraph_sentences);
    put("paragraph.disasters", b.disasters);
    if let Some(r) = b.major_characters {
        put("characters.major", r);
    }
    if let Some(r) = b.page_words {
        put("page.words", scale(r, factor));
    }
    if let Some(r) = b.four_pages_words {
        put("four-pages.words", scale(r, factor));
    }
    if let Some(r) = b.scene_rows {
        put("scenes.rows", scale(r, factor));
    }
    out.insert("sentence.words.max".into(), 15);
    out
}

/// Targets in effect: the writer's overrides win over sizing.
pub fn effective_targets(work: &WorkMeta) -> BTreeMap<String, u64> {
    let mut out = (crate::plan_pack::pack_of(work).sized_targets)(&sizing_for(work));
    if let Some(plan) = work.plan.as_ref() {
        for (k, v) in &plan.targets {
            out.insert(k.clone(), *v);
        }
    }
    out
}

/// Bring a stored plan up to date after the form or target changed: store
/// the new sizing and turn on steps the new form uses by default. A step
/// the writer turned on is never turned off, and no note is deleted.
pub fn resize(work: &mut WorkMeta) {
    let sizing = sizing_for(work);
    let pack = crate::plan_pack::pack_of(work);
    let Some(plan) = work.plan.as_mut() else {
        return;
    };
    let form_changed = plan.sizing.as_ref().is_some_and(|s| s.form != sizing.form);
    if form_changed {
        for id in (pack.default_steps)(sizing.form) {
            if let Some(step) = plan.steps.get_mut(id) {
                if step.state == aa_ipc::PlanStepState::Off {
                    step.state = aa_ipc::PlanStepState::Todo;
                }
            }
        }
    }
    plan.sizing = Some(sizing);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::preset;
    use aa_ipc::{PlanMeta, PlanStep, PlanStepState};

    fn work(form: WorkForm, target: Option<u64>) -> WorkMeta {
        let mut w = preset(form, None);
        w.target_words = target;
        w
    }

    #[test]
    fn each_form_has_its_default_steps() {
        assert!(default_steps(WorkForm::Novel).contains(&"four-pages"));
        assert!(!default_steps(WorkForm::Novel).contains(&"narratives"));
        assert_eq!(
            default_steps(WorkForm::ShortStory),
            vec!["sentence", "paragraph", "characters", "scenes", "draft"]
        );
        assert_eq!(
            default_steps(WorkForm::Flash),
            vec!["sentence", "paragraph", "draft"]
        );
        assert!(!default_steps(WorkForm::Novelette).contains(&"charts"));
    }

    #[test]
    fn targets_scale_with_the_basis_within_the_band() {
        let t = sized_targets(&sizing_for(&work(WorkForm::Novelette, Some(15_000))));
        let base = sized_targets(&sizing_for(&work(WorkForm::Novelette, None)));
        assert!(t["scenes.rows.max"] > base["scenes.rows.max"]);
        assert_eq!(t["paragraph.disasters.min"], 2);
        // Past the band edge the targets stop growing.
        let huge = sized_targets(&sizing_for(&work(WorkForm::Novelette, Some(90_000))));
        let edge = sized_targets(&sizing_for(&work(WorkForm::Novelette, Some(17_500))));
        assert_eq!(huge["scenes.rows.max"], edge["scenes.rows.max"]);
        let short = sized_targets(&sizing_for(&work(WorkForm::ShortStory, None)));
        assert_eq!((short["scenes.rows.min"], short["scenes.rows.max"]), (3, 8));
        assert!(!short.contains_key("page.words.min"));
    }

    #[test]
    fn overrides_win() {
        let mut w = work(WorkForm::Novel, None);
        let mut plan = PlanMeta {
            method: "snowflake".into(),
            sizing: None,
            targets: BTreeMap::new(),
            ignored_checks: Vec::new(),
            order: Vec::new(),
            steps: BTreeMap::new(),
            started_at: None,
            pack_version: None,
            user_version: None,
            shape: None,
            extra: serde_json::Map::new(),
        };
        plan.targets.insert("paragraph.disasters.min".into(), 4);
        w.plan = Some(plan);
        assert_eq!(effective_targets(&w)["paragraph.disasters.min"], 4);
    }

    #[test]
    fn resize_turns_steps_on_but_never_off() {
        let mut w = work(WorkForm::ShortStory, None);
        let mut steps = BTreeMap::new();
        for id in ["sentence", "page", "narratives"] {
            steps.insert(
                id.to_string(),
                PlanStep {
                    state: if id == "sentence" {
                        PlanStepState::Done
                    } else {
                        PlanStepState::Off
                    },
                    ..PlanStep::default()
                },
            );
        }
        steps.insert(
            "scenes".into(),
            PlanStep {
                state: PlanStepState::Active,
                ..PlanStep::default()
            },
        );
        w.plan = Some(PlanMeta {
            method: "snowflake".into(),
            sizing: Some(sizing_for(&w)),
            targets: BTreeMap::new(),
            ignored_checks: Vec::new(),
            order: Vec::new(),
            steps,
            started_at: None,
            pack_version: None,
            user_version: None,
            shape: None,
            extra: serde_json::Map::new(),
        });
        w.form = WorkForm::Novel;
        resize(&mut w);
        let plan = w.plan.as_ref().unwrap();
        assert_eq!(plan.steps["page"].state, PlanStepState::Todo);
        assert_eq!(plan.steps["narratives"].state, PlanStepState::Off);
        assert_eq!(plan.steps["sentence"].state, PlanStepState::Done);
        // Back to a short story: nothing is turned off.
        w.form = WorkForm::ShortStory;
        resize(&mut w);
        assert_eq!(
            w.plan.as_ref().unwrap().steps["page"].state,
            PlanStepState::Todo
        );
    }
}
