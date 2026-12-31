#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! `fixtures/universe-forms/` and the no-`work.json` guarantee (#155).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::{CollectionKind, NodeRole, WorkForm, WorkLevelKind};
use universe::{
    book_outline, close, get_book_index, load_all_works, open, parse_work, published_through,
    rebuild_book_index, release_order_units, release_order_works, resolve_compendium, work_info,
    work_to_canonical_json,
};

fn fixtures(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn tmp(tag: &str) -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-forms-{tag}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_tree(src: &Path, dest: &Path) {
    fs::create_dir_all(dest).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dest.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// Every tracked byte of a universe: skips gitignored locks and caches.
fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if rel == ".authorassist" || rel == ".git" || rel.ends_with("nwProject.lock") {
                continue;
            }
            if entry.file_type().unwrap().is_dir() {
                stack.push(path);
            } else {
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    out
}

#[test]
fn universe_without_work_json_writes_nothing_and_keeps_its_index() {
    let dest = tmp("plain");
    copy_tree(&fixtures("universe"), &dest);
    let before = snapshot(&dest);
    let uni = open(&dest, false).unwrap();
    let info = work_info(&uni, "the-wake").unwrap();
    assert!(!info.stored);
    assert_eq!(info.work.form, WorkForm::Novel);
    assert_eq!(info.work.levels.unit.label, "Chapter");
    let index = rebuild_book_index(&uni, "the-wake").unwrap();
    let _ = resolve_compendium(&uni, "mara", "the-wake").unwrap();
    close(&uni).unwrap();
    assert_eq!(
        snapshot(&dest),
        before,
        "opening a universe must not write a tracked byte"
    );

    // Index JSON is byte-identical to the golden written by main.
    let golden_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/the-wake.index.json");
    let disk = fs::read_to_string(dest.join(".authorassist/index/the-wake.json")).unwrap();
    if std::env::var_os("AA_BLESS_GOLDEN").is_some() {
        fs::write(&golden_path, &disk).unwrap();
    }
    let golden = fs::read_to_string(&golden_path).unwrap();
    assert_eq!(disk, golden);
    assert_eq!(index.scenes.len(), 1);
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn fixture_work_files_are_canonical() {
    let root = fixtures("universe-forms/books");
    for entry in fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path().join("work.json");
        let text = fs::read_to_string(&path).unwrap();
        let work = parse_work(&text).unwrap();
        assert_eq!(
            work_to_canonical_json(&work).unwrap(),
            text,
            "{} is not canonical",
            path.display()
        );
    }
}

#[test]
fn forms_fixture_reports_each_form() {
    let dest = tmp("forms");
    copy_tree(&fixtures("universe-forms"), &dest);
    let uni = open(&dest, false).unwrap();
    let form = |id: &str| work_info(&uni, id).unwrap().work;
    assert_eq!(form("salt-lines").form, WorkForm::ShortStory);
    assert!(!form("salt-lines").levels.unit.use_);
    assert_eq!(form("ash").form, WorkForm::Flash);
    assert_eq!(form("ash").levels.scene.label, "Piece");
    let serial = form("tidewatch");
    assert_eq!(serial.form, WorkForm::Serial);
    assert_eq!(serial.levels.group.label, "Season");
    assert_eq!(serial.levels.unit.label, "Episode");
    let tales = form("harbor-tales");
    assert_eq!(tales.collection_kind, Some(CollectionKind::WrittenAsOne));
    assert!(!tales.is_compiled());
    assert_eq!(
        tales
            .nodes
            .values()
            .filter(|n| n.role == Some(NodeRole::Story))
            .count(),
        2
    );
    let compiled = form("ember-stories");
    assert!(compiled.is_compiled());
    assert_eq!(compiled.members.len(), 2);
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn serial_flashback_orders_by_story_and_by_release() {
    let dest = tmp("serial");
    copy_tree(&fixtures("universe-forms"), &dest);
    let uni = open(&dest, false).unwrap();
    let work = work_info(&uni, "tidewatch").unwrap().work;
    let outline = book_outline(&uni, "tidewatch").unwrap();
    let units: Vec<String> = outline
        .iter()
        .filter(|n| n.level == Some(WorkLevelKind::Unit))
        .map(|n| n.name.clone())
        .collect();
    assert_eq!(
        units,
        [
            "The Light Goes Out",
            "Before the Storm",
            "Night Watch",
            "Morning"
        ]
    );
    let name = |h: &String| {
        outline
            .iter()
            .find(|n| &n.handle == h)
            .unwrap()
            .name
            .clone()
    };
    let released: Vec<String> = release_order_units(&work, &outline)
        .iter()
        .map(name)
        .collect();
    assert_eq!(
        released,
        [
            "The Light Goes Out",
            "Night Watch",
            "Before the Storm",
            "Morning"
        ]
    );
    let through = published_through(&work, &outline).unwrap();
    assert_eq!(name(&through), "Before the Storm");
    // Release order never touches story slots.
    let index = get_book_index(&uni, "tidewatch").unwrap();
    let headings: Vec<String> = index
        .scenes
        .iter()
        .filter_map(|s| s.heading.clone())
        .collect();
    assert_eq!(
        headings,
        // Recap and author-note documents are not slots (#163).
        ["Dusk", "Childhood", "Midnight", "Dawn"]
    );
    let works = load_all_works(&uni);
    let order = release_order_works(&uni.universe, &works);
    assert_eq!(order.first().map(String::as_str), Some("tidewatch"));
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn handle_progressions_resolve_to_current_slots() {
    let dest = tmp("handles");
    copy_tree(&fixtures("universe-forms"), &dest);
    let uni = open(&dest, false).unwrap();
    // Wren's progressions store only sceneHandle. Before #155 they all
    // resolved to the start of the book; now each sits at its scene's slot.
    // Story order: Dusk, Childhood, Midnight, Previously, Dawn.
    let index = get_book_index(&uni, "tidewatch").unwrap();
    let at = |heading: &str| {
        let handle = index
            .scenes
            .iter()
            .find(|s| s.heading.as_deref() == Some(heading))
            .unwrap()
            .scene_handle
            .clone();
        let slice = universe::compendium_story_slice(&uni, "tidewatch", Some(&handle)).unwrap();
        slice
            .facts
            .into_iter()
            .find(|f| f.id == "wren")
            .unwrap()
            .line
    };
    let dusk = at("Dusk");
    assert!(dusk.contains("role: keeper"), "{dusk}");
    assert!(!dusk.contains("age:"), "{dusk}");
    let childhood = at("Childhood");
    assert!(childhood.contains("age: child"), "{childhood}");
    let midnight = at("Midnight");
    assert!(midnight.contains("age: grown"), "{midnight}");
    assert!(!midnight.contains("missing"), "{midnight}");
    let dawn = at("Dawn");
    assert!(dawn.contains("role: missing"), "{dawn}");
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn board_carries_labels_hooks_and_flat_strip() {
    let dest = tmp("board");
    copy_tree(&fixtures("universe-forms"), &dest);
    let uni = open(&dest, false).unwrap();
    let serial = universe::book_board(&uni, "tidewatch").unwrap();
    assert!(!serial.flat);
    let band = serial
        .bands
        .iter()
        .find(|b| b.act.as_ref().is_some_and(|a| a.role == "act"))
        .unwrap();
    assert_eq!(band.act.as_ref().unwrap().label.as_deref(), Some("Season"));
    let first = &band.chapters[0];
    assert_eq!(first.card.label.as_deref(), Some("Episode"));
    assert_eq!(first.card.hook.as_deref(), Some("the lamp fails"));
    assert_eq!(first.card.release_number, Some(1));
    // The flashback is second in the outline and third by release.
    assert_eq!(band.chapters[1].card.name, "Before the Storm");
    assert_eq!(band.chapters[1].card.release_number, Some(3));
    assert_eq!(first.scenes[0].label.as_deref(), Some("Scene"));
    let levels = serial.level_labels.as_ref().unwrap();
    assert_eq!(levels.unit.label, "Episode");

    let story = universe::book_board(&uni, "salt-lines").unwrap();
    assert!(story.flat, "a short story has no unit level");
    assert!(!story.levels_in_use.contains(&WorkLevelKind::Unit));

    let flash = universe::book_board(&uni, "ash").unwrap();
    let piece = &flash
        .bands
        .iter()
        .flat_map(|b| &b.chapters)
        .next()
        .unwrap()
        .card;
    assert_eq!(piece.label.as_deref(), Some("Piece"));
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn novel_board_keeps_todays_words() {
    let dest = tmp("novel-board");
    copy_tree(&fixtures("universe"), &dest);
    let uni = open(&dest, false).unwrap();
    let board = universe::book_board(&uni, "the-wake").unwrap();
    assert_eq!(board.form, WorkForm::Novel);
    let levels = board.level_labels.unwrap();
    assert_eq!(
        [
            levels.group.label.as_str(),
            levels.title.label.as_str(),
            levels.unit.label.as_str(),
            levels.scene.label.as_str()
        ],
        ["Act", "Title page", "Chapter", "Scene"]
    );
    assert!(!board.flat);
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn work_status_counts_and_reports_published_through() {
    let dest = tmp("status");
    copy_tree(&fixtures("universe-forms"), &dest);
    let uni = open(&dest, false).unwrap();
    let serial = universe::work_status(&uni, "tidewatch").unwrap();
    let through = serial.published_through.unwrap();
    assert_eq!(through.name, "Before the Storm");
    assert_eq!(through.number, 3);
    // Recap and author note are not counted; episode scenes are.
    let outline = book_outline(&uni, "tidewatch").unwrap();
    let words = |name: &str| outline.iter().find(|n| n.name == name).unwrap().word_count;
    assert!(serial.counted_words > 0);
    assert_eq!(
        serial.counted_words,
        outline
            .iter()
            .filter(|n| n.is_file && n.depth > 0)
            .map(|n| n.word_count)
            .sum::<u64>()
            - words("Previously")
            - words("Author note")
    );
    let flash = universe::work_status(&uni, "ash").unwrap();
    assert_eq!(flash.length_category, Some(aa_ipc::LengthCategory::Flash));
    let compiled = universe::work_status(&uni, "ember-stories").unwrap();
    assert_eq!(compiled.length_category, None);
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

fn handle_named(uni: &universe::OpenUniverse, book: &str, name: &str) -> String {
    book_outline(uni, book)
        .unwrap()
        .into_iter()
        .find(|n| n.name == name)
        .unwrap()
        .handle
}

#[test]
fn reordering_release_never_touches_story_slots_or_index_bytes() {
    let dest = tmp("reorder");
    copy_tree(&fixtures("universe-forms"), &dest);
    let mut uni = open(&dest, false).unwrap();
    rebuild_book_index(&uni, "tidewatch").unwrap();
    let index_path = dest.join(".authorassist/index/tidewatch.json");
    let before = fs::read(&index_path).unwrap();
    let nwx_before = fs::read(dest.join("books/tidewatch/nwProject.nwx")).unwrap();
    let e3 = handle_named(&uni, "tidewatch", "Morning");
    let fb = handle_named(&uni, "tidewatch", "Before the Storm");
    let e1 = handle_named(&uni, "tidewatch", "The Light Goes Out");
    let e2 = handle_named(&uni, "tidewatch", "Night Watch");
    universe::release_reorder(
        &mut uni,
        "tidewatch",
        &[e1.clone(), e2.clone(), e3.clone(), fb.clone()],
    )
    .unwrap();
    let rows = universe::release_rows(&uni, "tidewatch").unwrap();
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "The Light Goes Out",
            "Night Watch",
            "Morning",
            "Before the Storm"
        ]
    );
    assert_eq!(
        rows[3].story_position, 1,
        "the flashback keeps its outline slot"
    );
    rebuild_book_index(&uni, "tidewatch").unwrap();
    assert_eq!(fs::read(&index_path).unwrap(), before);
    assert_eq!(
        fs::read(dest.join("books/tidewatch/nwProject.nwx")).unwrap(),
        nwx_before
    );
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn published_edit_warning_appears_only_after_an_edit() {
    let dest = tmp("warn");
    copy_tree(&fixtures("universe-forms"), &dest);
    let mut uni = open(&dest, false).unwrap();
    let e3 = handle_named(&uni, "tidewatch", "Morning");
    // The fixture's published episodes have no stored hash: no warning.
    assert!(universe::work_status(&uni, "tidewatch")
        .unwrap()
        .published_edits
        .is_empty());
    universe::release_set(
        &mut uni,
        "tidewatch",
        &e3,
        &aa_ipc::ReleaseChange::Publish {
            at: "2026-12-01T14:00:00Z".into(),
            links: vec![],
        },
    )
    .unwrap();
    let status = universe::work_status(&uni, "tidewatch").unwrap();
    assert!(status.published_edits.is_empty(), "no edit yet");
    assert_eq!(status.published_through.unwrap().name, "Morning");
    // Edit a scene inside the published episode.
    let dawn = handle_named(&uni, "tidewatch", "Dawn");
    let rel = format!("books/tidewatch/content/{dawn}.nwd");
    let read = universe::read_nwd(&uni, &rel).unwrap();
    universe::write_nwd(
        &mut uni,
        &rel,
        &format!("{}A late fix.\n", read.text),
        &read.hash,
        false,
    )
    .unwrap();
    let status = universe::work_status(&uni, "tidewatch").unwrap();
    assert_eq!(status.published_edits.len(), 1);
    assert_eq!(status.published_edits[0].unit, e3);
    assert!(status.published_edits[0].handles.contains(&dawn));
    let board = universe::book_board(&uni, "tidewatch").unwrap();
    let card = board
        .bands
        .iter()
        .flat_map(|b| &b.chapters)
        .find(|c| c.card.handle == e3)
        .unwrap();
    assert_eq!(
        card.card.release_state,
        Some(aa_ipc::ReleaseState::Published)
    );
    // Scheduling a published episode is refused.
    let err = universe::release_set(
        &mut uni,
        "tidewatch",
        &e3,
        &aa_ipc::ReleaseChange::Schedule {
            at: "2026-12-02T14:00:00Z".into(),
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("cannot schedule"), "{err}");
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn deleting_work_json_loses_no_prose() {
    let dest = tmp("delete");
    copy_tree(&fixtures("universe-forms"), &dest);
    let before: BTreeMap<String, Vec<u8>> = snapshot(&dest.join("books/tidewatch/content"));
    fs::remove_file(dest.join("books/tidewatch/work.json")).unwrap();
    let uni = open(&dest, false).unwrap();
    let info = work_info(&uni, "tidewatch").unwrap();
    assert!(!info.stored);
    assert_eq!(info.work.form, WorkForm::Novel);
    let index = rebuild_book_index(&uni, "tidewatch").unwrap();
    assert!(!index.scenes.is_empty());
    close(&uni).unwrap();
    assert_eq!(snapshot(&dest.join("books/tidewatch/content")), before);
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn reading_order_lists_story_and_release_positions() {
    let dest = tmp("reading");
    copy_tree(&fixtures("universe-forms"), &dest);
    let uni = open(&dest, false).unwrap();
    let rows = universe::reading_order(&uni).unwrap();
    assert_eq!(rows.len(), 5);
    let serial = rows.iter().find(|r| r.book_id == "tidewatch").unwrap();
    assert_eq!(serial.release_position, 1);
    assert_eq!(serial.story_order, 3);
    assert!(serial.published_through.is_some());
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

fn slice_line(
    uni: &universe::OpenUniverse,
    heading: &str,
    published: Option<universe::PublishedSet>,
) -> String {
    let index = get_book_index(uni, "tidewatch").unwrap();
    let handle = index
        .scenes
        .iter()
        .find(|s| s.heading.as_deref() == Some(heading))
        .unwrap()
        .scene_handle
        .clone();
    let slice =
        universe::compendium_story_slice_as_of(uni, "tidewatch", Some(&handle), published).unwrap();
    slice
        .facts
        .into_iter()
        .find(|f| f.id == "wren")
        .unwrap()
        .line
}

#[test]
fn as_published_differs_from_drafted_on_the_flashback_fixture() {
    let dest = tmp("published");
    copy_tree(&fixtures("universe-forms"), &dest);
    let uni = open(&dest, false).unwrap();
    // Dawn is in the scheduled (unpublished) episode: readers have not seen "missing".
    let drafted = slice_line(&uni, "Dawn", None);
    let published = slice_line(
        &uni,
        "Dawn",
        Some(universe::published_set(&uni, None).unwrap()),
    );
    assert!(drafted.contains("role: missing"), "{drafted}");
    assert!(published.contains("role: keeper"), "{published}");
    assert!(!published.contains("missing"), "{published}");
    // The flashback is published but released after Night Watch. As of Night
    // Watch's release, readers had not seen the childhood fact or Midnight.
    let e2 = handle_named(&uni, "tidewatch", "Night Watch");
    let at_e2 = universe::published_set(&uni, Some(("tidewatch", &e2))).unwrap();
    let childhood_now = slice_line(
        &uni,
        "Childhood",
        Some(universe::published_set(&uni, None).unwrap()),
    );
    let childhood_then = slice_line(&uni, "Childhood", Some(at_e2.clone()));
    assert!(childhood_now.contains("age: child"), "{childhood_now}");
    assert!(!childhood_then.contains("age:"), "{childhood_then}");
    let midnight_then = slice_line(&uni, "Midnight", Some(at_e2));
    let midnight_drafted = slice_line(&uni, "Midnight", None);
    assert!(
        midnight_drafted.contains("age: grown"),
        "{midnight_drafted}"
    );
    assert!(!midnight_then.contains("age:"), "{midnight_then}");
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn adding_a_recap_does_not_move_other_slots() {
    let dest = tmp("recap");
    copy_tree(&fixtures("universe-forms"), &dest);
    let mut uni = open(&dest, false).unwrap();
    let before: Vec<(String, u32)> = rebuild_book_index(&uni, "tidewatch")
        .unwrap()
        .scenes
        .iter()
        .map(|s| (s.scene_handle.clone(), s.scene_order))
        .collect();
    let e2 = handle_named(&uni, "tidewatch", "Night Watch");
    let recap = universe::create_item(
        &mut uni,
        "tidewatch",
        aa_ipc::ItemCreate {
            parent: Some(e2.clone()),
            item_type: "FILE".into(),
            class: "NOVEL".into(),
            layout: Some("DOCUMENT".into()),
            name: "Last time".into(),
            heading: Some("H3".into()),
        },
        false,
    )
    .unwrap();
    let mut work = universe::load_work(&uni, "tidewatch").unwrap();
    work.nodes.insert(
        recap.handle.clone(),
        aa_ipc::NodeMeta {
            role: Some(NodeRole::Recap),
            recap_of: Some(vec![handle_named(&uni, "tidewatch", "The Light Goes Out")]),
            ..aa_ipc::NodeMeta::default()
        },
    );
    universe::save_work(&mut uni, "tidewatch", work).unwrap();
    let after: Vec<(String, u32)> = rebuild_book_index(&uni, "tidewatch")
        .unwrap()
        .scenes
        .iter()
        .map(|s| (s.scene_handle.clone(), s.scene_order))
        .collect();
    assert_eq!(after, before);
    // Extract refuses the recap as a source.
    let rel = format!("books/tidewatch/content/{}.nwd", recap.handle);
    assert_eq!(
        universe::doc_role(&uni, &rel).unwrap(),
        Some(NodeRole::Recap)
    );
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn from_an_episode_still_resolves_after_a_story_reorder() {
    let dest = tmp("from-episode");
    copy_tree(&fixtures("universe-forms"), &dest);
    let mut uni = open(&dest, false).unwrap();
    let points = universe::story_points(&uni, "tidewatch").unwrap();
    let e3 = handle_named(&uni, "tidewatch", "Morning");
    let from_e3 = points.iter().find(|p| p.node == e3).unwrap();
    // The recap is not a slot, so Morning starts at Dawn.
    assert_eq!(
        from_e3.scene_handle,
        handle_named(&uni, "tidewatch", "Dawn")
    );
    assert!(
        from_e3.label.starts_with("Episode: Season One"),
        "{}",
        from_e3.label
    );
    // Move Morning to the front of the season in story order.
    let season = handle_named(&uni, "tidewatch", "Season One");
    universe::move_item(&mut uni, "tidewatch", &e3, &season, 0, false).unwrap();
    // "missing" applies from Dawn's handle, so it now holds from the first slot.
    let line = slice_line(&uni, "Dusk", None);
    assert!(line.contains("role: keeper"), "{line}");
    let line = slice_line(&uni, "Dawn", None);
    assert!(line.contains("role: missing"), "{line}");
    let index = get_book_index(&uni, "tidewatch").unwrap();
    assert_eq!(index.scenes[0].heading.as_deref(), Some("Dawn"));
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn installments_follow_release_order_and_toggles() {
    let dest = tmp("installments");
    copy_tree(&fixtures("universe-forms"), &dest);
    let uni = open(&dest, false).unwrap();
    let out = tmp("installments-out");
    let spec = |select, numbered, recap, notes, format| aa_ipc::InstallmentSpec {
        book_id: "tidewatch".into(),
        format,
        select,
        numbered_titles: numbered,
        recap_first: recap,
        author_notes: notes,
    };
    let written = universe::export_installments(
        &uni,
        &spec(
            aa_ipc::InstallmentSelect::Range { from: 1, to: 4 },
            true,
            true,
            true,
            aa_ipc::InstallmentFormat::Md,
        ),
        &out,
    )
    .unwrap();
    let names: Vec<String> = written
        .files
        .iter()
        .map(|f| {
            Path::new(f)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        names,
        [
            "001-the-light-goes-out.md",
            "002-night-watch.md",
            "003-before-the-storm.md",
            "004-morning.md"
        ]
    );
    assert_eq!(written.last_number, Some(4));
    let flashback = fs::read_to_string(out.join("003-before-the-storm.md")).unwrap();
    assert!(
        flashback.starts_with("## Episode 3: Before the Storm"),
        "{flashback}"
    );
    let first = fs::read_to_string(out.join("001-the-light-goes-out.md")).unwrap();
    assert!(
        !first.contains("%Story.hook"),
        "comments are stripped: {first}"
    );
    assert!(!first.contains("the lamp fails"));
    let morning = fs::read_to_string(out.join("004-morning.md")).unwrap();
    let recap_at = morning.find("Previously").unwrap();
    let dawn_at = morning.find("### Dawn").unwrap();
    assert!(recap_at < dawn_at, "recap first: {morning}");
    assert!(morning.contains("Thanks for reading"));

    // Toggles off: no recap, no author note, no number.
    let out2 = tmp("installments-off");
    universe::export_installments(
        &uni,
        &spec(
            aa_ipc::InstallmentSelect::Scheduled,
            false,
            false,
            false,
            aa_ipc::InstallmentFormat::Html,
        ),
        &out2,
    )
    .unwrap();
    let only = fs::read_to_string(out2.join("004-morning.html")).unwrap();
    assert!(only.contains("<h2>Morning</h2>"), "{only}");
    assert!(!only.contains("Previously"));
    assert!(!only.contains("Thanks for reading"));
    assert_eq!(
        fs::read_dir(&out2).unwrap().count(),
        1,
        "only the scheduled episode"
    );

    // Since the last export, as Word.
    let out3 = tmp("installments-since");
    let since = universe::export_installments(
        &uni,
        &spec(
            aa_ipc::InstallmentSelect::Since { after: 2 },
            false,
            false,
            false,
            aa_ipc::InstallmentFormat::Docx,
        ),
        &out3,
    )
    .unwrap();
    assert_eq!(since.files.len(), 2);
    assert!(out3.join("003-before-the-storm.docx").is_file());

    // Never into the replica.
    let inside = dest.join("exports");
    fs::create_dir_all(&inside).unwrap();
    let err = universe::export_installments(
        &uni,
        &spec(
            aa_ipc::InstallmentSelect::Range { from: 1, to: 1 },
            false,
            false,
            false,
            aa_ipc::InstallmentFormat::Txt,
        ),
        &inside,
    )
    .unwrap_err();
    assert!(matches!(err, universe::Error::PathEscape(_)), "{err}");
    close(&uni).unwrap();
    for d in [dest, out, out2, out3] {
        let _ = fs::remove_dir_all(d);
    }
}

#[test]
fn recap_sources_default_and_refuse_later_episodes() {
    let dest = tmp("recap-sources");
    copy_tree(&fixtures("universe-forms"), &dest);
    let mut uni = open(&dest, false).unwrap();
    let work = universe::load_work(&uni, "tidewatch").unwrap();
    let nodes = book_outline(&uni, "tidewatch").unwrap();
    let h = |n: &str| handle_named(&uni, "tidewatch", n);
    let (e1, e2, fb, e3, recap) = (
        h("The Light Goes Out"),
        h("Night Watch"),
        h("Before the Storm"),
        h("Morning"),
        h("Previously"),
    );
    // recapOf wins.
    let got = universe::recap_sources(&work, &nodes, &recap, &e3, None).unwrap();
    assert_eq!(got, [e2.clone(), fb.clone()]);
    // Explicit sources win over recapOf.
    let got = universe::recap_sources(&work, &nodes, &recap, &e3, Some(std::slice::from_ref(&e1)))
        .unwrap();
    assert_eq!(got, std::slice::from_ref(&e1));
    // Without recapOf: up to three episodes released just before.
    let got = universe::recap_sources(&work, &nodes, "0000000000000", &e3, None).unwrap();
    assert_eq!(got, [e1.clone(), e2.clone(), fb.clone()]);
    let got = universe::recap_sources(&work, &nodes, "0000000000000", &e2, None).unwrap();
    assert_eq!(got, std::slice::from_ref(&e1));
    // The flashback is released after Night Watch: refused for Night Watch.
    let err = universe::recap_sources(&work, &nodes, &recap, &e2, Some(std::slice::from_ref(&fb)))
        .unwrap_err();
    assert!(err.to_string().contains("released at or after"), "{err}");
    // The episode itself is not a source.
    assert!(
        universe::recap_sources(&work, &nodes, &recap, &e2, Some(std::slice::from_ref(&e2)))
            .is_err()
    );
    // Nothing before the first episode.
    assert!(universe::recap_sources(&work, &nodes, "0000000000000", &e1, None).is_err());

    // create_recap: a recap document as the episode's first child.
    let rel = universe::create_recap(&mut uni, "tidewatch", &e2).unwrap();
    assert_eq!(
        universe::doc_role(&uni, &rel).unwrap(),
        Some(NodeRole::Recap)
    );
    let outline = book_outline(&uni, "tidewatch").unwrap();
    let first_child = outline
        .iter()
        .find(|n| n.parent.as_deref() == Some(e2.as_str()))
        .unwrap();
    assert!(rel.ends_with(&format!("{}.nwd", first_child.handle)));
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

fn epub_text(path: &Path, name: &str) -> String {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut f = zip.by_name(name).unwrap();
    let mut s = String::new();
    f.read_to_string(&mut s).unwrap();
    s
}

fn epub_all(path: &Path) -> String {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        if f.name().unwrap().ends_with(".xhtml") {
            let mut s = String::new();
            f.read_to_string(&mut s).unwrap();
            out.push_str(&s);
        }
    }
    out
}

fn nav_titles(nav: &str) -> Vec<String> {
    nav.split("\">")
        .skip(1)
        .filter_map(|chunk| chunk.split("</a>").next())
        .filter(|t| !t.contains('<'))
        .map(str::to_string)
        .collect()
}

#[test]
fn form_aware_epub_short_story_collection_and_serial() {
    let dest = tmp("epub-forms");
    copy_tree(&fixtures("universe-forms"), &dest);
    let mut uni = open(&dest, false).unwrap();
    let out = tmp("epub-forms-out");

    // Short story: minimal navigation, one entry.
    let short = universe::export_epub(&mut uni, "salt-lines", &out, None).unwrap();
    let nav = epub_text(&short.epub, "OEBPS/nav.xhtml");
    assert_eq!(nav_titles(&nav).len(), 1, "{nav}");

    // Written as one: each story folder is a contents entry.
    let tales = universe::export_epub(&mut uni, "harbor-tales", &out, None).unwrap();
    let titles = nav_titles(&epub_text(&tales.epub, "OEBPS/nav.xhtml"));
    assert!(titles.contains(&"The Ferryman".to_string()), "{titles:?}");
    assert!(titles.contains(&"The Net Mender".to_string()), "{titles:?}");

    // Serial omnibus: Season is the part, episodes in release order, the
    // recap and author note left out.
    let serial = universe::export_epub(&mut uni, "tidewatch", &out, None).unwrap();
    let titles = nav_titles(&epub_text(&serial.epub, "OEBPS/nav.xhtml"));
    let episodes: Vec<&str> = titles
        .iter()
        .map(String::as_str)
        .filter(|t| {
            [
                "The Light Goes Out",
                "Night Watch",
                "Before the Storm",
                "Morning",
            ]
            .contains(t)
        })
        .collect();
    assert_eq!(
        episodes,
        [
            "The Light Goes Out",
            "Night Watch",
            "Before the Storm",
            "Morning"
        ]
    );
    assert!(titles.contains(&"Season One".to_string()), "{titles:?}");
    let all = epub_all(&serial.epub);
    assert!(
        !all.contains("The lamp went out and the keeper kept watch"),
        "recap excluded"
    );
    assert!(!all.contains("Thanks for reading"), "author note excluded");

    // Story order is the option: the flashback goes back to its outline slot.
    let mut work = universe::load_work(&uni, "tidewatch").unwrap();
    work.omnibus_order = Some(aa_ipc::OmnibusOrder::Story);
    universe::save_work(&mut uni, "tidewatch", work).unwrap();
    let story = universe::export_epub(&mut uni, "tidewatch", &out, None).unwrap();
    let titles = nav_titles(&epub_text(&story.epub, "OEBPS/nav.xhtml"));
    let episodes: Vec<&str> = titles
        .iter()
        .map(String::as_str)
        .filter(|t| {
            [
                "The Light Goes Out",
                "Night Watch",
                "Before the Storm",
                "Morning",
            ]
            .contains(t)
        })
        .collect();
    assert_eq!(
        episodes,
        [
            "The Light Goes Out",
            "Before the Storm",
            "Night Watch",
            "Morning"
        ]
    );

    // Each form's EPUB passes the pinned EPUBCheck when CI provides it.
    if let Ok(jar) = std::env::var("EPUBCHECK_JAR") {
        for file in [&short.epub, &tales.epub, &serial.epub, &story.epub] {
            let out = std::process::Command::new("java")
                .args(["-jar", &jar, "--quiet"])
                .arg(file)
                .output()
                .expect("java for EPUBCheck");
            assert!(
                out.status.success(),
                "EPUBCheck {}: {}{}",
                file.display(),
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    // The live outline never changes.
    let outline: Vec<String> = book_outline(&uni, "tidewatch")
        .unwrap()
        .into_iter()
        .filter(|n| n.level == Some(WorkLevelKind::Unit))
        .map(|n| n.name)
        .collect();
    assert_eq!(
        outline,
        [
            "The Light Goes Out",
            "Before the Storm",
            "Night Watch",
            "Morning"
        ]
    );
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn a_four_thousand_word_story_has_one_contents_entry() {
    let dest = tmp("interior-short");
    copy_tree(&fixtures("universe-forms"), &dest);
    let mut uni = open(&dest, false).unwrap();
    let low = handle_named(&uni, "salt-lines", "Low Water");
    let rel = format!("books/salt-lines/content/{low}.nwd");
    let read = universe::read_nwd(&uni, &rel).unwrap();
    let mut body = String::from("### Low Water\n\n");
    for p in 0..40 {
        body.push_str(&"tide ".repeat(100));
        body.push_str(&format!("end {p}.\n\n"));
    }
    universe::write_nwd(&mut uni, &rel, &body, &read.hash, false).unwrap();
    let out = tmp("interior-short-out");
    let written = universe::export_epub(&mut uni, "salt-lines", &out, None).unwrap();
    let titles = nav_titles(&epub_text(&written.epub, "OEBPS/nav.xhtml"));
    assert!(
        titles.len() <= 1,
        "a short story's ebook has one contents entry: {titles:?}"
    );
    let _ = fs::remove_dir_all(&out);
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn compiled_collection_compiles_members_in_place() {
    let dest = tmp("compiled");
    copy_tree(&fixtures("universe-forms"), &dest);
    let mut uni = open(&dest, false).unwrap();
    let out = tmp("compiled-out");
    let before = snapshot(&dest);

    // EPUB: front matter, then each member under its title, as contents entries.
    let written = universe::export_epub(&mut uni, "ember-stories", &out, None).unwrap();
    let titles = nav_titles(&epub_text(&written.epub, "OEBPS/nav.xhtml"));
    assert!(titles.contains(&"Salt Lines".to_string()), "{titles:?}");
    assert!(titles.contains(&"Ash (flash)".to_string()), "{titles:?}");
    let salt = titles.iter().position(|t| t == "Salt Lines").unwrap();
    let ash = titles.iter().position(|t| t == "Ash (flash)").unwrap();
    assert!(salt < ash, "members in order: {titles:?}");
    let all = epub_all(&written.epub);
    assert!(all.contains("These stories share one sea."), "front matter");
    assert!(all.contains("Low Water"), "member text");
    if let Ok(jar) = std::env::var("EPUBCHECK_JAR") {
        let status = std::process::Command::new("java")
            .args(["-jar", &jar, "--quiet"])
            .arg(&written.epub)
            .status()
            .unwrap();
        assert!(status.success(), "EPUBCheck compiled collection");
    }

    // Interchange compiles the members too.
    let md = universe::interchange_export_text(
        &uni,
        universe::InterchangeFormat::Md,
        &out,
        &["book:ember-stories".to_string()],
    )
    .unwrap();
    let text = fs::read_to_string(md).unwrap();
    let intro_at = text.find("These stories share one sea.").unwrap();
    let salt_at = text.find("# Salt Lines").unwrap();
    let ash_at = text.find("# Ash (flash)").unwrap();
    assert!(intro_at < salt_at && salt_at < ash_at, "{text}");

    // No file is copied or changed, including member attribution.
    assert_eq!(
        snapshot(&dest),
        before,
        "compiling copies nothing into the replica"
    );

    // Jobs started on the collection run against a member.
    assert_eq!(
        universe::job_book(&uni, "ember-stories").unwrap(),
        "salt-lines"
    );
    assert_eq!(universe::job_book(&uni, "tidewatch").unwrap(), "tidewatch");

    // A missing member is a warning, not a crash.
    let mut work = universe::load_work(&uni, "ember-stories").unwrap();
    work.members.push(aa_ipc::WorkMember {
        book_id: "gone".into(),
        title_override: None,
        extra: Default::default(),
    });
    universe::save_work(&mut uni, "ember-stories", work.clone()).unwrap();
    let again = universe::export_epub(&mut uni, "ember-stories", &out, None).unwrap();
    assert!(
        again
            .warnings
            .iter()
            .any(|w| w.contains("gone") && w.contains("left out")),
        "{:?}",
        again.warnings
    );
    // A collection cannot include itself.
    work.members.push(aa_ipc::WorkMember {
        book_id: "ember-stories".into(),
        title_override: None,
        extra: Default::default(),
    });
    assert!(universe::save_work(&mut uni, "ember-stories", work).is_err());
    close(&uni).unwrap();

    // An older build ignores work.json and opens a short valid 1.5 book.
    let project = nw_format::NwProject::open(dest.join("books/ember-stories")).unwrap();
    assert_eq!(project.tree.file_version, "1.5");
    assert!(project.tree.items.iter().any(|i| i.name == "Introduction"));
    let _ = fs::remove_dir_all(&dest);
    let _ = fs::remove_dir_all(&out);
}
