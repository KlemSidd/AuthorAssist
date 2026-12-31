//! The Misbelief pack (docs/writing-methods.md § Sketch: misbelief,
//! MB1–MB4, WM5, WM14). Character-first: the story presses a false belief.
//! The sheet lives on the Compendium entry for this work, so Extract and
//! Check can see it. "No false belief" and "already knows the truth" are
//! complete sheets; a story need not be a belief story.

use std::collections::BTreeMap;

use aa_ipc::{PlanCheck, PlanCheckLevel, PlanSizing, WorkForm};

use crate::plan::StepDef;
use crate::plan_text::{check, mark_ignored, prose_of, scene_rows, word_count, CheckContext};

pub const STEPS: &[StepDef] = &[
    StepDef {
        // The character-step id, so the cast, its chips, and its sheets are
        // the same machinery as Snowflake's step 3.
        id: "characters",
        number: 1,
        label: "Belief sheet",
        note: false,
        characters: true,
        upstream: &[],
        hours: None,
        optional: false,
        helper: "",
    },
    StepDef {
        id: "origin",
        number: 2,
        label: "Where it came from",
        note: true,
        characters: false,
        upstream: &["characters"],
        hours: None,
        optional: false,
        helper: "The moment the belief took hold, as plan notes. Not a manuscript scene.",
    },
    StepDef {
        id: "scenes",
        number: 3,
        label: "Scene list",
        note: true,
        characters: false,
        upstream: &["characters"],
        hours: None,
        optional: false,
        helper: "One row per scene: what happens, and what it does to the belief.",
    },
];

/// Flash keeps only the sheet; the one piece can carry a single pressure
/// line on it.
pub fn default_steps(form: WorkForm) -> Vec<&'static str> {
    match form {
        WorkForm::Flash => vec!["characters"],
        _ => vec!["characters", "origin", "scenes"],
    }
}

/// No sized targets yet (WM17: tuned with the writer).
pub fn sized_targets(_sizing: &PlanSizing) -> BTreeMap<String, u64> {
    BTreeMap::new()
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// Named checks. A row with no pressure line is a note, never a warning:
/// in a flat-arc or non-belief story it has nothing to press (MB2).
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
            let rows = scene_rows(text);
            if rows.is_empty() {
                out.push(check(
                    "empty",
                    PlanCheckLevel::Info,
                    "No scenes yet. A plan with no scene list is still a plan.".into(),
                ));
            } else {
                out.push(check(
                    "scenes.rows",
                    PlanCheckLevel::Ok,
                    plural(rows.len(), "scene"),
                ));
                let quiet = rows
                    .iter()
                    .filter(|r| r.plan.get("pressure").is_none_or(|v| v.trim().is_empty()))
                    .count();
                if quiet > 0 {
                    out.push(check(
                        "scenes.pressure",
                        PlanCheckLevel::Info,
                        format!("{} with no pressure line yet", plural(quiet, "row")),
                    ));
                }
            }
        }
        _ => {
            if word_count(&prose_of(text)) == 0 {
                out.push(check(
                    "empty",
                    PlanCheckLevel::Info,
                    "Nothing written yet.".into(),
                ));
            }
        }
    }
    mark_ignored(out, ctx.ignored)
}

/// The method as reference: what it suggests, never rules.
pub fn reference(step: &str) -> crate::plan_pack::Reference {
    match step {
        "characters" => (
            "For each major character: what they believe that the story will press, or that this is not a belief story.",
            &[
                "The method suggests naming the false belief, where it came from, what they want, what the belief costs them, and what would change their mind.",
                "It suggests choosing an arc: the belief changes, hardens, the character already knows the truth, or this is not that kind of story. The last two are complete answers.",
            ],
            &[
                "What do they believe that is not true?",
                "What would it take to change their mind?",
                "Or does this story test the world instead of the character?",
            ],
        ),
        "origin" => (
            "The moment the belief took hold, in plan notes.",
            &[
                "The method suggests one remembered moment, specific enough to picture. It stays a plan note; if you want it dramatized, you write that scene.",
            ],
            &["When did they first decide this was true?", "Who was there?"],
        ),
        "scenes" => (
            "One row per scene: what happens, and what it does to the belief.",
            &[
                "The method suggests asking of each scene what it does to the belief: press it, confirm it, crack it.",
                "A scene that only moves the plot is a question to ask, not a mistake.",
            ],
            &["What does this scene do to what they believe?"],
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

    use aa_ipc::{PlanCastFill, PlanStart, WorkForm};

    use crate::open::{close, create};

    #[test]
    fn a_sheet_with_no_false_belief_is_complete_and_flash_keeps_only_the_sheet() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-misbelief-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Misbelief").unwrap();
        let book = crate::book::create_book(&mut open, "Wake", "wake")
            .unwrap()
            .id;
        let mara = crate::compendium::create(&mut open, "character", "Mara Sen").unwrap();
        let voss = crate::compendium::create(&mut open, "character", "Admiral Voss").unwrap();
        let (status, created) = crate::plan_apply::start(
            &mut open,
            &PlanStart {
                book_id: book.clone(),
                method: Some("misbelief".into()),
                compendium_ids: vec![mara.entry.id.clone(), voss.entry.id.clone()],
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        assert_eq!(status.pack.id, "misbelief");
        assert_eq!(status.pack.field_key, "misbelief");
        let crate::plan_apply::PlanApplied::Created { rels } = created else {
            panic!("start creates notes");
        };
        assert_eq!(
            rels.len(),
            2,
            "origin and scene list are notes; the sheet is not"
        );

        let set = |open: &mut crate::open::OpenUniverse, read: &aa_ipc::CompendiumRead, v| {
            let mut entry = read.entry.clone();
            let mut fields = entry.fields.clone().unwrap_or_default();
            fields.insert("misbelief".into(), serde_json::json!({ book.clone(): v }));
            entry.fields = Some(fields);
            crate::compendium::write_fields(open, entry, &read.entry_hash).unwrap();
        };
        // A flat arc, with no belief written, is a complete sheet (WM14).
        set(
            &mut open,
            &mara,
            serde_json::json!({ "arc": "no false belief" }),
        );
        // A changing arc needs its belief, want, and cost.
        set(
            &mut open,
            &voss,
            serde_json::json!({ "arc": "changes", "belief": "Order is safety" }),
        );
        let status = crate::plan::status(&open, &book).unwrap();
        let fill = |name: &str| status.cast.iter().find(|c| c.name == name).unwrap().fill;
        assert_eq!(fill("Mara Sen"), PlanCastFill::Complete);
        assert_eq!(fill("Admiral Voss"), PlanCastFill::Partial);

        assert_eq!(super::default_steps(WorkForm::Flash), vec!["characters"]);
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
