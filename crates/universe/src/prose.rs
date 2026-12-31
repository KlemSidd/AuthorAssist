//! Reading model of `.nwd` text for exports that leave the app: headings,
//! paragraphs with emphasis, and scene breaks. Comments (`%`), `@` metadata,
//! and recovery headers are dropped. This never writes the replica.

use std::collections::BTreeMap;

/// The footnotes of one document: key to words.
pub(crate) type Notes = BTreeMap<String, String>;

/// One run of inline text, or a reference to a footnote.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// The words of the footnote referred to here. `text` is empty.
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// `level` 1–4. `numbered` is false for `#!` / `##!` / `###!`.
    Heading {
        level: u8,
        text: String,
        numbered: bool,
        /// Footnotes of the heading, printed after its text.
        notes: Vec<String>,
    },
    /// Lines of one paragraph. Each line is a list of runs; lines are joined
    /// by a line break.
    Para(Vec<Vec<Run>>),
    /// A scene break inside a document (`***`, `* * *`, `---`).
    Break,
}

pub(crate) fn heading(line: &str) -> Option<(u8, bool, String)> {
    const MARKERS: &[(&str, u8, bool)] = &[
        ("####", 4, true),
        ("###!", 3, false),
        ("###", 3, true),
        ("##!", 2, false),
        ("##", 2, true),
        ("#!", 1, false),
        ("#", 1, true),
    ];
    let line = line.trim_end();
    let (level, numbered, rest) = MARKERS
        .iter()
        .find_map(|(p, l, n)| line.strip_prefix(p).map(|rest| (*l, *n, rest)))?;
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    Some((level, numbered, rest.trim().to_string()))
}

pub(crate) fn is_break(line: &str) -> bool {
    let t: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && (t.chars().all(|c| c == '*') || t.chars().all(|c| c == '-'))
}

/// What novelWriter's `>` and `<` line marks ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Center,
    Right,
    Left,
    Indent,
}

fn marked(inner: &str, mark: Mark) -> Option<(&str, Mark)> {
    let inner = inner.trim();
    (!inner.is_empty()).then_some((inner, mark))
}

/// The text inside a line's `>` and `<` marks. `None` when it has none.
pub(crate) fn split_marks(line: &str) -> Option<(&str, Mark)> {
    let t = line.trim();
    let open = t.strip_prefix(">>");
    let centered = open
        .and_then(|r| r.strip_suffix("<<"))
        .and_then(|r| marked(r, Mark::Center));
    let found = centered
        .or_else(|| open.and_then(|r| marked(r, Mark::Right)))
        .or_else(|| t.strip_suffix("<<").and_then(|r| marked(r, Mark::Left)));
    if found.is_some() {
        return found;
    }
    // `><` and `<>` mean center and justify, and a doubled mark with no text
    // is not an indent.
    if ["><", "<>"]
        .iter()
        .any(|m| t.starts_with(m) || t.ends_with(m))
        || open.is_some()
        || t.ends_with("<<")
    {
        return None;
    }
    let front = t.strip_prefix('>');
    let rest = front.unwrap_or(t);
    let back = rest.strip_suffix('<');
    if front.is_none() && back.is_none() {
        return None;
    }
    marked(back.unwrap_or(rest), Mark::Indent)
}

/// Split a line on `[br]`, ignoring case. The parts stay one paragraph.
pub(crate) fn split_br(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.to_ascii_lowercase().find("[br]") {
        out.push(rest.get(..at).unwrap_or(""));
        rest = rest.get(at + 4..).unwrap_or("");
    }
    out.push(rest);
    out
}

/// novelWriter page and space codes. They are layout, not words.
pub(crate) fn is_layout_code(line: &str) -> bool {
    let t = line.trim().to_ascii_lowercase();
    t == "[newpage]"
        || t == "[new page]"
        || t == "[vspace]"
        || (t.starts_with("[vspace:") && t.ends_with(']'))
}

/// A comment or `@keyword:` line. A sentence that merely starts with `%` or
/// `@` is prose. Import writes a leading `\` so those sentences stay prose.
pub(crate) fn is_meta(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with('\\') {
        return false;
    }
    if t.starts_with('%') {
        return true;
    }
    let Some(rest) = t.strip_prefix('@') else {
        return false;
    };
    let key: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    !key.is_empty()
        && rest
            .get(key.len()..)
            .is_some_and(|tail| tail.starts_with(':'))
}

/// The prose a reader should print. A leading `\` before `%` or `@` is the
/// import escape and is not part of the sentence.
pub(crate) fn visible_line(line: &str) -> &str {
    let t = line.trim_start();
    if t.starts_with("\\%") || t.starts_with("\\@") {
        let skip = line.len() - t.len() + 1;
        line.get(skip..).unwrap_or(line)
    } else {
        line
    }
}

/// novelWriter keeps a footnote's words on a `%Footnote.key:` line of the
/// same document.
pub(crate) fn footnote_lines(body: &str) -> Notes {
    const HEAD: &str = "footnote.";
    body.lines()
        .filter_map(|line| {
            let comment = line.trim().strip_prefix('%')?.trim_start();
            let head = comment.get(..HEAD.len())?;
            if !head.eq_ignore_ascii_case(HEAD) {
                return None;
            }
            let (key, text) = comment.get(HEAD.len()..)?.split_once(':')?;
            let text = text.trim();
            (!text.is_empty()).then(|| (key.trim().to_string(), text.to_string()))
        })
        .collect()
}

/// The `[footnote:key]` at the start of `tail`: its key and its length.
fn note_at(tail: &str) -> Option<(&str, usize)> {
    const OPEN: &str = "[footnote:";
    if !tail.get(..OPEN.len())?.eq_ignore_ascii_case(OPEN) {
        return None;
    }
    let end = tail.find(']')?;
    Some((tail.get(OPEN.len()..end)?.trim(), end + 1))
}

/// A note's words. Older text holds the words in the brackets, not a key.
fn note_words(key: &str, notes: &Notes) -> String {
    notes.get(key).cloned().unwrap_or_else(|| key.to_string())
}

/// A heading's text without its footnote references, and the footnotes.
fn take_notes(text: &str, notes: &Notes) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut found = Vec::new();
    let mut tail = text;
    while let Some(c) = tail.chars().next() {
        let step = match note_at(tail) {
            Some((key, len)) => {
                if !key.is_empty() {
                    found.push(note_words(key, notes));
                }
                len
            }
            None => {
                out.push(c);
                c.len_utf8()
            }
        };
        tail = tail.get(step..).unwrap_or("");
    }
    (out.trim().to_string(), found)
}

/// A heading as one line: its text, then its footnotes.
pub(crate) fn heading_line(text: &str, notes: &[String]) -> Vec<Run> {
    let text = Run {
        text: text.to_string(),
        ..Run::default()
    };
    let notes = notes.iter().map(|note| Run {
        note: Some(note.clone()),
        ..Run::default()
    });
    std::iter::once(text).chain(notes).collect()
}

/// Whether a line prints nothing.
pub(crate) fn is_blank(line: &[Run]) -> bool {
    line.iter()
        .all(|run| run.note.is_none() && run.text.trim().is_empty())
}

/// Parse one document body into blocks. Footnote keys belong to a document,
/// so parse each document on its own.
pub fn blocks(body: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut para: Vec<Vec<Run>> = Vec::new();
    let notes = footnote_lines(body);
    let flush = |para: &mut Vec<Vec<Run>>, out: &mut Vec<Block>| {
        if !para.is_empty() {
            out.push(Block::Para(std::mem::take(para)));
        }
    };
    for raw in nw_format::unix_newlines(body).lines() {
        let raw = raw.trim_start_matches('\u{feff}');
        let escaped = raw.trim_start().starts_with("\\%") || raw.trim_start().starts_with("\\@");
        let line = visible_line(raw);
        if !escaped && (line.starts_with("%%~") || is_meta(line) || is_layout_code(line)) {
            continue;
        }
        if line.trim().is_empty() {
            flush(&mut para, &mut out);
            continue;
        }
        if let Some((level, numbered, text)) = heading(line) {
            flush(&mut para, &mut out);
            let (text, notes) = take_notes(&text, &notes);
            out.push(Block::Heading {
                level,
                text,
                numbered,
                notes,
            });
            continue;
        }
        // These copies keep no alignment, so the marks are only noise.
        let text = split_marks(line).map_or_else(|| line.trim(), |(inner, _)| inner);
        if is_break(text) {
            flush(&mut para, &mut out);
            out.push(Block::Break);
            continue;
        }
        for piece in split_br(text) {
            para.push(inline_notes(piece, &notes));
        }
    }
    flush(&mut para, &mut out);
    out
}

/// An emphasis marker: its text, the kind it toggles (0 bold, 1 italic,
/// 2 strike), and the text that closes it. A closing shortcode has none.
type Marker = (&'static str, usize, &'static str);

/// Longest first, so `**` wins over `*`. Shortcodes match without regard to case.
const MARKERS: &[Marker] = &[
    ("**", 0, "**"),
    ("__", 0, "__"),
    ("~~", 2, "~~"),
    ("[sub]", 3, "[/sub]"),
    ("[/sub]", 3, ""),
    ("[sup]", 3, "[/sup]"),
    ("[/sup]", 3, ""),
    ("[b]", 0, "[/b]"),
    ("[/b]", 0, ""),
    ("[i]", 1, "[/i]"),
    ("[/i]", 1, ""),
    ("[u]", 1, "[/u]"),
    ("[/u]", 1, ""),
    ("[s]", 2, "[/s]"),
    ("[/s]", 2, ""),
    ("[m]", 3, "[/m]"),
    ("[/m]", 3, ""),
    ("_", 1, "_"),
    ("*", 1, "*"),
];

fn marker_at(tail: &str) -> Option<Marker> {
    MARKERS.iter().copied().find(|m| {
        tail.get(..m.0.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(m.0))
    })
}

fn is_escape(tail: &str) -> Option<char> {
    let mut chars = tail.chars();
    if chars.next() != Some('\\') {
        return None;
    }
    chars
        .next()
        .filter(|c| matches!(c, '*' | '_' | '~' | '#' | '\\'))
}

fn is_space(c: Option<char>) -> bool {
    c.is_none_or(char::is_whitespace)
}

fn is_word(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// Markdown markers open only with text directly after them, and close only
/// with text directly before them. Shortcodes may sit inside a word.
fn can_open(marker: &str, prev: Option<char>, next: Option<char>) -> bool {
    if marker.starts_with('[') {
        return true;
    }
    !is_space(next) && !is_word(prev)
}

fn can_close(marker: &str, prev: Option<char>, next: Option<char>) -> bool {
    if marker.starts_with('[') {
        return true;
    }
    !is_space(prev) && !is_word(next)
}

/// Whether `close` follows with something before it. A `**` does not close a
/// `*`, and a `__` does not close a `_`.
fn closes_later(after: &str, close: &str) -> bool {
    let mut at = 0;
    let mut saw_text = false;
    while let Some(tail) = after.get(at..).filter(|t| !t.is_empty()) {
        if let Some(ch) = is_escape(tail) {
            saw_text = true;
            at += 1 + ch.len_utf8();
            continue;
        }
        if let Some((text, _, _)) = marker_at(tail) {
            if text.eq_ignore_ascii_case(close) {
                let prev = after.get(..at).and_then(|s| s.chars().last());
                let next = tail.get(text.len()..).and_then(|s| s.chars().next());
                if !saw_text {
                    return false;
                }
                if can_close(close, prev, next) {
                    return true;
                }
            }
            at += text.len();
            continue;
        }
        if let Some((_, len)) = note_at(tail) {
            at += len;
            continue;
        }
        let ch = tail.chars().next().unwrap_or('\0');
        if !matches!(ch, '*' | '_' | '~') {
            saw_text = true;
        }
        at += ch.len_utf8();
    }
    false
}

/// `**bold**` / `__bold__`, `_italic_` / `*italic*`, `~~strike~~`, and
/// novelWriter shortcodes `[b]` `[i]` `[s]` `[u]` (underline reads as italic).
/// An unmatched marker stays literal, and so does an underscore marker inside
/// a word. Every export uses this rule. `packages/nw-language/src/inline.ts`
/// is the editor's copy.
pub fn inline(text: &str) -> Vec<Run> {
    runs_of(text, None)
}

/// [`inline`] for a line of a document: `[footnote:key]` becomes a run that
/// carries the note's words from `notes`.
pub(crate) fn inline_notes(text: &str, notes: &Notes) -> Vec<Run> {
    runs_of(text, Some(notes))
}

fn runs_of(text: &str, notes: Option<&Notes>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut cur = Run::default();
    // What closes each open kind. Slot 3 is a shortcode that adds no style.
    let mut open: [Option<&'static str>; 4] = [None; 4];
    let mut filled = [false; 4];
    let mut prev: Option<char> = None;
    let mut tail = text;
    while let Some(c) = tail.chars().next() {
        if let Some(ch) = is_escape(tail) {
            cur.text.push(ch);
            filled = filled.map(|_| true);
            prev = Some(ch);
            tail = tail.get(1 + ch.len_utf8()..).unwrap_or("");
            continue;
        }
        if tail.len() >= 4
            && tail
                .get(..4)
                .is_some_and(|head| head.eq_ignore_ascii_case("[br]"))
        {
            tail = tail.get(4..).unwrap_or("");
            continue;
        }
        if let Some((notes, (key, len))) = notes.zip(note_at(tail)) {
            if !key.is_empty() {
                let next = Run {
                    text: String::new(),
                    ..cur.clone()
                };
                if !cur.text.is_empty() {
                    runs.push(std::mem::replace(&mut cur, next.clone()));
                }
                runs.push(Run {
                    note: Some(note_words(key, notes)),
                    ..next
                });
            }
            prev = Some(']');
            tail = tail.get(len..).unwrap_or("");
            continue;
        }
        let Some((marker, kind, close)) = marker_at(tail) else {
            cur.text.push(c);
            filled = filled.map(|_| true);
            prev = Some(c);
            tail = tail.get(c.len_utf8()..).unwrap_or("");
            continue;
        };
        let after = tail.get(marker.len()..).unwrap_or("");
        let next = after.chars().next();
        let slot = open.get_mut(kind);
        let closing = slot
            .as_ref()
            .is_some_and(|slot| slot.is_some_and(|want| want.eq_ignore_ascii_case(marker)));
        let is_filled = filled.get(kind).copied().unwrap_or(false);
        let toggled = match slot {
            Some(slot) if closing && is_filled && can_close(marker, prev, next) => {
                *slot = None;
                if let Some(flag) = filled.get_mut(kind) {
                    *flag = false;
                }
                true
            }
            Some(slot)
                if slot.is_none()
                    && !close.is_empty()
                    && can_open(marker, prev, next)
                    && closes_later(after, close) =>
            {
                *slot = Some(close);
                if let Some(flag) = filled.get_mut(kind) {
                    *flag = false;
                }
                true
            }
            _ => false,
        };
        if toggled {
            if !cur.text.is_empty() {
                runs.push(std::mem::take(&mut cur));
            }
            let [bold, italic, strike, _] = open;
            cur.bold = bold.is_some();
            cur.italic = italic.is_some();
            cur.strike = strike.is_some();
        } else {
            cur.text.push_str(&tail[..marker.len()]);
            filled = filled.map(|_| true);
        }
        prev = marker.chars().last();
        tail = after;
    }
    if !cur.text.is_empty() {
        runs.push(cur);
    }
    runs
}

/// Plain text of runs (for headings and text export).
pub fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

pub(crate) fn xml_escape(s: &str) -> String {
    nw_format::xml_escape(s)
}

/// The notes of a file that has no footnotes of its own. The text prints a
/// number, and the notes are listed at the end.
#[derive(Default)]
struct EndNotes(Vec<String>);

impl EndNotes {
    fn number(&mut self, note: &str) -> usize {
        self.0.push(note.to_string());
        self.0.len()
    }
}

fn line_html(line: &[Run], notes: &mut EndNotes) -> String {
    let mut out = String::new();
    for run in line {
        let mut t = match &run.note {
            Some(note) => {
                out.push_str(&format!("<sup>{}</sup>", notes.number(note)));
                continue;
            }
            None => xml_escape(&run.text),
        };
        if run.strike {
            t = format!("<s>{t}</s>");
        }
        if run.italic {
            t = format!("<em>{t}</em>");
        }
        if run.bold {
            t = format!("<strong>{t}</strong>");
        }
        out.push_str(&t);
    }
    out
}

/// Generic paste-ready HTML for a list of blocks (FDD12). No classes, no
/// scripts, no platform flavor.
pub fn blocks_to_html(blocks: &[Block]) -> String {
    let mut out = String::new();
    let mut end = EndNotes::default();
    for block in blocks {
        match block {
            Block::Heading {
                level, text, notes, ..
            } => {
                let l = (*level).clamp(1, 4);
                let line = line_html(&heading_line(text, notes), &mut end);
                out.push_str(&format!("<h{l}>{line}</h{l}>\n"));
            }
            Block::Break => out.push_str("<hr>\n"),
            Block::Para(lines) => {
                let lines: Vec<String> = lines.iter().map(|l| line_html(l, &mut end)).collect();
                out.push_str(&format!("<p>{}</p>\n", lines.join("<br>")));
            }
        }
    }
    if !end.0.is_empty() {
        out.push_str("<h2>Notes</h2>\n");
    }
    for (i, note) in end.0.iter().enumerate() {
        let line = line_html(&inline(note), &mut EndNotes::default());
        out.push_str(&format!("<p>{}. {line}</p>\n", i + 1));
    }
    out
}

/// A complete HTML file around `body`.
pub fn html_document(title: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n</head>\n<body>\n{body}</body>\n</html>\n",
        xml_escape(title)
    )
}

fn line_markdown(line: &[Run], notes: &mut EndNotes) -> String {
    let mut out = String::new();
    for run in line {
        if let Some(note) = &run.note {
            out.push_str(&format!("[{}]", notes.number(note)));
            continue;
        }
        let core = run.text.trim();
        if core.is_empty() {
            out.push_str(&run.text);
            continue;
        }
        let mut t = core.to_string();
        if run.strike {
            t = format!("~~{t}~~");
        }
        if run.italic {
            t = format!("_{t}_");
        }
        if run.bold {
            t = format!("**{t}**");
        }
        // Markdown does not read a marker that sits next to a space inside.
        let lead = run.text.len() - run.text.trim_start().len();
        out.push_str(run.text.get(..lead).unwrap_or(""));
        out.push_str(&t);
        out.push_str(run.text.get(lead + core.len()..).unwrap_or(""));
    }
    out
}

/// Markdown with comments and metadata stripped (reading copy).
pub fn blocks_to_markdown(blocks: &[Block]) -> String {
    let mut out = String::new();
    let mut end = EndNotes::default();
    for block in blocks {
        match block {
            Block::Heading {
                level, text, notes, ..
            } => {
                out.push_str(&"#".repeat(usize::from((*level).clamp(1, 4))));
                out.push(' ');
                out.push_str(&line_markdown(&heading_line(text, notes), &mut end));
                out.push_str("\n\n");
            }
            Block::Break => out.push_str("* * *\n\n"),
            Block::Para(lines) => {
                let rendered: Vec<String> =
                    lines.iter().map(|l| line_markdown(l, &mut end)).collect();
                out.push_str(&rendered.join("  \n"));
                out.push_str("\n\n");
            }
        }
    }
    if !end.0.is_empty() {
        out.push_str("## Notes\n\n");
    }
    for (i, note) in end.0.iter().enumerate() {
        let line = line_markdown(&inline(note), &mut EndNotes::default());
        out.push_str(&format!("{}. {line}\n", i + 1));
    }
    out
}

fn line_text(line: &[Run], notes: &mut EndNotes) -> String {
    line.iter()
        .map(|run| match &run.note {
            Some(note) => format!("[{}]", notes.number(note)),
            None => run.text.clone(),
        })
        .collect()
}

/// Plain text with comments and metadata stripped.
pub fn blocks_to_text(blocks: &[Block]) -> String {
    let mut out = String::new();
    let mut end = EndNotes::default();
    for block in blocks {
        match block {
            Block::Heading { text, notes, .. } => {
                out.push_str(&line_text(&heading_line(text, notes), &mut end));
                out.push_str("\n\n");
            }
            Block::Break => out.push_str("* * *\n\n"),
            Block::Para(lines) => {
                let rendered: Vec<String> = lines.iter().map(|l| line_text(l, &mut end)).collect();
                out.push_str(&rendered.join("\n"));
                out.push_str("\n\n");
            }
        }
    }
    if !end.0.is_empty() {
        out.push_str("Notes\n\n");
    }
    for (i, note) in end.0.iter().enumerate() {
        out.push_str(&format!("{}. {}\n", i + 1, plain(&inline(note))));
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn drops_comments_metadata_and_headers() {
        let body = "%%~name: X\n### Dusk\n\n%Synopsis: hidden\n@pov: Wren\nThe tide _turned_ **hard**.\nSecond line.\n\n***\n\nAfter.\n";
        let b = blocks(body);
        assert_eq!(b.len(), 4);
        assert!(matches!(&b[0], Block::Heading { level: 3, text, .. } if text == "Dusk"));
        let html = blocks_to_html(&b);
        assert!(html.contains("<em>turned</em>"));
        assert!(html.contains("<strong>hard</strong>"));
        assert!(html.contains("<br>Second line."));
        assert!(html.contains("<hr>"));
        assert!(!html.contains("hidden"));
        assert!(!html.contains("Wren"));
    }

    #[test]
    fn layout_codes_and_alignment_marks_are_not_printed() {
        let body = "[newpage]\n[New Page]\n[vspace:2]\n\n>> a <<\n\n>> b\n\nc <<\n\n> d <\n\n> e\n\nf <\n\ng ><\n";
        assert_eq!(
            blocks_to_text(&blocks(body)),
            "a\n\nb\n\nc\n\nd\n\ne\n\nf\n\ng ><\n\n"
        );
    }

    #[test]
    fn a_centered_break_is_a_break() {
        assert!(blocks("a\n\n>> * * * <<\n\nb\n").contains(&Block::Break));
    }

    #[test]
    fn inline_markers_need_a_close() {
        assert_eq!(plain(&inline("snake_case word")), "snake_case word");
        assert_eq!(plain(&inline("a * b")), "a * b");
        let runs = inline("[i]shout[/i] now");
        assert!(runs[0].italic && runs[0].text == "shout");
        assert!(!runs[1].italic);
    }

    const NOTED: &str = "# Tide[footnote:h]\n\n_Low[footnote:a_1] water._ High.[footnote:Neap tide]\n\n%Footnote.a_1: The _neap_ tide.\n%footnote.h: Of 1908.\n";

    #[test]
    fn footnotes_are_numbered_and_listed_at_the_end() {
        let b = blocks(NOTED);
        assert_eq!(
            blocks_to_text(&b),
            "Tide[1]\n\nLow[2] water. High.[3]\n\nNotes\n\n1. Of 1908.\n2. The neap tide.\n3. Neap tide\n"
        );
        assert_eq!(
            blocks_to_markdown(&b),
            "# Tide[1]\n\n_Low_[2] _water._ High.[3]\n\n## Notes\n\n1. Of 1908.\n2. The _neap_ tide.\n3. Neap tide\n"
        );
        assert_eq!(
            blocks_to_html(&b),
            "<h1>Tide<sup>1</sup></h1>\n<p><em>Low</em><sup>2</sup><em> water.</em> High.<sup>3</sup></p>\n<h2>Notes</h2>\n<p>1. Of 1908.</p>\n<p>2. The <em>neap</em> tide.</p>\n<p>3. Neap tide</p>\n"
        );
    }

    /// Lines and what each reads as, in HTML. The EPUB test runs them too, and
    /// `inline.test.ts` in `packages/nw-language` keeps the same list.
    pub(crate) const EMPHASIS: &[(&str, &str)] = &[
        ("open some_page_here now", "open some_page_here now"),
        ("snake__case__name", "snake__case__name"),
        (
            "_italic_ and (_italic_)",
            "<em>italic</em> and (<em>italic</em>)",
        ),
        (
            "__bold__ and **bold**",
            "<strong>bold</strong> and <strong>bold</strong>",
        ),
        ("*see some_page here*", "<em>see some_page here</em>"),
        ("_a__b_ c", "<em>a__b</em> c"),
        ("*a** b", "*a** b"),
        ("été_là_bas", "été_là_bas"),
        ("What the f*** is this s***?", "What the f*** is this s***?"),
        (
            "Dear Mr. ____ and Mrs. ____, hello.",
            "Dear Mr. ____ and Mrs. ____, hello.",
        ),
        ("5 * 3 * 2 = 30", "5 * 3 * 2 = 30"),
        ("_see some_page here_", "<em>see some_page here</em>"),
        (
            "H[sub]2[/sub]O and the 5[sup]th[/sup] of [m]May[/m]",
            "H2O and the 5th of May",
        ),
        ("A \\*starred\\* word", "A *starred* word"),
        ("[B]LOUD[/B]", "<strong>LOUD</strong>"),
        ("**bold**", "<strong>bold</strong>"),
        ("_italic_", "<em>italic</em>"),
        ("***both***", "<strong><em>both</em></strong>"),
        ("**a _b_** c", "<strong>a <em>b</em></strong> c"),
    ];

    #[test]
    fn underscores_inside_a_word_are_text() {
        for (line, html) in EMPHASIS {
            let got = blocks_to_html(&blocks(line));
            let want = format!("<p>{html}</p>\n");
            if *line == "**a _b_** c" {
                assert_eq!(
                    got, "<p><strong>a </strong><strong><em>b</em></strong> c</p>\n",
                    "{line}"
                );
            } else {
                assert_eq!(got, want, "{line}");
            }
        }
    }

    #[test]
    fn escapes_html() {
        let html = blocks_to_html(&blocks("A <b> & \"c\"\n"));
        assert!(html.contains("A &lt;b&gt; &amp; &quot;c&quot;"));
    }

    #[test]
    fn unnumbered_headings_are_marked() {
        let b = blocks("##! Prologue\n");
        assert!(matches!(
            &b[0],
            Block::Heading {
                level: 2,
                numbered: false,
                ..
            }
        ));
    }
}
