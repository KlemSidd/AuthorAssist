//! Interchange import: txt/md copies become FileFormatSpec 1.5 `.nwd`.
//! Source is never the live replica. Destination files are never `.md`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use aa_ipc::{
    InterchangeChapterPreview, InterchangeImportResult, InterchangeImportSpec, InterchangeLeftOut,
    InterchangePreview, InterchangeScenePreview, ItemCreate,
};
use nw_format::count_text;
use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::interchange::{dest_inside_replica, ensure_heading, InterchangeFormat};
use crate::ix_office::LeftOut;
use crate::nwd::{read_nwd, write_nwd};
use crate::open::OpenUniverse;

#[derive(Debug, Clone)]
struct ParsedDoc {
    title: Option<String>,
    title_body: String,
    parts: Vec<ParsedPart>,
    left_out: LeftOut,
}

/// Chapters that share one parent. `act` is a Novelcrafter `##` part; `None`
/// means the chapters sit on the novel root.
#[derive(Debug, Clone)]
struct ParsedPart {
    act: Option<String>,
    lead: String,
    chapters: Vec<ParsedChapter>,
}

#[derive(Debug, Clone)]
struct ParsedChapter {
    name: String,
    body: String,
    scenes: Vec<ParsedScene>,
}

#[derive(Debug, Clone)]
struct ParsedScene {
    name: String,
    body: String,
}

pub fn preview(
    open: &OpenUniverse,
    format: InterchangeFormat,
    src: impl AsRef<Path>,
) -> Result<InterchangePreview> {
    let parsed = load_parsed(open, format, src.as_ref())?;
    let chapters: Vec<InterchangeChapterPreview> = parsed
        .parts
        .iter()
        .flat_map(|part| {
            part.chapters.iter().map(|ch| InterchangeChapterPreview {
                name: ch.name.clone(),
                words: count_text(&ch.body).words
                    + ch.scenes
                        .iter()
                        .map(|s| count_text(&s.body).words)
                        .sum::<u64>(),
                scenes: ch
                    .scenes
                    .iter()
                    .map(|s| InterchangeScenePreview {
                        name: s.name.clone(),
                        words: count_text(&s.body).words,
                    })
                    .collect(),
                act: part.act.clone(),
            })
        })
        .collect();
    let has_scenes = chapters.iter().any(|c| !c.scenes.is_empty());
    Ok(InterchangePreview {
        title: parsed.title,
        chapters,
        has_scenes,
        left_out: (parsed.left_out != LeftOut::default()).then_some(InterchangeLeftOut {
            comments: parsed.left_out.comments,
            deletions: parsed.left_out.deletions,
            pictures: parsed.left_out.pictures,
        }),
    })
}

pub fn import_text(
    open: &mut OpenUniverse,
    format: InterchangeFormat,
    src: impl AsRef<Path>,
    spec: &InterchangeImportSpec,
) -> Result<InterchangeImportResult> {
    let mut parsed = load_parsed(open, format, src.as_ref())?;
    if spec.place.trim() != "book" {
        fold_title_body(&mut parsed);
    }
    match spec.place.trim() {
        "book" => import_new_book(open, parsed, spec),
        "chapters" => import_chapters(open, parsed, spec, true),
        "chapter" => import_one_chapter(open, parsed, spec),
        "scene" => import_scene(open, parsed, spec),
        "compendium" => import_compendium(open, parsed, spec),
        _ => Err(Error::InvalidName),
    }
}

fn load_parsed(open: &OpenUniverse, format: InterchangeFormat, src: &Path) -> Result<ParsedDoc> {
    if matches!(
        format,
        InterchangeFormat::Html
            | InterchangeFormat::WordStyled
            | InterchangeFormat::Idml
            | InterchangeFormat::Pandoc
    ) {
        // HTML and Word for typesetting are export copies. Import takes
        // Markdown, text, ODT, or Word.
        return Err(Error::InvalidName);
    }
    if !src.exists() {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            src.display().to_string(),
        )));
    }
    let src = fs::canonicalize(src)?;
    let root = fs::canonicalize(open.root())?;
    if dest_inside_replica(&root, &src)? {
        return Err(Error::PathEscape(src.display().to_string()));
    }
    if src.is_dir() {
        return load_dir(format, &src);
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    check_import_file(&src)?;
    let mut left_out = LeftOut::default();
    let text = if matches!(format, InterchangeFormat::Odt | InterchangeFormat::Docx)
        || matches!(ext.as_str(), "odt" | "docx")
    {
        let converted = crate::ix_office::convert(&src)?;
        left_out = converted.left_out;
        converted.markdown
    } else {
        read_import_text(&src)?
    };
    let parse_as = match format {
        InterchangeFormat::Txt => InterchangeFormat::Txt,
        _ => InterchangeFormat::Md,
    };
    let mut parsed = parse_document(&text, parse_as);
    parsed.left_out = left_out;
    if parsed.title.is_none() {
        if let Some(stem) = src.file_stem().and_then(|s| s.to_str()) {
            let only = chapters_of(&parsed).count() == 1;
            if only {
                if let Some(ch) = parsed
                    .parts
                    .iter_mut()
                    .find_map(|part| part.chapters.first_mut())
                {
                    if ch.name == "Chapter" {
                        ch.name = stem.to_string();
                    }
                }
            }
            parsed.title = Some(stem.to_string());
        }
    }
    if chapters_of(&parsed).next().is_none() {
        return Err(Error::EmptySelection);
    }
    Ok(parsed)
}

/// Largest document `interchange_import` reads.
const IMPORT_SOURCE_MAX_BYTES: u64 = 256 * 1024 * 1024;

/// A FIFO or device would block or never end; only regular files of a sane
/// size are read.
fn check_import_file(path: &Path) -> Result<()> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() {
        return Err(Error::PathEscape(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    if meta.len() > IMPORT_SOURCE_MAX_BYTES {
        return Err(Error::PathEscape(format!(
            "{} is larger than 256 MiB",
            path.display()
        )));
    }
    Ok(())
}

/// Read a text document, never more than the cap, whatever its size said.
fn read_import_text(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut buf = Vec::new();
    fs::File::open(path)?
        .take(IMPORT_SOURCE_MAX_BYTES + 1)
        .read_to_end(&mut buf)?;
    if buf.len() as u64 > IMPORT_SOURCE_MAX_BYTES {
        return Err(Error::PathEscape(format!(
            "{} is larger than 256 MiB",
            path.display()
        )));
    }
    String::from_utf8(buf)
        .map_err(|err| Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, err)))
}

fn load_dir(format: InterchangeFormat, src: &Path) -> Result<ParsedDoc> {
    let mut files: Vec<PathBuf> = fs::read_dir(src)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            match format {
                InterchangeFormat::Md => ext == "md",
                InterchangeFormat::Txt => ext == "txt" || ext == "text",
                InterchangeFormat::Odt => ext == "odt",
                InterchangeFormat::Docx => ext == "docx",
                InterchangeFormat::Html
                | InterchangeFormat::WordStyled
                | InterchangeFormat::Idml
                | InterchangeFormat::Pandoc => false,
            }
        })
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(Error::EmptySelection);
    }
    let mut parts = Vec::new();
    let mut title = None;
    // The whole folder stays under the same cap as one document.
    let mut total = 0u64;
    let mut inflated = 0u64;
    let mut left_out = LeftOut::default();
    for file in files {
        check_import_file(&file)?;
        total += fs::metadata(&file)?.len();
        if total > IMPORT_SOURCE_MAX_BYTES {
            return Err(Error::PathEscape(format!(
                "{} holds more than 256 MiB of documents",
                src.display()
            )));
        }
        let text = if matches!(format, InterchangeFormat::Odt | InterchangeFormat::Docx) {
            let converted = crate::ix_office::convert(&file)?;
            left_out.add(converted.left_out);
            converted.markdown
        } else {
            read_import_text(&file)?
        };
        // Inflated Office text counts too: many small archives stay capped.
        inflated += text.len() as u64;
        if inflated > IMPORT_SOURCE_MAX_BYTES {
            return Err(Error::PathEscape(format!(
                "{} expands past 256 MiB of text",
                src.display()
            )));
        }
        let parse_as = match format {
            InterchangeFormat::Txt => InterchangeFormat::Txt,
            _ => InterchangeFormat::Md,
        };
        let mut parsed = parse_document(&text, parse_as);
        // Only one title page comes out of a folder, so keep each file's text.
        fold_title_body(&mut parsed);
        if title.is_none() {
            title = parsed.title.clone();
        }
        if chapters_of(&parsed).next().is_none() {
            let name = file
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Chapter")
                .to_string();
            parts.push(ParsedPart {
                act: None,
                lead: String::new(),
                chapters: vec![ParsedChapter {
                    name,
                    body: text,
                    scenes: vec![],
                }],
            });
        } else {
            parts.extend(parsed.parts);
        }
    }
    if parts.iter().all(|part| part.chapters.is_empty()) {
        return Err(Error::EmptySelection);
    }
    Ok(ParsedDoc {
        title,
        title_body: String::new(),
        parts,
        left_out,
    })
}

/// Move the text between a document's title and its first chapter into that
/// chapter. Only a new book has a title page to hold it.
fn fold_title_body(doc: &mut ParsedDoc) {
    if doc.title_body.trim().is_empty() {
        return;
    }
    // Text before the title is already in the chapter. Text after the title
    // follows it, so the source order stays.
    let after_title = doc
        .parts
        .iter()
        .map(|part| part.chapters.len())
        .sum::<usize>()
        == 1
        && doc
            .parts
            .iter()
            .find_map(|part| part.chapters.first())
            .is_some_and(|chapter| doc.title.as_deref() == Some(chapter.name.as_str()));
    let Some(chapter) = doc
        .parts
        .iter_mut()
        .find_map(|part| part.chapters.first_mut())
    else {
        return;
    };
    let lead = std::mem::take(&mut doc.title_body);
    chapter.body = if chapter.body.trim().is_empty() {
        lead
    } else if after_title {
        format!("{}\n\n{}", chapter.body.trim_end(), lead.trim())
    } else {
        format!("{}\n\n{}", lead.trim_end(), chapter.body)
    };
}

fn chapters_of(doc: &ParsedDoc) -> impl Iterator<Item = &ParsedChapter> {
    doc.parts.iter().flat_map(|part| part.chapters.iter())
}

fn parse_document(text: &str, format: InterchangeFormat) -> ParsedDoc {
    let text = nw_format::unix_newlines(text.trim_start_matches('\u{feff}'))
        .replace(['\u{000b}', '\u{000c}'], "\n");
    let lines: Vec<&str> = text.lines().collect();
    let hashed =
        format == InterchangeFormat::Md || lines.iter().any(|l| md_heading(l.trim()).is_some());
    if hashed {
        parse_hashed(&lines)
    } else {
        parse_txt_boundaries(&lines)
    }
}

fn md_heading(line: &str) -> Option<(u8, String)> {
    if !line.starts_with('#') {
        return None;
    }
    let n = line.chars().take_while(|c| *c == '#').count();
    if n == 0 || n > 6 {
        return None;
    }
    let rest = &line[n..];
    if !rest.is_empty() && !rest.starts_with(|c: char| c.is_whitespace()) {
        return None;
    }
    let rest = rest.trim();
    if rest.starts_with('#') {
        return None;
    }
    let name = rest.trim_start_matches('!').trim();
    if name.is_empty() {
        return None;
    }
    Some((n as u8, name.to_string()))
}

/// Novelcrafter exports `#` title, `##` act, `###` chapter, `####` scene.
/// A manuscript that never uses `####` keeps `##` as the chapter and `###` as the scene.
fn uses_act_outline(lines: &[&str]) -> bool {
    let mut chapter = false;
    let mut scene = false;
    for line in lines {
        let Some((level, _)) = md_heading(line.trim()) else {
            continue;
        };
        if level == 3 {
            chapter = true;
        }
        if level == 4 {
            scene = true;
        }
    }
    chapter && scene
}

#[derive(Clone, Copy)]
enum HeadingRole {
    Title,
    Act,
    Chapter,
    Scene,
    Body,
}

fn heading_role(level: u8, acts: bool) -> HeadingRole {
    if acts {
        match level {
            1 => HeadingRole::Title,
            2 => HeadingRole::Act,
            3 => HeadingRole::Chapter,
            4 => HeadingRole::Scene,
            _ => HeadingRole::Body,
        }
    } else {
        match level {
            1 => HeadingRole::Title,
            2 => HeadingRole::Chapter,
            3 => HeadingRole::Scene,
            _ => HeadingRole::Body,
        }
    }
}

/// Several `#` headings and no deeper heading: each one is a chapter.
fn h1_chapters_only(lines: &[&str]) -> bool {
    let mut titles = 0usize;
    for line in lines {
        let Some((level, _)) = md_heading(line.trim()) else {
            continue;
        };
        if level == 1 {
            titles += 1;
        } else {
            return false;
        }
    }
    titles > 1
}

fn parse_hashed(lines: &[&str]) -> ParsedDoc {
    let acts = uses_act_outline(lines);
    let h1_chapters = h1_chapters_only(lines);
    let mut title = None;
    let mut title_body = String::new();
    let mut parts: Vec<ParsedPart> = Vec::new();
    let mut preamble = String::new();
    for line in lines {
        let trimmed = line.trim();
        let mut consumed = false;
        if let Some((level, name)) = md_heading(trimmed) {
            match heading_role(level, acts) {
                HeadingRole::Title if !h1_chapters && title.is_none() && parts.is_empty() => {
                    title = Some(name);
                    consumed = true;
                }
                HeadingRole::Title if h1_chapters => {
                    open_part(&mut parts);
                    if let Some(part) = parts.last_mut() {
                        part.chapters.push(ParsedChapter {
                            name,
                            body: String::new(),
                            scenes: vec![],
                        });
                    }
                    consumed = true;
                }
                HeadingRole::Act => {
                    parts.push(ParsedPart {
                        act: Some(name),
                        lead: String::new(),
                        chapters: vec![],
                    });
                    consumed = true;
                }
                HeadingRole::Chapter => {
                    open_part(&mut parts);
                    if let Some(part) = parts.last_mut() {
                        part.chapters.push(ParsedChapter {
                            name,
                            body: String::new(),
                            scenes: vec![],
                        });
                    }
                    consumed = true;
                }
                HeadingRole::Scene => {
                    open_part(&mut parts);
                    if let Some(part) = parts.last_mut() {
                        if part.chapters.is_empty() {
                            part.chapters.push(ParsedChapter {
                                name: "Chapter".into(),
                                body: String::new(),
                                scenes: vec![],
                            });
                        }
                        if let Some(chapter) = part.chapters.last_mut() {
                            chapter.scenes.push(ParsedScene {
                                name,
                                body: String::new(),
                            });
                        }
                    }
                    consumed = true;
                }
                _ => {}
            }
        }
        if !consumed {
            push_line(
                &mut parts,
                &mut title_body,
                &mut preamble,
                title.is_some(),
                line,
            );
        }
    }
    finish_parsed(title, title_body, preamble, parts)
}

fn open_part(parts: &mut Vec<ParsedPart>) {
    if parts.is_empty() {
        parts.push(ParsedPart {
            act: None,
            lead: String::new(),
            chapters: vec![],
        });
    }
}

/// Longer lines that start with `Chapter` or `Act` are read as prose.
const TXT_HEADING_MAX_WORDS: usize = 8;
/// The same, when punctuation sets a title apart: `Chapter 7: …`.
const TXT_TITLED_MAX_WORDS: usize = 24;

/// A heading, not a sentence that starts with the same word. A line that is
/// not one stays in the text.
fn is_txt_boundary(line: &str) -> bool {
    let words: Vec<&str> = line.split_whitespace().collect();
    let Some((first, rest)) = words.split_first() else {
        return false;
    };
    if !matches!(*first, "Chapter" | "CHAPTER" | "Act" | "ACT") {
        return false;
    }
    let Some((second, tail)) = rest.split_first() else {
        return true;
    };
    // The number can take up to three words: `One Hundred:`, `Twenty One -`.
    let titled = second.ends_with('.')
        || second.contains(['\u{2013}', '\u{2014}'])
        || rest
            .iter()
            .take(3)
            .any(|word| word.ends_with(':') || matches!(*word, "-" | "\u{2013}" | "\u{2014}"));
    let limit = if titled {
        TXT_TITLED_MAX_WORDS
    } else {
        TXT_HEADING_MAX_WORDS
    };
    if words.len() > limit {
        return false;
    }
    // "Act I did not see it coming" is the pronoun: a lower-case word follows.
    if *second == "I"
        && tail
            .first()
            .is_some_and(|word| word.starts_with(char::is_lowercase))
    {
        return false;
    }
    let number = second
        .split(['.', ':', '\u{2013}', '\u{2014}'])
        .next()
        .unwrap_or(second);
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
        || is_roman_numeral(number)
        || is_spelled_number(number)
}

/// Upper case and well formed, up to 399, so `did` and `MILD` are words.
fn is_roman_numeral(word: &str) -> bool {
    let mut rest = word;
    for _ in 0..3 {
        rest = rest.strip_prefix('C').unwrap_or(rest);
    }
    for group in [["XC", "XL", "L", "X"], ["IX", "IV", "V", "I"]] {
        let [nine, four, five, one] = group;
        if let Some(after) = rest.strip_prefix(nine).or_else(|| rest.strip_prefix(four)) {
            rest = after;
            continue;
        }
        rest = rest.strip_prefix(five).unwrap_or(rest);
        for _ in 0..3 {
            rest = rest.strip_prefix(one).unwrap_or(rest);
        }
    }
    !word.is_empty() && rest.is_empty()
}

/// `one` to `one hundred`, as its first word: `Twenty-One`, or `TWENTY` of
/// `TWENTY ONE`.
fn is_spelled_number(word: &str) -> bool {
    const UNITS: [&str; 9] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    const TEENS: [&str; 10] = [
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 8] = [
        "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    let word = word.to_ascii_lowercase();
    if let Some((tens, unit)) = word.split_once('-') {
        return (TENS.contains(&tens) && UNITS.contains(&unit))
            || (tens == "one" && unit == "hundred");
    }
    let word = word.as_str();
    UNITS.contains(&word) || TEENS.contains(&word) || TENS.contains(&word) || word == "hundred"
}

fn parse_txt_boundaries(lines: &[&str]) -> ParsedDoc {
    let mut chapters: Vec<ParsedChapter> = Vec::new();
    let mut preamble = String::new();
    for line in lines {
        if is_txt_boundary(line) {
            chapters.push(ParsedChapter {
                name: line.trim().to_string(),
                body: String::new(),
                scenes: vec![],
            });
            continue;
        }
        if let Some(ch) = chapters.last_mut() {
            push_body(&mut ch.body, line);
        } else {
            push_body(&mut preamble, line);
        }
    }
    let parts = if chapters.is_empty() {
        Vec::new()
    } else {
        vec![ParsedPart {
            act: None,
            lead: String::new(),
            chapters,
        }]
    };
    finish_parsed(None, String::new(), preamble, parts)
}

fn push_line(
    parts: &mut [ParsedPart],
    title_body: &mut String,
    preamble: &mut String,
    has_title: bool,
    line: &str,
) {
    if let Some(part) = parts.last_mut() {
        if let Some(ch) = part.chapters.last_mut() {
            if let Some(scene) = ch.scenes.last_mut() {
                push_body(&mut scene.body, line);
            } else {
                push_body(&mut ch.body, line);
            }
        } else {
            push_body(&mut part.lead, line);
        }
    } else if has_title {
        push_body(title_body, line);
    } else {
        push_body(preamble, line);
    }
}

fn push_body(body: &mut String, line: &str) {
    if !body.is_empty() {
        body.push('\n');
    }
    body.push_str(&escape_meta_prose(line));
}

/// Keep a prose line that starts with `%` or `@` from becoming a comment or
/// keyword when the scene is exported.
fn escape_meta_prose(line: &str) -> String {
    let trimmed = line.trim_start();
    if is_imported_meta(trimmed) {
        return line.to_string();
    }
    if trimmed.starts_with('%') || trimmed.starts_with('@') {
        let pad = line.len() - trimmed.len();
        format!("{}\\{trimmed}", &line[..pad])
    } else {
        line.to_string()
    }
}

fn is_imported_meta(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    if lower.starts_with("%synopsis:")
        || lower.starts_with("%short:")
        || lower.starts_with("%footnote")
        || lower.starts_with("%story.")
        || lower.starts_with("%note.")
        || lower.starts_with("%~")
    {
        return true;
    }
    crate::prose::is_meta(line) && line.starts_with('@')
}

fn is_scene_break(line: &str) -> bool {
    let marks = line.trim().chars().filter(|c| !c.is_whitespace()).count();
    marks >= 3
        && line
            .trim()
            .chars()
            .all(|c| c.is_whitespace() || matches!(c, '*' | '-' | '_'))
}

/// Novelcrafter writes `* * *` between scenes. Drop that trailing break.
fn trim_trailing_break(body: &str) -> String {
    let mut lines: Vec<&str> = body.lines().collect();
    let trim_blank = |lines: &mut Vec<&str>| {
        while lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.pop();
        }
    };
    trim_blank(&mut lines);
    if lines.last().is_some_and(|line| is_scene_break(line)) {
        lines.pop();
        trim_blank(&mut lines);
    }
    lines.join("\n")
}

fn finish_parsed(
    title: Option<String>,
    title_body: String,
    preamble: String,
    mut parts: Vec<ParsedPart>,
) -> ParsedDoc {
    for part in &mut parts {
        let lead = std::mem::take(&mut part.lead);
        if lead.trim().is_empty() {
            continue;
        }
        if part.chapters.is_empty() {
            part.chapters.push(ParsedChapter {
                name: part.act.clone().unwrap_or_else(|| "Chapter".into()),
                body: lead,
                scenes: vec![],
            });
        } else if let Some(chapter) = part.chapters.first_mut() {
            if chapter.body.is_empty() {
                chapter.body = lead;
            } else {
                chapter.body = format!("{}\n\n{}", lead.trim_end(), chapter.body);
            }
        }
    }
    let has_chapter = parts.iter().any(|part| !part.chapters.is_empty());
    if !has_chapter {
        let name = title.clone().unwrap_or_else(|| "Chapter".into());
        parts = vec![ParsedPart {
            act: None,
            lead: String::new(),
            chapters: vec![ParsedChapter {
                name,
                body: preamble,
                scenes: vec![],
            }],
        }];
    } else if !preamble.trim().is_empty() {
        if let Some(first) = parts.iter_mut().find_map(|part| part.chapters.first_mut()) {
            if first.body.is_empty() {
                first.body = preamble;
            } else {
                first.body = format!("{}\n\n{}", preamble.trim_end(), first.body);
            }
        }
    }
    for part in &mut parts {
        for chapter in &mut part.chapters {
            for scene in &mut chapter.scenes {
                scene.body = trim_trailing_break(&scene.body);
            }
        }
    }
    ParsedDoc {
        title,
        title_body,
        parts,
        left_out: LeftOut::default(),
    }
}

fn folded_body(chapter: &ParsedChapter) -> String {
    let mut body = chapter.body.trim().to_string();
    for scene in &chapter.scenes {
        let piece = ensure_heading(&scene.body, "###", &scene.name);
        if body.is_empty() {
            body = piece;
        } else {
            body.push_str("\n\n");
            body.push_str(&piece);
        }
    }
    body
}

fn chapter_text(chapter: &ParsedChapter, split_scenes: bool) -> String {
    let body = if split_scenes {
        chapter.body.trim().to_string()
    } else {
        folded_body(chapter)
    };
    ensure_heading(&body, "##", &chapter.name)
}

fn import_new_book(
    open: &mut OpenUniverse,
    parsed: ParsedDoc,
    spec: &InterchangeImportSpec,
) -> Result<InterchangeImportResult> {
    let title = spec
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(parsed.title.as_deref())
        .unwrap_or("Untitled");
    let book = crate::book::create_book(open, title, "")?;
    let mut rels = Vec::new();
    let filled = (|| -> Result<()> {
        write_title_page(open, &book.id, &parsed, &mut rels)?;
        fill_chapters(open, &book.id, &parsed, spec.split_scenes, true, &mut rels)
    })();
    if let Err(err) = filled {
        // A half-filled book never stays. The first error is the one reported.
        let _ = crate::book::delete_book(open, &book.id);
        return Err(err);
    }
    Ok(InterchangeImportResult {
        book_id: Some(book.id),
        created: rels.len() as u32,
        rels,
    })
}

fn import_chapters(
    open: &mut OpenUniverse,
    parsed: ParsedDoc,
    spec: &InterchangeImportSpec,
    split: bool,
) -> Result<InterchangeImportResult> {
    let book_id = spec
        .book_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or(Error::InvalidName)?
        .to_string();
    let mut rels = Vec::new();
    fill_chapters(
        open,
        &book_id,
        &parsed,
        spec.split_scenes && split,
        false,
        &mut rels,
    )?;
    Ok(InterchangeImportResult {
        book_id: Some(book_id),
        created: rels.len() as u32,
        rels,
    })
}

fn import_one_chapter(
    open: &mut OpenUniverse,
    parsed: ParsedDoc,
    spec: &InterchangeImportSpec,
) -> Result<InterchangeImportResult> {
    let book_id = spec
        .book_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or(Error::InvalidName)?
        .to_string();
    let name = spec
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(parsed.title.as_deref())
        .unwrap_or_else(|| {
            chapters_of(&parsed)
                .next()
                .map(|c| c.name.as_str())
                .unwrap_or("Chapter")
        });
    let mut body = String::new();
    for ch in chapters_of(&parsed) {
        if !body.is_empty() {
            body.push_str("\n\n");
        }
        body.push_str(&chapter_text(ch, false));
    }
    let rel = create_doc(
        open,
        &book_id,
        novel_root(open, &book_id)?,
        name,
        "H2",
        &body,
    )?;
    Ok(InterchangeImportResult {
        book_id: Some(book_id),
        created: 1,
        rels: vec![rel],
    })
}

fn import_scene(
    open: &mut OpenUniverse,
    parsed: ParsedDoc,
    spec: &InterchangeImportSpec,
) -> Result<InterchangeImportResult> {
    let book_id = spec
        .book_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or(Error::InvalidName)?
        .to_string();
    let parent = spec
        .parent
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| default_chapter_handle(open, &book_id))
        .ok_or(Error::InvalidName)?;
    let name = spec
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(parsed.title.as_deref())
        .unwrap_or_else(|| {
            chapters_of(&parsed)
                .next()
                .and_then(|c| {
                    c.scenes
                        .first()
                        .map(|s| s.name.as_str())
                        .or(Some(c.name.as_str()))
                })
                .unwrap_or("Scene")
        });
    let mut body = String::new();
    for ch in chapters_of(&parsed) {
        let piece = chapter_text(ch, false);
        if piece.trim().is_empty() {
            continue;
        }
        if !body.is_empty() {
            body.push_str("\n\n");
        }
        body.push_str(&piece);
    }
    let rel = create_doc(open, &book_id, parent, name, "H3", &body)?;
    Ok(InterchangeImportResult {
        book_id: Some(book_id),
        created: 1,
        rels: vec![rel],
    })
}

fn import_compendium(
    open: &mut OpenUniverse,
    parsed: ParsedDoc,
    spec: &InterchangeImportSpec,
) -> Result<InterchangeImportResult> {
    let type_ = spec
        .comp_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("lore");
    let chapters: Vec<&ParsedChapter> = chapters_of(&parsed).collect();
    let mut sheets: Vec<(String, String)> = Vec::new();
    if chapters.len() == 1
        && chapters
            .first()
            .is_some_and(|chapter| chapter.scenes.is_empty())
        && parsed.title.is_some()
    {
        if let (Some(title), Some(chapter)) = (parsed.title.clone(), chapters.first()) {
            sheets.push((title, chapter.body.clone()));
        }
    } else {
        for ch in chapters {
            sheets.push((ch.name.clone(), folded_body(ch)));
        }
    }
    let mut rels = Vec::new();
    let mut created_ids = Vec::new();
    let written = (|| {
        for (name, body) in sheets {
            let (kept, fields) = peel_fields(&body);
            let created = crate::compendium::create(open, type_, &name)?;
            created_ids.push(created.entry.id.clone());
            let mut entry = created.entry;
            if !fields.is_empty() {
                let mut map = entry.fields.unwrap_or_default();
                for (k, v) in fields {
                    map.insert(k, v);
                }
                entry.fields = Some(map);
            }
            let nwd = ensure_heading(&kept, "#", &name);
            crate::compendium::write_fields(open, entry.clone(), &created.entry_hash)?;
            crate::compendium::write_text(open, &entry.id, &nwd, &created.hash)?;
            rels.push(entry.nwd);
        }
        Ok(())
    })();
    if let Err(err) = written {
        for id in created_ids.iter().rev() {
            let _ = crate::compendium::delete(open, id);
        }
        return Err(err);
    }
    Ok(InterchangeImportResult {
        book_id: None,
        created: rels.len() as u32,
        rels,
    })
}

fn peel_fields(body: &str) -> (String, Map<String, Value>) {
    let mut seen = BTreeSet::new();
    let mut repeated = false;
    for line in body.lines() {
        if let Some((key, _)) = parse_field_line(line) {
            if !seen.insert(key) {
                repeated = true;
                break;
            }
        }
    }
    // A repeated label is dialogue or a second note, not a field. Keep the page.
    if repeated {
        return (body.to_string(), Map::new());
    }
    let mut fields = Map::new();
    let mut kept = Vec::new();
    for line in body.lines() {
        if let Some((k, v)) = parse_field_line(line) {
            fields.insert(k, Value::String(v));
        } else {
            kept.push(line);
        }
    }
    (kept.join("\n"), fields)
}

fn parse_field_line(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    // A field value cannot hold a footnote: its `%Footnote` line stays in the text.
    if line.starts_with(['#', '@', '%']) || line.contains("[footnote:") {
        return None;
    }
    let (key, val) = line.split_once(':')?;
    let key = key.trim();
    let val = val.trim();
    if key.is_empty()
        || val.is_empty()
        || key.len() > 40
        || key.contains("Applies from")
        || !key.chars().next()?.is_ascii_alphabetic()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-')
    {
        return None;
    }
    Some((key.to_string(), val.to_string()))
}

fn write_title_page(
    open: &mut OpenUniverse,
    book_id: &str,
    parsed: &ParsedDoc,
    rels: &mut Vec<String>,
) -> Result<()> {
    let Some(title) = parsed.title.as_deref() else {
        return Ok(());
    };
    let tree = crate::items::tree(open, book_id)?;
    let Some(item) = tree
        .iter()
        .find(|i| i.item_type == "FILE" && i.heading.as_deref() == Some("H1"))
    else {
        return Ok(());
    };
    if item.name != title {
        crate::items::rename_item(open, book_id, &item.handle, title, false)?;
    }
    let rel = item.rel.clone().ok_or(Error::NotNwd(item.handle.clone()))?;
    let body = ensure_heading(&parsed.title_body, "#", title);
    write_body(open, &rel, &body)?;
    rels.push(rel);
    Ok(())
}

fn fill_chapters(
    open: &mut OpenUniverse,
    book_id: &str,
    parsed: &ParsedDoc,
    split_scenes: bool,
    reuse_defaults: bool,
    rels: &mut Vec<String>,
) -> Result<()> {
    let root = novel_root(open, book_id)?;
    let tree = crate::items::tree(open, book_id)?;
    let default_chapter = if reuse_defaults {
        tree.iter()
            .find(|i| i.item_type == "FILE" && i.heading.as_deref() == Some("H2"))
            .cloned()
    } else {
        None
    };
    let default_scene = if reuse_defaults {
        tree.iter()
            .find(|i| i.item_type == "FILE" && i.heading.as_deref() == Some("H3"))
            .cloned()
    } else {
        None
    };
    let mut spare_chapter = default_chapter;
    let mut spare_scene = default_scene;
    for part in &parsed.parts {
        let parent = if let Some(name) = &part.act {
            create_act(open, book_id, root.clone(), name)?
        } else {
            root.clone()
        };
        for ch in &part.chapters {
            let text = chapter_text(ch, split_scenes);
            let (chapter_handle, chapter_rel) = if let Some(item) = spare_chapter.take() {
                if item.name != ch.name {
                    crate::items::rename_item(open, book_id, &item.handle, &ch.name, false)?;
                }
                if item.parent.as_deref() != Some(parent.as_str()) {
                    crate::items::move_item(open, book_id, &item.handle, &parent, 0, false)?;
                }
                let rel = item.rel.clone().ok_or(Error::NotNwd(item.handle.clone()))?;
                write_body(open, &rel, &text)?;
                (item.handle, rel)
            } else {
                let rel = create_doc(open, book_id, parent.clone(), &ch.name, "H2", &text)?;
                let handle = handle_of(open, book_id, &rel)?;
                (handle, rel)
            };
            rels.push(chapter_rel);
            if !split_scenes {
                continue;
            }
            for scene in &ch.scenes {
                if let Some(item) = spare_scene.take() {
                    if item.name != scene.name {
                        crate::items::rename_item(open, book_id, &item.handle, &scene.name, false)?;
                    }
                    crate::items::move_item(
                        open,
                        book_id,
                        &item.handle,
                        &chapter_handle,
                        0,
                        false,
                    )?;
                    let rel = item.rel.clone().ok_or(Error::NotNwd(item.handle.clone()))?;
                    write_body(open, &rel, &ensure_heading(&scene.body, "###", &scene.name))?;
                    rels.push(rel);
                    continue;
                }
                let rel = create_doc(
                    open,
                    book_id,
                    chapter_handle.clone(),
                    &scene.name,
                    "H3",
                    &scene.body,
                )?;
                rels.push(rel);
            }
        }
    }
    if let Some(item) = spare_scene {
        let _ = crate::items::delete_item(open, book_id, &item.handle, false);
    }
    Ok(())
}

fn create_act(
    open: &mut OpenUniverse,
    book_id: &str,
    parent: String,
    name: &str,
) -> Result<String> {
    let item = crate::items::create_item(
        open,
        book_id,
        ItemCreate {
            parent: Some(parent),
            item_type: "FOLDER".into(),
            class: "NOVEL".into(),
            layout: None,
            name: name.to_string(),
            heading: None,
        },
        false,
    )?;
    Ok(item.handle)
}

fn create_doc(
    open: &mut OpenUniverse,
    book_id: &str,
    parent: String,
    name: &str,
    heading: &str,
    body: &str,
) -> Result<String> {
    let item = crate::items::create_item(
        open,
        book_id,
        ItemCreate {
            parent: Some(parent),
            item_type: "FILE".into(),
            class: "NOVEL".into(),
            layout: Some("DOCUMENT".into()),
            name: name.to_string(),
            heading: Some(heading.into()),
        },
        false,
    )?;
    let rel = item.rel.ok_or(Error::NotNwd(item.handle))?;
    if rel.ends_with(".md") {
        return Err(Error::Format(nw_format::Error::MdNotSupported));
    }
    let hashes = match heading {
        "H1" => "#",
        "H2" => "##",
        _ => "###",
    };
    write_body(open, &rel, &ensure_heading(body, hashes, name))?;
    Ok(rel)
}

#[cfg(test)]
thread_local! {
    /// Body writes left before one fails.
    static WRITES_BEFORE_FAILURE: std::cell::Cell<Option<u32>> =
        const { std::cell::Cell::new(None) };
}

fn write_body(open: &mut OpenUniverse, rel: &str, body: &str) -> Result<()> {
    #[cfg(test)]
    if let Some(left) = WRITES_BEFORE_FAILURE.get() {
        WRITES_BEFORE_FAILURE.set(left.checked_sub(1));
        if left == 0 {
            return Err(Error::Io(std::io::Error::other("injected write failure")));
        }
    }
    let read = read_nwd(open, rel)?;
    write_nwd(open, rel, body, &read.hash, false)?;
    Ok(())
}

fn novel_root(open: &OpenUniverse, book_id: &str) -> Result<String> {
    let tree = crate::items::tree(open, book_id)?;
    tree.iter()
        .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
        .map(|i| i.handle.clone())
        .ok_or(Error::InvalidName)
}

fn default_chapter_handle(open: &OpenUniverse, book_id: &str) -> Option<String> {
    crate::items::tree(open, book_id).ok().and_then(|tree| {
        tree.iter()
            .find(|i| i.item_type == "FILE" && i.heading.as_deref() == Some("H2"))
            .map(|i| i.handle.clone())
            .or_else(|| {
                tree.iter()
                    .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
                    .map(|i| i.handle.clone())
            })
    })
}

fn handle_of(open: &OpenUniverse, book_id: &str, rel: &str) -> Result<String> {
    let tree = crate::items::tree(open, book_id)?;
    tree.iter()
        .find(|i| i.rel.as_deref() == Some(rel))
        .map(|i| i.handle.clone())
        .ok_or_else(|| Error::NotNwd(rel.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::open::{close, create as create_universe};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-ix-in-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_md_title_and_chapters() {
        let parsed = parse_document(
            "# The Wake\n\n## Harbor\n\nTide.\n\n## Night\n\nGulls.\n",
            InterchangeFormat::Md,
        );
        assert_eq!(parsed.title.as_deref(), Some("The Wake"));
        assert_eq!(parsed.parts.len(), 1);
        assert!(parsed.parts[0].act.is_none());
        assert_eq!(parsed.parts[0].chapters.len(), 2);
        assert_eq!(parsed.parts[0].chapters[0].name, "Harbor");
        assert!(parsed.parts[0].chapters[0].body.contains("Tide"));
        assert_eq!(parsed.parts[0].chapters[1].name, "Night");
    }

    #[test]
    fn parse_three_levels_keeps_chapters_and_scenes() {
        let parsed = parse_document(
            "# The Wake\n\n## Harbor\n\nTide.\n\n### Gull\n\nCried.\n",
            InterchangeFormat::Md,
        );
        assert_eq!(parsed.parts.len(), 1);
        assert!(parsed.parts[0].act.is_none());
        assert_eq!(parsed.parts[0].chapters.len(), 1);
        assert!(parsed.parts[0].chapters[0].body.contains("Tide"));
        assert_eq!(parsed.parts[0].chapters[0].scenes.len(), 1);
        assert_eq!(parsed.parts[0].chapters[0].scenes[0].name, "Gull");
        assert!(parsed.parts[0].chapters[0].scenes[0].body.contains("Cried"));
    }

    #[test]
    fn parse_novelcrafter_acts_chapters_and_scenes() {
        let parsed = parse_document(
            "# The Harbor Road\nby Ada Writer\n\n## Prologue\n\n### Prologue\n\n#### Tobin\n\nThe bell rang twice.\n\n## Act 1\n\n### Chapter 1\n\n#### Mara\n\nRain fell.\n\n* * *\n\n#### Ines\n\nMara had left the quay.\n",
            InterchangeFormat::Md,
        );
        assert_eq!(parsed.title.as_deref(), Some("The Harbor Road"));
        assert!(parsed.title_body.contains("by Ada Writer"));
        assert_eq!(parsed.parts.len(), 2);
        assert_eq!(parsed.parts[0].act.as_deref(), Some("Prologue"));
        assert_eq!(parsed.parts[0].chapters[0].name, "Prologue");
        assert_eq!(parsed.parts[0].chapters[0].scenes[0].name, "Tobin");
        assert!(parsed.parts[0].chapters[0].scenes[0]
            .body
            .contains("The bell rang"));
        assert_eq!(parsed.parts[1].act.as_deref(), Some("Act 1"));
        let chapter = &parsed.parts[1].chapters[0];
        assert_eq!(chapter.name, "Chapter 1");
        assert_eq!(chapter.scenes.len(), 2);
        assert_eq!(chapter.scenes[0].name, "Mara");
        assert!(chapter.scenes[0].body.contains("Rain fell"));
        assert!(!chapter.scenes[0].body.contains("* * *"));
        assert_eq!(chapter.scenes[1].name, "Ines");
        assert!(chapter.scenes[1].body.contains("Mara had left"));
    }

    #[test]
    fn parse_txt_chapter_lines() {
        let parsed = parse_document("Chapter 1\nHello\nChapter 2\nBye\n", InterchangeFormat::Txt);
        assert_eq!(parsed.parts[0].chapters.len(), 2);
        assert_eq!(parsed.parts[0].chapters[0].name, "Chapter 1");
        assert!(parsed.parts[0].chapters[0].body.contains("Hello"));
    }

    #[test]
    fn txt_chapter_lines_are_headings_not_sentences() {
        for line in [
            "Chapter 1",
            "Chapter 1.",
            "Chapter 12: The Long Way Home",
            "CHAPTER XIV",
            "Chapter Seven: The Tide",
            "Chapter Twenty-One",
            "CHAPTER TWENTY ONE",
            "Chapter One Hundred",
            "Act II",
            "ACT II",
            "Act I",
            "Chapter I: The Tide",
            "Chapter I The Tide",
            "Chapter 1\u{2014}The Tide",
            "Chapter Two \u{2013} The Tide",
            "Chapter 7: The Night the Harbor Master Did Not Come Home",
            "Chapter Twenty One: The Night the Harbor Master Did Not Come Home",
            "Chapter",
            "  Chapter 3  ",
        ] {
            assert!(is_txt_boundary(line), "{line:?}");
        }
        for line in [
            "Act as if nothing happened,",
            "\"Act as if nothing happened,\" she said.",
            "Chapter and verse, he knew it.",
            "Acting",
            "Act I did not see coming",
            "Act I, however, was long.",
            "Chapter did not end there.",
            "Act DID",
            "Chapter iv",
            "Chapter IIII",
            "Chapter Twenty-Eleven",
            "Chapter 2 was the one she had not wanted to read.",
        ] {
            assert!(!is_txt_boundary(line), "{line:?}");
        }
    }

    #[test]
    fn txt_line_that_is_not_a_heading_stays_in_the_prose() {
        let parsed = parse_document(
            "Chapter 1\nShe turned.\nAct as if nothing happened,\nhe said.\n",
            InterchangeFormat::Txt,
        );
        let chapters: Vec<&ParsedChapter> = chapters_of(&parsed).collect();
        assert_eq!(chapters.len(), 1);
        assert_eq!(
            chapters[0].body,
            "She turned.\nAct as if nothing happened,\nhe said."
        );
    }

    #[test]
    fn parse_plain_prose_is_one_chapter() {
        let parsed = parse_document("Just prose.\n", InterchangeFormat::Txt);
        assert_eq!(parsed.parts[0].chapters.len(), 1);
        assert!(parsed.parts[0].chapters[0].body.contains("Just prose"));
    }

    #[test]
    fn import_md_as_book_and_scene_writes_nwd() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let src = parent.join("wake.md");
        fs::write(
            &src,
            "# The Wake\n\n## Harbor\n\nThe tide pulled.\n\n## Night\n\nGulls.\n",
        )
        .unwrap();

        let book = import_text(
            &mut uni,
            InterchangeFormat::Md,
            &src,
            &InterchangeImportSpec {
                place: "book".into(),
                book_id: None,
                parent: None,
                title: None,
                split_scenes: false,
                comp_type: None,
            },
        )
        .unwrap();
        assert!(book.book_id.is_some());
        let tree = crate::items::tree(&uni, book.book_id.as_deref().unwrap()).unwrap();
        assert!(tree
            .iter()
            .any(|i| i.name == "Harbor" && i.rel.as_deref().is_some_and(|r| r.ends_with(".nwd"))));
        assert!(tree.iter().any(|i| i.name == "Night"));
        assert!(!tree
            .iter()
            .any(|i| i.rel.as_deref().is_some_and(|r| r.ends_with(".md"))));
        let harbor = tree.iter().find(|i| i.name == "Harbor").unwrap();
        let body = read_nwd(&uni, harbor.rel.as_deref().unwrap()).unwrap().text;
        assert!(body.contains("## Harbor"));
        assert!(body.contains("The tide pulled"));

        let existing = create_book(&mut uni, "Other", "").unwrap();
        let scene = import_text(
            &mut uni,
            InterchangeFormat::Md,
            &src,
            &InterchangeImportSpec {
                place: "scene".into(),
                book_id: Some(existing.id.clone()),
                parent: None,
                title: Some("Imported scene".into()),
                split_scenes: false,
                comp_type: None,
            },
        )
        .unwrap();
        assert_eq!(scene.created, 1);
        let scene_rel = &scene.rels[0];
        assert!(scene_rel.ends_with(".nwd"));
        assert!(scene_rel.contains("/content/"));

        let odt = parent.join("other-sea.odt");
        crate::ix_office::write_odt(&odt, "# Other Sea\n\n## Dock\n\nSalt.\n").unwrap();
        let from_odt = import_text(
            &mut uni,
            InterchangeFormat::Odt,
            &odt,
            &InterchangeImportSpec {
                place: "book".into(),
                book_id: None,
                parent: None,
                title: None,
                split_scenes: false,
                comp_type: None,
            },
        )
        .unwrap();
        assert!(from_odt.book_id.is_some());
        let odt_tree = crate::items::tree(&uni, from_odt.book_id.as_deref().unwrap()).unwrap();
        assert!(odt_tree
            .iter()
            .any(|i| i.name == "Dock" && i.rel.as_deref().is_some_and(|r| r.ends_with(".nwd"))));

        let inside_src = uni.root().join("universe.json");
        let inside = import_text(
            &mut uni,
            InterchangeFormat::Md,
            inside_src,
            &InterchangeImportSpec {
                place: "book".into(),
                book_id: None,
                parent: None,
                title: None,
                split_scenes: false,
                comp_type: None,
            },
        );
        assert!(matches!(inside, Err(Error::PathEscape(_))));

        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    fn novelcrafter_md() -> &'static str {
        "# The Harbor Road\n\
         by Ada Writer\n\
         \n\
         ## Prologue\n\
         \n\
         ### Prologue\n\
         \n\
         #### Tobin\n\
         \n\
         The bell rang twice.\n\
         \n\
         ## Act 1\n\
         \n\
         ### Chapter 1\n\
         \n\
         #### Mara\n\
         \n\
         Rain fell.\n\
         \n\
         * * *\n\
         \n\
         #### Ines\n\
         \n\
         Mara had left the quay.\n"
    }

    fn book_spec(split_scenes: bool) -> InterchangeImportSpec {
        InterchangeImportSpec {
            place: "book".into(),
            book_id: None,
            parent: None,
            title: None,
            split_scenes,
            comp_type: None,
        }
    }

    #[test]
    fn novelcrafter_import_builds_acts_and_keeps_prose() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Fermi").unwrap();
        let src = parent.join("harbor-road.md");
        fs::write(&src, novelcrafter_md()).unwrap();

        let split = import_text(&mut uni, InterchangeFormat::Md, &src, &book_spec(true)).unwrap();
        let book_id = split.book_id.as_deref().unwrap();
        let tree = crate::items::tree(&uni, book_id).unwrap();
        let act = tree
            .iter()
            .find(|i| i.name == "Act 1" && i.item_type == "FOLDER")
            .unwrap();
        let prologue = tree
            .iter()
            .find(|i| i.name == "Prologue" && i.item_type == "FOLDER")
            .unwrap();
        let prologue_chapter = tree
            .iter()
            .find(|i| {
                i.name == "Prologue" && i.item_type == "FILE" && i.heading.as_deref() == Some("H2")
            })
            .unwrap();
        assert_eq!(
            prologue_chapter.parent.as_deref(),
            Some(prologue.handle.as_str())
        );
        let tobin = tree.iter().find(|i| i.name == "Tobin").unwrap();
        assert_eq!(
            tobin.parent.as_deref(),
            Some(prologue_chapter.handle.as_str())
        );
        let tobin_body = read_nwd(&uni, tobin.rel.as_deref().unwrap()).unwrap().text;
        assert!(tobin_body.contains("The bell rang"));
        let chapter = tree
            .iter()
            .find(|i| i.name == "Chapter 1" && i.heading.as_deref() == Some("H2"))
            .unwrap();
        assert_eq!(chapter.parent.as_deref(), Some(act.handle.as_str()));
        let mara = tree.iter().find(|i| i.name == "Mara").unwrap();
        assert_eq!(mara.parent.as_deref(), Some(chapter.handle.as_str()));
        let mara_body = read_nwd(&uni, mara.rel.as_deref().unwrap()).unwrap().text;
        assert!(mara_body.contains("### Mara"));
        assert!(mara_body.contains("Rain fell"));
        assert!(!mara_body.contains("* * *"));
        let title = tree
            .iter()
            .find(|i| i.heading.as_deref() == Some("H1"))
            .unwrap();
        let title_body = read_nwd(&uni, title.rel.as_deref().unwrap()).unwrap().text;
        assert!(title_body.contains("by Ada Writer"));
        assert!(tree.iter().all(|i| i.name != "Scene"));

        let mut folded_spec = book_spec(false);
        folded_spec.title = Some("Harbor folded".into());
        let folded = import_text(&mut uni, InterchangeFormat::Md, &src, &folded_spec).unwrap();
        let folded_id = folded.book_id.as_deref().unwrap();
        let folded_tree = crate::items::tree(&uni, folded_id).unwrap();
        assert!(folded_tree.iter().all(|i| i.name != "Mara"));
        let kept = folded_tree.iter().find(|i| i.name == "Chapter 1").unwrap();
        let kept_body = read_nwd(&uni, kept.rel.as_deref().unwrap()).unwrap().text;
        assert!(kept_body.contains("## Chapter 1"));
        assert!(kept_body.contains("### Mara"));
        assert!(kept_body.contains("Rain fell"));
        assert!(kept_body.contains("### Ines"));
        assert!(kept_body.contains("Mara had left"));

        let nested = parent.join("wake-scenes.md");
        fs::write(
            &nested,
            "# The Wake\n\n## Harbor\n\nThe tide pulled.\n\n### Gull\n\nCried.\n",
        )
        .unwrap();
        let kept_scenes =
            import_text(&mut uni, InterchangeFormat::Md, &nested, &book_spec(false)).unwrap();
        let wake = crate::items::tree(&uni, kept_scenes.book_id.as_deref().unwrap()).unwrap();
        assert!(wake.iter().all(|i| i.name != "Gull"));
        let harbor = wake.iter().find(|i| i.name == "Harbor").unwrap();
        let harbor_body = read_nwd(&uni, harbor.rel.as_deref().unwrap()).unwrap().text;
        assert!(harbor_body.contains("The tide pulled"));
        assert!(harbor_body.contains("### Gull"));
        assert!(harbor_body.contains("Cried"));

        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    /// Every file and folder of the replica, with file contents. The universe
    /// document's own timestamp is left out: removing a book stamps it.
    fn replica(root: &Path) -> std::collections::BTreeMap<PathBuf, String> {
        let mut out = std::collections::BTreeMap::new();
        let mut dirs = vec![root.to_path_buf()];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                let text = if path.is_dir() {
                    dirs.push(path.clone());
                    String::new()
                } else {
                    String::from_utf8_lossy(&fs::read(&path).unwrap())
                        .lines()
                        .filter(|line| !line.contains("\"updatedAt\""))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                out.insert(path, text);
            }
        }
        out
    }

    #[test]
    fn a_failed_new_book_import_leaves_no_book() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        create_book(&mut uni, "Other", "").unwrap();
        let src = parent.join("wake.md");
        fs::write(
            &src,
            "# The Wake\n\n## Harbor\n\nTide.\n\n## Night\n\nGulls.\n",
        )
        .unwrap();
        let books = uni.universe.books.clone();
        let before = replica(uni.root());

        // The title page and the first chapter are written; the second fails.
        WRITES_BEFORE_FAILURE.set(Some(2));
        let err =
            import_text(&mut uni, InterchangeFormat::Md, &src, &spec("book", None)).unwrap_err();
        assert!(err.to_string().contains("injected write failure"), "{err}");
        assert_eq!(uni.universe.books, books);
        assert_eq!(replica(uni.root()), before);

        // The name is free again.
        let out = import_text(&mut uni, InterchangeFormat::Md, &src, &spec("book", None)).unwrap();
        assert_eq!(out.book_id.as_deref(), Some("the-wake"));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn imported_at_and_percent_prose_stays_in_html() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let src = parent.join("wake.txt");
        fs::write(
            &src,
            "Chapter 1\nThe tide pulled.\n\n% of the crew voted to stay.\n\n@Mara was the handle she used online.\n",
        )
        .unwrap();
        let spec = InterchangeImportSpec {
            place: "book".into(),
            book_id: None,
            parent: None,
            title: None,
            split_scenes: false,
            comp_type: Some("lore".into()),
        };
        let res = import_text(&mut uni, InterchangeFormat::Txt, &src, &spec).unwrap();
        let book = res.book_id.unwrap();
        let keys = vec![format!("book:{book}")];
        let out = parent.join("out");
        fs::create_dir_all(&out).unwrap();
        let html = fs::read_to_string(
            crate::interchange::export_text(
                &uni,
                InterchangeFormat::Html,
                out.join("a.html"),
                &keys,
            )
            .unwrap(),
        )
        .unwrap();
        assert!(html.contains("of the crew voted"), "{html}");
        assert!(html.contains("was the handle"), "{html}");
        let md = parent.join("wake.md");
        fs::write(
            &md,
            "# Wake\n\n## Chapter 1\n\n@mara_v posted at noon.\n\n%100 sure, she wrote.\n\nEnd.\n",
        )
        .unwrap();
        fs::create_dir_all(parent.join("two")).unwrap();
        let mut uni2 = create_universe(parent.join("two"), "Ember Sea").unwrap();
        let res = import_text(&mut uni2, InterchangeFormat::Md, &md, &spec).unwrap();
        let book = res.book_id.unwrap();
        let html = fs::read_to_string(
            crate::interchange::export_text(
                &uni2,
                InterchangeFormat::Html,
                out.join("b.html"),
                &[format!("book:{book}")],
            )
            .unwrap(),
        )
        .unwrap();
        assert!(html.contains("posted at noon"), "{html}");
        assert!(
            html.contains("%100 sure") || html.contains("100 sure"),
            "{html}"
        );
        close(&uni2).unwrap();
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_failed_compendium_import_leaves_no_new_pages() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        crate::compendium::create(&mut uni, "lore", "Mara").unwrap();
        let before: Vec<String> = crate::compendium::list(&uni)
            .unwrap()
            .iter()
            .map(|m| m.id.clone())
            .collect();
        let src = parent.join("lore.md");
        fs::write(&src, "## Tide\n\nThe tide rose.\n\n## Mara\n\nAgain.\n").unwrap();
        let spec = InterchangeImportSpec {
            place: "compendium".into(),
            book_id: None,
            parent: None,
            title: None,
            split_scenes: false,
            comp_type: Some("lore".into()),
        };
        let out = import_text(&mut uni, InterchangeFormat::Md, &src, &spec);
        let after: Vec<String> = crate::compendium::list(&uni)
            .unwrap()
            .iter()
            .map(|m| m.id.clone())
            .collect();
        assert!(out.is_err());
        assert_eq!(before, after, "a failed import must not leave pages behind");
        let retry = import_text(&mut uni, InterchangeFormat::Md, &src, &spec);
        assert!(retry.is_err());
        let again: Vec<String> = crate::compendium::list(&uni)
            .unwrap()
            .iter()
            .map(|m| m.id.clone())
            .collect();
        assert_eq!(before, again);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    fn spec(place: &str, book_id: Option<String>) -> InterchangeImportSpec {
        InterchangeImportSpec {
            place: place.into(),
            book_id,
            parent: None,
            title: None,
            split_scenes: true,
            comp_type: None,
        }
    }

    fn write_docx_parts(path: &Path, body: &str, notes: &[&str]) {
        use std::io::Write;
        let document = format!("<w:document><w:body>{body}</w:body></w:document>");
        let notes: String = notes
            .iter()
            .enumerate()
            .map(|(i, text)| {
                format!(
                    "<w:footnote w:id=\"{}\"><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:footnote>",
                    i + 1
                )
            })
            .collect();
        let footnotes = format!("<w:footnotes>{notes}</w:footnotes>");
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, part) in [
            ("word/document.xml", &document),
            ("word/footnotes.xml", &footnotes),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(part.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn docx_para(style: &str, text: &str, note: Option<u32>) -> String {
        let note = note
            .map(|id| format!("<w:r><w:footnoteReference w:id=\"{id}\"/></w:r>"))
            .unwrap_or_default();
        format!(
            "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr><w:r><w:t>{text}</w:t></w:r>{note}</w:p>"
        )
    }

    /// Every reference has its `%Footnote` line in the same text, and back.
    fn keys_pair_up(body: &str) -> usize {
        let keys = |mark: &str, end: char| -> Vec<String> {
            body.split(mark)
                .skip(1)
                .map(|rest| rest.split(end).next().unwrap().to_string())
                .collect()
        };
        let refs = keys("[footnote:", ']');
        assert_eq!(refs, keys("%Footnote.", ':'), "{body}");
        refs.len()
    }

    #[test]
    fn footnotes_land_beside_their_reference_in_every_file_and_split() {
        let root = tmp();
        let src = tmp();
        for name in ["a.docx", "b.docx"] {
            let body = [
                docx_para("Heading1", "Title", Some(1)),
                docx_para("Normal", "Before any chapter.", None),
                docx_para("Heading2", "Harbor", Some(2)),
                docx_para("Normal", "Tide.", Some(3)),
                docx_para("Heading3", "Dusk", Some(4)),
                docx_para("Normal", "Gulls.", Some(5)),
                docx_para("Normal", "* * *", None),
            ]
            .concat();
            write_docx_parts(
                &src.join(name),
                &body,
                &["one", "two", "three", "four", "five"],
            );
        }
        let mut open = create_universe(&root, "U").unwrap();
        let preview = preview(&open, InterchangeFormat::Docx, &src).unwrap();
        assert!(preview.left_out.is_none());
        let out = import_text(
            &mut open,
            InterchangeFormat::Docx,
            &src,
            &spec("book", None),
        )
        .unwrap();
        let mut notes = 0;
        let mut keys = std::collections::HashSet::new();
        let mut all = String::new();
        for rel in &out.rels {
            let body = read_nwd(&open, rel).unwrap().text;
            notes += keys_pair_up(&body);
            for rest in body.split("[footnote:").skip(1) {
                assert!(keys.insert(rest.split(']').next().unwrap().to_string()));
            }
            all.push_str(&body);
        }
        assert_eq!(notes, 10, "{all}");
        assert_eq!(all.matches("Before any chapter.").count(), 2, "{all}");
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&src);
    }

    #[test]
    fn other_places_keep_the_text_under_the_title() {
        let root = tmp();
        let src = tmp();
        let file = src.join("mara.docx");
        let body = [
            docx_para("Heading1", "Mara", Some(1)),
            docx_para("Normal", "Age: 40", Some(2)),
        ]
        .concat();
        write_docx_parts(&file, &body, &["one", "two"]);
        let mut open = create_universe(&root, "U").unwrap();
        let book = create_book(&mut open, "B", "").unwrap();
        for place in ["chapters", "chapter", "scene", "compendium"] {
            let out = import_text(
                &mut open,
                InterchangeFormat::Docx,
                &file,
                &spec(place, Some(book.id.clone())),
            )
            .unwrap();
            // A Compendium sheet is not a book document, so read the file.
            let body = fs::read_to_string(open.root().join(&out.rels[0]))
                .or_else(|_| read_nwd(&open, &out.rels[0]).map(|read| read.text))
                .unwrap();
            assert!(body.contains("Age: 40[footnote:"), "{place}: {body}");
            assert_eq!(keys_pair_up(&body), 2, "{place}: {body}");
        }
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&src);
    }

    #[test]
    fn awkward_note_text_reads_back_and_prints() {
        let root = tmp();
        let src = tmp();
        let file = src.join("tide.docx");
        let notes = [
            "50% of [sic] the tide",
            "% Synopsis: not one",
            "a * b and snake_case [1]",
            "@pov: ## Heading",
        ];
        let body = [
            docx_para("Heading2", "Harbor", None),
            docx_para("Normal", "Low", Some(1)),
            docx_para("Normal", "High", Some(2)),
            docx_para("Normal", "Slack", Some(3)),
            docx_para("Normal", "Neap", Some(4)),
        ]
        .concat();
        write_docx_parts(&file, &body, &notes);
        let mut open = create_universe(&root, "U").unwrap();
        let out = import_text(
            &mut open,
            InterchangeFormat::Docx,
            &file,
            &spec("book", None),
        )
        .unwrap();
        let body = out
            .rels
            .iter()
            .map(|rel| read_nwd(&open, rel).unwrap().text)
            .find(|body| body.contains("[footnote:"))
            .unwrap();
        assert_eq!(keys_pair_up(&body), 4, "{body}");
        assert_eq!(count_text(&body).words, 5, "{body}");
        let book = out.book_id.unwrap();
        let written = crate::epub::export_epub(&mut open, &book, src.join("out"), None).unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(written.epub).unwrap()).unwrap();
        let mut html = String::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            let mut buf = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut buf).unwrap();
            html.push_str(&String::from_utf8_lossy(&buf));
        }
        for note in notes {
            assert!(html.contains(note), "{note}");
        }
        assert!(!html.contains("[footnote:"));
        close(&open).unwrap();
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&src);
    }
}
