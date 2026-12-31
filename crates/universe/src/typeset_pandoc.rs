//! Pandoc Markdown for writers who typeset with Pandoc, LaTeX, or Typst
//! (#566).
//!
//! One work per file, with a YAML metadata header: `title` and `author`
//! from the book, `subtitle` and `lang` from the Export window. Parts and
//! chapters are headings: with parts, a part is `#` and a chapter `##`;
//! without parts, a chapter is `#`. Front and back matter headings sit at
//! the chapter level, unnumbered, with a `front-matter` or `back-matter`
//! class. A scene break is a `::: scene-break` fenced div, and a chapter
//! subtitle and an epigraph are `chapter-subtitle` and `epigraph` divs, so a
//! filter or template can style them. A footnote is an inline note, `^[…]`. Emphasis comes from the `.nwd`
//! markup. The paragraphs and form rules are `book_flow`'s, as in the Word
//! export. No template or filter ships with the app.

use crate::book_flow::{Flow, Role, Work};
use crate::prose::{self, Run};

/// The whole Markdown file.
pub fn markdown(flow: &Flow, work: &Work, subtitle: Option<&str>, lang: &str) -> String {
    let mut out = String::from("---\n");
    // A title the writer picked from the outline wins over the book's.
    let title = flow
        .paras
        .iter()
        .find(|p| p.role == Role::BookTitle)
        .map(|p| p.text())
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| work.title.clone());
    out.push_str(&format!("title: {}\n", yaml_string(&title)));
    if let Some(subtitle) = subtitle {
        out.push_str(&format!("subtitle: {}\n", yaml_string(subtitle)));
    }
    if !work.authors.is_empty() {
        out.push_str("author:\n");
        for author in &work.authors {
            out.push_str(&format!("  - {}\n", yaml_string(author)));
        }
    }
    out.push_str(&format!("lang: {}\n", yaml_string(lang)));
    out.push_str("---\n");

    let parts = flow.paras.iter().any(|p| p.role == Role::PartTitle);
    let chapter = if parts { "##" } else { "#" };
    for para in &flow.paras {
        let block = match para.role {
            Role::BookTitle => continue,
            Role::PartTitle => format!("# {}", heading_text(&para.lines)),
            Role::ChapterTitle => format!("{chapter} {}", heading_text(&para.lines)),
            Role::FrontMatterHeading => format!(
                "{chapter} {} {{.unnumbered .front-matter}}",
                heading_text(&para.lines)
            ),
            Role::BackMatterHeading => format!(
                "{chapter} {} {{.unnumbered .back-matter}}",
                heading_text(&para.lines)
            ),
            Role::SceneBreak => "::: scene-break\n\\*\n:::".to_string(),
            Role::ChapterSubtitle => format!("::: chapter-subtitle\n{}\n:::", body(&para.lines)),
            Role::Epigraph => format!("::: epigraph\n{}\n:::", body(&para.lines)),
            Role::BlockQuote => body(&para.lines)
                .lines()
                .map(|l| format!("> {l}"))
                .collect::<Vec<_>>()
                .join("\n"),
            Role::FirstParagraph | Role::Body => body(&para.lines),
        };
        if block.trim().is_empty() {
            continue;
        }
        out.push('\n');
        out.push_str(&block);
        out.push('\n');
    }
    out
}

/// A heading's text on one line: its lines joined by a space.
fn heading_text(lines: &[Vec<Run>]) -> String {
    let joined: Vec<String> = lines.iter().map(|l| inline(l)).collect();
    joined.join(" ").trim().to_string()
}

/// A paragraph's lines, joined by Pandoc's hard line break (a backslash at
/// the end of the line).
fn body(lines: &[Vec<Run>]) -> String {
    lines
        .iter()
        .map(|l| inline(l))
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\\\n")
}

/// One line of runs as Markdown. Emphasis markers sit inside the run's
/// whitespace, so `*` never opens next to a space.
fn inline(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        if let Some(note) = &run.note {
            // An inline note, so it can sit in a heading or a quote.
            out.push_str(&format!("^[{}]", inline(&prose::inline(note))));
            continue;
        }
        let text = run.text.replace(['\r', '\n'], " ");
        let core = text.trim();
        if core.is_empty() {
            out.push_str(&text);
            continue;
        }
        let start = text.len() - text.trim_start().len();
        let lead = text.get(..start).unwrap_or("");
        let trail = text.get(start + core.len()..).unwrap_or("");
        let (open, close) = match (run.bold, run.italic, run.strike) {
            (_, _, true) => ("~~", "~~"),
            (true, true, false) => ("***", "***"),
            (true, false, false) => ("**", "**"),
            (false, true, false) => ("*", "*"),
            (false, false, false) => ("", ""),
        };
        out.push_str(lead);
        out.push_str(open);
        out.push_str(&escape(core));
        out.push_str(close);
        out.push_str(trail);
    }
    line_start(out.trim())
}

/// Backslash-escapes the punctuation Pandoc Markdown gives a meaning inside
/// a line. Every escaped character is ASCII punctuation, which Pandoc reads
/// back as itself.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() && c != '\t' {
            continue;
        }
        if matches!(
            c,
            '\\' | '`'
                | '*'
                | '_'
                | '['
                | ']'
                | '{'
                | '}'
                | '<'
                | '>'
                | '#'
                | '~'
                | '^'
                | '$'
                | '|'
                | '@'
                | '&'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Escapes what would start a list, a definition, a heading underline, or
/// a fenced div at the start of a line.
fn line_start(line: &str) -> String {
    let mut chars = line.chars();
    match chars.next() {
        Some(c @ ('-' | '+' | ':' | '=' | '%')) => format!("\\{c}{}", chars.as_str()),
        Some(c) if c.is_ascii_digit() => {
            let digits = line.chars().take_while(char::is_ascii_digit).count();
            match line.get(digits..digits + 1) {
                Some(mark @ ("." | ")")) => {
                    format!("{}\\{mark}{}", &line[..digits], &line[digits + 1..])
                }
                _ => line.to_string(),
            }
        }
        _ => line.to_string(),
    }
}

/// A double-quoted YAML scalar. Pandoc reads metadata strings as Markdown,
/// so the text is escaped for Markdown first.
fn yaml_string(text: &str) -> String {
    let md = escape(text.trim());
    let mut out = String::from("\"");
    for c in md.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, bold: bool, italic: bool) -> Run {
        Run {
            text: text.into(),
            bold,
            italic,
            ..Run::default()
        }
    }

    #[test]
    fn emphasis_sits_inside_the_spaces() {
        let line = [
            run("Then ", false, false),
            run("bold ", true, false),
            run("and", false, true),
        ];
        assert_eq!(inline(&line), "Then **bold** *and*");
    }

    #[test]
    fn markdown_punctuation_and_line_starts_are_escaped() {
        assert_eq!(
            inline(&[run("a *b* [c] <d> @e & #f", false, false)]),
            "a \\*b\\* \\[c\\] \\<d\\> \\@e \\& \\#f"
        );
        assert_eq!(
            inline(&[run("1984. It was", false, false)]),
            "1984\\. It was"
        );
        assert_eq!(
            inline(&[run("- not a list", false, false)]),
            "\\- not a list"
        );
        assert_eq!(inline(&[run("::: no div", false, false)]), "\\::: no div");
    }

    #[test]
    fn yaml_strings_are_quoted_and_escaped() {
        assert_eq!(
            yaml_string("A \"Tale\": *two*"),
            "\"A \\\"Tale\\\": \\\\*two\\\\*\""
        );
    }
}
