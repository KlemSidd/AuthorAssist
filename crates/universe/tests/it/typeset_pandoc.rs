#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! Pandoc Markdown (#566): the YAML header parses, and headings and scene
//! breaks fall where the manuscript has them.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use universe::{close, interchange_export_with, open, ExportOptions, InterchangeFormat};
use yaml_rust2::{Yaml, YamlLoader};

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
    let dir = std::env::temp_dir().join(format!("aa-pandoc-{tag}-{}-{n}", std::process::id()));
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

fn export(root: &Path, keys: &[&str], options: ExportOptions, tag: &str) -> (PathBuf, String) {
    let uni = open(root, false).unwrap();
    let dest = tmp(tag);
    let keys: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
    let path =
        interchange_export_with(&uni, InterchangeFormat::Pandoc, &dest, &keys, &options).unwrap();
    close(&uni).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let _ = fs::remove_dir_all(&dest);
    (path, text)
}

/// The YAML header and the Markdown after it.
fn split(text: &str) -> (Yaml, String) {
    let rest = text.strip_prefix("---\n").expect("header first");
    let end = rest.find("\n---\n").expect("header closed");
    let docs = YamlLoader::load_from_str(&rest[..end]).unwrap();
    (docs[0].clone(), rest[end + 5..].to_string())
}

/// The structural lines: headings, divs, and block quotes.
fn outline(body: &str) -> Vec<String> {
    body.lines()
        .filter(|l| l.starts_with('#') || l.starts_with(":::") || l.starts_with('>'))
        .map(str::to_string)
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

Then **bold** and ***both*** & <more>.

%synopsis: left out
@pov: Mara

### Departure

After the scene.

* * *

1984. It was cold.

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
fn a_novel_has_a_yaml_header_and_its_structure_in_place() {
    let root = novel();
    let (path, text) = export(
        &root,
        &["book:the-wake"],
        ExportOptions {
            language: Some("en-GB".into()),
            subtitle: Some("A \"Harbor\" Novel: Book *One*".into()),
            ..Default::default()
        },
        "novel",
    );
    assert_eq!(
        path.file_name().and_then(|n| n.to_str()),
        Some("the-wake.md")
    );

    let (meta, body) = split(&text);
    assert_eq!(meta["title"].as_str(), Some("The Wake"));
    // Pandoc reads metadata as Markdown: the escapes give back the text.
    assert_eq!(
        meta["subtitle"].as_str(),
        Some("A \"Harbor\" Novel: Book \\*One\\*")
    );
    assert_eq!(meta["author"][0].as_str(), Some("Test Author"));
    assert_eq!(meta["lang"].as_str(), Some("en-GB"));

    assert_eq!(
        outline(&body),
        [
            "# Part One",
            "## Chapter One",
            "::: chapter-subtitle",
            ":::",
            "::: epigraph",
            ":::",
            "::: scene-break",
            ":::",
            "::: scene-break",
            ":::",
            "## Chapter Two",
            "> A quote mid-chapter.",
        ]
    );
    assert!(body.contains("::: chapter-subtitle\nIn which the tide turns\n:::"));
    assert!(body.contains("::: epigraph\nThe sea remembers.\n:::"));
    assert!(body.contains("::: scene-break\n\\*\n:::"));
    assert!(body.contains("\nFirst *line* here.\\\nSecond line.\n"));
    assert!(body.contains("\nThen **bold** and ***both*** \\& \\<more\\>.\n"));
    assert!(body.contains("\n1984\\. It was cold.\n"));
    // The book title is the header's, not a heading; notes are left out.
    assert!(!body.contains("The Wake"));
    assert!(!body.contains("synopsis") && !body.contains("Mara"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn without_parts_chapters_are_top_level_and_matter_is_unnumbered() {
    let root = tmp("forms");
    copy_tree(&fixtures("universe-forms"), &root);

    let (_, text) = export(
        &root,
        &["book:ember-stories"],
        ExportOptions::default(),
        "compiled",
    );
    let (meta, body) = split(&text);
    assert_eq!(meta["title"].as_str(), Some("Ember Sea Stories"));
    assert_eq!(meta["lang"].as_str(), Some("en"));
    assert!(meta["subtitle"].is_badvalue());
    let headings: Vec<String> = outline(&body)
        .into_iter()
        .filter(|l| l.starts_with('#'))
        .collect();
    assert_eq!(
        headings,
        [
            "# Introduction {.unnumbered .front-matter}",
            "# Salt Lines",
            "# Ash (flash)",
        ]
    );

    // A serial in release order, seasons as parts, without recap or note.
    let (_, text) = export(
        &root,
        &["book:tidewatch"],
        ExportOptions::default(),
        "serial",
    );
    let (_, body) = split(&text);
    let headings: Vec<String> = outline(&body)
        .into_iter()
        .filter(|l| l.starts_with('#'))
        .collect();
    assert_eq!(
        headings,
        [
            "# Season One",
            "## The Light Goes Out",
            "## Night Watch",
            "## Before the Storm",
            "## Morning",
        ]
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn one_work_per_file_and_a_bad_language_is_refused() {
    let root = tmp("refused");
    copy_tree(&fixtures("universe-forms"), &root);
    let uni = open(&root, false).unwrap();
    let dest = tmp("refused-out");
    let two = interchange_export_with(
        &uni,
        InterchangeFormat::Pandoc,
        &dest,
        &["book:tidewatch".to_string(), "book:salt-lines".to_string()],
        &ExportOptions::default(),
    )
    .unwrap_err();
    assert_eq!(two.code(), "one-work");
    let lang = interchange_export_with(
        &uni,
        InterchangeFormat::Pandoc,
        &dest,
        &["book:tidewatch".to_string()],
        &ExportOptions {
            language: Some("not a tag".into()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(lang.code(), "invalid-language");
    let comp = interchange_export_with(
        &uni,
        InterchangeFormat::Pandoc,
        &dest,
        &["comp-type:character".to_string()],
        &ExportOptions::default(),
    );
    assert!(comp.is_err());
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&dest);
}
