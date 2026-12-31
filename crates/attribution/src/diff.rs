use aa_ipc::{AttributionSource, AttributionSpan, JobName, PatchRecord};
use similar::{ChangeTag, TextDiff};

use crate::spans::{copy_range, covering};

pub struct LlmMeta {
    pub patch_id: String,
    pub job: JobName,
    pub session_id: Option<String>,
    pub checked_against_compendium: bool,
    pub origin: Option<aa_ipc::PatchOrigin>,
}

/// Provenance for an accepted or rejected manuscript record.
/// Check is the only job that was checked against the Compendium.
pub fn llm_meta_for(rec: &PatchRecord) -> LlmMeta {
    LlmMeta {
        patch_id: rec.id.clone(),
        job: rec.job,
        session_id: rec.session_id.clone(),
        checked_against_compendium: rec.job == JobName::Check,
        origin: rec.origin.clone(),
    }
}

fn llm_template(meta: &LlmMeta) -> AttributionSpan {
    AttributionSpan {
        start: 0,
        end: 0,
        source: AttributionSource::ToolingLlm,
        patch_id: Some(meta.patch_id.clone()),
        job: Some(meta.job),
        session_id: meta.session_id.clone(),
        checked_against_compendium: meta.checked_against_compendium,
        origin: meta.origin.clone(),
    }
}

fn user_template() -> AttributionSpan {
    AttributionSpan {
        start: 0,
        end: 0,
        source: AttributionSource::User,
        patch_id: None,
        job: None,
        session_id: None,
        checked_against_compendium: false,
        origin: None,
    }
}

/// Inserts in `new` keyed by splice offset into `old` (start of a replaced range).
fn inserts_at(old: &str, new: &str) -> Vec<(u64, String)> {
    let diff = TextDiff::from_chars(old, new);
    let mut at = 0u64;
    let mut pending_delete = 0u64;
    let mut out = Vec::new();
    for change in diff.iter_all_changes() {
        let piece = change.value();
        let n = piece.chars().count() as u64;
        match change.tag() {
            ChangeTag::Equal => {
                at += n;
                pending_delete = 0;
            }
            ChangeTag::Delete => {
                pending_delete += n;
                at += n;
            }
            ChangeTag::Insert => {
                out.push((at - pending_delete, piece.to_string()));
                pending_delete = 0;
            }
        }
    }
    out
}

/// Build a span map for `resolved` from `base` spans.
///
/// Inserts that match the `proposed` hunk at the same base offset (or the
/// whole file when `resolved == proposed`) are `tooling-llm`.
pub fn accept_resolved(
    base: &str,
    proposed: &str,
    resolved: &str,
    base_spans: &[AttributionSpan],
    meta: &LlmMeta,
) -> Vec<AttributionSpan> {
    if resolved.is_empty() {
        return Vec::new();
    }
    if base.is_empty() {
        let source = if resolved == proposed {
            AttributionSource::ToolingLlm
        } else {
            AttributionSource::User
        };
        let mut spans = covering(resolved.chars().count() as u64, source);
        if source == AttributionSource::ToolingLlm {
            let t = llm_template(meta);
            for s in &mut spans {
                s.patch_id = t.patch_id.clone();
                s.job = t.job;
                s.session_id = t.session_id.clone();
                s.checked_against_compendium = t.checked_against_compendium;
                s.origin = t.origin.clone();
            }
        }
        return crate::spans::coalesce(spans);
    }

    let proposed_ins = inserts_at(base, proposed);
    let whole_llm = resolved == proposed;
    let diff = TextDiff::from_chars(base, resolved);
    let mut base_at = 0u64;
    let mut dest_at = 0u64;
    let mut pending_delete = 0u64;
    let mut out = Vec::new();
    let llm = llm_template(meta);
    let user = user_template();

    for change in diff.iter_all_changes() {
        let piece = change.value();
        let n = piece.chars().count() as u64;
        match change.tag() {
            ChangeTag::Equal => {
                out.extend(copy_range(base_spans, base_at, n, dest_at));
                base_at += n;
                dest_at += n;
                pending_delete = 0;
            }
            ChangeTag::Delete => {
                pending_delete += n;
                base_at += n;
            }
            ChangeTag::Insert => {
                let splice = base_at - pending_delete;
                let llm_here = whole_llm
                    || proposed_ins
                        .iter()
                        .any(|(at, text)| *at == splice && text == piece);
                let t = if llm_here { &llm } else { &user };
                if n > 0 {
                    out.push(t.with_range(dest_at, dest_at + n));
                }
                dest_at += n;
                pending_delete = 0;
            }
        }
    }
    crate::spans::coalesce(out)
}

/// Rebase a span map across an outside change (`docs/addressing-ai.md`
/// § Sync rebase): ranges `old` and `new` share keep their spans, inserted
/// text is `imported`, deleted text drops out. Also returns the inserted
/// and deleted scalar counts.
pub fn rebase_imported(
    old: &str,
    new: &str,
    old_spans: &[AttributionSpan],
) -> (Vec<AttributionSpan>, u64, u64) {
    let imported = AttributionSpan {
        start: 0,
        end: 0,
        source: AttributionSource::Imported,
        patch_id: None,
        job: None,
        session_id: None,
        checked_against_compendium: false,
        origin: None,
    };
    let diff = TextDiff::from_chars(old, new);
    let mut old_at = 0u64;
    let mut dest_at = 0u64;
    let mut inserted = 0u64;
    let mut deleted = 0u64;
    let mut out = Vec::new();
    for change in diff.iter_all_changes() {
        let n = change.value().chars().count() as u64;
        match change.tag() {
            ChangeTag::Equal => {
                out.extend(copy_range(old_spans, old_at, n, dest_at));
                old_at += n;
                dest_at += n;
            }
            ChangeTag::Delete => {
                old_at += n;
                deleted += n;
            }
            ChangeTag::Insert => {
                if n > 0 {
                    out.push(imported.with_range(dest_at, dest_at + n));
                }
                dest_at += n;
                inserted += n;
            }
        }
    }
    (crate::spans::coalesce(out), inserted, deleted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spans::covering;

    #[test]
    fn rebase_keeps_unchanged_text_and_imports_the_rest() {
        let old = "Mine. Theirs?";
        let mut spans = covering(6, AttributionSource::User);
        spans.extend(
            covering(7, AttributionSource::ToolingLlm)
                .into_iter()
                .map(|s| s.with_range(6, 13)),
        );
        let new = "Mine. Ours now. Theirs?";
        let (out, ins, del) = rebase_imported(old, new, &spans);
        assert_eq!(ins, 10);
        assert_eq!(del, 0);
        let srcs: Vec<_> = out.iter().map(|s| (s.start, s.end, s.source)).collect();
        assert_eq!(
            srcs,
            vec![
                (0, 6, AttributionSource::User),
                (6, 16, AttributionSource::Imported),
                (16, 23, AttributionSource::ToolingLlm),
            ]
        );
    }

    /// #167: an accepted Recap patch is tooling-llm with job recap and was
    /// not checked against the Compendium.
    #[test]
    fn accepted_recap_is_tooling_llm_recap() {
        let rec = PatchRecord {
            schema_version: 1,
            id: "pat_recap".into(),
            created_at: String::new(),
            job: JobName::Recap,
            session_id: Some("ses".into()),
            status: aa_ipc::PatchStatus::Accepted,
            kind: aa_ipc::PatchKind::Manuscript,
            group_id: None,
            summary: None,
            findings: vec![],
            author: Some(aa_ipc::PatchAuthor::Agent),
            origin: None,
            structure: None,
            files: vec![],
        };
        let meta = llm_meta_for(&rec);
        assert_eq!(meta.job, JobName::Recap);
        assert!(!meta.checked_against_compendium);
        let base = "### Previously\n\nOld.\n";
        let proposed = "### Previously\n\nThe keeper watched the sea.\n";
        let spans = accept_resolved(
            base,
            proposed,
            proposed,
            &covering(base.chars().count() as u64, AttributionSource::Boilerplate),
            &meta,
        );
        let llm: Vec<_> = spans
            .iter()
            .filter(|s| s.source == AttributionSource::ToolingLlm)
            .collect();
        assert!(!llm.is_empty(), "{spans:?}");
        assert!(llm
            .iter()
            .all(|s| s.job == Some(JobName::Recap) && !s.checked_against_compendium));
    }

    fn meta() -> LlmMeta {
        LlmMeta {
            patch_id: "pat_1".into(),
            job: JobName::Check,
            session_id: Some("ses_1".into()),
            checked_against_compendium: true,
            origin: None,
        }
    }

    #[test]
    fn untouched_accept_is_llm() {
        let base = "### Scene\n\nhello\n";
        let proposed = "### Scene\n\nhello world\n";
        let spans = covering(base.chars().count() as u64, AttributionSource::User);
        let out = accept_resolved(base, proposed, proposed, &spans, &meta());
        assert!(out
            .iter()
            .any(|s| s.source == AttributionSource::ToolingLlm));
        assert!(out.iter().any(|s| s.source == AttributionSource::User));
        let llm: u64 = out
            .iter()
            .filter(|s| s.source == AttributionSource::ToolingLlm)
            .map(|s| s.end - s.start)
            .sum();
        assert_eq!(llm, " world".chars().count() as u64);
    }

    #[test]
    fn merge_view_edit_is_user() {
        let base = "aaa";
        let proposed = "aaaBBB";
        let resolved = "aaaCCC";
        let spans = covering(3, AttributionSource::Imported);
        let out = accept_resolved(base, proposed, resolved, &spans, &meta());
        assert_eq!(out.last().unwrap().source, AttributionSource::User);
        assert_eq!(out.first().unwrap().source, AttributionSource::Imported);
    }

    #[test]
    fn mcp_meta_is_unchecked_and_keeps_origin() {
        use aa_ipc::{PatchKind, PatchOrigin, PatchOriginKind, PatchRecord, PatchStatus};

        let rec = PatchRecord {
            schema_version: 1,
            id: "pat_mcp".into(),
            created_at: "2026-09-02T12:34:56Z".into(),
            job: JobName::Mcp,
            status: PatchStatus::Pending,
            kind: PatchKind::Manuscript,
            files: vec![],
            session_id: None,
            group_id: None,
            summary: None,
            findings: vec![],
            author: None,
            origin: Some(PatchOrigin {
                kind: PatchOriginKind::Mcp,
                connection_id: "conn_1".into(),
                connection_label: "Cursor".into(),
                client_name: Some("cursor".into()),
                client_version: None,
            }),
            structure: None,
        };
        let meta = llm_meta_for(&rec);
        assert_eq!(meta.job, JobName::Mcp);
        assert!(!meta.checked_against_compendium);
        assert_eq!(meta.origin.unwrap().connection_label, "Cursor");

        let check = PatchRecord {
            job: JobName::Check,
            origin: None,
            ..rec
        };
        assert!(llm_meta_for(&check).checked_against_compendium);
        assert!(llm_meta_for(&check).origin.is_none());
    }
}
