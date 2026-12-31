#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! Import keeps source order around headings, and `#word` stays prose.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::InterchangeImportSpec;
use universe::{
    close, create, create_book, interchange_import, list_docs, read_nwd, InterchangeFormat,
    OpenUniverse,
};

fn tmp(tag: &str) -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-imp-{tag}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn spec(place: &str, book: &str) -> InterchangeImportSpec {
    InterchangeImportSpec {
        place: place.into(),
        book_id: Some(book.into()),
        parent: None,
        title: None,
        split_scenes: false,
        comp_type: Some("lore".into()),
    }
}

fn imported_text(uni: &OpenUniverse, rels: &[String]) -> String {
    rels.iter()
        .filter(|rel| !rel.starts_with("compendium/"))
        .map(|rel| read_nwd(uni, rel).unwrap().text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn source_lines_in_order(imported: &str, lines: &[&str]) {
    let mut at = 0usize;
    for line in lines {
        let found = imported[at..]
            .find(line)
            .unwrap_or_else(|| panic!("missing {line:?} in:\n{imported}"));
        at += found + line.len();
    }
}

fn import_into(
    tag: &str,
    name: &str,
    text: &str,
    format: InterchangeFormat,
    place: &str,
) -> (PathBuf, OpenUniverse, String) {
    let dir = tmp(tag);
    let mut uni = create(&dir, "Ember Sea").unwrap();
    let book = create_book(&mut uni, "Tidewater", "").unwrap();
    let src = dir.join(name);
    fs::write(&src, text).unwrap();
    let out = interchange_import(&mut uni, format, &src, &spec(place, &book.id)).unwrap();
    let all = imported_text(&uni, &out.rels);
    (dir, uni, all)
}

#[test]
fn txt_hashtag_stays_prose_and_keeps_order() {
    let text = "First, Mara cut the rope.\n\nThen her phone lit up.\n\n#blessed, her brother had posted.\n\nLast, she threw it in the harbor.\n";
    let (dir, uni, all) = import_into(
        "hash",
        "seven.txt",
        text,
        InterchangeFormat::Txt,
        "chapters",
    );
    source_lines_in_order(
        &all,
        &[
            "First, Mara cut the rope.",
            "Then her phone lit up.",
            "#blessed, her brother had posted.",
            "Last, she threw it in the harbor.",
        ],
    );
    assert!(
        !all.contains("## blessed"),
        "hashtag became a heading:\n{all}"
    );
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn text_before_a_title_stays_first() {
    let text =
        "First, a letter found in the wreck.\n\n# The Tide\n\nLast, she threw it in the harbor.\n";
    let (dir, uni, all) = import_into("title", "tide.md", text, InterchangeFormat::Md, "chapter");
    assert!(all.contains("The Tide"), "{all}");
    source_lines_in_order(
        &all,
        &[
            "First, a letter found in the wreck.",
            "Last, she threw it in the harbor.",
        ],
    );
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn one_scene_keeps_chapter_titles() {
    let text = "## The Long Night\n\nOne.\n\n## The Short Morning\n\nTwo.\n";
    let (dir, uni, all) = import_into("scene", "two.md", text, InterchangeFormat::Md, "scene");
    source_lines_in_order(
        &all,
        &["The Long Night", "One.", "The Short Morning", "Two."],
    );
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn imported_book_docs_keep_every_source_line() {
    let dir = tmp("book-lines");
    let mut uni = create(&dir, "Ember Sea").unwrap();
    let book = create_book(&mut uni, "Tidewater", "").unwrap();
    let src = dir.join("seven.txt");
    let text = "First, Mara cut the rope.\n\nThen her phone lit up.\n\n#blessed, her brother had posted.\n\nLast, she threw it in the harbor.\n";
    fs::write(&src, text).unwrap();
    interchange_import(
        &mut uni,
        InterchangeFormat::Txt,
        &src,
        &spec("chapters", &book.id),
    )
    .unwrap();
    let joined = list_docs(&uni, &book.id)
        .unwrap()
        .iter()
        .map(|doc| read_nwd(&uni, &doc.rel).unwrap().text)
        .collect::<Vec<_>>()
        .join("\n");
    source_lines_in_order(
        &joined,
        &[
            "First, Mara cut the rope.",
            "#blessed, her brother had posted.",
            "Last, she threw it in the harbor.",
        ],
    );
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
}
