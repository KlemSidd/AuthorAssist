#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! IDML for InDesign, Affinity Publisher, and DesignCraft (#564): read the
//! package back with `craft-idml` and check each paragraph's style, the text
//! order, the page size, and the one text frame that holds the story.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use craft_idml::model::{spreads, stories, ItemKind};
use craft_idml::{Local, Package, Props};
use universe::{
    book_flow, close, interchange_export_with, open, BookRole, ExportOptions, InterchangeFormat,
    PageSize,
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
    let dir = std::env::temp_dir().join(format!("aa-idml-{tag}-{}-{n}", std::process::id()));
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

/// One paragraph read back: style name, `StartParagraph` override, text
/// (a forced line break as `\n`), and the character styles of its ranges.
#[derive(Debug, Clone, PartialEq)]
struct P {
    style: String,
    start: Option<String>,
    text: String,
    char_styles: Vec<String>,
}

/// The package read back: its paragraphs, page size in points, and the
/// paragraph styles of `Styles.xml` as (name, StartParagraph).
struct Read {
    paras: Vec<P>,
    page: (f64, f64),
    styles: Vec<(String, Option<String>)>,
    char_style_names: Vec<String>,
}

fn read(path: &Path) -> Read {
    let bytes = fs::read(path).unwrap();
    assert!(craft_idml::is_idml(&bytes));
    let doc = Package::open(&bytes).unwrap().document().unwrap();
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);

    let all = stories(&doc.top);
    assert_eq!(all.len(), 1, "one threaded story");
    let story = &all[0];
    let story_id = story.values.get("Self").unwrap().to_string();

    // One text frame on the first page holds the story.
    let spreads = spreads(&doc);
    let frames: Vec<_> = spreads
        .iter()
        .flat_map(|s| s.all_items())
        .filter(|(item, _)| item.kind == ItemKind::TextFrame)
        .collect();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].0.parent_story(), Some(story_id.as_str()));

    let strip = |s: &str| s.strip_prefix("ParagraphStyle/").unwrap_or(s).to_string();
    let paras = story
        .paragraphs()
        .into_iter()
        .map(|range| {
            let text = range
                .text(|_| None)
                .trim_end_matches('\n')
                .replace('\u{2028}', "\n");
            P {
                style: strip(range.paragraph_style().unwrap()),
                start: range.values.get("StartParagraph").map(str::to_string),
                text,
                char_styles: range
                    .characters()
                    .into_iter()
                    .filter_map(|c| c.character_style())
                    .filter(|s| !s.contains("[No character style]"))
                    .map(|s| s.strip_prefix("CharacterStyle/").unwrap_or(s).to_string())
                    .collect(),
            }
        })
        .collect();

    let pref = doc
        .top
        .iter()
        .find(|e| e.name == "DocumentPreference")
        .unwrap();
    let page = (
        pref.num("PageWidth").unwrap(),
        pref.num("PageHeight").unwrap(),
    );

    let mut styles = Vec::new();
    let mut char_style_names = Vec::new();
    for group in doc.top.iter() {
        for style in group.find_all(Local("ParagraphStyle")) {
            styles.push((
                style.attr("Name").unwrap().to_string(),
                style.attr("StartParagraph").map(str::to_string),
            ));
        }
        for style in group.find_all(Local("CharacterStyle")) {
            char_style_names.push(style.attr("Name").unwrap().to_string());
        }
    }
    Read {
        paras,
        page,
        styles,
        char_style_names,
    }
}

fn export(root: &Path, keys: &[&str], page: Option<PageSize>, tag: &str) -> Read {
    let uni = open(root, false).unwrap();
    let dest = tmp(tag);
    let keys: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
    let path = interchange_export_with(
        &uni,
        InterchangeFormat::Idml,
        &dest,
        &keys,
        &ExportOptions {
            page,
            ..Default::default()
        },
    )
    .unwrap();
    close(&uni).unwrap();
    assert_eq!(path.extension().and_then(|e| e.to_str()), Some("idml"));
    let out = read(&path);
    let _ = fs::remove_dir_all(&dest);
    out
}

const NOVEL: &str = "\
# Part One

## Chapter One

>> In which the tide turns <<

> The sea remembers. <

### Arrival

First _line_ here.
Second line.

Then **bold** and ***both*** & <more>.

%synopsis: left out
@pov: Mara

### Departure

After the scene.

* * *

After the stars.

## Chapter Two

Plain start.

> A quote mid-chapter.

After the quote.
";

fn novel() -> PathBuf {
    let root = tmp("novel");
    copy_tree(&fixtures("universe"), &root);
    let doc = root.join("books/the-wake/content/bbbbbbbbbbbbb.nwd");
    let head: String = fs::read_to_string(&doc)
        .unwrap()
        .lines()
        .take_while(|l| l.starts_with("%%~"))
        .map(|l| format!("{l}\n"))
        .collect();
    fs::write(&doc, format!("{head}{NOVEL}")).unwrap();
    root
}

#[test]
fn each_role_carries_its_style_in_manuscript_order() {
    let root = novel();
    let read = export(&root, &["book:the-wake"], None, "novel");

    // The same paragraphs, roles, and text as the book's structure.
    let uni = open(&root, false).unwrap();
    let flow = book_flow(&uni, &["book:the-wake".to_string()]).unwrap();
    close(&uni).unwrap();
    let expected: Vec<(String, String)> = flow
        .paras
        .iter()
        .map(|p| (p.role.style_name().to_string(), p.text()))
        .collect();
    let got: Vec<(String, String)> = read
        .paras
        .iter()
        .map(|p| (p.style.clone(), p.text.clone()))
        .collect();
    assert_eq!(got, expected);

    let styles: Vec<&str> = read.paras.iter().map(|p| p.style.as_str()).collect();
    assert_eq!(
        styles,
        [
            "Title",
            "Part Title",
            "Chapter Title",
            "Chapter Subtitle",
            "Epigraph",
            "First Paragraph",
            "Body Text",
            "Scene Break",
            "First Paragraph",
            "Scene Break",
            "First Paragraph",
            "Chapter Title",
            "First Paragraph",
            "Block Text",
            "First Paragraph",
        ]
    );
    assert_eq!(read.paras[5].text, "First line here.\nSecond line.");
    assert_eq!(read.paras[5].char_styles, ["Emphasis"]);
    assert_eq!(read.paras[6].text, "Then bold and both & <more>.");
    assert_eq!(read.paras[6].char_styles, ["Strong", "Bold Italic"]);
    // Only the first paragraph of the file turns its page break off.
    let overrides: Vec<(&str, &str)> = read
        .paras
        .iter()
        .filter_map(|p| Some((p.style.as_str(), p.start.as_deref()?)))
        .collect();
    assert_eq!(overrides, [("Title", "Anywhere")]);
    assert!(!read
        .paras
        .iter()
        .any(|p| p.text.contains("synopsis") || p.text.contains("Mara")));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn styles_are_named_and_the_page_size_comes_from_the_export() {
    let root = novel();
    let read = export(&root, &["book:the-wake"], None, "default-size");
    assert_eq!(read.page, (432.0, 648.0), "6 x 9 in by default");
    for role in BookRole::ALL {
        let (name, start) = read
            .styles
            .iter()
            .find(|(n, _)| n == role.style_name())
            .unwrap_or_else(|| panic!("{role:?}"));
        let breaks = start.as_deref() == Some("NextPage");
        assert_eq!(breaks, role.starts_page(), "{name}");
    }
    for name in ["Emphasis", "Strong", "Bold Italic", "Strikethrough"] {
        assert!(read.char_style_names.iter().any(|n| n == name), "{name}");
    }

    let small = PageSize {
        width_in: 5.0,
        height_in: 8.0,
    };
    let read = export(&root, &["book:the-wake"], Some(small), "5x8");
    assert_eq!(read.page, (360.0, 576.0));

    let uni = open(&root, false).unwrap();
    let dest = tmp("bad-size");
    for bad in [(1.0, 9.0), (6.0, 30.0), (f64::NAN, 9.0)] {
        let err = interchange_export_with(
            &uni,
            InterchangeFormat::Idml,
            &dest,
            &["book:the-wake".to_string()],
            &ExportOptions {
                page: Some(PageSize {
                    width_in: bad.0,
                    height_in: bad.1,
                }),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.code(), "invalid-page-size");
    }
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn form_rules_match_the_word_export() {
    let root = tmp("forms");
    copy_tree(&fixtures("universe-forms"), &root);

    // A serial in release order, without its recap and author note.
    let serial = export(&root, &["book:tidewatch"], None, "serial");
    let headings: Vec<(&str, &str)> = serial
        .paras
        .iter()
        .filter(|p| p.style.ends_with("Title"))
        .map(|p| (p.style.as_str(), p.text.as_str()))
        .collect();
    assert_eq!(
        headings,
        [
            ("Title", "Tidewatch"),
            ("Part Title", "Season One"),
            ("Chapter Title", "The Light Goes Out"),
            ("Chapter Title", "Night Watch"),
            ("Chapter Title", "Before the Storm"),
            ("Chapter Title", "Morning"),
        ]
    );

    // A short story's chapter keeps its style but not the page break.
    let doc = root.join("books/salt-lines/content/a010000000004.nwd");
    let text = fs::read_to_string(&doc).unwrap();
    fs::write(&doc, text.replace("### High Water", "## High Water")).unwrap();
    let short = export(&root, &["book:salt-lines"], None, "short");
    let chapter = short
        .paras
        .iter()
        .find(|p| p.style == "Chapter Title")
        .unwrap();
    assert_eq!(chapter.text, "High Water");
    assert_eq!(chapter.start.as_deref(), Some("Anywhere"));

    // Compendium keys are not part of a typeset book.
    let uni = open(&root, false).unwrap();
    let dest = tmp("refused");
    assert!(interchange_export_with(
        &uni,
        InterchangeFormat::Idml,
        &dest,
        &["comp-type:character".to_string()],
        &ExportOptions::default(),
    )
    .is_err());
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&dest);
}
