#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable,
        clippy::indexing_slicing,
        clippy::get_unwrap,
    )
)]

//! Local spelling for 1.5 `.nwd` prose.
//!
//! The word lists are filtered SCOWL lists (see `WORDLIST-COPYRIGHT.txt`).
//! Nothing in this crate sends text off the machine. Comment lines, recovery
//! headers, and `@` metadata are not checked. Names passed in (Compendium,
//! tags, the writer's list) are treated as words.

use std::collections::HashSet;
use std::sync::OnceLock;

/// English dialect. Canadian, Australian, and Indian accept both American and
/// British spellings, because this crate ships only those two lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dialect {
    #[default]
    American,
    British,
    Canadian,
    Australian,
    Indian,
}

/// One unknown word. `from` and `to` are UTF-16 offsets, matching CodeMirror.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub from: u32,
    pub to: u32,
    pub word: String,
    pub suggestions: Vec<String>,
}

const MAX_CHARS: usize = 250_000;
const MAX_HITS: usize = 400;

const COMMON: &[&str] = &[
    "the", "be", "to", "of", "and", "a", "in", "that", "have", "i", "it", "for", "not", "on",
    "with", "he", "as", "you", "do", "at", "this", "but", "his", "by", "from", "they", "we", "say",
    "her", "she", "or", "an", "will", "my", "one", "all", "would", "there", "their", "what", "so",
    "up", "out", "if", "about", "who", "get", "which", "go", "me", "when", "make", "can", "like",
    "time", "no", "just", "him", "know", "take", "people", "into", "year", "your", "good", "some",
    "could", "them", "see", "other", "than", "then", "now", "look", "only", "come", "its", "over",
    "think", "also", "back", "after", "use", "two", "how", "our", "work", "first", "well", "way",
    "even", "new", "want", "because", "any", "these", "give", "day", "most", "us", "was", "were",
    "been", "had", "has", "did", "said", "went", "came", "saw", "got", "made", "the", "too", "two",
    "there", "their", "they're",
];

/// Spellcheck prose. `extra_words` are names and dictionary entries, not the scene.
pub fn lint_nwd(text: &str, extra_words: &[String], dialect: Dialect) -> Vec<Hit> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let text = truncate_chars(text, MAX_CHARS);
    let (masked, learned) = mask_nwd(&text);
    let dict = dictionary(dialect);
    let mut extra = HashSet::new();
    for raw in learned.iter().chain(extra_words.iter()) {
        for token in dictionary_tokens(raw) {
            extra.insert(normalize(&token));
        }
    }

    // One pass over the prose: `chars[i]` and `units[i]` (UTF-16 offset of char i)
    // answer every word without rescanning. Masking keeps char indexes aligned.
    let chars: Vec<char> = text.chars().collect();
    let mut units: Vec<u32> = Vec::with_capacity(chars.len() + 1);
    let mut acc: u32 = 0;
    for ch in &chars {
        units.push(acc);
        acc = acc.saturating_add(ch.len_utf16() as u32);
    }
    units.push(acc);

    let mut hits = Vec::new();
    for (start, end) in word_spans(&masked) {
        let Some(slice) = chars.get(start..end) else {
            continue;
        };
        let word: String = slice.iter().collect();
        let norm = normalize(&word);
        if norm.chars().count() < 2 || known(&norm, dict, &extra) {
            continue;
        }
        let (Some(&from), Some(&to)) = (units.get(start), units.get(end)) else {
            continue;
        };
        if to <= from {
            continue;
        }
        let suggestions = suggest(&norm, dict)
            .into_iter()
            .map(|s| match_case(&word, &s))
            .filter(|s| s != &word)
            .take(3)
            .collect();
        hits.push(Hit {
            from,
            to,
            word,
            suggestions,
        });
        if hits.len() == MAX_HITS {
            break;
        }
    }
    hits
}

fn dictionary(dialect: Dialect) -> &'static HashSet<&'static str> {
    match dialect {
        Dialect::American => american(),
        Dialect::British => british(),
        Dialect::Canadian | Dialect::Australian | Dialect::Indian => both(),
    }
}

fn american() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| load(include_str!("../words/american.txt")))
}

fn british() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| load(include_str!("../words/british.txt")))
}

fn both() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        let mut set = HashSet::new();
        set.extend(american().iter().copied());
        set.extend(british().iter().copied());
        set
    })
}

fn load(text: &'static str) -> HashSet<&'static str> {
    text.lines().filter(|line| !line.is_empty()).collect()
}

fn known(norm: &str, dict: &HashSet<&str>, extra: &HashSet<String>) -> bool {
    if extra.contains(norm) || dict.contains(norm) {
        return true;
    }
    if let Some(stem) = possessive(norm) {
        if extra.contains(stem) || dict.contains(stem) {
            return true;
        }
    }
    if norm.contains('-') {
        let parts: Vec<&str> = norm.split('-').filter(|part| !part.is_empty()).collect();
        if parts.len() > 1
            && parts.iter().all(|part| {
                part.chars().count() < 2 || extra.contains(*part) || dict.contains(*part)
            })
        {
            return true;
        }
    }
    false
}

fn possessive(norm: &str) -> Option<&str> {
    norm.strip_suffix("'s")
        .or_else(|| norm.strip_suffix("s'"))
        .filter(|stem| !stem.is_empty())
}

fn suggest(norm: &str, dict: &HashSet<&str>) -> Vec<String> {
    let mut found: Vec<String> = edits1(norm)
        .into_iter()
        .filter(|cand| dict.contains(cand.as_str()) && cand != norm)
        .collect();
    found.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.cmp(b)));
    found.dedup();
    found.truncate(3);
    found
}

fn rank(word: &str) -> u16 {
    COMMON
        .iter()
        .position(|item| *item == word)
        .map(|i| i as u16)
        .unwrap_or(u16::MAX)
}

fn edits1(word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let n = chars.len();
    let mut out = Vec::new();
    for i in 0..n {
        let mut deleted = chars.clone();
        deleted.remove(i);
        if deleted.len() >= 2 {
            out.push(deleted.into_iter().collect());
        }
    }
    for i in 0..n.saturating_sub(1) {
        let mut swapped = chars.clone();
        swapped.swap(i, i + 1);
        out.push(swapped.into_iter().collect());
    }
    for i in 0..n {
        for ch in 'a'..='z' {
            let mut replaced = chars.clone();
            if let Some(slot) = replaced.get_mut(i) {
                *slot = ch;
            }
            out.push(replaced.into_iter().collect());
        }
    }
    for i in 0..=n {
        for ch in 'a'..='z' {
            let mut inserted = chars.clone();
            inserted.insert(i, ch);
            out.push(inserted.into_iter().collect());
        }
        let mut apostrophe = chars.clone();
        apostrophe.insert(i, '\'');
        out.push(apostrophe.into_iter().collect());
    }
    out
}

fn match_case(original: &str, suggestion: &str) -> String {
    let letters: Vec<char> = original.chars().filter(|c| c.is_alphabetic()).collect();
    if !letters.is_empty() && letters.iter().all(|c| c.is_uppercase()) {
        return suggestion.to_uppercase();
    }
    if original.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut chars = suggestion.chars();
        let Some(first) = chars.next() else {
            return suggestion.to_string();
        };
        let mut out: String = first.to_uppercase().collect();
        out.extend(chars);
        return out;
    }
    suggestion.to_string()
}

fn normalize(word: &str) -> String {
    word.chars()
        .flat_map(|c| {
            let c = if c == '’' || c == '‘' { '\'' } else { c };
            c.to_lowercase()
        })
        .collect()
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

fn word_spans(masked: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = masked.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let Some(ch) = chars.get(i) else {
            break;
        };
        if !ch.is_alphabetic() {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < chars.len() {
            let Some(ch) = chars.get(i).copied() else {
                break;
            };
            if ch.is_alphabetic() {
                i += 1;
                continue;
            }
            if matches!(ch, '\'' | '’' | '-')
                && chars.get(i + 1).is_some_and(|next| next.is_alphabetic())
            {
                i += 1;
                continue;
            }
            break;
        }
        out.push((start, i));
    }
    out
}

/// Blank comment, recovery, and `@` lines in place so character offsets stay put.
/// Words on `@` lines are returned so a tagged name is known in the prose.
fn mask_nwd(text: &str) -> (String, Vec<String>) {
    let mut out = String::with_capacity(text.len());
    let mut learned = Vec::new();
    for line in text.split_inclusive('\n') {
        let newline = line.ends_with('\n');
        let body = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = body.trim_start();
        if trimmed.starts_with('%') || trimmed.starts_with('@') {
            if trimmed.starts_with('@') {
                learned.extend(tag_words(trimmed));
            }
            for ch in body.chars() {
                out.push(if ch == '\t' { '\t' } else { ' ' });
            }
        } else {
            for ch in body.chars() {
                out.push(if matches!(ch, '*' | '_' | '~') {
                    ' '
                } else {
                    ch
                });
            }
        }
        if newline {
            out.push('\n');
        }
    }
    debug_assert_eq!(text.chars().count(), out.chars().count());
    (out, learned)
}

fn tag_words(trimmed: &str) -> Vec<String> {
    let Some((_, rest)) = trimmed.split_once(':') else {
        return Vec::new();
    };
    dictionary_tokens(rest)
}

fn dictionary_tokens(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for piece in raw.split(|c: char| {
        c.is_whitespace() || matches!(c, ',' | ';' | '|' | '/' | '(' | ')' | '"' | '“' | '”' | '.')
    }) {
        let piece =
            piece.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’' && c != '-');
        push_token(&mut out, piece);
        if piece.contains('-') {
            for part in piece.split('-') {
                push_token(&mut out, part);
            }
        }
    }
    out
}

fn push_token(out: &mut Vec<String>, piece: &str) {
    if piece.chars().count() < 2 || !piece.chars().any(|c| c.is_alphabetic()) {
        return;
    }
    out.push(piece.to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words_of(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|h| h.word.as_str()).collect()
    }

    #[test]
    fn lists_are_loaded() {
        assert!(american().len() > 50_000);
        assert!(british().contains("colour"));
        assert!(!american().contains("colour"));
        assert!(american().contains("color"));
        assert!(!british().contains("color"));
    }

    #[test]
    fn hit_offsets_are_utf16_after_a_non_bmp_char() {
        let text = "Fine words 😀 here, then a mispeled one.";
        let hits = lint_nwd(text, &[], Dialect::American);
        let hit = hits
            .iter()
            .find(|h| h.word == "mispeled")
            .expect("mispeled");
        let char_start = text
            .find("mispeled")
            .map(|b| text[..b].chars().count())
            .unwrap();
        let from: u32 = text
            .chars()
            .take(char_start)
            .map(|c| c.len_utf16() as u32)
            .sum();
        let to: u32 = text
            .chars()
            .take(char_start + "mispeled".chars().count())
            .map(|c| c.len_utf16() as u32)
            .sum();
        assert_eq!((hit.from, hit.to), (from, to));
        // The emoji is two UTF-16 units, so offsets differ from the char index.
        assert_eq!(from as usize, char_start + 1);
        let units: Vec<u16> = text.encode_utf16().collect();
        assert_eq!(
            String::from_utf16(&units[hit.from as usize..hit.to as usize]).unwrap(),
            "mispeled"
        );
    }

    #[test]
    fn flags_a_typo_and_offers_the_fix() {
        let hits = lint_nwd("The teh cat sat.", &[], Dialect::American);
        let hit = hits.iter().find(|h| h.word == "teh").expect("teh");
        assert_eq!(
            hit.suggestions.first().map(String::as_str),
            Some("the"),
            "{:?}",
            hit.suggestions
        );
        let text = "The teh cat sat.";
        assert_eq!(&text[hit.from as usize..hit.to as usize], "teh");
    }

    #[test]
    fn skips_markup_and_learns_tag_names() {
        let text = "% Qurthx is a note\n@char: Qurthx\nQurthx walked home.\n%%~ recovery Qurthx\n";
        let hits = lint_nwd(text, &[], Dialect::American);
        assert!(
            !words_of(&hits).contains(&"Qurthx"),
            "tagged name should be known, hits={:?}",
            words_of(&hits)
        );
    }

    #[test]
    fn unknown_name_is_flagged_until_it_is_given() {
        let text = "Qurthx walked home.";
        let hits = lint_nwd(text, &[], Dialect::American);
        assert!(words_of(&hits).contains(&"Qurthx"), "{:?}", words_of(&hits));
        let known = lint_nwd(text, &["Qurthx".into()], Dialect::American);
        assert!(!words_of(&known).contains(&"Qurthx"));
    }

    #[test]
    fn american_flags_colour_and_british_accepts_it() {
        let text = "The colour of the sea.";
        let american = lint_nwd(text, &[], Dialect::American);
        assert!(
            words_of(&american).contains(&"colour"),
            "{:?}",
            words_of(&american)
        );
        let british = lint_nwd(text, &[], Dialect::British);
        assert!(
            !words_of(&british).contains(&"colour"),
            "{:?}",
            words_of(&british)
        );
        let canadian = lint_nwd("The colour and the color.", &[], Dialect::Canadian);
        assert!(words_of(&canadian).is_empty(), "{:?}", words_of(&canadian));
    }

    #[test]
    fn emphasis_does_not_hide_a_typo() {
        let hits = lint_nwd("She said **teh** again.", &[], Dialect::American);
        assert!(words_of(&hits).contains(&"teh"), "{:?}", words_of(&hits));
    }

    #[test]
    fn emoji_offset_is_utf16() {
        let text = "🙂 teh";
        let hits = lint_nwd(text, &[], Dialect::American);
        let hit = hits.iter().find(|h| h.word == "teh").expect("teh");
        assert_eq!(hit.from, 3);
        assert_eq!(hit.to, 6);
    }

    #[test]
    fn mask_keeps_character_length() {
        let text = "🙂 line\n% hidden\n@char: Name\n";
        let (masked, learned) = mask_nwd(text);
        assert_eq!(text.chars().count(), masked.chars().count());
        assert!(learned.iter().any(|w| w == "Name"));
        assert!(!masked.contains("hidden"));
        assert!(!masked.contains('@'));
    }
}
