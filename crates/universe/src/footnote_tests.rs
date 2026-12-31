//! Every export prints the words of a footnote and never its key (#663).

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::{
    ContactProfile, InstallmentFormat, InstallmentSelect, InstallmentSpec, ItemCreate,
    ManuscriptFormat, ManuscriptSpec, ManuscriptVariant, WorkPreset,
};

use crate::interchange::{export_text, InterchangeFormat};
use crate::open::{create, OpenUniverse};

/// Two documents use the key `n1` for different notes. The chapter heading
/// has a note, and one paragraph is only a note.
const CHAPTER: &str = "## Harbor[footnote:h1]\n\n_The tide[footnote:n1] turned._\n\n[footnote:n2]\n\n%Footnote.h1: A deep harbor.\n%Footnote.n1: The _neap_ tide.\n%Footnote.n2: Alone & small.\n";
const SCENE: &str = "### Dusk\n\nIt came back.[footnote:n1]\n\n%Footnote.n1: The spring tide.\n";
const WORDS: [&str; 5] = [
    "A deep harbor.",
    "neap",
    "Alone",
    "small.",
    "The spring tide.",
];
const KEYS: [&str; 4] = ["footnote:", "h1]", "n1]", "n2]"];

struct Book {
    dir: PathBuf,
    uni: OpenUniverse,
    id: String,
}

impl Book {
    fn new(tag: &str, preset: WorkPreset) -> Book {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-notes-{tag}-{}-{n}", std::process::id()));
        fs::create_dir_all(dir.join("out")).unwrap();
        let mut uni = create(&dir, "Ember").unwrap();
        let id = crate::book::create_work(&mut uni, "The Salt Lines", "", preset)
            .unwrap()
            .id;
        let tree = crate::items::tree(&uni, &id).unwrap();
        let first = |h: &str| tree.iter().find(|i| i.heading.as_deref() == Some(h));
        let scene = first("H3").unwrap();
        let mut book = Book { dir, uni, id };
        let chapter = match first("H2") {
            Some(chapter) => chapter.rel.clone().unwrap(),
            None => crate::items::create_item(
                &mut book.uni,
                &book.id,
                ItemCreate {
                    parent: scene.parent.clone(),
                    item_type: "FILE".into(),
                    class: "NOVEL".into(),
                    layout: Some("DOCUMENT".into()),
                    name: "Harbor".into(),
                    heading: Some("H2".into()),
                },
                false,
            )
            .unwrap()
            .rel
            .unwrap(),
        };
        book.write(&chapter, CHAPTER);
        book.write(scene.rel.as_deref().unwrap(), SCENE);
        book
    }

    fn write(&mut self, rel: &str, text: &str) {
        let hash = crate::nwd::read_nwd(&self.uni, rel).unwrap().hash;
        crate::nwd::write_nwd(&mut self.uni, rel, text, &hash, false).unwrap();
    }

    fn out(&self) -> PathBuf {
        self.dir.join("out")
    }

    fn export(&self, format: InterchangeFormat, name: &str) -> PathBuf {
        let keys = [format!("book:{}", self.id)];
        export_text(&self.uni, format, self.out().join(name), &keys).unwrap()
    }
}

impl Drop for Book {
    fn drop(&mut self) {
        let _ = crate::open::close(&self.uni);
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

fn check(text: &str) {
    for words in WORDS {
        assert!(text.contains(words), "{words} missing in {text}");
    }
    for key in KEYS {
        assert!(!text.contains(key), "{key} printed in {text}");
    }
}

/// A Word file with four linked notes, which the app's own import reads back.
fn check_docx(path: &Path) {
    let doc = part(path, "word/document.xml");
    let notes = part(path, "word/footnotes.xml");
    check(&notes);
    assert!(!doc.contains("footnote:"), "{doc}");
    for id in 1..=4 {
        assert!(doc.contains(&format!("<w:footnoteReference w:id=\"{id}\"/>")));
        assert!(notes.contains(&format!("<w:footnote w:id=\"{id}\">")));
    }
    assert!(!doc.contains("<w:footnoteReference w:id=\"5\"/>"));
    assert!(part(path, "[Content_Types].xml").contains("/word/footnotes.xml"));
    assert!(part(path, "word/_rels/document.xml.rels").contains("footnotes.xml"));
    assert!(part(path, "word/styles.xml").contains("FootnoteReference"));
    let back = crate::ix_office::to_markdown(path).unwrap();
    assert!(back.contains("The spring tide."), "{back}");
    assert_eq!(back.matches("%Footnote.").count(), 4, "{back}");
}

#[test]
fn typesetting_exports_write_real_footnotes() {
    let book = Book::new("typeset", WorkPreset::Novel);
    check_docx(&book.export(InterchangeFormat::WordStyled, "styled.docx"));

    let md = fs::read_to_string(book.export(InterchangeFormat::Pandoc, "pandoc.md")).unwrap();
    check(&md);
    assert!(md.contains("Harbor^[A deep harbor.]"), "{md}");
    assert!(
        md.contains("*The tide*^[The *neap* tide.] *turned.*"),
        "{md}"
    );
    assert!(md.contains("\n^[Alone \\& small.]\n"), "{md}");

    let idml = book.export(InterchangeFormat::Idml, "book.idml");
    let story = part(&idml, "Stories/Story_u_story.xml");
    check(&story);
    assert_eq!(story.matches("<Footnote>").count(), 4, "{story}");
    assert_eq!(story.matches("<?ACE 4?>").count(), 4, "{story}");
    assert!(part(&idml, "Resources/Styles.xml").contains("Footnote Text"));
}

#[test]
fn the_manuscript_writes_real_footnotes() {
    let book = Book::new("manuscript", WorkPreset::Novel);
    let export = |format| {
        let spec = ManuscriptSpec {
            book_id: book.id.clone(),
            format,
            variant: ManuscriptVariant::Modern,
            end_mark: true,
        };
        let profile = ContactProfile::default();
        crate::manuscript::export_manuscript(&book.uni, &spec, &profile, &book.out()).unwrap()
    };
    check_docx(&export(ManuscriptFormat::Docx));
    let odt = export(ManuscriptFormat::Odt);
    let content = part(&odt, "content.xml");
    check(&content);
    assert_eq!(content.matches("<text:note ").count(), 4, "{content}");
    let back = crate::ix_office::to_markdown(&odt).unwrap();
    assert_eq!(back.matches("%Footnote.").count(), 4, "{back}");
}

#[test]
fn installments_print_their_footnotes() {
    let book = Book::new("installments", WorkPreset::Serial);
    let export = |format| {
        let spec = InstallmentSpec {
            book_id: book.id.clone(),
            format,
            select: InstallmentSelect::Since { after: 0 },
            numbered_titles: true,
            recap_first: false,
            author_notes: false,
        };
        let done = crate::installment::export_installments(&book.uni, &spec, &book.out()).unwrap();
        PathBuf::from(&done.files[0])
    };
    for (format, number) in [
        (InstallmentFormat::Md, "It came back.[4]"),
        (InstallmentFormat::Txt, "It came back.[4]"),
        (InstallmentFormat::Html, "It came back.<sup>4</sup>"),
    ] {
        let text = fs::read_to_string(export(format)).unwrap();
        check(&text);
        assert!(text.contains(number), "{text}");
        assert!(text.contains("4. The spring tide."), "{text}");
    }
    check_docx(&export(InstallmentFormat::Docx));
}

#[test]
fn html_prints_notes_and_the_source_formats_keep_their_lines() {
    let book = Book::new("interchange", WorkPreset::Novel);
    let html = fs::read_to_string(book.export(InterchangeFormat::Html, "book.html")).unwrap();
    check(&html);
    assert!(html.contains("4. The spring tide."), "{html}");
    // These carry the `.nwd` text itself, comment lines and all, for import.
    for format in [InterchangeFormat::Txt, InterchangeFormat::Md] {
        let text = fs::read_to_string(book.export(format, "source")).unwrap();
        assert!(text.contains("[footnote:n2]"), "{text}");
        assert!(text.contains("%Footnote.n2: Alone & small."), "{text}");
    }
}
