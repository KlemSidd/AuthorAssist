//! Personal spelling words live on `universe.json` so Sync carries them.
//! Compendium names are not stored here; the checker reads those from the overlays.

use aa_ipc::UniverseSettings;

use crate::error::{Error, Result};
use crate::open::{effective_settings, set_settings, OpenUniverse};

const MAX_WORDS: usize = 2000;

/// One dictionary entry: letters, with interior apostrophes or hyphens. No spaces.
pub fn normalize_spell_word(raw: &str) -> Option<String> {
    let word = raw.trim();
    let count = word.chars().count();
    if !(1..=80).contains(&count) {
        return None;
    }
    if word.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    if !word.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    Some(word.to_string())
}

fn same_word(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

fn stored_words(open: &OpenUniverse) -> Vec<String> {
    open.universe
        .settings
        .as_ref()
        .and_then(|s| s.spell_words.clone())
        .unwrap_or_default()
}

pub fn add_spell_word(open: &mut OpenUniverse, raw: &str) -> Result<UniverseSettings> {
    let word = normalize_spell_word(raw).ok_or(Error::InvalidSpellWord)?;
    let mut words = stored_words(open);
    if words.iter().any(|existing| same_word(existing, &word)) {
        return Ok(effective_settings(&open.universe));
    }
    if words.len() >= MAX_WORDS {
        return Err(Error::InvalidSpellWord);
    }
    words.push(word);
    set_settings(
        open,
        UniverseSettings {
            spell_words: Some(words),
            ..Default::default()
        },
    )
}

pub fn remove_spell_word(open: &mut OpenUniverse, raw: &str) -> Result<UniverseSettings> {
    let word = raw.trim();
    if word.is_empty() {
        return Err(Error::InvalidSpellWord);
    }
    let words = stored_words(open)
        .into_iter()
        .filter(|existing| !same_word(existing, word))
        .collect();
    set_settings(
        open,
        UniverseSettings {
            spell_words: Some(words),
            ..Default::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_a_name_and_rejects_a_phrase() {
        assert_eq!(normalize_spell_word("  Qurthx ").as_deref(), Some("Qurthx"));
        assert_eq!(normalize_spell_word("O'Brien").as_deref(), Some("O'Brien"));
        assert_eq!(
            normalize_spell_word("Anne-Marie").as_deref(),
            Some("Anne-Marie")
        );
        assert!(normalize_spell_word("Mara Sen").is_none());
        assert!(normalize_spell_word("42").is_none());
        assert!(normalize_spell_word("").is_none());
    }
}
