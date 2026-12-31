#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! Form feed and vertical tab must not make invalid XML.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::InterchangeImportSpec;
use quick_xml::Reader;
use universe::{
    book_tree, close, create, create_book, export_epub, interchange_export_text,
    interchange_import, rename_item, InterchangeFormat,
};

fn tmp(tag: &str) -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-xml-{tag}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn spec(place: &str, book: Option<&str>) -> InterchangeImportSpec {
    InterchangeImportSpec {
        place: place.into(),
        book_id: book.map(str::to_string),
        parent: None,
        title: None,
        split_scenes: true,
        comp_type: Some("lore".into()),
    }
}

fn assert_xml(label: &str, data: &[u8]) {
    let text = std::str::from_utf8(data).unwrap_or("");
    assert_eq!(
        forbidden_controls(text),
        0,
        "{label} contains characters XML 1.0 forbids"
    );
    let mut reader = Reader::from_reader(data);
    reader.config_mut().check_end_names = true;
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(quick_xml::events::Event::Eof) => break,
            Ok(_) => {}
            Err(err) => panic!("{label} not well-formed: {err}"),
        }
        buf.clear();
    }
}

fn assert_zip_xml(path: &Path) {
    let file = fs::File::open(path).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().to_string();
        if !(name.ends_with(".xml") || name.ends_with(".xhtml")) {
            continue;
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        assert_xml(&format!("{} {name}", path.display()), &data);
    }
}

fn forbidden_controls(text: &str) -> usize {
    text.chars()
        .filter(|c| c.is_control() && !"\n\r\t".contains(*c))
        .count()
}

#[test]
fn form_feed_exports_are_well_formed() {
    let dir = tmp("ff");
    let mut uni = create(&dir, "Ember Sea").unwrap();
    let src = dir.join("draft.txt");
    fs::write(
        &src,
        "Chapter 1\n\nThe tide turned.\n\u{c}\nShe ran home.\u{b}Then slept.\n",
    )
    .unwrap();
    let id = interchange_import(&mut uni, InterchangeFormat::Txt, &src, &spec("book", None))
        .unwrap()
        .book_id
        .unwrap();
    let imported = universe::list_docs(&uni, &id)
        .unwrap()
        .iter()
        .map(|doc| universe::read_nwd(&uni, &doc.rel).unwrap().text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(imported.contains("She ran home."), "{imported}");
    assert!(imported.contains("Then slept."), "{imported}");
    assert!(!imported.contains("homeThen"), "{imported}");
    let keys = [format!("book:{id}")];
    let out = dir.join("out");
    fs::create_dir_all(&out).unwrap();
    for (format, name) in [
        (InterchangeFormat::Docx, "a.docx"),
        (InterchangeFormat::Odt, "a.odt"),
        (InterchangeFormat::WordStyled, "styled.docx"),
        (InterchangeFormat::Idml, "a.idml"),
    ] {
        let path = interchange_export_text(&uni, format, out.join(name), &keys).unwrap();
        assert_zip_xml(&path);
    }
    export_epub(&mut uni, &id, &out, Some("en")).unwrap();
    let epub = fs::read_dir(&out)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "epub"))
        .unwrap();
    assert_zip_xml(&epub);
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_book_outline_stays_valid_xml() {
    let dir = tmp("ctl");
    let mut uni = create(&dir, "Ember Sea").unwrap();
    let book = create_book(&mut uni, "The Wake", "").unwrap();
    let src = dir.join("x.txt");
    fs::write(&src, "Chapter 1: The \u{c}Tide\n\nText.\n").unwrap();
    interchange_import(
        &mut uni,
        InterchangeFormat::Txt,
        &src,
        &spec("chapters", Some(&book.id)),
    )
    .unwrap();
    let nwx = uni.root().join("books/the-wake/nwProject.nwx");
    let raw = fs::read_to_string(&nwx).unwrap();
    assert_eq!(forbidden_controls(&raw), 0, "{raw}");
    assert_xml("nwProject.nwx", raw.as_bytes());
    let scene = book_tree(&uni, &book.id)
        .unwrap()
        .into_iter()
        .find(|item| item.heading.as_deref() == Some("H3"))
        .unwrap();
    rename_item(&mut uni, &book.id, &scene.handle, "The \u{c}Tide", false).unwrap();
    let raw = fs::read_to_string(&nwx).unwrap();
    assert_eq!(forbidden_controls(&raw), 0, "{raw}");
    assert_xml("nwProject.nwx", raw.as_bytes());
    assert!(book_tree(&uni, &book.id).unwrap().len() > 1);
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
}
