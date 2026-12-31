//! Text edits as operations (`docs/v1-design.md` § Engine-first architecture, constraint 4).
//!
//! The UI still saves whole documents. The engine turns each save into the one span that
//! changed, with the text it replaced, so a later engine-level undo or an editor that sends
//! operations needs no new storage format. The journal is in memory and bounded; it is not
//! written to disk or synced.

use std::collections::VecDeque;
use std::sync::Mutex;

use serde::Serialize;

/// Operations kept before the oldest is dropped.
pub const JOURNAL_LIMIT: usize = 256;

/// One saved change to a document: at byte offset `at`, `removed` became `inserted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextEdit {
    /// Increases by one per recorded edit.
    pub seq: u64,
    /// Replica-relative path of the document.
    pub rel: String,
    /// Byte offset of the change in the old and the new text (they agree up to here).
    pub at: usize,
    pub removed: String,
    pub inserted: String,
    /// Content hash of the document after the edit, as the save returned it.
    pub hash: String,
}

impl TextEdit {
    /// Applies the edit to the text it was recorded against.
    pub fn apply(&self, before: &str) -> Option<String> {
        let end = self.at.checked_add(self.removed.len())?;
        if before.get(self.at..end)? != self.removed {
            return None;
        }
        let mut out = String::with_capacity(before.len() + self.inserted.len());
        out.push_str(before.get(..self.at)?);
        out.push_str(&self.inserted);
        out.push_str(before.get(end..)?);
        Some(out)
    }

    /// Reverts the edit on the text it produced.
    pub fn revert(&self, after: &str) -> Option<String> {
        TextEdit {
            removed: self.inserted.clone(),
            inserted: self.removed.clone(),
            ..self.clone()
        }
        .apply(after)
    }
}

/// The single changed span between `before` and `after`: `(at, removed, inserted)`.
/// `None` when the texts are equal.
pub fn diff_span(before: &str, after: &str) -> Option<(usize, String, String)> {
    if before == after {
        return None;
    }
    let prefix = before
        .char_indices()
        .zip(after.chars())
        .find(|((_, a), b)| a != b)
        .map_or_else(|| before.len().min(after.len()), |((i, _), _)| i);
    let before_rest = before.get(prefix..).unwrap_or_default();
    let after_rest = after.get(prefix..).unwrap_or_default();
    let suffix: usize = before_rest
        .chars()
        .rev()
        .zip(after_rest.chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    let removed = before_rest.get(..before_rest.len() - suffix)?;
    let inserted = after_rest.get(..after_rest.len() - suffix)?;
    Some((prefix, removed.to_owned(), inserted.to_owned()))
}

/// Recent edits, oldest first.
#[derive(Default)]
pub struct EditJournal {
    inner: Mutex<(u64, VecDeque<TextEdit>)>,
}

impl EditJournal {
    /// Records the change from `before` to `after` in `rel`. Nothing is recorded when they are
    /// equal.
    pub fn record(&self, rel: &str, before: &str, after: &str, hash: &str) {
        let Some((at, removed, inserted)) = diff_span(before, after) else {
            return;
        };
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let (seq, log) = &mut *guard;
        *seq += 1;
        log.push_back(TextEdit {
            seq: *seq,
            rel: rel.to_owned(),
            at,
            removed,
            inserted,
            hash: hash.to_owned(),
        });
        while log.len() > JOURNAL_LIMIT {
            log.pop_front();
        }
    }

    /// Edits with `seq` greater than `after`, oldest first.
    pub fn since(&self, after: u64) -> Vec<TextEdit> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.1.iter().filter(|e| e.seq > after).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_span_is_found_and_round_trips() {
        let before = "The ship sailed at dawn.";
        let after = "The ship left at dawn.";
        let (at, removed, inserted) = diff_span(before, after).unwrap_or_default();
        assert_eq!(
            (at, removed.as_str(), inserted.as_str()),
            (9, "sailed", "left")
        );
        let edit = TextEdit {
            seq: 1,
            rel: "x.nwd".into(),
            at,
            removed,
            inserted,
            hash: String::new(),
        };
        assert_eq!(edit.apply(before).as_deref(), Some(after));
        assert_eq!(edit.revert(after).as_deref(), Some(before));
    }

    #[test]
    fn spans_stay_on_character_boundaries() {
        let before = "café au lait";
        let after = "cafè au lait";
        let (at, removed, inserted) = diff_span(before, after).unwrap_or_default();
        assert_eq!((at, removed.as_str(), inserted.as_str()), (3, "é", "è"));
        assert!(diff_span("same", "same").is_none());
        assert_eq!(
            diff_span("abc", "abcdef"),
            Some((3, String::new(), "def".into()))
        );
        assert_eq!(diff_span("aXa", "a"), Some((1, "Xa".into(), String::new())));
    }

    #[test]
    fn the_journal_is_bounded() {
        let journal = EditJournal::default();
        for i in 0..(JOURNAL_LIMIT + 10) {
            journal.record("a.nwd", "", &i.to_string(), "h");
        }
        let all = journal.since(0);
        assert_eq!(all.len(), JOURNAL_LIMIT);
        assert_eq!(all.first().map(|e| e.seq), Some(11));
    }
}
