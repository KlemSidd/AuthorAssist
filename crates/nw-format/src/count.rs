//! Word / character / paragraph / heading counts for `.nwd` body text.
//!
//! FileFormatSpec 1.5 counting rules (headings included; comments and `@`
//! meta lines skipped; shortcodes stripped; en/em dashes are word separators).

const EN_DASH: char = '\u{2013}';
const EM_DASH: char = '\u{2014}';

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextCounts {
    pub chars: u64,
    pub words: u64,
    pub paras: u64,
}

/// Count characters, words, and paragraphs in document body (no `%%~` headers).
pub fn count_text(body: &str) -> TextCounts {
    let mut chars = 0u64;
    let mut words = 0u64;
    let mut paras = 0u64;
    let mut prev_empty = true;

    for mut line in preprocess(body) {
        let mut count_para = true;
        if line.is_empty() {
            prev_empty = true;
            continue;
        }

        if line.starts_with('#') {
            if let Some(rest) = strip_heading_prefix(&line) {
                line = rest.to_string();
                count_para = false;
            }
        }

        words += line.split_whitespace().count() as u64;
        chars += line.chars().count() as u64;
        if count_para && prev_empty {
            paras += 1;
        }
        prev_empty = !count_para;
    }

    TextCounts {
        chars,
        words,
        paras,
    }
}

/// Unicode scalar offset in `body` of the first character of each word that
/// [`count_text`] counts. Attribution uses it to count words by source: a
/// word belongs to the source of its first scalar. The length always equals
/// `count_text(body).words`.
pub fn word_starts(body: &str) -> Vec<u64> {
    let mut out = Vec::new();
    let mut line_start = 0u64;
    for raw in body.split('\n') {
        let chars: Vec<char> = raw.chars().collect();
        let base = line_start;
        line_start += chars.len() as u64 + 1;
        // Same trims as `preprocess`, kept as offsets into `chars`.
        let mut end = chars.len();
        while end > 0 && chars.get(end - 1).is_some_and(|c| c.is_whitespace()) {
            end -= 1;
        }
        if end == 0 {
            continue;
        }
        let mut start = 0usize;
        match chars.first() {
            Some('%' | '@') => continue,
            Some('>') => {
                while start < end && chars.get(start) == Some(&'>') {
                    start += 1;
                }
                while start < end && chars.get(start) == Some(&' ') {
                    start += 1;
                }
            }
            _ => {}
        }
        if chars.get(end - 1) == Some(&'<') {
            while end > start && chars.get(end - 1) == Some(&'<') {
                end -= 1;
            }
            while end > start && chars.get(end - 1) == Some(&' ') {
                end -= 1;
            }
        }
        // Kept characters after shortcode stripping, with their offsets.
        let slice: String = chars.get(start..end).unwrap_or_default().iter().collect();
        let kept: Vec<(usize, char)> = if slice.contains('[') {
            strip_shortcodes_at(&slice)
        } else {
            slice.chars().enumerate().collect()
        };
        let text: String = kept.iter().map(|(_, c)| *c).collect();
        let skip = strip_heading_prefix(&text)
            .map(|rest| text.chars().count() - rest.chars().count())
            .unwrap_or(0);
        let mut in_word = false;
        for (i, (at, ch)) in kept.iter().enumerate() {
            if i < skip {
                continue;
            }
            let gap = ch.is_whitespace() || *ch == EN_DASH || *ch == EM_DASH;
            if !gap && !in_word {
                out.push(base + (start + at) as u64);
            }
            in_word = !gap;
        }
    }
    out
}

/// [`strip_shortcodes`] that keeps each kept character's offset in `line`.
fn strip_shortcodes_at(line: &str) -> Vec<(usize, char)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        if chars.get(i) == Some(&'[') && !(i > 0 && chars.get(i - 1) == Some(&'\\')) {
            if let Some(rel) = chars
                .get(i + 1..)
                .and_then(|rest| rest.iter().position(|c| *c == ']'))
            {
                let inner: String = chars
                    .get(i + 1..i + 1 + rel)
                    .unwrap_or_default()
                    .iter()
                    .collect();
                if is_count_shortcode(&inner) {
                    i += rel + 2;
                    continue;
                }
            }
        }
        if let Some(c) = chars.get(i) {
            out.push((i, *c));
        }
        i += 1;
    }
    out
}

/// Markdown `#` prefix for a 1.5 heading level. Defaults to scene (`###`).
pub fn heading_prefix(level: Option<&str>) -> &'static str {
    match level.map(str::trim) {
        Some("H1" | "h1" | "#") => "#",
        Some("H2" | "h2" | "##") => "##",
        Some("H4" | "h4" | "####") => "####",
        _ => "###",
    }
}

/// First heading in the body: `H1`–`H4`, or `H0` if none.
pub fn first_heading(body: &str) -> &'static str {
    for line in body.lines() {
        let line = line.trim_start();
        if line.starts_with("#### ") {
            return "H4";
        }
        if line.starts_with("###! ") || line.starts_with("### ") {
            return "H3";
        }
        if line.starts_with("##! ") || line.starts_with("## ") {
            return "H2";
        }
        if line.starts_with("#! ") || line.starts_with("# ") {
            return "H1";
        }
    }
    "H0"
}

fn preprocess(text: &str) -> Vec<String> {
    let mut text = text.to_string();
    if text.contains(EN_DASH) {
        text = text.replace(EN_DASH, " ");
    }
    if text.contains(EM_DASH) {
        text = text.replace(EM_DASH, " ");
    }

    let mut result = Vec::new();
    for raw in text.split('\n') {
        let mut line: &str = raw.trim_end_matches(['\r', ' ', '\t']);
        // strip trailing whitespace
        line = line.trim_end();
        if !line.is_empty() {
            let Some(first) = line.chars().next() else {
                continue;
            };
            if first == '%' || first == '@' {
                continue;
            }
            if first == '>' {
                line = line.trim_start_matches('>').trim_start_matches(' ');
            }
        }
        let mut owned = line.to_string();
        if !owned.is_empty() {
            if owned.ends_with('<') {
                owned = owned
                    .trim_end_matches('<')
                    .trim_end_matches(' ')
                    .to_string();
            }
            if owned.contains('[') {
                owned = strip_shortcodes(&owned);
            }
        }
        result.push(owned);
    }
    result
}

fn strip_heading_prefix(line: &str) -> Option<&str> {
    const PREFIXES: &[&str] = &["#### ", "###! ", "### ", "##! ", "## ", "#! ", "# "];
    for p in PREFIXES {
        if let Some(rest) = line.strip_prefix(p) {
            return Some(rest);
        }
    }
    None
}

fn strip_shortcodes(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'[') && !is_escaped(bytes, i) {
            if let Some(rest) = line.get(i + 1..) {
                if let Some(rel) = rest.find(']') {
                    if let Some(inner) = rest.get(..rel) {
                        if is_count_shortcode(inner) {
                            i = i + 1 + rel + 1;
                            continue;
                        }
                    }
                }
            }
        }
        let Some(rest) = line.get(i..) else {
            break;
        };
        let Some(ch) = rest.chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_escaped(bytes: &[u8], i: usize) -> bool {
    i > 0 && bytes.get(i - 1) == Some(&b'\\')
}

fn is_count_shortcode(inner: &str) -> bool {
    let lower = inner.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "b" | "/b"
            | "i"
            | "/i"
            | "s"
            | "/s"
            | "u"
            | "/u"
            | "m"
            | "/m"
            | "sup"
            | "/sup"
            | "sub"
            | "/sub"
            | "br"
            | "newpage"
            | "new page"
            | "vspace"
    ) || lower.starts_with("footnote:")
        || lower.starts_with("field:")
        || lower.starts_with("vspace:")
        || lower.starts_with("newpage:")
        || lower.starts_with("new page:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiny_body_counts() {
        let body = "### Opening\n\nHello tiny world.\n";
        let c = count_text(body);
        assert_eq!(c.words, 4);
        assert_eq!(c.chars, 24);
        assert_eq!(c.paras, 1);
        assert_eq!(first_heading(body), "H3");
    }

    #[test]
    fn skips_comments_and_tags() {
        let body = "### Scene\n\n@pov: Jane\n%synopsis: skip me\nHello world.\n";
        let c = count_text(body);
        assert_eq!(c.words, 3); // Scene + Hello + world.
        assert_eq!(c.paras, 1);
        assert_eq!(first_heading(body), "H3");
    }

    #[test]
    fn title_bang_is_h1() {
        assert_eq!(first_heading("#! My Novel\n\nHi\n"), "H1");
        assert_eq!(first_heading("plain text only\n"), "H0");
        assert_eq!(first_heading("#### Section\n"), "H4");
    }

    #[test]
    fn heading_prefix_levels() {
        assert_eq!(heading_prefix(Some("H1")), "#");
        assert_eq!(heading_prefix(Some("H2")), "##");
        assert_eq!(heading_prefix(Some("H3")), "###");
        assert_eq!(heading_prefix(Some("H4")), "####");
        assert_eq!(heading_prefix(None), "###");
    }

    #[test]
    fn word_starts_match_the_count() {
        let bodies = [
            "### Opening\n\nHello tiny world.\n",
            "### Scene\n\n@pov: Jane\n%synopsis: skip me\nHello world.\n",
            "Jane Smith[br]\n42 Main Street[br]\n",
            ">> Centred text <<\n",
            "[i]soft[/i] words and [b]bold[/b]\n",
            "one\u{2014}two\u{2013}three  four\n",
            "#! Title Page\n##! Prologue\n",
            "caf\u{e9} \u{1F600} na\u{ef}ve\n\n   \nTrailing   \n",
            "[footnote:abc] a \\[b] b\n",
        ];
        for body in bodies {
            let starts = word_starts(body);
            assert_eq!(starts.len() as u64, count_text(body).words, "{body:?}");
            let chars: Vec<char> = body.chars().collect();
            for at in starts {
                let c = chars.get(at as usize).copied().unwrap_or(' ');
                assert!(!c.is_whitespace(), "{body:?} at {at}");
            }
        }
    }

    #[test]
    fn word_starts_skip_markup() {
        let body = "### Opening\n>> Centred <<\n";
        let chars: Vec<char> = body.chars().collect();
        let firsts: Vec<char> = word_starts(body)
            .into_iter()
            .filter_map(|at| chars.get(at as usize).copied())
            .collect();
        assert_eq!(firsts, vec!['O', 'C']);
    }

    #[test]
    fn strips_br_shortcode() {
        let body = "Jane Smith[br]\n42 Main Street[br]\n";
        let c = count_text(body);
        assert_eq!(c.words, 5);
        // Consecutive non-empty lines without a blank are one paragraph.
        assert_eq!(c.paras, 1);
        assert_eq!(
            c.chars,
            "Jane Smith".len() as u64 + "42 Main Street".len() as u64
        );
    }
}
