#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! CR, LF, and CRLF all import as the same line breaks.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::InterchangeImportSpec;
use universe::{
    close, create, interchange_import, list_docs, read_nwd, InterchangeFormat, OpenUniverse,
};

fn tmp(tag: &str) -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-nl-{tag}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn spec() -> InterchangeImportSpec {
    InterchangeImportSpec {
        place: "book".into(),
        book_id: None,
        parent: None,
        title: None,
        split_scenes: true,
        comp_type: Some("lore".into()),
    }
}

fn book_text(uni: &OpenUniverse, book: &str) -> String {
    list_docs(uni, book)
        .unwrap()
        .iter()
        .map(|doc| format!("[{}]\n{}", doc.name, read_nwd(uni, &doc.rel).unwrap().text))
        .collect::<Vec<_>>()
        .join("\n")
}

fn import_with(ending: &str, tag: &str) -> String {
    let dir = tmp(tag);
    let mut uni = create(&dir, "Ember Sea").unwrap();
    let src = dir.join("draft.txt");
    let body = [
        "Chapter 1",
        "The tide turned.",
        "She ran home.",
        "Chapter 2",
        "Gulls cried.",
    ]
    .join(ending)
        + ending;
    fs::write(&src, body).unwrap();
    let id = interchange_import(&mut uni, InterchangeFormat::Txt, &src, &spec())
        .unwrap()
        .book_id
        .unwrap();
    let text = book_text(&uni, &id);
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
    text
}

#[test]
fn cr_lf_and_crlf_import_the_same_book() {
    let lf = import_with("\n", "lf");
    let crlf = import_with("\r\n", "crlf");
    let cr = import_with("\r", "cr");
    assert!(lf.contains("She ran home."), "{lf}");
    assert!(!lf.contains("turned.She"), "{lf}");
    assert!(lf.contains("Chapter 1"), "{lf}");
    assert_eq!(crlf, lf, "CRLF differed from LF:\n{crlf}");
    assert_eq!(cr, lf, "CR differed from LF:\n{cr}");
}

#[test]
fn mixed_line_endings_keep_their_words() {
    let dir = tmp("mixed");
    let mut uni = create(&dir, "Ember Sea").unwrap();
    let src = dir.join("draft.txt");
    fs::write(
        &src,
        "Chapter 1\r\nThe tide turned.\rShe ran home.\nChapter 2\r\nGulls cried.\r",
    )
    .unwrap();
    let id = interchange_import(&mut uni, InterchangeFormat::Txt, &src, &spec())
        .unwrap()
        .book_id
        .unwrap();
    let text = book_text(&uni, &id);
    assert!(text.contains("She ran home."), "{text}");
    assert!(!text.contains("turned.She"), "{text}");
    assert!(text.contains("Gulls cried."), "{text}");
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
}
