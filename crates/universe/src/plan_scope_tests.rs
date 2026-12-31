//! Group plans (docs/snowflake-design.md § Every form, #433): one plan per
//! serial season and per story of a collection written as one project.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::{ItemCreate, PlanSceneRow, PlanStart, PlanStepState, WorkPreset};

use crate::open::{close, create, OpenUniverse};

fn tmp() -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-plan-scope-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn novel_root(open: &OpenUniverse, book: &str) -> String {
    crate::items::tree(open, book)
        .unwrap()
        .into_iter()
        .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
        .unwrap()
        .handle
}

fn group(open: &mut OpenUniverse, book: &str, name: &str) -> String {
    let root = novel_root(open, book);
    crate::items::create_item(
        open,
        book,
        ItemCreate {
            parent: Some(root),
            item_type: "FOLDER".into(),
            class: "NOVEL".into(),
            layout: None,
            name: name.into(),
            heading: None,
        },
        false,
    )
    .unwrap()
    .handle
}

fn start(open: &mut OpenUniverse, scope: &str) {
    crate::plan::start(
        open,
        &PlanStart {
            book_id: scope.into(),
            ..PlanStart::default()
        },
        false,
    )
    .unwrap();
}

fn row(chapter: &str, title: &str) -> PlanSceneRow {
    PlanSceneRow {
        row_id: None,
        chapter: Some(chapter.into()),
        title: title.into(),
        pov: None,
        synopsis: Some("Something happens.".into()),
        plan: BTreeMap::new(),
        notes: Vec::new(),
    }
}

#[test]
fn a_serial_season_has_its_own_plan_and_builds_its_episodes_inside_it() {
    let dir = tmp();
    let mut open = create(&dir, "Serial").unwrap();
    let book = crate::book::create_work(&mut open, "Tides", "tides", WorkPreset::Serial)
        .unwrap()
        .id;
    let one = group(&mut open, &book, "Season 1");
    let two = group(&mut open, &book, "Season 2");
    let s1 = format!("{book}#{one}");
    let s2 = format!("{book}#{two}");

    let scopes = crate::plan::scopes(&open, &book).unwrap();
    // The work's own plan first, then each season folder (the seed's first).
    let ids: Vec<&str> = scopes.iter().map(|s| s.scope.as_str()).collect();
    assert_eq!(ids.first().copied(), Some(book.as_str()));
    assert!(ids.ends_with(&[s1.as_str(), s2.as_str()]), "{ids:?}");
    assert!(scopes.iter().all(|s| !s.planned));

    start(&mut open, &s1);
    // The season's notes sit in their own folder; the work and season 2
    // still have no plan.
    let tree = crate::items::tree(&open, &book).unwrap();
    assert!(tree.iter().any(|i| i.name == "Plan · Season 1"));
    assert!(crate::plan::status(&open, &book).unwrap().plan.is_none());
    assert!(crate::plan::status(&open, &s2).unwrap().plan.is_none());
    let status = crate::plan::status(&open, &s1).unwrap();
    assert!(status.plan.is_some());
    assert_eq!(status.book_id, s1);
    let sentence = status
        .steps
        .iter()
        .find(|s| s.id == "sentence")
        .and_then(|s| s.note_rel.clone())
        .unwrap();
    assert!(crate::plan::is_plan_note(&open, &sentence));
    let scopes = crate::plan::scopes(&open, &book).unwrap();
    let planned = |id: &str| scopes.iter().find(|s| s.scope == id).unwrap().planned;
    assert!(planned(&s1) && !planned(&s2));

    // Season 2 gets its own plan; marking a step in one leaves the other.
    start(&mut open, &s2);
    crate::plan::set_step(&mut open, &s1, "sentence", PlanStepState::Skipped).unwrap();
    let st2 = crate::plan::status(&open, &s2).unwrap();
    assert_eq!(
        st2.steps.iter().find(|s| s.id == "sentence").unwrap().state,
        PlanStepState::Todo
    );
    let note2 = st2
        .steps
        .iter()
        .find(|s| s.id == "sentence")
        .and_then(|s| s.note_rel.clone())
        .unwrap();
    assert_ne!(note2, sentence);

    // Rows become episodes and scenes inside that season.
    crate::plan::set_scene_rows(
        &mut open,
        &s1,
        &[row("Pilot", "The seizure"), row("Pilot", "A name")],
    )
    .unwrap();
    let built = crate::plan_build::build(&mut open, &s1, None, false).unwrap();
    assert_eq!(built.scenes.len(), 2);
    let tree = crate::items::tree(&open, &book).unwrap();
    let episode = tree.iter().find(|i| i.name == "Pilot").unwrap();
    assert_eq!(episode.parent.as_deref(), Some(one.as_str()));
    // The whole-work plan can still start beside the season plans.
    start(&mut open, &book);
    assert!(crate::plan::status(&open, &s1).unwrap().plan.is_some());
    assert!(crate::plan::status(&open, &book).unwrap().plan.is_some());

    close(&open).unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_written_as_one_collection_plans_each_story_folder() {
    let dir = tmp();
    let mut open = create(&dir, "Stories").unwrap();
    let book =
        crate::book::create_work(&mut open, "Harbor Tales", "harbor", WorkPreset::Collection)
            .unwrap()
            .id;
    let story = group(&mut open, &book, "The Lamplighter");
    let scope = format!("{book}#{story}");
    start(&mut open, &scope);
    let tree = crate::items::tree(&open, &book).unwrap();
    assert!(tree.iter().any(|i| i.name == "Plan · The Lamplighter"));
    let status = crate::plan::status(&open, &scope).unwrap();
    assert!(status.plan.is_some());

    // A novel uses no group level, so a group plan is refused.
    let novel = crate::book::create_work(&mut open, "Wake", "wake", WorkPreset::Novel)
        .unwrap()
        .id;
    let act = group(&mut open, &novel, "Act One");
    let refused = crate::plan::start(
        &mut open,
        &PlanStart {
            book_id: format!("{novel}#{act}"),
            ..PlanStart::default()
        },
        false,
    );
    assert!(refused.is_err());
    close(&open).unwrap();
    let _ = std::fs::remove_dir_all(dir);
}
