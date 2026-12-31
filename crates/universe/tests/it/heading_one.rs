#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! Heading 1 chapters import as chapters, and exports keep their prose.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::{ContactProfile, InterchangeImportSpec, ManuscriptSpec};
use universe::{
    book_flow, book_tree, close, create, create_book, export_manuscript, interchange_export_text,
    interchange_import, interchange_preview, read_nwd, write_nwd, InterchangeFormat, OpenUniverse,
};

fn tmp(tag: &str) -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-h1-{tag}-{}-{n}", std::process::id()));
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

fn office_text(path: &Path) -> String {
    if path
        .extension()
        .is_some_and(|ext| ext == "md" || ext == "txt" || ext == "html")
    {
        return fs::read_to_string(path).unwrap();
    }
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        out.push_str(&String::from_utf8_lossy(&bytes));
    }
    out
}

fn import_h1(tag: &str) -> (PathBuf, OpenUniverse, String) {
    let dir = tmp(tag);
    let mut uni = create(&dir, "Ember Sea").unwrap();
    let src = dir.join("novel.md");
    fs::write(
        &src,
        "# Chapter One\n\nThe tide turned.\n\n# Chapter Two\n\nGulls cried.\n\n# Chapter Three\n\nShe ran.\n",
    )
    .unwrap();
    let id = interchange_import(&mut uni, InterchangeFormat::Md, &src, &spec())
        .unwrap()
        .book_id
        .unwrap();
    (dir, uni, id)
}

#[test]
fn heading_one_chapters_preview_and_import() {
    let dir = tmp("preview");
    let mut uni = create(&dir, "Ember Sea").unwrap();
    let src = dir.join("novel.md");
    fs::write(
        &src,
        "# Chapter One\n\nThe tide turned.\n\n# Chapter Two\n\nGulls cried.\n\n# Chapter Three\n\nShe ran.\n",
    )
    .unwrap();
    let preview = interchange_preview(&uni, InterchangeFormat::Md, &src).unwrap();
    let words: u64 = preview.chapters.iter().map(|chapter| chapter.words).sum();
    assert_eq!(preview.chapters.len(), 3, "{preview:?}");
    assert!(words > 0, "{preview:?}");
    assert_eq!(preview.chapters[0].name, "Chapter One");
    assert_eq!(preview.chapters[1].name, "Chapter Two");
    assert_eq!(preview.chapters[2].name, "Chapter Three");
    let id = interchange_import(&mut uni, InterchangeFormat::Md, &src, &spec())
        .unwrap()
        .book_id
        .unwrap();
    let flow = book_flow(&uni, &[format!("book:{id}")]).unwrap();
    let text: String = flow
        .paras
        .iter()
        .flat_map(|para| para.lines.iter().flatten().map(|run| run.text.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(text.contains("Gulls cried"), "{text}");
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn heading_one_book_exports_its_prose() {
    let (dir, uni, id) = import_h1("export");
    let mut lost = Vec::new();
    for format in [
        InterchangeFormat::Md,
        InterchangeFormat::Docx,
        InterchangeFormat::WordStyled,
        InterchangeFormat::Idml,
        InterchangeFormat::Pandoc,
    ] {
        let dest = dir.join(format!("{format:?}"));
        fs::create_dir_all(&dest).unwrap();
        let path = interchange_export_text(&uni, format, &dest, &[format!("book:{id}")]).unwrap();
        if !office_text(&path).contains("Gulls cried") {
            lost.push(format!("{format:?}"));
        }
    }
    let spec = ManuscriptSpec {
        book_id: id,
        format: Default::default(),
        variant: Default::default(),
        end_mark: false,
    };
    let dest = dir.join("ms");
    fs::create_dir_all(&dest).unwrap();
    let path = export_manuscript(&uni, &spec, &ContactProfile::default(), &dest).unwrap();
    if !office_text(&path).contains("Gulls cried") {
        lost.push("manuscript".into());
    }
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(lost.is_empty(), "exported without the prose: {lost:?}");
}

#[test]
fn title_page_prose_is_kept_in_typeset_and_manuscript_exports() {
    let dir = tmp("title-prose");
    let mut uni = create(&dir, "Ember Sea").unwrap();
    let book = create_book(&mut uni, "Tidewater", "").unwrap();
    let title = book_tree(&uni, &book.id)
        .unwrap()
        .into_iter()
        .find(|item| item.heading.as_deref() == Some("H1"))
        .unwrap();
    let rel = title.rel.unwrap();
    let hash = read_nwd(&uni, &rel).unwrap().hash;
    write_nwd(
        &mut uni,
        &rel,
        "# Tidewater\n\nA line the title page still holds.\n",
        &hash,
        false,
    )
    .unwrap();
    let dest = dir.join("styled");
    fs::create_dir_all(&dest).unwrap();
    let styled = interchange_export_text(
        &uni,
        InterchangeFormat::WordStyled,
        &dest,
        &[format!("book:{}", book.id)],
    )
    .unwrap();
    assert!(
        office_text(&styled).contains("A line the title page still holds."),
        "{}",
        office_text(&styled)
    );
    let ms = dir.join("ms");
    fs::create_dir_all(&ms).unwrap();
    let path = export_manuscript(
        &uni,
        &ManuscriptSpec {
            book_id: book.id,
            format: Default::default(),
            variant: Default::default(),
            end_mark: false,
        },
        &ContactProfile::default(),
        &ms,
    )
    .unwrap();
    assert!(
        office_text(&path).contains("A line the title page still holds."),
        "{}",
        office_text(&path)
    );
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
}
