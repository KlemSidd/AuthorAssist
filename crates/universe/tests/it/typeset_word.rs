#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! Word for typesetting tools (#563): read the written file back and check
//! each paragraph's style, the scene breaks, and the chapter page breaks.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use quick_xml::events::Event;
use quick_xml::Reader;
use universe::{close, interchange_export_text, open, InterchangeFormat};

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
    let dir = std::env::temp_dir().join(format!("aa-typeset-{tag}-{}-{n}", std::process::id()));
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

/// One paragraph read back: style id, an explicit "no page break", its
/// text, and the character styles of its runs.
#[derive(Debug, Clone, PartialEq)]
struct P {
    style: String,
    no_break: bool,
    text: String,
    char_styles: Vec<String>,
}

fn zip_part(path: &Path, name: &str) -> String {
    let file = fs::File::open(path).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

fn attr(e: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == key)
        .map(|a| a.value.to_string())
}

fn paragraphs(docx: &Path) -> Vec<P> {
    let xml = zip_part(docx, "word/document.xml");
    let mut reader = Reader::from_str(&xml);
    let mut out = Vec::new();
    let mut cur: Option<P> = None;
    let mut in_text = false;
    loop {
        match reader.read_event().unwrap() {
            Event::Start(e) | Event::Empty(e) => match e.name().as_ref() {
                "w:p" => {
                    cur = Some(P {
                        style: String::new(),
                        no_break: false,
                        text: String::new(),
                        char_styles: Vec::new(),
                    })
                }
                "w:pStyle" => cur.as_mut().unwrap().style = attr(&e, "w:val").unwrap(),
                "w:pageBreakBefore" => {
                    cur.as_mut().unwrap().no_break = attr(&e, "w:val").as_deref() == Some("0")
                }
                "w:rStyle" => cur
                    .as_mut()
                    .unwrap()
                    .char_styles
                    .push(attr(&e, "w:val").unwrap()),
                "w:br" => cur.as_mut().unwrap().text.push('\n'),
                "w:t" => in_text = true,
                _ => {}
            },
            Event::Text(t) if in_text => cur.as_mut().unwrap().text.push_str(&t),
            Event::GeneralRef(r) if in_text => {
                let ch = match &*r {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    other => panic!("entity {other}"),
                };
                cur.as_mut().unwrap().text.push_str(ch);
            }
            Event::End(e) => match e.name().as_ref() {
                "w:t" => in_text = false,
                "w:p" => out.push(cur.take().unwrap()),
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    out
}

/// Style id → (name, has a page break) from `word/styles.xml`.
fn styles(docx: &Path) -> Vec<(String, String, bool)> {
    let xml = zip_part(docx, "word/styles.xml");
    let mut reader = Reader::from_str(&xml);
    let mut out = Vec::new();
    let mut cur: Option<(String, String, bool)> = None;
    loop {
        match reader.read_event().unwrap() {
            Event::Start(e) | Event::Empty(e) => match e.name().as_ref() {
                "w:style" => cur = Some((attr(&e, "w:styleId").unwrap(), String::new(), false)),
                "w:name" => {
                    if let Some(c) = cur.as_mut() {
                        c.1 = attr(&e, "w:val").unwrap();
                    }
                }
                "w:pageBreakBefore" => {
                    if let Some(c) = cur.as_mut() {
                        c.2 = true;
                    }
                }
                _ => {}
            },
            Event::End(e) if e.name().as_ref() == "w:style" => out.push(cur.take().unwrap()),
            Event::Eof => break,
            _ => {}
        }
    }
    out
}

fn export(root: &Path, keys: &[&str], tag: &str) -> Vec<P> {
    let uni = open(root, false).unwrap();
    let dest = tmp(tag);
    let keys: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
    let path = interchange_export_text(&uni, InterchangeFormat::WordStyled, &dest, &keys).unwrap();
    close(&uni).unwrap();
    assert_eq!(path.extension().and_then(|e| e.to_str()), Some("docx"));
    let out = paragraphs(&path);
    let _ = fs::remove_dir_all(&dest);
    out
}

fn outline(paras: &[P]) -> Vec<(String, String)> {
    paras
        .iter()
        .map(|p| {
            let text = if p.style == "FirstParagraph" || p.style == "BodyText" {
                String::new()
            } else {
                p.text.clone()
            };
            (p.style.clone(), text)
        })
        .collect()
}

fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(s, t)| (s.to_string(), t.to_string()))
        .collect()
}

const NOVEL: &str = "\
# Part One

## Chapter One

>> In which the tide turns <<

> The sea remembers. <

### Arrival

First _line_ here.
Second line.

Then **bold** and ***both***.

%synopsis: left out
@pov: Mara

### Departure

After the scene.

* * *

After the stars.

#### A section heading

Still the same scene.

## Chapter Two

Plain start.

> A quote mid-chapter.

After the quote.
";

#[test]
fn a_novel_carries_one_style_per_role() {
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

    let paras = export(&root, &["book:the-wake"], "novel");
    assert_eq!(
        outline(&paras),
        pairs(&[
            ("Title", "The Wake"),
            ("PartTitle", "Part One"),
            ("ChapterTitle", "Chapter One"),
            ("ChapterSubtitle", "In which the tide turns"),
            ("Epigraph", "The sea remembers."),
            ("FirstParagraph", ""),
            ("BodyText", ""),
            ("SceneBreak", "*"),
            ("FirstParagraph", ""),
            ("SceneBreak", "*"),
            ("FirstParagraph", ""),
            ("BodyText", ""),
            ("ChapterTitle", "Chapter Two"),
            ("FirstParagraph", ""),
            ("BlockText", "A quote mid-chapter."),
            ("FirstParagraph", ""),
        ])
    );
    let first = &paras[5];
    assert_eq!(first.text, "First line here.\nSecond line.");
    assert_eq!(first.char_styles, ["Emphasis"]);
    assert_eq!(paras[6].char_styles, ["Strong", "BoldItalic"]);
    // Every chapter breaks the page through its style, not an override.
    assert!(paras.iter().all(|p| !p.no_break || p.style == "Title"));
    assert!(!paras
        .iter()
        .any(|p| p.text.contains("synopsis") || p.text.contains("Mara")));
    assert!(!paras.iter().any(|p| p.text.contains("section heading")));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn styles_are_named_and_chapters_break_the_page() {
    let root = tmp("styles");
    copy_tree(&fixtures("universe"), &root);
    let uni = open(&root, false).unwrap();
    let dest = tmp("styles-out");
    let path = interchange_export_text(
        &uni,
        InterchangeFormat::WordStyled,
        &dest,
        &["book:the-wake".to_string()],
    )
    .unwrap();
    close(&uni).unwrap();
    let styles = styles(&path);
    let named = |id: &str| styles.iter().find(|s| s.0 == id).cloned().unwrap();
    for (id, name, breaks) in [
        ("Title", "Title", true),
        ("PartTitle", "Part Title", true),
        ("ChapterTitle", "Chapter Title", true),
        ("ChapterSubtitle", "Chapter Subtitle", false),
        ("SceneBreak", "Scene Break", false),
        ("FirstParagraph", "First Paragraph", false),
        ("BodyText", "Body Text", false),
        ("Epigraph", "Epigraph", false),
        ("BlockText", "Block Text", false),
        ("FrontMatterHeading", "Front Matter Heading", true),
        ("BackMatterHeading", "Back Matter Heading", true),
        ("Emphasis", "Emphasis", false),
        ("Strong", "Strong", false),
        ("BoldItalic", "Bold Italic", false),
    ] {
        assert_eq!(
            named(id),
            (id.to_string(), name.to_string(), breaks),
            "{id}"
        );
    }
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&dest);
}

fn forms() -> PathBuf {
    let root = tmp("forms");
    copy_tree(&fixtures("universe-forms"), &root);
    root
}

#[test]
fn a_serial_omnibus_has_seasons_as_parts_and_episodes_in_release_order() {
    let root = forms();
    let paras = export(&root, &["book:tidewatch"], "serial");
    let headings: Vec<(String, String)> = outline(&paras)
        .into_iter()
        .filter(|(s, _)| s != "FirstParagraph" && s != "BodyText" && s != "SceneBreak")
        .collect();
    assert_eq!(
        headings,
        pairs(&[
            ("Title", "Tidewatch"),
            ("PartTitle", "Season One"),
            ("ChapterTitle", "The Light Goes Out"),
            ("ChapterTitle", "Night Watch"),
            ("ChapterTitle", "Before the Storm"),
            ("ChapterTitle", "Morning"),
        ])
    );
    // The recap and the author note are left out.
    let recap = fs::read_to_string(root.join("books/tidewatch/content/a03000000000b.nwd")).unwrap();
    let note = fs::read_to_string(root.join("books/tidewatch/content/a03000000000d.nwd")).unwrap();
    for skipped in [recap, note] {
        let line = skipped
            .lines()
            .rfind(|l| !l.trim().is_empty() && !l.starts_with('%') && !l.starts_with('#'))
            .unwrap()
            .to_string();
        assert!(!paras.iter().any(|p| p.text == line), "{line}");
    }
    // Each episode opens on its first scene with no break before it.
    for pair in paras.windows(2) {
        if pair[0].style == "ChapterTitle" {
            assert_ne!(pair[1].style, "SceneBreak");
        }
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_collection_gives_each_story_a_chapter() {
    let root = forms();
    let written = export(&root, &["book:harbor-tales"], "written");
    let headings: Vec<(String, String)> = outline(&written)
        .into_iter()
        .filter(|(s, _)| s != "FirstParagraph" && s != "BodyText")
        .collect();
    assert_eq!(
        headings,
        pairs(&[
            ("Title", "Harbor Tales"),
            ("ChapterTitle", "The Ferryman"),
            ("ChapterTitle", "The Net Mender"),
            ("SceneBreak", "*"),
        ])
    );

    let compiled = export(&root, &["book:ember-stories"], "compiled");
    let headings: Vec<(String, String)> = outline(&compiled)
        .into_iter()
        .filter(|(s, _)| s != "FirstParagraph" && s != "BodyText")
        .collect();
    assert_eq!(
        headings,
        pairs(&[
            ("Title", "Ember Sea Stories"),
            ("FrontMatterHeading", "Introduction"),
            ("ChapterTitle", "Salt Lines"),
            ("SceneBreak", "*"),
            ("ChapterTitle", "Ash (flash)"),
        ])
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_short_story_has_no_chapter_page_breaks() {
    let root = forms();
    let paras = export(&root, &["book:salt-lines"], "short");
    assert_eq!(
        outline(&paras),
        pairs(&[
            ("Title", "Salt Lines"),
            ("FirstParagraph", ""),
            ("SceneBreak", "*"),
            ("FirstParagraph", ""),
        ])
    );
    // A chapter heading in a short work keeps its style but not the page break.
    let doc = root.join("books/salt-lines/content/a010000000004.nwd");
    let text = fs::read_to_string(&doc).unwrap();
    fs::write(&doc, text.replace("### High Water", "## High Water")).unwrap();
    let paras = export(&root, &["book:salt-lines"], "short-chapter");
    let chapter = paras.iter().find(|p| p.style == "ChapterTitle").unwrap();
    assert_eq!(chapter.text, "High Water");
    assert!(chapter.no_break);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_picked_item_exports_alone_and_other_keys_are_refused() {
    let root = forms();
    // The second episode only: its chapter title, no book title, no part.
    let paras = export(&root, &["item:tidewatch:a030000000006"], "picked");
    assert_eq!(
        paras.first().map(|p| p.style.as_str()),
        Some("ChapterTitle")
    );
    assert_eq!(
        paras.first().map(|p| p.text.as_str()),
        Some("Before the Storm")
    );
    assert!(paras.first().is_some_and(|p| p.no_break));
    assert!(!paras
        .iter()
        .any(|p| p.style == "Title" || p.style == "PartTitle"));

    let uni = open(&root, false).unwrap();
    let dest = tmp("refused");
    let err = interchange_export_text(
        &uni,
        InterchangeFormat::WordStyled,
        &dest,
        &["comp-type:character".to_string()],
    );
    assert!(err.is_err());
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&dest);
}
