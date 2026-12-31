//! The Revision map pack (docs/writing-methods.md § Sketch: revision map,
//! RV1–RV4, WM13). A reverse outline of a draft that already exists: one
//! row per scene, what it does and what changes, and the writer's mark.
//! Marks are labels only; nothing here moves, cuts, or rewrites a scene.

use std::collections::BTreeMap;

use aa_ipc::{PlanCheck, PlanCheckLevel, PlanSizing, WorkForm};

use crate::plan::StepDef;
use crate::plan_text::{check, mark_ignored, prose_of, scene_rows, word_count, CheckContext};

pub const STEPS: &[StepDef] = &[
    StepDef {
        // The scene-list step id, so import, links, the grid, Build outline,
        // and Draft vs plan work unchanged (one scene list).
        id: "scenes",
        number: 1,
        label: "Scene map",
        note: true,
        characters: false,
        upstream: &[],
        hours: None,
        optional: false,
        helper: "One row per scene the draft has: what it does, what changes, and your mark.",
    },
    StepDef {
        id: "passes",
        number: 2,
        label: "Revision passes",
        note: true,
        characters: false,
        upstream: &["scenes"],
        hours: None,
        optional: true,
        helper: "Notes for each pass you plan: structure, character, language, or your own.",
    },
];

pub fn default_steps(_form: WorkForm) -> Vec<&'static str> {
    vec!["scenes"]
}

/// No sized targets: the map has as many rows as the draft has scenes
/// (WM17: tuned with the writer later).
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

/// Named checks. Warnings and notes only; a cut or unsure row is a state,
/// never a failure.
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
                    "No rows yet. Import the outline to map the draft you have.".into(),
                ));
            } else {
                out.push(check(
                    "map.rows",
                    PlanCheckLevel::Ok,
                    plural(rows.len(), "scene"),
                ));
                let unmarked = rows
                    .iter()
                    .filter(|r| r.plan.get("mark").is_none_or(|m| m.trim().is_empty()))
                    .count();
                if unmarked > 0 {
                    out.push(check(
                        "map.unmarked",
                        PlanCheckLevel::Info,
                        format!("{} without a mark yet", plural(unmarked, "row")),
                    ));
                }
                let undecided = rows
                    .iter()
                    .filter(|r| r.plan.get("mark").is_some_and(|m| m == "unsure"))
                    .count();
                if undecided > 0 {
                    out.push(check(
                        "map.unsure",
                        PlanCheckLevel::Info,
                        format!("{} marked unsure", plural(undecided, "row")),
                    ));
                }
                let no_does = rows.iter().filter(|r| r.synopsis.is_none()).count();
                if no_does > 0 {
                    out.push(check(
                        "map.does",
                        PlanCheckLevel::Warn,
                        format!("{} without what it does", plural(no_does, "row")),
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
        "scenes" => (
            "A map of the draft you have: one row per scene, what it does, what changes, and your mark.",
            &[
                "The method suggests asking of each scene what it does, and whether anything is different at its end from its start.",
                "It suggests a mark per row: keep, cut, move, or unsure. A mark is a note to yourself; it changes no scene.",
                "It suggests noticing two rows that do the same job.",
            ],
            &[
                "What does this scene do that no other scene does?",
                "What is different at the end of it?",
                "If it went, what would the reader miss?",
            ],
        ),
        "passes" => (
            "Notes for the passes you plan through the draft.",
            &[
                "The method suggests one pass per concern: structure first, then character, then language, or your own order.",
            ],
            &["What will this pass look for?", "Which rows does it touch?"],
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

    use aa_ipc::{PlanCheckLevel, PlanStart, PlanTest};

    use crate::open::{close, create};

    #[test]
    fn a_revision_map_imports_the_draft_and_marks_change_no_scene() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-revision-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Revision").unwrap();
        let book = crate::book::create_book(&mut open, "Wake", "wake")
            .unwrap()
            .id;
        let tree_before: Vec<String> = crate::items::tree(&open, &book)
            .unwrap()
            .into_iter()
            .filter(|i| i.class == "NOVEL")
            .map(|i| i.handle)
            .collect();
        let (status, _) = crate::plan_apply::start(
            &mut open,
            &PlanStart {
                book_id: book.clone(),
                method: Some("revision".into()),
                from_outline: true,
                ..PlanStart::default()
            },
            false,
        )
        .unwrap();
        assert_eq!(status.pack.id, "revision");
        assert_eq!(status.pack.columns[0].key, "mark");
        let ids: Vec<&str> = status.steps.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["scenes", "passes"]);
        let mut rows = crate::plan::scene_list(&open, &book).unwrap();
        assert!(!rows.is_empty(), "the draft's scenes are imported");
        let checks = crate::plan::tests(&open, &book, "scenes").unwrap();
        assert!(checks.iter().any(|c| c.id == "map.unmarked"));
        // Marking a row cut is a label in the note; the outline is unchanged.
        rows[0].plan.insert("mark".into(), "cut".into());
        crate::plan::set_scene_rows(&mut open, &book, &rows).unwrap();
        let tree_after: Vec<String> = crate::items::tree(&open, &book)
            .unwrap()
            .into_iter()
            .filter(|i| i.class == "NOVEL")
            .map(|i| i.handle)
            .collect();
        assert_eq!(tree_before, tree_after);
        let checks = crate::plan::tests(&open, &book, "scenes").unwrap();
        assert!(checks
            .iter()
            .all(|c| c.level != PlanCheckLevel::Warn || c.id == "map.does"));
        // Swain's test is off until the writer turns it on.
        assert!(!checks.iter().any(|c| c.id == "pick.swain"));
        let swain = PlanTest {
            kind: "swain".into(),
            min: None,
            max: None,
            key: None,
        };
        crate::plan::edit_step(&mut open, &book, "scenes", None, Some(&[swain])).unwrap();
        let checks = crate::plan::tests(&open, &book, "scenes").unwrap();
        assert!(checks
            .iter()
            .any(|c| c.id == "pick.swain" && c.level == PlanCheckLevel::Warn));
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
