#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable,
        clippy::indexing_slicing,
        clippy::get_unwrap,
    )
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use nw_format::{
    count_text, extract_balanced, extract_item, first_heading, format_toc, is_handle, scan_content,
    Error, ItemLayout, ItemType, NewBook, NwProject, NwdDocument, NwxTree, ProjectLock,
    FILE_VERSION, HEX_VERSION,
};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nw-1.5")
}

#[test]
fn source_pins_format_1_5() {
    let src = fs::read_to_string(fixtures().join("SOURCE.txt")).unwrap();
    assert!(src.contains("FileFormatSpec 1.5"));
    assert!(src.contains("fileRevision 6"));
}

#[test]
fn tiny_project_round_reads() {
    let project = NwProject::open(fixtures().join("tiny")).unwrap();
    assert_eq!(project.tree.file_version, FILE_VERSION);
    assert_eq!(project.tree.file_revision, Some(6));
    assert_eq!(
        project.tree.project.id.as_deref(),
        Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee")
    );
    assert_eq!(project.tree.project.name.as_deref(), Some("Tiny Book"));
    assert_eq!(project.tree.project.authors, ["Test Author"]);
    assert_eq!(project.tree.items.len(), 2);

    let root = project.tree.item("aaaaaaaaaaaaa").unwrap();
    assert_eq!(root.item_type, ItemType::Root);
    assert!(root.layout.is_none());
    assert_eq!(root.name, "Novel");

    let scene = project.tree.item("bbbbbbbbbbbbb").unwrap();
    assert_eq!(scene.item_type, ItemType::File);
    assert_eq!(scene.layout, Some(ItemLayout::Document));
    assert_eq!(scene.active, Some(true));
    assert_eq!(scene.meta.word_count, Some(3));

    assert_eq!(project.documents.len(), 1);
    assert_eq!(
        project.documents[0].recovery.name.as_deref(),
        Some("Opening")
    );
    assert!(project.documents[0].body.contains("Hello tiny world"));

    let lock = project.lock.as_ref().unwrap();
    assert_eq!(lock.os_or_app, "AuthorAssist");
    assert_eq!(project.toc.len(), 1);
    assert_eq!(project.toc[0].label, "Opening");
}

#[test]
fn sample_project_round_reads() {
    let project = NwProject::open(fixtures().join("sample")).unwrap();
    assert_eq!(project.tree.app_version.as_deref(), Some("Fixture 1.0"));
    assert_eq!(project.tree.file_version, "1.5");
    assert_eq!(project.tree.file_revision, Some(6));
    assert_eq!(
        project.tree.project.id.as_deref(),
        Some("b7e3c1a0-4d2f-4e91-9c8a-1f2e3d4c5b6a")
    );
    assert_eq!(project.tree.project.name.as_deref(), Some("Harbor Lights"));
    assert_eq!(project.tree.content.items, Some(9));
    assert_eq!(project.tree.items.len(), 9);
    assert_eq!(
        project
            .tree
            .items
            .iter()
            .filter(|i| i.item_type == ItemType::Root)
            .count(),
        3
    );
    assert!(project
        .tree
        .items
        .iter()
        .filter(|i| i.item_type == ItemType::Root)
        .all(|i| i.layout.is_none()));

    let scene = project.tree.item("4444444444444").unwrap();
    assert_eq!(scene.name, "Harbor Watch");
    assert_eq!(scene.layout, Some(ItemLayout::Document));
    assert_eq!(scene.meta.heading.as_deref(), Some("H3"));

    assert_eq!(project.documents.len(), 6);
    for doc in &project.documents {
        assert!(doc.handle.as_ref().is_some_and(|h| is_handle(h)));
    }

    let lock = project.lock.as_ref().unwrap();
    assert_eq!(lock.host, "ember-laptop");
    assert_eq!(lock.os_or_app, "Linux");

    assert!(!project.toc.is_empty());
    assert!(project.toc.iter().any(|e| e.label == "Harbor Watch"));
}

#[test]
fn nwx_bytes_are_not_mutated() {
    let path = fixtures().join("sample/nwProject.nwx");
    let on_disk = fs::read_to_string(&path).unwrap();
    let tree = NwxTree::read_file(&path).unwrap();
    assert_eq!(tree.raw, on_disk);
}

#[test]
fn nwd_bytes_are_not_mutated() {
    let path = fixtures().join("sample/content/4444444444444.nwd");
    let on_disk = fs::read_to_string(&path).unwrap();
    let doc = NwdDocument::read_file(&path).unwrap();
    assert_eq!(doc.raw, on_disk);
}

#[test]
fn refuses_non_1_5() {
    let xml = "<novelWriterXML fileVersion=\"1.4\"></novelWriterXML>";
    let err = NwxTree::parse(xml).unwrap_err();
    assert!(matches!(err, Error::UnsupportedFileVersion(v) if v == "1.4"));
}

#[test]
fn refuses_md_document() {
    let err = NwdDocument::read_file("foo.md").unwrap_err();
    assert!(matches!(err, Error::MdNotSupported));
}

#[test]
fn scan_content_refuses_md_in_folder() {
    let dir = tempfile_content_with_md();
    let err = scan_content(&dir).unwrap_err();
    assert!(matches!(err, Error::MdNotSupported));
}

fn tempfile_content_with_md() -> PathBuf {
    let dir = unique_temp("aa-nw-md");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("aaaaaaaaaaaaa.md"), "# no\n").unwrap();
    dir
}

fn unique_temp(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()))
}

fn copy_tree(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

#[test]
fn sample_toc_regenerates_layout() {
    let dir = unique_temp("aa-nw-toc");
    copy_tree(&fixtures().join("sample"), &dir);
    let mut project = NwProject::open(&dir).unwrap();
    project.write_toc().unwrap();
    let got = fs::read_to_string(dir.join("ToC.txt")).unwrap();
    let expected = fs::read_to_string(fixtures().join("sample/ToC.txt")).unwrap();
    assert_eq!(got, expected);
    assert_eq!(format_toc(&project.toc), expected);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mutate_one_name_preserves_settings_and_untouched_items() {
    let dir = unique_temp("aa-nw-rename");
    copy_tree(&fixtures().join("sample"), &dir);
    let original = fs::read_to_string(dir.join("nwProject.nwx")).unwrap();
    let mut project = NwProject::open(&dir).unwrap();
    let before_save = project.tree.project.save_count;
    project.rename_item("4444444444444", "A Watch").unwrap();

    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(leftovers.is_empty());

    let saved = fs::read_to_string(dir.join("nwProject.nwx")).unwrap();
    let reopened = NwProject::open(&dir).unwrap();
    assert_eq!(reopened.tree.item("4444444444444").unwrap().name, "A Watch");
    assert_eq!(
        reopened.tree.app_version.as_deref(),
        Some("Fixture 1.0"),
        "mutate must preserve existing appVersion"
    );
    assert_eq!(reopened.tree.hex_version.as_deref(), Some("0x01000000"));
    assert_eq!(reopened.tree.file_version, "1.5");
    assert_ne!(
        reopened.tree.time_stamp,
        NwxTree::parse(&original).unwrap().time_stamp
    );
    assert_eq!(reopened.tree.project.save_count, before_save.map(|n| n + 1));

    assert_eq!(
        extract_balanced(&original, "settings", None),
        extract_balanced(&saved, "settings", None)
    );
    assert_eq!(
        extract_balanced(&original, "autoReplace", None),
        extract_balanced(&saved, "autoReplace", None)
    );
    assert_eq!(
        extract_item(&original, "2222222222222"),
        extract_item(&saved, "2222222222222")
    );
    assert_eq!(
        extract_item(&original, "1111111111111"),
        extract_item(&saved, "1111111111111")
    );
    assert_eq!(
        extract_item(&original, "5555555555555"),
        extract_item(&saved, "5555555555555")
    );
    let changed = extract_item(&saved, "4444444444444").unwrap();
    assert!(changed.contains(">A Watch</name>"));
    assert!(!changed.contains(">Harbor Watch</name>"));
    assert!(changed.contains("charCount=\"286\""));
    assert_eq!(reopened.tree.content.novel_words, Some(84));
    assert_eq!(reopened.tree.content.notes_words, Some(23));
    assert!(!saved.contains("nwx_write_tree"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn nwd_write_updates_one_item_meta_and_totals() {
    let dir = unique_temp("aa-nw-nwd");
    copy_tree(&fixtures().join("tiny"), &dir);
    let original = fs::read_to_string(dir.join("nwProject.nwx")).unwrap();
    let mut project = NwProject::open(&dir).unwrap();
    let other = extract_item(&original, "aaaaaaaaaaaaa")
        .unwrap()
        .to_string();
    project
        .write_nwd("bbbbbbbbbbbbb", "### Opening\n\nHello tiny world.\n")
        .unwrap();

    let saved = fs::read_to_string(dir.join("nwProject.nwx")).unwrap();
    assert_eq!(extract_item(&saved, "aaaaaaaaaaaaa").unwrap(), other);
    let scene = project.tree.item("bbbbbbbbbbbbb").unwrap();
    let counts = count_text("### Opening\n\nHello tiny world.\n");
    assert_eq!(scene.meta.word_count, Some(counts.words));
    assert_eq!(scene.meta.char_count, Some(counts.chars));
    assert_eq!(scene.meta.para_count, Some(counts.paras));
    assert_eq!(scene.meta.heading.as_deref(), Some("H3"));
    assert_eq!(scene.meta.cursor_pos, Some(0));
    assert_eq!(project.tree.content.novel_words, Some(counts.words));
    assert_eq!(project.tree.content.notes_words, Some(0));

    let disk = fs::read_to_string(dir.join("content/bbbbbbbbbbbbb.nwd")).unwrap();
    assert!(disk.starts_with("%%~name: Opening\n"));
    assert!(disk.contains("%%~path: aaaaaaaaaaaaa/bbbbbbbbbbbbb\n"));
    assert!(disk.contains("%%~kind: NOVEL/DOCUMENT\n"));
    assert!(!disk.contains('\r'));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn create_new_book_goldens() {
    let dir = unique_temp("aa-nw-create");
    let project = NwProject::create(
        &dir,
        NewBook {
            name: "Ember Sea".into(),
            author: Some("Mara".into()),
            timestamp: Some("2026-09-02 12:00:00".into()),
            scene_name: Some("Opening".into()),
            seed: nw_format::SeedLayout::Novel,
        },
    )
    .unwrap();
    assert_eq!(project.tree.file_version, FILE_VERSION);
    assert_eq!(project.tree.file_revision, Some(6));
    assert_eq!(project.tree.hex_version.as_deref(), Some(HEX_VERSION));
    assert!(project
        .tree
        .app_version
        .as_deref()
        .unwrap()
        .starts_with("AuthorAssist "));
    assert_eq!(
        project.tree.time_stamp.as_deref(),
        Some("2026-09-02 12:00:00")
    );
    assert!(project.tree.project.id.as_ref().unwrap().contains('-'));
    assert_eq!(project.tree.project.name.as_deref(), Some("Ember Sea"));
    assert_eq!(project.tree.project.authors, ["Mara"]);
    assert!(!project.tree.raw.contains("<title>"));
    assert_eq!(project.tree.items.len(), 4);
    let root = project
        .tree
        .items
        .iter()
        .find(|i| i.item_type == ItemType::Root)
        .unwrap();
    assert!(root.layout.is_none());
    assert!(!extract_item(&project.tree.raw, &root.handle)
        .unwrap()
        .contains("layout="));
    let title = project
        .tree
        .items
        .iter()
        .find(|i| i.meta.heading.as_deref() == Some("H1"))
        .unwrap();
    assert_eq!(title.parent.as_deref(), Some(root.handle.as_str()));
    assert_eq!(title.order, 0);
    let chapter = project
        .tree
        .items
        .iter()
        .find(|i| i.meta.heading.as_deref() == Some("H2"))
        .unwrap();
    assert_eq!(chapter.parent.as_deref(), Some(root.handle.as_str()));
    let file = project
        .tree
        .items
        .iter()
        .find(|i| i.meta.heading.as_deref() == Some("H3"))
        .unwrap();
    assert_eq!(file.layout, Some(ItemLayout::Document));
    assert_eq!(file.name, "Opening");
    assert_eq!(file.parent.as_deref(), Some(chapter.handle.as_str()));
    assert!(project.tree.raw.contains("key=\"s000001\""));
    assert!(project.tree.raw.contains("key=\"s000006\""));
    assert!(project.tree.raw.contains("key=\"i000003\""));
    assert!(project.tree.raw.contains("color=\"#777777\""));

    let nwd = fs::read_to_string(dir.join("content").join(format!("{}.nwd", file.handle))).unwrap();
    assert!(nwd.contains("%%~name: Opening\n"));
    assert!(nwd.contains("### Opening\n"));
    assert!(!nwd.contains('\r'));
    assert_eq!(project.toc.len(), 3);
    assert_eq!(project.toc[2].label, "Opening");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sample_scene_counts_match_nwx_meta() {
    let path = fixtures().join("sample/content/4444444444444.nwd");
    let doc = NwdDocument::read_file(&path).unwrap();
    let counts = count_text(&doc.body);
    assert_eq!(first_heading(&doc.body), "H3");
    assert_eq!(counts.words, 53);
    assert_eq!(counts.chars, 286);
    assert_eq!(counts.paras, 2);
}

#[test]
fn lock_fixture_four_fields() {
    let lock = ProjectLock::read_file(fixtures().join("sample/nwProject.lock")).unwrap();
    assert_eq!(lock.host, "ember-laptop");
    assert_eq!(lock.unix_secs, "1756800000");
}
