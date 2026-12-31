//! Standard manuscript format (Shunn modern / classic) for one work, as DOCX
//! or ODT. The contact block comes from the app-data profile passed in by
//! the caller (FDD7); nothing here reads or writes a profile in the replica.
//! The file is written outside the replica.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use aa_ipc::{
    ContactProfile, ManuscriptFormat, ManuscriptSpec, ManuscriptVariant, NodeRole, WorkLevelKind,
    WorkMeta,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::docx_notes::DocxNotes;
use crate::error::{Error, Result};
use crate::id::slugify;
use crate::interchange::dest_inside_replica;
use crate::open::OpenUniverse;
use crate::prose::{self, xml_escape, Block, Run};
use crate::work::{book_outline, counted_words, find_book, OutlineNode};

/// Word count shown on page one: nearest 100, or nearest 500 at 17,500
/// words or more (Shunn).
pub fn rounded_words(words: u64) -> u64 {
    let step = if words >= 17_500 { 500 } else { 100 };
    ((words + step / 2) / step) * step
}

/// One line of the manuscript.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Line {
    /// Starts a new page with a centered heading (a novel's chapter).
    Chapter(Vec<Run>),
    /// Centered `#`.
    SceneBreak,
    Para(Vec<Vec<Run>>),
}

fn excluded(role: Option<NodeRole>) -> bool {
    matches!(
        role,
        Some(NodeRole::FrontMatter | NodeRole::BackMatter | NodeRole::Recap | NodeRole::AuthorNote)
    )
}

/// True when a title page holds more than its title heading.
fn title_page_has_story(body: &str) -> bool {
    let mut seen_title = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || crate::prose::is_meta(trimmed) {
            continue;
        }
        if let Some((level, _, _)) = prose::heading(trimmed) {
            if !seen_title && level == 1 {
                seen_title = true;
                continue;
            }
            return true;
        }
        return true;
    }
    false
}

/// Documents of the work in story order: active prose under the Novel root,
/// minus the title page and the excluded roles.
pub(crate) fn story_documents<'a>(
    work: &WorkMeta,
    nodes: &'a [OutlineNode],
) -> Vec<&'a OutlineNode> {
    let title_page = nodes
        .iter()
        .find(|n| n.depth == 0 && n.is_file && n.level == Some(WorkLevelKind::Title))
        .map(|n| n.handle.as_str());
    let mut skip: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for node in nodes {
        let parent_skipped = node.parent.as_deref().is_some_and(|p| skip.contains(p));
        if parent_skipped || excluded(work.role(&node.handle)) || !node.active {
            skip.insert(node.handle.as_str());
            continue;
        }
        if node.is_file && !node.note && Some(node.handle.as_str()) != title_page {
            out.push(node);
        }
    }
    out
}

/// Turn story documents into manuscript lines. Chapters (H2) start a page
/// when the work uses the unit level; scenes after the first in a chapter
/// get a `#` break, as do in-text `***` breaks.
pub(crate) fn lines_for(work: &WorkMeta, bodies: &[(String, String)]) -> Vec<Line> {
    let chapters = work.levels.unit.use_;
    let mut out: Vec<Line> = Vec::new();
    let mut content_since_break = false;
    for (_, body) in bodies {
        for block in prose::blocks(body) {
            match block {
                Block::Heading {
                    level: 1 | 2,
                    text,
                    notes,
                    ..
                } if chapters => {
                    out.push(Line::Chapter(prose::heading_line(&text, &notes)));
                    content_since_break = false;
                }
                Block::Heading { .. } | Block::Break => {
                    if content_since_break {
                        out.push(Line::SceneBreak);
                        content_since_break = false;
                    }
                }
                Block::Para(lines) => {
                    out.push(Line::Para(lines));
                    content_since_break = true;
                }
            }
        }
    }
    while matches!(out.last(), Some(Line::SceneBreak)) {
        out.pop();
    }
    out
}

struct Head {
    title: String,
    byline: String,
    header: String,
    words: u64,
}

fn surname_of(profile: &ContactProfile, byline: &str) -> String {
    let s = profile.surname.trim();
    if !s.is_empty() {
        return s.to_string();
    }
    byline.split_whitespace().last().unwrap_or("").to_string()
}

fn keyword_of(profile: &ContactProfile, title: &str) -> String {
    let k = profile.keyword.trim();
    if !k.is_empty() {
        return k.to_string();
    }
    const SMALL: &[&str] = &["a", "an", "the", "of", "and", "in", "on", "to"];
    title
        .split_whitespace()
        .find(|w| !SMALL.contains(&w.to_ascii_lowercase().as_str()))
        .or_else(|| title.split_whitespace().next())
        .unwrap_or("")
        .to_string()
}

/// Write the manuscript. `dest` is a folder (the file is named after the
/// work) or a file path. Writing inside the replica is refused.
pub fn export_manuscript(
    open: &OpenUniverse,
    spec: &ManuscriptSpec,
    profile: &ContactProfile,
    dest: &Path,
) -> Result<PathBuf> {
    let book = find_book(&open.universe, &spec.book_id)?.clone();
    let work = crate::work::load(open, &book.id)?;
    let nodes = book_outline(open, &book.id)?;
    let docs = story_documents(&work, &nodes);
    let mut bodies = Vec::new();
    if let Some(title_page) = nodes
        .iter()
        .find(|n| n.depth == 0 && n.is_file && n.level == Some(WorkLevelKind::Title))
    {
        let rel = format!("{}/content/{}.nwd", book.path, title_page.handle);
        if let Ok(read) = crate::nwd::read_nwd(open, &rel) {
            if title_page_has_story(&read.text) {
                bodies.push((title_page.handle.clone(), read.text));
            }
        }
    }
    for doc in docs {
        let rel = format!("{}/content/{}.nwd", book.path, doc.handle);
        let read = crate::nwd::read_nwd(open, &rel)?;
        bodies.push((doc.handle.clone(), read.text));
    }
    let lines = lines_for(&work, &bodies);
    if lines.is_empty() {
        return Err(Error::EmptySelection);
    }
    let byline = if profile.byline.trim().is_empty() {
        profile.legal_name.trim().to_string()
    } else {
        profile.byline.trim().to_string()
    };
    let head = Head {
        title: book.title.clone(),
        header: format!(
            "{} / {} / ",
            surname_of(profile, &byline),
            keyword_of(profile, &book.title)
        ),
        byline,
        words: rounded_words(counted_words(&work, &nodes)),
    };
    let ext = match spec.format {
        ManuscriptFormat::Docx => "docx",
        ManuscriptFormat::Odt => "odt",
    };
    let path = if dest.is_dir() {
        let slug = slugify(&book.title).unwrap_or_else(|_| "manuscript".into());
        dest.join(format!("{slug}-manuscript.{ext}"))
    } else {
        dest.to_path_buf()
    };
    let root = fs::canonicalize(open.root())?;
    if dest_inside_replica(&root, &path)? {
        return Err(Error::PathEscape(path.display().to_string()));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    match spec.format {
        ManuscriptFormat::Docx => write_docx(&path, profile, &head, &lines, spec)?,
        ManuscriptFormat::Odt => write_odt(&path, profile, &head, &lines, spec)?,
    }
    Ok(path)
}

fn zip_err(e: zip::result::ZipError) -> Error {
    Error::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        e.to_string(),
    ))
}

fn font(spec: &ManuscriptSpec) -> &'static str {
    match spec.variant {
        ManuscriptVariant::Modern => "Times New Roman",
        ManuscriptVariant::Classic => "Courier New",
    }
}

fn contact_lines(profile: &ContactProfile) -> Vec<String> {
    let mut lines = Vec::new();
    if !profile.legal_name.trim().is_empty() {
        lines.push(profile.legal_name.trim().to_string());
    }
    for l in profile.address.lines() {
        if !l.trim().is_empty() {
            lines.push(l.trim().to_string());
        }
    }
    for l in [&profile.phone, &profile.email] {
        if !l.trim().is_empty() {
            lines.push(l.trim().to_string());
        }
    }
    lines
}

fn words_label(words: u64) -> String {
    let mut digits = words.to_string();
    let mut grouped = String::new();
    while digits.len() > 3 {
        let tail = digits.split_off(digits.len() - 3);
        grouped = format!(",{tail}{grouped}");
    }
    format!("about {digits}{grouped} words")
}

// ---------------------------------------------------------------------------
// DOCX

const TWIPS_LINE_DOUBLE: u32 = 480;
const TWIPS_INDENT: u32 = 720;

fn w_run(run: &Run) -> String {
    let mut props = String::new();
    if run.bold {
        props.push_str("<w:b/>");
    }
    if run.italic {
        props.push_str("<w:i/>");
    }
    if run.strike {
        props.push_str("<w:strike/>");
    }
    if !props.is_empty() {
        props = format!("<w:rPr>{props}</w:rPr>");
    }
    format!(
        "<w:r>{props}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
        xml_escape(&run.text)
    )
}

/// One line of runs with direct formatting, its footnotes added to `notes`.
pub(crate) fn w_runs(line: &[Run], notes: &mut DocxNotes) -> String {
    line.iter()
        .map(|run| match &run.note {
            Some(note) => notes.refer(note, w_run),
            None => w_run(run),
        })
        .collect()
}

fn w_text(style: &str, text: &str) -> String {
    format!(
        "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
        xml_escape(text)
    )
}

pub(crate) fn docx_document(
    profile: &ContactProfile,
    head: &HeadView,
    lines: &[Line],
    end: bool,
    notes: &mut DocxNotes,
) -> String {
    let mut body = String::new();
    // Contact block, single spaced. The word count sits at the right margin
    // on the first line.
    let contact = contact_lines(profile);
    for (i, line) in contact.iter().enumerate() {
        if i == 0 {
            body.push_str(&format!(
                "<w:p><w:pPr><w:pStyle w:val=\"Contact\"/><w:tabs><w:tab w:val=\"right\" w:pos=\"9360\"/></w:tabs></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r><w:r><w:tab/><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                xml_escape(line),
                xml_escape(&words_label(head.words))
            ));
        } else {
            body.push_str(&w_text("Contact", line));
        }
    }
    if contact.is_empty() {
        body.push_str(&format!(
            "<w:p><w:pPr><w:pStyle w:val=\"Contact\"/><w:jc w:val=\"right\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            xml_escape(&words_label(head.words))
        ));
    }
    // Title about halfway down the first page, then the byline.
    body.push_str(&format!(
        "<w:p><w:pPr><w:pStyle w:val=\"Center\"/><w:spacing w:before=\"4320\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
        xml_escape(head.title)
    ));
    if !head.byline.is_empty() {
        body.push_str(&w_text("Center", &format!("by {}", head.byline)));
    }
    body.push_str("<w:p><w:pPr><w:pStyle w:val=\"Center\"/></w:pPr></w:p>");
    let mut first_chapter = true;
    for line in lines {
        match line {
            Line::Chapter(title) => {
                let brk = if first_chapter {
                    ""
                } else {
                    "<w:pageBreakBefore/>"
                };
                first_chapter = false;
                body.push_str(&format!(
                    "<w:p><w:pPr><w:pStyle w:val=\"Center\"/>{brk}</w:pPr>{}</w:p>",
                    w_runs(title, notes)
                ));
            }
            Line::SceneBreak => body.push_str(&w_text("Center", "#")),
            Line::Para(rows) => {
                body.push_str("<w:p><w:pPr><w:pStyle w:val=\"Normal\"/></w:pPr>");
                for (i, row) in rows.iter().enumerate() {
                    if i > 0 {
                        body.push_str("<w:r><w:br/></w:r>");
                    }
                    body.push_str(&w_runs(row, notes));
                }
                body.push_str("</w:p>");
            }
        }
    }
    if end {
        body.push_str(&w_text("Center", "END"));
    }
    // Letter page, 1-inch margins. titlePg gives page one its own (absent)
    // header, so the running header starts on page two.
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>{body}<w:sectPr><w:headerReference w:type="default" r:id="rId2"/><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/><w:titlePg/></w:sectPr></w:body></w:document>"#
    )
}

pub(crate) struct HeadView<'a> {
    pub title: &'a str,
    pub byline: &'a str,
    pub header: &'a str,
    pub words: u64,
}

fn docx_styles(font: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}" w:cs="{font}" w:eastAsia="{font}"/><w:sz w:val="24"/><w:szCs w:val="24"/></w:rPr></w:rPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:before="0" w:after="0" w:line="{TWIPS_LINE_DOUBLE}" w:lineRule="auto"/><w:ind w:firstLine="{TWIPS_INDENT}"/><w:jc w:val="left"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Contact"><w:name w:val="Contact"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:line="240" w:lineRule="auto"/><w:ind w:firstLine="0"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Center"><w:name w:val="Center"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:firstLine="0"/><w:jc w:val="center"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Header"><w:name w:val="header"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:line="240" w:lineRule="auto"/><w:ind w:firstLine="0"/><w:jc w:val="right"/></w:pPr></w:style>
</w:styles>"#
    )
}

fn docx_header(text: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:pPr><w:pStyle w:val="Header"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>2</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p></w:hdr>"#,
        xml_escape(text)
    )
}

const DOCX_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
<Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>
</Types>"#;

const DOCX_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

const DOCX_DOC_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/>
</Relationships>"#;

fn write_docx(
    path: &Path,
    profile: &ContactProfile,
    head: &Head,
    lines: &[Line],
    spec: &ManuscriptSpec,
) -> Result<()> {
    let view = HeadView {
        title: &head.title,
        byline: &head.byline,
        header: &head.header,
        words: head.words,
    };
    let file = File::create(path)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut notes = DocxNotes::default();
    let document = docx_document(profile, &view, lines, spec.end_mark, &mut notes);
    let mut parts = vec![
        ("[Content_Types].xml", DOCX_TYPES.to_string()),
        ("_rels/.rels", DOCX_RELS.to_string()),
        ("word/_rels/document.xml.rels", DOCX_DOC_RELS.to_string()),
        ("word/styles.xml", docx_styles(font(spec))),
        ("word/header1.xml", docx_header(view.header)),
        ("word/document.xml", document),
    ];
    notes.add_to(&mut parts);
    for (name, body) in parts {
        zip.start_file(name, opts).map_err(zip_err)?;
        zip.write_all(body.as_bytes())?;
    }
    zip.finish().map_err(zip_err)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// ODT

/// `notes` counts the footnotes written so far.
fn odt_runs(line: &[Run], notes: &mut u32) -> String {
    let mut out = String::new();
    for run in line {
        if let Some(note) = &run.note {
            *notes += 1;
            out.push_str(&format!(
                "<text:note text:id=\"ftn{notes}\" text:note-class=\"footnote\"><text:note-citation>{notes}</text:note-citation><text:note-body><text:p text:style-name=\"Footnote\">{}</text:p></text:note-body></text:note>",
                odt_runs(&prose::inline(note), &mut 0)
            ));
            continue;
        }
        let style = match (run.bold, run.italic) {
            (true, true) => Some("BoldItalic"),
            (true, false) => Some("Bold"),
            (false, true) => Some("Italic"),
            (false, false) if run.strike => Some("Strike"),
            _ => None,
        };
        let text = xml_escape(&run.text);
        match style {
            Some(s) => out.push_str(&format!(
                "<text:span text:style-name=\"{s}\">{text}</text:span>"
            )),
            None => out.push_str(&text),
        }
    }
    out
}

fn odt_content(profile: &ContactProfile, head: &Head, lines: &[Line], end: bool) -> String {
    let mut body = String::new();
    let mut notes = 0;
    let contact = contact_lines(profile);
    // The first paragraph uses the First Page master, which has no header.
    for (i, line) in contact.iter().enumerate() {
        let style = if i == 0 { "ContactFirst" } else { "Contact" };
        let tail = if i == 0 {
            format!("<text:tab/>{}", xml_escape(&words_label(head.words)))
        } else {
            String::new()
        };
        body.push_str(&format!(
            "<text:p text:style-name=\"{style}\">{}{tail}</text:p>",
            xml_escape(line)
        ));
    }
    if contact.is_empty() {
        body.push_str(&format!(
            "<text:p text:style-name=\"ContactFirst\"><text:tab/>{}</text:p>",
            xml_escape(&words_label(head.words))
        ));
    }
    body.push_str(&format!(
        "<text:p text:style-name=\"Title\">{}</text:p>",
        xml_escape(&head.title)
    ));
    if !head.byline.is_empty() {
        body.push_str(&format!(
            "<text:p text:style-name=\"Center\">by {}</text:p><text:p text:style-name=\"Center\"/>",
            xml_escape(&head.byline)
        ));
    }
    let mut first_chapter = true;
    for line in lines {
        match line {
            Line::Chapter(title) => {
                let style = if first_chapter {
                    "Center"
                } else {
                    "ChapterBreak"
                };
                first_chapter = false;
                body.push_str(&format!(
                    "<text:p text:style-name=\"{style}\">{}</text:p>",
                    odt_runs(title, &mut notes)
                ));
            }
            Line::SceneBreak => body.push_str("<text:p text:style-name=\"Center\">#</text:p>"),
            Line::Para(rows) => {
                body.push_str("<text:p text:style-name=\"Text\">");
                for (i, row) in rows.iter().enumerate() {
                    if i > 0 {
                        body.push_str("<text:line-break/>");
                    }
                    body.push_str(&odt_runs(row, &mut notes));
                }
                body.push_str("</text:p>");
            }
        }
    }
    if end {
        body.push_str("<text:p text:style-name=\"Center\">END</text:p>");
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" office:version="1.3">
<office:body><office:text>{body}</office:text></office:body>
</office:document-content>"#
    )
}

fn odt_styles(font: &str, header: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" office:version="1.3">
<office:font-face-decls><style:font-face style:name="{font}" svg:font-family="'{font}'"/></office:font-face-decls>
<office:styles>
<style:default-style style:family="paragraph"><style:text-properties style:font-name="{font}" fo:font-size="12pt"/></style:default-style>
<style:style style:name="Text" style:family="paragraph"><style:paragraph-properties fo:line-height="200%" fo:text-indent="0.5in" fo:text-align="start" fo:margin-top="0in" fo:margin-bottom="0in"/></style:style>
<style:style style:name="Contact" style:family="paragraph"><style:paragraph-properties fo:line-height="100%"><style:tab-stops><style:tab-stop style:position="6.5in" style:type="right"/></style:tab-stops></style:paragraph-properties></style:style>
<style:style style:name="ContactFirst" style:family="paragraph" style:parent-style-name="Contact" style:master-page-name="FirstPage"/>
<style:style style:name="Center" style:family="paragraph"><style:paragraph-properties fo:line-height="200%" fo:text-align="center" fo:text-indent="0in"/></style:style>
<style:style style:name="Title" style:family="paragraph" style:parent-style-name="Center"><style:paragraph-properties fo:margin-top="3in"/></style:style>
<style:style style:name="ChapterBreak" style:family="paragraph" style:parent-style-name="Center"><style:paragraph-properties fo:break-before="page"/></style:style>
<style:style style:name="Footnote" style:family="paragraph"><style:paragraph-properties fo:line-height="100%"/><style:text-properties fo:font-size="10pt"/></style:style>
<style:style style:name="Header" style:family="paragraph"><style:paragraph-properties fo:text-align="end"/></style:style>
<style:style style:name="Italic" style:family="text"><style:text-properties fo:font-style="italic"/></style:style>
<style:style style:name="Bold" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
<style:style style:name="BoldItalic" style:family="text"><style:text-properties fo:font-weight="bold" fo:font-style="italic"/></style:style>
<style:style style:name="Strike" style:family="text"><style:text-properties style:text-line-through-style="solid"/></style:style>
</office:styles>
<office:automatic-styles>
<style:page-layout style:name="Letter"><style:page-layout-properties fo:page-width="8.5in" fo:page-height="11in" fo:margin-top="1in" fo:margin-bottom="1in" fo:margin-left="1in" fo:margin-right="1in"/></style:page-layout>
</office:automatic-styles>
<office:master-styles>
<style:master-page style:name="Standard" style:page-layout-name="Letter"><style:header><text:p text:style-name="Header">{}<text:page-number text:select-page="current">2</text:page-number></text:p></style:header></style:master-page>
<style:master-page style:name="FirstPage" style:page-layout-name="Letter" style:next-style-name="Standard"/>
</office:master-styles>
</office:document-styles>"#,
        xml_escape(header)
    )
}

const ODT_MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">
<manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/>
<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
<manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#;

fn write_odt(
    path: &Path,
    profile: &ContactProfile,
    head: &Head,
    lines: &[Line],
    spec: &ManuscriptSpec,
) -> Result<()> {
    let file = File::create(path)?;
    let mut zip = ZipWriter::new(file);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("mimetype", stored).map_err(zip_err)?;
    zip.write_all(b"application/vnd.oasis.opendocument.text")?;
    for (name, body) in [
        (
            "content.xml",
            odt_content(profile, head, lines, spec.end_mark),
        ),
        ("styles.xml", odt_styles(font(spec), &head.header)),
        ("META-INF/manifest.xml", ODT_MANIFEST.to_string()),
    ] {
        zip.start_file(name, deflated).map_err(zip_err)?;
        zip.write_all(body.as_bytes())?;
    }
    zip.finish().map_err(zip_err)?;
    Ok(())
}

/// App-data file for the contact profile (FDD7). Never in a replica.
pub const CONTACT_PROFILE_FILE: &str = "contact-profile.json";

/// Read the profile from the app-data folder. Missing means empty.
pub fn load_contact_profile(app_dir: &Path) -> Result<ContactProfile> {
    match fs::read_to_string(app_dir.join(CONTACT_PROFILE_FILE)) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| Error::Json(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ContactProfile::default()),
        Err(e) => Err(e.into()),
    }
}

/// Write the profile into the app-data folder. `replica` is the open
/// universe, if any: a folder inside it is refused, so contact details never
/// reach the replica or a remote.
pub fn save_contact_profile(
    app_dir: &Path,
    replica: Option<&Path>,
    profile: &ContactProfile,
) -> Result<()> {
    fs::create_dir_all(app_dir)?;
    if let Some(root) = replica {
        let root = fs::canonicalize(root)?;
        if dest_inside_replica(&root, &app_dir.join(CONTACT_PROFILE_FILE))? {
            return Err(Error::PathEscape(app_dir.display().to_string()));
        }
    }
    let mut text = serde_json::to_string_pretty(profile).map_err(|e| Error::Json(e.to_string()))?;
    text.push('\n');
    nw_format::atomic_write_str(app_dir.join(CONTACT_PROFILE_FILE), &text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{close, create};
    use std::io::Read;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp(tag: &str) -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-ms-{tag}-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry(path: &Path, name: &str) -> String {
        let mut zip = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
        let mut f = zip.by_name(name).unwrap();
        let mut s = String::new();
        f.read_to_string(&mut s).unwrap();
        s
    }

    fn profile() -> ContactProfile {
        ContactProfile {
            legal_name: "Quill Tester".into(),
            address: "17 Lighthouse Row\nPortmere, ZZ 00000".into(),
            phone: "555-0100".into(),
            email: "quill@example.invalid".into(),
            byline: "Q. Tester".into(),
            surname: "".into(),
            keyword: "".into(),
        }
    }

    #[test]
    fn rounding_follows_shunn() {
        assert_eq!(rounded_words(1_507), 1_500);
        assert_eq!(rounded_words(1_550), 1_600);
        assert_eq!(rounded_words(17_499), 17_500);
        assert_eq!(rounded_words(18_240), 18_000);
        assert_eq!(rounded_words(18_250), 18_500);
        assert_eq!(words_label(18_000), "about 18,000 words");
        assert_eq!(words_label(1_500), "about 1,500 words");
    }

    fn short_story(parent: &Path) -> (OpenUniverse, aa_ipc::BookRef) {
        let mut uni = create(parent, "Ember").unwrap();
        let book = crate::book::create_work(
            &mut uni,
            "The Salt Lines",
            "",
            aa_ipc::WorkPreset::ShortStory,
        )
        .unwrap();
        let rows = crate::items::tree(&uni, &book.id).unwrap();
        let scene = rows
            .iter()
            .find(|r| r.heading.as_deref() == Some("H3"))
            .unwrap();
        let rel = scene.rel.clone().unwrap();
        let read = crate::nwd::read_nwd(&uni, &rel).unwrap();
        crate::nwd::write_nwd(
            &mut uni,
            &rel,
            "### Low Water\n\n%Synopsis: secret\nThe tide went _out_.\n\n***\n\nIt came back.\n",
            &read.hash,
            false,
        )
        .unwrap();
        (uni, book)
    }

    #[test]
    fn docx_has_shunn_layout() {
        let parent = tmp("docx");
        let (uni, book) = short_story(&parent);
        let out = tmp("docx-out");
        let spec = ManuscriptSpec {
            book_id: book.id.clone(),
            format: ManuscriptFormat::Docx,
            variant: ManuscriptVariant::Modern,
            end_mark: true,
        };
        let path = export_manuscript(&uni, &spec, &profile(), &out).unwrap();
        assert!(path.starts_with(&out));
        let doc = entry(&path, "word/document.xml");
        let styles = entry(&path, "word/styles.xml");
        let header = entry(&path, "word/header1.xml");
        // No header on page one: titlePg, and no first-page header part.
        assert!(doc.contains("<w:titlePg/>"));
        assert!(!doc.contains("w:type=\"first\""));
        assert!(doc.contains("w:type=\"default\""));
        assert!(header.contains("Tester / Salt / "));
        assert!(header.contains(" PAGE "));
        // Double spacing and half-inch indent, Times New Roman 12.
        assert!(styles.contains("w:line=\"480\""));
        assert!(styles.contains("w:firstLine=\"720\""));
        assert!(styles.contains("Times New Roman"));
        assert!(styles.contains("w:sz w:val=\"24\""));
        // Contact block, byline, scene break, END, emphasis.
        assert!(doc.contains("Quill Tester"));
        assert!(doc.contains("about "));
        assert!(doc.contains("by Q. Tester"));
        assert!(doc.contains(">#<"));
        assert!(doc.contains(">END<"));
        assert!(doc.contains("<w:i/>"));
        assert!(!doc.contains("secret"));
        assert!(!doc.contains("Low Water"), "scene titles are not printed");
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn classic_uses_courier_and_odt_has_a_first_page_master() {
        let parent = tmp("odt");
        let (uni, book) = short_story(&parent);
        let out = tmp("odt-out");
        let spec = ManuscriptSpec {
            book_id: book.id.clone(),
            format: ManuscriptFormat::Odt,
            variant: ManuscriptVariant::Classic,
            end_mark: false,
        };
        let path = export_manuscript(&uni, &spec, &profile(), &out).unwrap();
        let styles = entry(&path, "styles.xml");
        let content = entry(&path, "content.xml");
        assert!(styles.contains("Courier New"));
        assert!(styles.contains("fo:line-height=\"200%\""));
        assert!(styles.contains("style:name=\"FirstPage\""));
        assert!(content.contains("ContactFirst"));
        assert!(content.contains(">#<"));
        assert!(!content.contains("END"));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn novel_chapters_start_a_page() {
        let work = crate::work::default_novel();
        let bodies = vec![
            ("a".to_string(), "## One\n\nText one.\n".to_string()),
            ("b".to_string(), "### Scene\n\nMore.\n".to_string()),
            ("c".to_string(), "## Two\n\nText two.\n".to_string()),
        ];
        let lines = lines_for(&work, &bodies);
        assert_eq!(lines[0], Line::Chapter(prose::heading_line("One", &[])));
        assert!(matches!(lines[2], Line::SceneBreak));
        let profile = ContactProfile::default();
        let view = HeadView {
            title: "T",
            byline: "",
            header: "",
            words: 100,
        };
        let doc = docx_document(&profile, &view, &lines, false, &mut DocxNotes::default());
        assert_eq!(doc.matches("<w:pageBreakBefore/>").count(), 1);
    }

    #[test]
    fn contact_never_lands_in_the_replica_and_export_into_it_is_refused() {
        let parent = tmp("replica");
        let (uni, book) = short_story(&parent);
        let spec = ManuscriptSpec {
            book_id: book.id.clone(),
            format: ManuscriptFormat::Docx,
            variant: ManuscriptVariant::Modern,
            end_mark: false,
        };
        let inside = uni.root().join("exports");
        fs::create_dir_all(&inside).unwrap();
        let err = export_manuscript(&uni, &spec, &profile(), &inside).unwrap_err();
        assert!(matches!(err, Error::PathEscape(_)), "{err}");
        let out = tmp("replica-out");
        export_manuscript(&uni, &spec, &profile(), &out).unwrap();
        let needles = [
            "Quill Tester",
            "Lighthouse Row",
            "555-0100",
            "quill@example.invalid",
        ];
        let mut stack = vec![uni.root().to_path_buf()];
        while let Some(dir) = stack.pop() {
            for e in fs::read_dir(&dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if let Ok(bytes) = fs::read(&p) {
                    let text = String::from_utf8_lossy(&bytes);
                    for n in needles {
                        assert!(!text.contains(n), "{n} found in {}", p.display());
                    }
                }
            }
        }
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
        let _ = fs::remove_dir_all(&out);
    }
}
