//! ODT / DOCX interchange. Conversion is Rust zip+XML. Macros and OLE are
//! never executed. Footnotes and endnotes become novelWriter footnotes.
//! Comments, pictures, and tracked deletions are skipped and counted.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::docx_notes::DocxNotes;
use crate::error::{Error, Result};
use crate::manuscript::w_runs;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Block {
    Heading(u8, String),
    Comment(String),
    Tag(String),
    Para(String),
}

fn zip_err(e: zip::result::ZipError) -> Error {
    Error::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        e.to_string(),
    ))
}

fn xml_escape(s: &str) -> String {
    nw_format::xml_escape(s)
}

fn blocks(md: &str) -> Vec<Block> {
    let mut out = Vec::new();
    for line in nw_format::unix_newlines(md).lines() {
        let t = line.trim_end();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("### ") {
            out.push(Block::Heading(3, rest.trim().to_string()));
        } else if let Some(rest) = t.strip_prefix("## ") {
            out.push(Block::Heading(2, rest.trim().to_string()));
        } else if let Some(rest) = t.strip_prefix("# ") {
            out.push(Block::Heading(1, rest.trim().to_string()));
        } else if t.starts_with('%') {
            out.push(Block::Comment(t.to_string()));
        } else if t.starts_with('@') {
            out.push(Block::Tag(t.to_string()));
        } else {
            out.push(Block::Para(t.to_string()));
        }
    }
    out
}

fn blocks_to_md(blocks: &[Block]) -> String {
    let mut out = String::new();
    for b in blocks {
        if !out.is_empty() {
            out.push('\n');
        }
        match b {
            Block::Heading(1, t) => out.push_str(&format!("# {t}")),
            Block::Heading(2, t) => out.push_str(&format!("## {t}")),
            Block::Heading(3, t) => out.push_str(&format!("### {t}")),
            Block::Heading(4, t) => out.push_str(&format!("#### {t}")),
            Block::Heading(_, t) => out.push_str(t),
            Block::Comment(t) | Block::Tag(t) | Block::Para(t) => out.push_str(t),
        }
        out.push('\n');
    }
    out
}

pub fn write_odt(dest: &Path, md: &str) -> Result<()> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("mimetype", stored).map_err(zip_err)?;
    zip.write_all(b"application/vnd.oasis.opendocument.text")?;
    let content = odt_content(md);
    zip.start_file("content.xml", deflated).map_err(zip_err)?;
    zip.write_all(content.as_bytes())?;
    zip.start_file("META-INF/manifest.xml", deflated)
        .map_err(zip_err)?;
    zip.write_all(ODT_MANIFEST.as_bytes())?;
    let bytes = zip.finish().map_err(zip_err)?.into_inner();
    // Temp then rename: a link planted at `dest` is replaced, never followed.
    nw_format::atomic_write(dest, &bytes)?;
    Ok(())
}

pub fn write_docx(dest: &Path, md: &str) -> Result<()> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, body) in [
        ("[Content_Types].xml", DOCX_TYPES),
        ("_rels/.rels", DOCX_RELS),
        ("word/_rels/document.xml.rels", DOCX_DOC_RELS),
        ("word/styles.xml", DOCX_STYLES),
    ] {
        zip.start_file(name, opts).map_err(zip_err)?;
        zip.write_all(body.as_bytes())?;
    }
    let document = docx_document(md);
    zip.start_file("word/document.xml", opts).map_err(zip_err)?;
    zip.write_all(document.as_bytes())?;
    let bytes = zip.finish().map_err(zip_err)?.into_inner();
    // Temp then rename: a link planted at `dest` is replaced, never followed.
    nw_format::atomic_write(dest, &bytes)?;
    Ok(())
}

/// Word copy of reading blocks: headings, paragraphs with emphasis, and
/// centered scene breaks. Comments and metadata are already gone.
pub fn write_docx_blocks(dest: &Path, blocks: &[crate::prose::Block]) -> Result<()> {
    use crate::prose::Block as B;
    let mut body = String::new();
    let mut notes = DocxNotes::default();
    for block in blocks {
        match block {
            B::Heading {
                level,
                text,
                notes: own,
                ..
            } => {
                let style = match level {
                    1 => "Heading1",
                    2 => "Heading2",
                    _ => "Heading3",
                };
                body.push_str(&format!(
                    "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{}</w:p>",
                    w_runs(&crate::prose::heading_line(text, own), &mut notes)
                ));
            }
            B::Break => body.push_str(
                "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:t>* * *</w:t></w:r></w:p>",
            ),
            B::Para(lines) => {
                body.push_str("<w:p>");
                for (i, line) in lines.iter().enumerate() {
                    if i > 0 {
                        body.push_str("<w:r><w:br/></w:r>");
                    }
                    body.push_str(&w_runs(line, &mut notes));
                }
                body.push_str("</w:p>");
            }
        }
    }
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}<w:sectPr/></w:body></w:document>"#
    );
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut parts = vec![
        ("[Content_Types].xml", DOCX_TYPES.to_string()),
        ("_rels/.rels", DOCX_RELS.to_string()),
        ("word/_rels/document.xml.rels", DOCX_DOC_RELS.to_string()),
        ("word/styles.xml", DOCX_STYLES.to_string()),
        ("word/document.xml", document),
    ];
    notes.add_to(&mut parts);
    for (name, part) in parts {
        zip.start_file(name, opts).map_err(zip_err)?;
        zip.write_all(part.as_bytes())?;
    }
    let bytes = zip.finish().map_err(zip_err)?.into_inner();
    // Temp then rename: a link planted at `dest` is replaced, never followed.
    nw_format::atomic_write(dest, &bytes)?;
    Ok(())
}

/// What an import leaves in the source file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeftOut {
    pub comments: u32,
    pub deletions: u32,
    pub pictures: u32,
}

impl LeftOut {
    pub fn add(&mut self, other: LeftOut) {
        self.comments = self.comments.saturating_add(other.comments);
        self.deletions = self.deletions.saturating_add(other.deletions);
        self.pictures = self.pictures.saturating_add(other.pictures);
    }
}

#[derive(Debug)]
pub struct Converted {
    pub markdown: String,
    pub left_out: LeftOut,
}

#[cfg(test)]
pub fn to_markdown(path: &Path) -> Result<String> {
    Ok(convert(path)?.markdown)
}

pub fn convert(path: &Path) -> Result<Converted> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "odt" => odt_to_md(path),
        "docx" => docx_to_md(path),
        _ => Err(Error::InvalidName),
    }
}

fn odt_content(md: &str) -> String {
    let mut body = String::new();
    for b in blocks(md) {
        match b {
            Block::Heading(level, t) => {
                let level = level.clamp(1, 3);
                body.push_str(&format!(
                    "<text:h text:outline-level=\"{level}\">{}</text:h>",
                    xml_escape(&t)
                ));
            }
            Block::Comment(t) | Block::Tag(t) => {
                body.push_str(&format!(
                    "<text:p text:style-name=\"Emphasis\">{}</text:p>",
                    xml_escape(&t)
                ));
            }
            Block::Para(t) => {
                body.push_str(&format!("<text:p>{}</text:p>", xml_escape(&t)));
            }
        }
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
<office:body><office:text>{body}</office:text></office:body>
</office:document-content>"#
    )
}

fn docx_document(md: &str) -> String {
    let mut body = String::new();
    for b in blocks(md) {
        match b {
            Block::Heading(level, t) => {
                let style = match level {
                    1 => "Heading1",
                    2 => "Heading2",
                    _ => "Heading3",
                };
                body.push_str(&format!(
                    "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                    xml_escape(&t)
                ));
            }
            Block::Comment(t) | Block::Tag(t) => {
                body.push_str(&format!(
                    "<w:p><w:r><w:rPr><w:i/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                    xml_escape(&t)
                ));
            }
            Block::Para(t) => {
                body.push_str(&format!(
                    "<w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                    xml_escape(&t)
                ));
            }
        }
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}<w:sectPr/></w:body></w:document>"#
    )
}

const ODT_MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
<manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/>
<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#;

const DOCX_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#;

const DOCX_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

const DOCX_DOC_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;

const DOCX_STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:style w:type="paragraph" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:outlineLvl w:val="1"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:outlineLvl w:val="2"/></w:pPr></w:style>
</w:styles>"#;

/// Largest document part read out of a DOCX or ODT archive.
const OFFICE_ENTRY_MAX_BYTES: u64 = 256 * 1024 * 1024;

fn read_zip_entry(path: &Path, name: &str) -> Result<String> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file).map_err(zip_err)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(zip_err)?;
        let n = entry.name().map_err(zip_err)?.replace('\\', "/");
        if n.eq_ignore_ascii_case(name) {
            // A small archive can inflate without bound; stop at the cap.
            let mut buf = String::new();
            (&mut entry)
                .take(OFFICE_ENTRY_MAX_BYTES + 1)
                .read_to_string(&mut buf)?;
            if buf.len() as u64 > OFFICE_ENTRY_MAX_BYTES {
                return Err(Error::PathEscape(format!(
                    "{} inflates past 256 MiB",
                    path.display()
                )));
            }
            return Ok(buf);
        }
    }
    Err(Error::InvalidName)
}

fn has_macros(path: &Path) -> Result<bool> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file).map_err(zip_err)?;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(zip_err)?;
        let n = entry
            .name()
            .map_err(zip_err)?
            .replace('\\', "/")
            .to_ascii_lowercase();
        if n.contains("vbaproject") || n.contains("macros") || n.contains("/embeddings/") {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Refuse a package that carries macros or embedded objects. Nothing from it is imported.
fn refuse_macros(path: &Path) -> Result<()> {
    if has_macros(path)? {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Err(Error::OfficeMacros(name));
    }
    Ok(())
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Look {
    bold: bool,
    italic: bool,
    strike: bool,
    /// A footnote reference. It never takes emphasis and is not prose.
    note: bool,
}

/// One open paragraph. A text box inside it finishes first but is written after it.
#[derive(Default)]
struct Frame {
    runs: Vec<(String, Look)>,
    /// Open spans (ODT) or runs (DOCX); the innermost look applies to new text.
    looks: Vec<Look>,
    heading: Option<u8>,
    /// `%Footnote` lines for the references in this paragraph.
    notes: Vec<Block>,
    after: Vec<Block>,
}

impl Frame {
    fn look(&self) -> Look {
        self.looks.last().copied().unwrap_or_default()
    }

    fn push(&mut self, text: &str) {
        let look = self.look();
        match self.runs.last_mut() {
            Some((last, l)) if *l == look => last.push_str(text),
            _ => self.runs.push((text.to_string(), look)),
        }
    }

    fn push_note(&mut self, mark: &str) {
        let look = Look {
            note: true,
            ..Look::default()
        };
        self.runs.push((mark.to_string(), look));
    }

    /// Source-file newlines and tabs are layout. Real breaks and tabs are elements.
    fn push_source(&mut self, text: &str) {
        self.push(&text.replace(['\r', '\n', '\t'], " "));
    }
}

fn close_frame(frames: &mut Vec<Frame>, blocks: &mut Vec<Block>) {
    let Some(mut frame) = frames.pop() else {
        return;
    };
    let mut done = paragraph(&frame);
    done.append(&mut frame.notes);
    done.append(&mut frame.after);
    match frames.last_mut() {
        Some(parent) => parent.after.append(&mut done),
        None => blocks.append(&mut done),
    }
}

/// The runs cut at line breaks, without first-line indent tabs.
fn lines_of(runs: &[(String, Look)]) -> Vec<Vec<(String, Look)>> {
    let mut lines: Vec<Vec<(String, Look)>> = vec![Vec::new()];
    for (text, look) in runs {
        for (i, part) in text.split('\n').enumerate() {
            if i > 0 {
                lines.push(Vec::new());
            }
            let Some(line) = lines.last_mut() else {
                continue;
            };
            let indent = line.iter().all(|(t, _)| t.is_empty());
            let part = if indent {
                part.trim_start_matches('\t')
            } else {
                part
            };
            if !part.is_empty() {
                line.push((part.replace('\t', " "), *look));
            }
        }
    }
    lines
}

fn plain_line(line: &[(String, Look)]) -> String {
    line.iter().map(|(t, _)| t.as_str()).collect()
}

/// One line with emphasis markers. Markers hug the words, never the spaces.
fn marked_line(line: &[(String, Look)]) -> String {
    let mut out = String::new();
    for (i, (text, look)) in line.iter().enumerate() {
        let core = text.trim();
        if core.is_empty() || look.note || *look == Look::default() {
            out.push_str(text);
            continue;
        }
        let lead = text
            .get(..text.len() - text.trim_start().len())
            .unwrap_or("");
        let trail = text.get(text.trim_end().len()..).unwrap_or("");
        let before = lead.chars().last().or_else(|| out.chars().last());
        let after = trail
            .chars()
            .next()
            .or_else(|| line.get(i + 1).and_then(|(t, _)| t.chars().next()));
        // `_` does not open inside a word, so use shortcodes there.
        let mid_word = [before, after]
            .iter()
            .any(|c| c.is_some_and(char::is_alphanumeric));
        let mut open = String::new();
        let mut close = String::new();
        for (on, mark, code) in [
            (look.bold, "**", "b"),
            (look.italic, "_", "i"),
            (look.strike, "~~", "s"),
        ] {
            if !on {
                continue;
            }
            if mid_word {
                open.push_str(&format!("[{code}]"));
                close.insert_str(0, &format!("[/{code}]"));
            } else {
                open.push_str(mark);
                close.insert_str(0, mark);
            }
        }
        out.push_str(&format!("{lead}{open}{core}{close}{trail}"));
    }
    out
}

/// The blocks of one paragraph. Footnote references stay in the prose. A line
/// that is not prose (heading, comment, tag, scene break) keeps its own shape,
/// and its references follow it in a paragraph of their own.
fn paragraph(frame: &Frame) -> Vec<Block> {
    let prose: Vec<(String, Look)> = frame
        .runs
        .iter()
        .filter(|(_, look)| !look.note)
        .cloned()
        .collect();
    let plain: Vec<String> = lines_of(&prose).iter().map(|l| plain_line(l)).collect();
    let plain = plain.join("\n");
    let plain = plain.trim();
    let marks: String = frame
        .runs
        .iter()
        .filter(|(_, look)| look.note)
        .map(|(mark, _)| mark.as_str())
        .collect();
    let comment = plain.starts_with('%');
    let tag = plain.starts_with('@');
    let bare = comment || tag || crate::prose::is_break(plain);
    if !marks.is_empty() && (plain.is_empty() || bare || frame.heading.is_some()) {
        let own = Frame {
            runs: prose,
            heading: frame.heading,
            ..Frame::default()
        };
        let mut out = paragraph(&own);
        out.push(Block::Para(marks));
        return out;
    }
    if plain.is_empty() {
        return Vec::new();
    }
    if let Some(level) = frame.heading {
        return vec![Block::Heading(level, plain.replace('\n', " "))];
    }
    let mut out: Vec<String> = Vec::new();
    for line in &lines_of(&frame.runs) {
        let text = if bare {
            plain_line(line)
        } else {
            marked_line(line)
        };
        let text = text.trim_end();
        if out.is_empty() && text.is_empty() {
            continue;
        }
        // A later line must not become a heading, or vanish as a comment or tag.
        if !out.is_empty() && text.trim_start().starts_with(['#', '%', '@']) {
            while out.last().is_some_and(String::is_empty) {
                out.pop();
            }
            if let Some(last) = out.last_mut() {
                last.push(' ');
                last.push_str(text.trim_start());
                continue;
            }
        }
        out.push(text.to_string());
    }
    let text = out.join("\n").trim_end().to_string();
    vec![if comment {
        Block::Comment(text)
    } else if tag {
        Block::Tag(text)
    } else {
        Block::Para(text)
    }]
}

/// A note's paragraphs as one line, because a `%Footnote` comment is one line.
fn note_text(blocks: &[Block]) -> String {
    let parts: Vec<&str> = blocks
        .iter()
        .map(|b| match b {
            Block::Heading(_, t) | Block::Comment(t) | Block::Tag(t) | Block::Para(t) => t.trim(),
        })
        .filter(|t| !t.is_empty())
        .collect();
    parts.join(" ").replace(['\r', '\n'], " ")
}

/// Footnote keys for one source file. The file's name is part of each key, so
/// several files imported into one document never share a key.
struct NoteKeys {
    file: u64,
    count: u32,
}

impl NoteKeys {
    fn new(path: &Path) -> Self {
        let mut hasher = std::hash::DefaultHasher::new();
        path.file_name().hash(&mut hasher);
        NoteKeys {
            file: hasher.finish() & 0x00ff_ffff,
            count: 0,
        }
    }

    /// Put a reference here and its `%Footnote` line after the paragraph. A
    /// note with no text is dropped.
    fn attach(&mut self, frame: &mut Frame, text: &str) {
        if text.is_empty() {
            return;
        }
        self.count += 1;
        let key = format!("fn{}x{:06x}", self.count, self.file);
        frame.push_note(&format!("[footnote:{key}]"));
        frame
            .notes
            .push(Block::Comment(format!("%Footnote.{key}: {text}")));
    }
}

fn attr(e: &BytesStart<'_>, name: &str) -> Option<String> {
    e.attributes()
        .filter_map(|a| a.ok())
        .find(|a| a.key.local_name().as_ref() == name)
        .map(|a| a.value.into_owned())
}

fn xml_err(e: quick_xml::Error) -> Error {
    Error::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        e.to_string(),
    ))
}

/// Reader that reports `<x/>` as a start and an end, so stacks stay balanced.
fn xml_reader(xml: &str) -> Reader<&[u8]> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    reader.config_mut().expand_empty_elements = true;
    reader
}

fn odt_text_look(e: &BytesStart<'_>, look: &mut Look) {
    if attr(e, "font-style").is_some_and(|v| v == "italic" || v == "oblique") {
        look.italic = true;
    }
    if attr(e, "font-weight")
        .is_some_and(|v| v == "bold" || v.parse::<u16>().is_ok_and(|w| w >= 600))
    {
        look.bold = true;
    }
    if attr(e, "text-line-through-style").is_some_and(|v| v != "none") {
        look.strike = true;
    }
}

/// The look of a named style, on top of the look it sits in.
fn odt_look(styles: &HashMap<String, Look>, e: &BytesStart<'_>, base: Look) -> Look {
    let Some(name) = attr(e, "style-name") else {
        return base;
    };
    let own = styles.get(&name).copied().unwrap_or_default();
    Look {
        bold: base.bold || own.bold || name == "Strong_20_Emphasis",
        italic: base.italic || own.italic || name == "Emphasis",
        strike: base.strike || own.strike,
        note: false,
    }
}

fn odt_to_md(path: &Path) -> Result<Converted> {
    refuse_macros(path)?;
    let xml = read_zip_entry(path, "content.xml")?;
    let mut reader = xml_reader(&xml);
    let mut buf = Vec::new();
    let mut blocks = Vec::new();
    let mut frames: Vec<Frame> = Vec::new();
    let mut styles: HashMap<String, Look> = HashMap::new();
    let mut style: Option<String> = None;
    let mut left_out = LeftOut::default();
    let mut keys = NoteKeys::new(path);
    // The text around each open note, set aside while its body is read.
    let mut outside: Vec<(Vec<Frame>, Vec<Block>)> = Vec::new();
    // Open drawing frames, and whether each one's picture is counted.
    let mut pictured: Vec<bool> = Vec::new();
    // Depth inside a comment or the tracked changes.
    let mut skip = 0usize;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if skip > 0 => {
                skip += 1;
                match e.local_name().as_ref() {
                    "annotation" => left_out.comments += 1,
                    "deletion" => left_out.deletions += 1,
                    _ => {}
                }
            }
            Ok(Event::End(_)) if skip > 0 => skip -= 1,
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                "annotation" => {
                    left_out.comments += 1;
                    skip = 1;
                }
                "tracked-changes" => skip = 1,
                "note" => outside.push((std::mem::take(&mut frames), std::mem::take(&mut blocks))),
                "frame" => pictured.push(false),
                // One frame can hold the same picture in two formats.
                "image" => {
                    if !pictured
                        .last_mut()
                        .is_some_and(|counted| std::mem::replace(counted, true))
                    {
                        left_out.pictures += 1;
                    }
                }
                "style" => style = attr(&e, "name"),
                "text-properties" => {
                    if let Some(name) = &style {
                        odt_text_look(&e, styles.entry(name.clone()).or_default());
                    }
                }
                local @ ("p" | "h") => {
                    let heading = (local == "h").then(|| {
                        attr(&e, "outline-level")
                            .and_then(|v| v.parse::<u8>().ok())
                            .unwrap_or(1)
                            .clamp(1, 4)
                    });
                    frames.push(Frame {
                        looks: vec![odt_look(&styles, &e, Look::default())],
                        heading,
                        ..Frame::default()
                    });
                }
                "span" => {
                    if let Some(frame) = frames.last_mut() {
                        let look = odt_look(&styles, &e, frame.look());
                        frame.looks.push(look);
                    }
                }
                "line-break" => {
                    if let Some(frame) = frames.last_mut() {
                        frame.push("\n");
                    }
                }
                "tab" => {
                    if let Some(frame) = frames.last_mut() {
                        frame.push("\t");
                    }
                }
                "s" => {
                    if let Some(frame) = frames.last_mut() {
                        let n = attr(&e, "c")
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(1);
                        frame.push(&" ".repeat(n.min(100)));
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "p" | "h" => close_frame(&mut frames, &mut blocks),
                "frame" => {
                    pictured.pop();
                }
                "note" => {
                    if let Some((around, before)) = outside.pop() {
                        let text = note_text(&blocks);
                        frames = around;
                        blocks = before;
                        if let Some(frame) = frames.last_mut() {
                            if outside.is_empty() {
                                keys.attach(frame, &text);
                            } else if !text.is_empty() {
                                // A note inside a note stays with it.
                                frame.push_note(&format!(" ({text})"));
                            }
                        }
                    }
                }
                "span" => {
                    if let Some(frame) = frames.last_mut() {
                        frame.looks.pop();
                    }
                }
                "style" => style = None,
                _ => {}
            },
            Ok(Event::Text(t)) if skip == 0 => {
                if let Some(frame) = frames.last_mut() {
                    frame.push_source(&t);
                }
            }
            Ok(Event::GeneralRef(r)) if skip == 0 => {
                if let Some(frame) = frames.last_mut() {
                    let mut text = String::new();
                    push_ref(&mut text, &r);
                    frame.push(&text);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(xml_err(e)),
            _ => {}
        }
        buf.clear();
    }
    Ok(Converted {
        markdown: blocks_to_md(&blocks),
        left_out,
    })
}

/// Paragraph style id to lower-case style name. Word translates ids, not names.
fn docx_style_names(path: &Path) -> Result<HashMap<String, String>> {
    let xml = match read_zip_entry(path, "word/styles.xml") {
        Ok(xml) => xml,
        Err(Error::InvalidName) => return Ok(HashMap::new()),
        Err(e) => return Err(e),
    };
    let mut reader = xml_reader(&xml);
    let mut buf = Vec::new();
    let mut names = HashMap::new();
    let mut id: Option<String> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                "style" => {
                    id = attr(&e, "styleId")
                        .filter(|_| attr(&e, "type").is_none_or(|t| t == "paragraph"));
                }
                "name" => {
                    if let (Some(id), Some(name)) = (&id, attr(&e, "val")) {
                        names.insert(id.clone(), name.to_lowercase());
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) if e.local_name().as_ref() == "style" => id = None,
            Ok(Event::Eof) => break,
            Err(e) => return Err(xml_err(e)),
            _ => {}
        }
        buf.clear();
    }
    Ok(names)
}

fn docx_heading(names: &HashMap<String, String>, id: &str) -> Option<u8> {
    if let Some(name) = names.get(id) {
        if name == "title" {
            return Some(1);
        }
        let level: u8 = name.strip_prefix("heading ")?.parse().ok()?;
        return Some(level.clamp(1, 4));
    }
    let s = id.to_ascii_lowercase().replace(' ', "");
    if s.contains("heading1") || s == "title" {
        Some(1)
    } else if s.contains("heading2") {
        Some(2)
    } else if s.contains("heading3") {
        Some(3)
    } else {
        None
    }
}

/// Set the look of the open run from one run property.
fn docx_run_property(e: &BytesStart<'_>, look: &mut Look) {
    let val = attr(e, "val");
    let on = !matches!(val.as_deref(), Some("0" | "false" | "off"));
    match e.local_name().as_ref() {
        "b" => look.bold = on,
        "i" => look.italic = on,
        "strike" => look.strike = on,
        "rStyle" => match val.as_deref() {
            Some("Emphasis") => look.italic = true,
            Some("Strong") => look.bold = true,
            _ => {}
        },
        _ => {}
    }
}

/// Which note part a reference points into. Their ids are separate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum NoteKind {
    Foot,
    End,
}

type NoteId = (NoteKind, String);

/// One run of paragraphs: the document body, or one note.
#[derive(Default)]
struct Section {
    blocks: Vec<Block>,
    left_out: LeftOut,
}

/// An open `drawing` or `pict`.
#[derive(Default)]
struct Drawing {
    boxed: bool,
    image: bool,
}

/// Read the paragraphs of one DOCX part. A note part yields one section for
/// each note; the document yields one, with no id. `reference` puts a note
/// reference into the open paragraph.
fn docx_sections(
    xml: &str,
    names: &HashMap<String, String>,
    mut reference: impl FnMut(&mut Frame, NoteId, &mut LeftOut),
) -> Result<Vec<(Option<NoteId>, Section)>> {
    let mut reader = xml_reader(xml);
    let mut buf = Vec::new();
    let mut done = Vec::new();
    let mut section = Section::default();
    let mut note: Option<NoteId> = None;
    let mut frames: Vec<Frame> = Vec::new();
    let mut in_t = false;
    // Open elements from the first one whose content is never read.
    let mut skip: Vec<String> = Vec::new();
    let mut deleted_text = false;
    // Open drawings at each text box level. Their own text is not prose.
    let mut drawings: Vec<Vec<Drawing>> = vec![Vec::new()];
    loop {
        let drawn = drawings.last().is_some_and(|level| !level.is_empty());
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if !skip.is_empty() => {
                let local = e.local_name().as_ref().to_string();
                match local.as_str() {
                    // A comment on deleted text is still a comment.
                    "commentReference" if !skip.iter().any(|n| n == "Fallback") => {
                        section.left_out.comments += 1;
                    }
                    "t" | "delText" => deleted_text = true,
                    _ => {}
                }
                skip.push(local);
            }
            Ok(Event::End(_)) if !skip.is_empty() => {
                if let Some(closed) = skip.pop() {
                    if skip.is_empty() && closed == "del" && deleted_text {
                        section.left_out.deletions += 1;
                    }
                }
            }
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                // `del`, `rPrChange`, and `pPrChange` hold what a tracked change replaced.
                local @ ("instrText" | "object" | "Fallback" | "moveFrom" | "del" | "rPrChange"
                | "pPrChange") => {
                    deleted_text = false;
                    skip.push(local.to_string());
                }
                local @ ("footnote" | "endnote") => {
                    // Typed notes are Word's separator lines, not text.
                    if attr(&e, "type").is_some_and(|t| t != "normal") {
                        skip.push(local.to_string());
                    } else {
                        let kind = if local == "footnote" {
                            NoteKind::Foot
                        } else {
                            NoteKind::End
                        };
                        note = attr(&e, "id").map(|id| (kind, id));
                        section = Section::default();
                    }
                }
                "drawing" | "pict" => {
                    if let Some(level) = drawings.last_mut() {
                        level.push(Drawing::default());
                    }
                }
                "blip" | "imagedata" => {
                    if let Some(open) = drawings.last_mut().and_then(|level| level.last_mut()) {
                        open.image = true;
                    }
                }
                "txbxContent" => {
                    if let Some(open) = drawings.last_mut().and_then(|level| level.last_mut()) {
                        open.boxed = true;
                    }
                    drawings.push(Vec::new());
                }
                _ if drawn => {}
                "p" => frames.push(Frame::default()),
                "commentReference" => section.left_out.comments += 1,
                local => {
                    let Some(frame) = frames.last_mut() else {
                        continue;
                    };
                    let in_run = !frame.looks.is_empty();
                    match local {
                        "r" => frame.looks.push(Look::default()),
                        "t" => in_t = true,
                        "pStyle" => {
                            frame.heading = attr(&e, "val").and_then(|id| docx_heading(names, &id));
                        }
                        "br" if in_run => {
                            let kind = attr(&e, "type");
                            if !matches!(kind.as_deref(), Some("page" | "column")) {
                                frame.push("\n");
                            }
                        }
                        "cr" if in_run => frame.push("\n"),
                        "tab" if in_run => frame.push("\t"),
                        "noBreakHyphen" if in_run => frame.push("\u{2011}"),
                        "footnoteReference" | "endnoteReference" => {
                            let kind = if local == "footnoteReference" {
                                NoteKind::Foot
                            } else {
                                NoteKind::End
                            };
                            if let Some(id) = attr(&e, "id") {
                                reference(frame, (kind, id), &mut section.left_out);
                            }
                        }
                        _ => {
                            if let Some(look) = frame.looks.last_mut() {
                                docx_run_property(&e, look);
                            }
                        }
                    }
                }
            },
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "drawing" | "pict" => {
                    if let Some(open) = drawings.last_mut().and_then(Vec::pop) {
                        if open.image || !open.boxed {
                            section.left_out.pictures += 1;
                        }
                    }
                }
                "txbxContent" => {
                    drawings.pop();
                }
                _ if drawn => {}
                "p" => close_frame(&mut frames, &mut section.blocks),
                "r" => {
                    if let Some(frame) = frames.last_mut() {
                        frame.looks.pop();
                    }
                }
                "t" => in_t = false,
                "footnote" | "endnote" => {
                    if let Some(id) = note.take() {
                        done.push((Some(id), std::mem::take(&mut section)));
                    }
                }
                _ => {}
            },
            Ok(Event::Text(t)) if in_t && !drawn && skip.is_empty() => {
                if let Some(frame) = frames.last_mut() {
                    frame.push_source(&t);
                }
            }
            Ok(Event::GeneralRef(r)) if in_t && !drawn && skip.is_empty() => {
                if let Some(frame) = frames.last_mut() {
                    let mut text = String::new();
                    push_ref(&mut text, &r);
                    frame.push(&text);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(xml_err(e)),
            _ => {}
        }
        buf.clear();
    }
    done.push((None, section));
    Ok(done)
}

/// Holds the place of a reference made inside another note.
const NESTED_OPEN: char = '\u{F0000}';
const NESTED_CLOSE: char = '\u{F0001}';

fn docx_notes(path: &Path, names: &HashMap<String, String>) -> Result<HashMap<NoteId, Section>> {
    let mut notes = HashMap::new();
    for part in ["word/footnotes.xml", "word/endnotes.xml"] {
        let xml = match read_zip_entry(path, part) {
            Ok(xml) => xml,
            Err(Error::InvalidName) => continue,
            Err(e) => return Err(e),
        };
        let sections = docx_sections(&xml, names, |frame, (kind, id), _| {
            let kind = if kind == NoteKind::Foot { 'f' } else { 'e' };
            frame.push_note(&format!("{NESTED_OPEN}{kind}{id}{NESTED_CLOSE}"));
        })?;
        notes.extend(
            sections
                .into_iter()
                .filter_map(|(id, section)| id.map(|id| (id, section))),
        );
    }
    Ok(notes)
}

/// One note's line, with the notes it refers to in parentheses. A note is read
/// once, so a loop of references ends.
fn docx_note_line(
    notes: &HashMap<NoteId, Section>,
    id: NoteId,
    used: &mut HashSet<NoteId>,
    left_out: &mut LeftOut,
    depth: u8,
) -> String {
    let Some(section) = notes.get(&id) else {
        return String::new();
    };
    if depth > 8 || !used.insert(id) {
        return String::new();
    }
    left_out.add(section.left_out);
    let raw = note_text(&section.blocks);
    let mut pieces = raw.split(NESTED_OPEN);
    let mut out = pieces.next().unwrap_or("").to_string();
    for piece in pieces {
        let Some((mark, rest)) = piece.split_once(NESTED_CLOSE) else {
            out.push_str(piece);
            continue;
        };
        let mut chars = mark.chars();
        let kind = match chars.next() {
            Some('f') => NoteKind::Foot,
            _ => NoteKind::End,
        };
        let inner = docx_note_line(notes, (kind, chars.collect()), used, left_out, depth + 1);
        if !inner.is_empty() {
            out.push_str(&format!(" ({inner})"));
        }
        out.push_str(rest);
    }
    out.trim().to_string()
}

fn docx_to_md(path: &Path) -> Result<Converted> {
    refuse_macros(path)?;
    let xml = read_zip_entry(path, "word/document.xml")?;
    let names = docx_style_names(path)?;
    let notes = docx_notes(path, &names)?;
    let mut used = HashSet::new();
    let mut keys = NoteKeys::new(path);
    let sections = docx_sections(&xml, &names, |frame, id, left_out| {
        let text = docx_note_line(&notes, id, &mut used, left_out, 0);
        keys.attach(frame, &text);
    })?;
    let mut blocks = Vec::new();
    let mut left_out = LeftOut::default();
    for (_, section) in sections {
        blocks.extend(section.blocks);
        left_out.add(section.left_out);
    }
    Ok(Converted {
        markdown: blocks_to_md(&blocks),
        left_out,
    })
}

fn push_ref(buf: &mut String, reference: &quick_xml::events::BytesRef<'_>) {
    if let Ok(Some(ch)) = reference.resolve_char_ref() {
        buf.push(ch);
        return;
    }
    if let Some(value) = quick_xml::escape::resolve_predefined_entity(reference) {
        buf.push_str(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> std::path::PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-office-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn odt_and_docx_roundtrip_headings_and_tags() {
        let dir = tmp();
        let md = "# The Wake\n\n## Harbor\n\nThe tide pulled Tom & Jerry.\n\n@tag: Mara | Mara\n\n%Short: note\n\n### Scene\n\nGulls.\n";
        let odt = dir.join("wake.odt");
        let docx = dir.join("wake.docx");
        write_odt(&odt, md).unwrap();
        write_docx(&docx, md).unwrap();
        let odt_back = to_markdown(&odt).unwrap();
        let docx_back = to_markdown(&docx).unwrap();
        for back in [&odt_back, &docx_back] {
            assert!(back.contains("# The Wake"));
            assert!(back.contains("## Harbor"));
            assert!(back.contains("### Scene"));
            assert!(back.contains("The tide pulled Tom & Jerry"));
            assert!(back.contains("@tag: Mara | Mara"));
            assert!(back.contains("%Short: note"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Copy `src` into `dest` and add one extra entry.
    fn with_extra_entry(src: &std::path::Path, dest: &std::path::Path, name: &str) {
        let mut archive = ZipArchive::new(File::open(src).unwrap()).unwrap();
        let mut zip = ZipWriter::new(File::create(dest).unwrap());
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).unwrap();
            zip.start_file(entry.name().unwrap().into_owned(), opts)
                .unwrap();
            zip.write_all(&buf).unwrap();
        }
        zip.start_file(name, opts).unwrap();
        zip.write_all(b"\0macro").unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn odt_and_docx_with_macros_or_embeddings_are_refused() {
        let dir = tmp();
        let md = "# The Wake\n\nSecret prose.\n";
        let odt = dir.join("clean.odt");
        let docx = dir.join("clean.docx");
        write_odt(&odt, md).unwrap();
        write_docx(&docx, md).unwrap();
        let cases = [
            (&odt, "bad-basic.odt", "Basic/Standard/Macros.xml"),
            (&odt, "bad-embed.odt", "Object 1/embeddings/oleObject1.bin"),
            (&docx, "bad-vba.docx", "word/vbaProject.bin"),
            (&docx, "bad-embed.docx", "word/embeddings/oleObject1.bin"),
        ];
        for (src, name, entry) in cases {
            let bad = dir.join(name);
            with_extra_entry(src, &bad, entry);
            match to_markdown(&bad) {
                Err(Error::OfficeMacros(n)) => assert_eq!(n, name),
                other => panic!("{name}: expected OfficeMacros, got {other:?}"),
            }
        }
        assert!(to_markdown(&odt).unwrap().contains("Secret prose"));
        assert!(to_markdown(&docx).unwrap().contains("Secret prose"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn zip_of(dest: &Path, entries: &[(&str, &str)]) {
        let mut zip = ZipWriter::new(File::create(dest).unwrap());
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, body) in entries {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn import(file: &str, entries: &[(&str, &str)]) -> String {
        let dir = tmp();
        let path = dir.join(file);
        zip_of(&path, entries);
        let md = to_markdown(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        md
    }

    fn odt_styled(styles: &str, body: &str) -> String {
        let xml = format!(
            "<office:document-content><office:automatic-styles>{styles}</office:automatic-styles>\
             <office:body><office:text>{body}</office:text></office:body></office:document-content>"
        );
        import("in.odt", &[("content.xml", &xml)])
    }

    fn odt(body: &str) -> String {
        odt_styled("", body)
    }

    fn docx(body: &str) -> String {
        let xml = format!("<w:document><w:body>{body}</w:body></w:document>");
        import("in.docx", &[("word/document.xml", &xml)])
    }

    #[test]
    fn odt_comment_keeps_the_prose() {
        let md = odt(
            "<text:p>The door closed <office:annotation><dc:creator>Ed</dc:creator>\
             <text:p>Too fast?</text:p></office:annotation>behind them.</text:p>",
        );
        assert_eq!(md, "The door closed behind them.\n");
    }

    #[test]
    fn odt_footnote_keeps_the_prose() {
        let md = odt(
            "<text:p>The tide turned<text:note text:note-class=\"footnote\">\
             <text:note-citation>1</text:note-citation><text:note-body>\
             <text:p>A note.</text:p></text:note-body></text:note> at noon.</text:p>",
        );
        assert_eq!(
            unhashed(&md),
            "The tide turned[footnote:fn1] at noon.\n\n%Footnote.fn1: A note.\n"
        );
    }

    #[test]
    fn odt_tracked_deletion_stays_deleted() {
        let md = odt("<text:tracked-changes><text:changed-region><text:deletion>\
             <office:change-info><dc:creator>Ed</dc:creator></office:change-info>\
             <text:p>CUT TEXT</text:p></text:deletion></text:changed-region>\
             </text:tracked-changes><text:p>Kept.<text:change text:change-id=\"c1\"/></text:p>");
        assert_eq!(md, "Kept.\n");
    }

    #[test]
    fn line_breaks_stay_two_lines() {
        let md = odt("<text:p>line one<text:line-break/>line two</text:p>");
        assert_eq!(md, "line one\nline two\n");
        let md = docx(
            "<w:p><w:r><w:t>line one</w:t><w:br/><w:t>line two</w:t></w:r>\
             <w:r><w:br w:type=\"page\"/></w:r></w:p>",
        );
        assert_eq!(md, "line one\nline two\n");
    }

    #[test]
    fn a_later_line_never_turns_into_a_heading_comment_or_tag() {
        let md = odt(
            "<text:p>Room<text:line-break/># four<text:line-break/><text:line-break/>\
             % of it<text:line-break/>@ dawn</text:p>",
        );
        assert_eq!(md, "Room # four % of it @ dawn\n");
    }

    #[test]
    fn docx_text_box_follows_its_paragraph() {
        let md = docx(
            "<w:p><w:r><w:t xml:space=\"preserve\">Before the box, </w:t></w:r><w:r><w:drawing>\
             <wp:inline><a:p><a:r><a:t>shape</a:t></a:r></a:p><wps:txbx><w:txbxContent>\
             <w:p><w:r><w:t>Inside the box.</w:t></w:r></w:p></w:txbxContent></wps:txbx>\
             </wp:inline></w:drawing></w:r><w:r><w:t>and after.</w:t></w:r></w:p>",
        );
        assert_eq!(md, "Before the box, and after.\n\nInside the box.\n");
    }

    #[test]
    fn odt_styles_spaces_tabs_and_empty_paragraphs() {
        let md = odt_styled(
            "<style:style style:name=\"T1\" style:family=\"text\">\
             <style:text-properties fo:font-style=\"italic\"/></style:style>",
            "<text:p>One <text:span text:style-name=\"T1\">soft</text:span>\
             <text:s text:c=\"2\"/>word<text:tab/>here.</text:p><text:p/><text:p>Two.</text:p>",
        );
        assert_eq!(md, "One _soft_  word here.\n\nTwo.\n");
    }

    #[test]
    fn docx_run_formatting_and_tabs() {
        let md = docx(
            "<w:p><w:pPr><w:tabs><w:tab w:val=\"left\"/></w:tabs><w:rPr><w:b/></w:rPr></w:pPr>\
             <w:r><w:tab/><w:t xml:space=\"preserve\">A </w:t></w:r>\
             <w:r><w:rPr><w:b/></w:rPr><w:t>bold</w:t></w:r>\
             <w:r><w:t xml:space=\"preserve\"> and </w:t></w:r>\
             <w:r><w:rPr><w:i/></w:rPr><w:t>slanted</w:t></w:r>\
             <w:r><w:t xml:space=\"preserve\"> and </w:t></w:r>\
             <w:r><w:rPr><w:b w:val=\"0\"/></w:rPr><w:t>plain.</w:t></w:r></w:p>",
        );
        assert_eq!(md, "A **bold** and _slanted_ and plain.\n");
    }

    #[test]
    fn docx_alternate_content_is_read_once() {
        let boxed = "<w:txbxContent><w:p><w:r><w:t>Boxed.</w:t></w:r></w:p></w:txbxContent>";
        let md = docx(&format!(
            "<w:p><w:r><mc:AlternateContent><mc:Choice><w:drawing>{boxed}</w:drawing></mc:Choice>\
             <mc:Fallback><w:pict>{boxed}</w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>"
        ));
        assert_eq!(md, "Boxed.\n");
    }

    #[test]
    fn docx_moved_text_is_read_once() {
        let md = docx(
            "<w:p><w:moveFrom><w:r><w:t>Moved.</w:t></w:r></w:moveFrom></w:p>\
             <w:p><w:moveTo><w:r><w:t>Moved.</w:t></w:r></w:moveTo></w:p>",
        );
        assert_eq!(md, "Moved.\n");
    }

    #[test]
    fn docx_heading_comes_from_the_style_name() {
        let styles = "<w:styles><w:style w:type=\"paragraph\" w:styleId=\"berschrift1\">\
                      <w:name w:val=\"heading 1\"/></w:style></w:styles>";
        let document = "<w:document><w:body><w:p><w:pPr><w:pStyle w:val=\"berschrift1\"/></w:pPr>\
                        <w:r><w:rPr><w:b/></w:rPr><w:t>The Wake</w:t></w:r></w:p></w:body></w:document>";
        let md = import(
            "in.docx",
            &[("word/document.xml", document), ("word/styles.xml", styles)],
        );
        assert_eq!(md, "# The Wake\n");
    }

    #[test]
    fn italic_inside_a_word_uses_shortcodes() {
        let md = docx(
            "<w:p><w:r><w:t>un</w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>believ</w:t></w:r>\
             <w:r><w:t>able</w:t></w:r></w:p>",
        );
        assert_eq!(md, "un[i]believ[/i]able\n");
        let runs = crate::prose::inline(md.trim());
        assert!(runs.iter().any(|r| r.italic && r.text == "believ"));
    }

    #[test]
    fn a_bold_scene_break_stays_a_scene_break() {
        let md = docx("<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>* * *</w:t></w:r></w:p>");
        assert_eq!(md, "* * *\n");
    }

    fn convert_of(file: &str, entries: &[(&str, &str)]) -> Converted {
        let dir = tmp();
        let path = dir.join(file);
        zip_of(&path, entries);
        let converted = convert(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        converted
    }

    fn odt_convert(body: &str) -> Converted {
        let xml = format!(
            "<office:document-content><office:body><office:text>{body}</office:text>\
             </office:body></office:document-content>"
        );
        convert_of("in.odt", &[("content.xml", &xml)])
    }

    fn docx_convert(body: &str, footnotes: &str, endnotes: &str) -> Converted {
        let document = format!("<w:document><w:body>{body}</w:body></w:document>");
        let foot = format!("<w:footnotes>{footnotes}</w:footnotes>");
        let end = format!("<w:endnotes>{endnotes}</w:endnotes>");
        convert_of(
            "in.docx",
            &[
                ("word/document.xml", &document),
                ("word/footnotes.xml", &foot),
                ("word/endnotes.xml", &end),
            ],
        )
    }

    fn left(comments: u32, deletions: u32, pictures: u32) -> LeftOut {
        LeftOut {
            comments,
            deletions,
            pictures,
        }
    }

    /// The import with each key's file hash cut off, so it can be compared.
    fn unhashed(md: &str) -> String {
        let mut out = String::new();
        let mut rest = md;
        while let Some(at) = rest.find('x') {
            let (head, tail) = rest.split_at(at);
            out.push_str(head);
            let keyed = head
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .ends_with("fn")
                && tail.len() > 6
                && tail.chars().skip(1).take(6).all(|c| c.is_ascii_hexdigit());
            if keyed {
                rest = &tail[7..];
            } else {
                out.push('x');
                rest = &tail[1..];
            }
        }
        out.push_str(rest);
        out
    }

    fn odt_note(body: &str) -> String {
        format!(
            "<text:note text:note-class=\"footnote\"><text:note-citation>1</text:note-citation>\
             <text:note-body>{body}</text:note-body></text:note>"
        )
    }

    fn footnote(id: u32, body: &str) -> String {
        format!("<w:footnote w:id=\"{id}\">{body}</w:footnote>")
    }

    fn para(text: &str) -> String {
        format!("<w:p><w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r></w:p>")
    }

    const REF: &str = "<w:r><w:footnoteReference w:id=\"1\"/></w:r>";

    #[test]
    fn odt_footnote_is_kept_outside_emphasis() {
        let note = odt_note("<text:p>First.</text:p><text:p>Second.</text:p>");
        let md = odt_styled(
            "<style:style style:name=\"T1\" style:family=\"text\">\
             <style:text-properties fo:font-style=\"italic\"/></style:style>",
            &format!(
                "<text:p><text:span text:style-name=\"T1\">The tide{note} turned.</text:span>\
                 </text:p><text:p>Next.</text:p>"
            ),
        );
        assert_eq!(
            unhashed(&md),
            "_The tide_[footnote:fn1] _turned._\n\n%Footnote.fn1: First. Second.\n\nNext.\n"
        );
    }

    #[test]
    fn docx_footnote_and_endnote_with_one_id_stay_apart() {
        let footnotes = format!(
            "<w:footnote w:type=\"separator\" w:id=\"-1\">{}</w:footnote>{}",
            para("SEPARATOR"),
            footnote(
                1,
                "<w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space=\"preserve\"> At </w:t></w:r>\
                 <w:r><w:rPr><w:i/></w:rPr><w:t>neap</w:t></w:r></w:p>"
            )
        );
        let endnotes = format!("<w:endnote w:id=\"1\">{}</w:endnote>", para("The end."));
        let out = docx_convert(
            "<w:p><w:r><w:rPr><w:i/></w:rPr><w:t>Low</w:t></w:r><w:r><w:rPr><w:i/></w:rPr>\
             <w:footnoteReference w:id=\"1\"/></w:r><w:r><w:t xml:space=\"preserve\"> water.\
             </w:t></w:r><w:r><w:endnoteReference w:id=\"1\"/></w:r></w:p>",
            &footnotes,
            &endnotes,
        );
        assert_eq!(
            unhashed(&out.markdown),
            "_Low_[footnote:fn1] water.[footnote:fn2]\n\n%Footnote.fn1: At _neap_\n\n\
             %Footnote.fn2: The end.\n"
        );
        assert!(out.markdown.contains("[footnote:fn1x"));
        assert_eq!(out.left_out, left(0, 0, 0));
    }

    #[test]
    fn a_note_on_a_line_that_is_not_prose_follows_it() {
        let note = |text: &str| odt_note(&format!("<text:p>{text}</text:p>"));
        let md = odt(&format!(
            "<text:h text:outline-level=\"2\">Harbor{}</text:h><text:p>* * *{}</text:p>\
             <text:p>% hidden{}</text:p><text:p>{}</text:p>",
            note("h"),
            note("b"),
            note("c"),
            note("alone"),
        ));
        assert_eq!(
            unhashed(&md),
            "## Harbor\n\n[footnote:fn1]\n\n%Footnote.fn1: h\n\n\
             * * *\n\n[footnote:fn2]\n\n%Footnote.fn2: b\n\n\
             % hidden\n\n[footnote:fn3]\n\n%Footnote.fn3: c\n\n\
             [footnote:fn4]\n\n%Footnote.fn4: alone\n"
        );
    }

    #[test]
    fn notes_in_tables_and_lists_are_kept() {
        let note = |text: &str| odt_note(&format!("<text:p>{text}</text:p>"));
        let md = odt(&format!(
            "<text:list><text:list-item><text:p>Item{}</text:p></text:list-item></text:list>\
             <table:table><table:table-row><table:table-cell><text:p>Cell{}</text:p>\
             </table:table-cell></table:table-row></table:table>",
            note("one"),
            note("two"),
        ));
        assert_eq!(
            unhashed(&md),
            "Item[footnote:fn1]\n\n%Footnote.fn1: one\n\nCell[footnote:fn2]\n\n\
             %Footnote.fn2: two\n"
        );
    }

    #[test]
    fn a_note_inside_a_note_stays_in_its_text() {
        let inner = odt_note("<text:p>inner</text:p>");
        let md = odt(&format!(
            "<text:p>A{}.</text:p>",
            odt_note(&format!("<text:p>outer{inner} end</text:p>"))
        ));
        assert_eq!(
            unhashed(&md),
            "A[footnote:fn1].\n\n%Footnote.fn1: outer (inner) end\n"
        );
        // A loop of references ends.
        let out = docx_convert(
            &format!("<w:p><w:r><w:t>A</w:t></w:r>{REF}</w:p>"),
            &format!(
                "{}{}",
                footnote(
                    1,
                    "<w:p><w:r><w:t>outer</w:t><w:footnoteReference w:id=\"2\"/></w:r></w:p>"
                ),
                footnote(
                    2,
                    "<w:p><w:r><w:t>inner</w:t><w:footnoteReference w:id=\"1\"/></w:r></w:p>"
                ),
            ),
            "",
        );
        assert_eq!(
            unhashed(&out.markdown),
            "A[footnote:fn1]\n\n%Footnote.fn1: outer (inner)\n"
        );
    }

    #[test]
    fn a_missing_empty_or_deleted_note_leaves_no_reference() {
        let out = docx_convert(
            &format!(
                "<w:p><w:r><w:t>Kept</w:t></w:r>{REF}<w:r><w:footnoteReference w:id=\"9\"/></w:r>\
                 <w:del><w:r><w:footnoteReference w:id=\"2\"/></w:r></w:del>\
                 <mc:AlternateContent><mc:Fallback><w:r><w:footnoteReference w:id=\"2\"/></w:r>\
                 </mc:Fallback></mc:AlternateContent></w:p>"
            ),
            &format!("{}{}", footnote(1, &para(" ")), footnote(2, &para("GONE"))),
            "",
        );
        assert_eq!(out.markdown, "Kept\n");
        let md = odt(&format!(
            "<text:tracked-changes><text:changed-region><text:deletion><text:p>x{}</text:p>\
             </text:deletion></text:changed-region></text:tracked-changes><text:p>Kept{}</text:p>",
            odt_note("<text:p>GONE</text:p>"),
            odt_note("<text:p/>"),
        ));
        assert_eq!(md, "Kept\n");
    }

    #[test]
    fn odt_counts_what_it_leaves_out() {
        let comment = "<office:annotation><text:p>Too fast?</text:p></office:annotation>";
        let out = odt_convert(&format!(
            "<text:tracked-changes><text:changed-region><text:deletion><text:p>CUT{comment}</text:p>\
             </text:deletion></text:changed-region><text:changed-region><text:insertion/>\
             </text:changed-region></text:tracked-changes>\
             <text:p>One{comment}<office:annotation-end/>.<draw:frame><draw:image/><draw:image/>\
             </draw:frame><draw:frame><draw:text-box><text:p>Boxed<draw:frame><draw:image/>\
             </draw:frame></text:p></draw:text-box></draw:frame>{}</text:p>",
            odt_note(&format!(
                "<text:p>n{comment}<draw:frame><draw:image/></draw:frame></text:p>"
            )),
        ));
        assert_eq!(out.left_out, left(3, 1, 3));
        assert!(out.markdown.contains("Boxed") && !out.markdown.contains("CUT"));
    }

    #[test]
    fn docx_counts_what_it_leaves_out() {
        let comment = "<w:commentRangeStart w:id=\"0\"/><w:commentRangeEnd w:id=\"0\"/>\
                       <w:r><w:commentReference w:id=\"0\"/></w:r>";
        let picture = "<w:r><w:drawing><pic:blipFill><a:blip/></pic:blipFill></w:drawing></w:r>";
        let boxed = "<w:txbxContent><w:p><w:r><w:t>Boxed.</w:t></w:r></w:p></w:txbxContent>";
        let body = format!(
            "<w:p>{comment}{picture}<w:r><mc:AlternateContent><mc:Choice>{picture}</mc:Choice>\
             <mc:Fallback><w:pict><v:imagedata/></w:pict>{comment}</mc:Fallback>\
             </mc:AlternateContent></w:r>\
             <w:r><w:drawing>{boxed}</w:drawing></w:r>\
             <w:del><w:r><w:delText>CUT</w:delText></w:r>{comment}</w:del>\
             <w:del><w:r><w:t>CUT</w:t></w:r></w:del>\
             <w:pPr><w:rPr><w:del w:id=\"1\"/></w:rPr></w:pPr>{REF}</w:p>"
        );
        let note = format!(
            "<w:p><w:r><w:t>n</w:t></w:r>{comment}{picture}\
             <w:del><w:r><w:delText>CUT</w:delText></w:r></w:del></w:p>"
        );
        // Nothing in an unused note is part of the document.
        let out = docx_convert(&body, &(footnote(1, &note) + &footnote(2, &note)), "");
        assert_eq!(out.left_out, left(3, 3, 3));
        assert!(!out.markdown.contains("CUT"));
        assert!(out.markdown.contains("%Footnote.fn1x") && out.markdown.contains(": n\n"));
    }
}
