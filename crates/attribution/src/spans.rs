use aa_ipc::{AttributionSource, AttributionSpan};

pub fn scalar_len(s: &str) -> u64 {
    s.chars().count() as u64
}

pub fn covering(len: u64, source: AttributionSource) -> Vec<AttributionSpan> {
    if len == 0 {
        Vec::new()
    } else {
        vec![AttributionSpan {
            start: 0,
            end: len,
            source,
            patch_id: None,
            job: None,
            session_id: None,
            checked_against_compendium: false,
            origin: None,
        }]
    }
}

pub fn coalesce(spans: Vec<AttributionSpan>) -> Vec<AttributionSpan> {
    let mut out: Vec<AttributionSpan> = Vec::new();
    for span in spans {
        if span.start >= span.end {
            continue;
        }
        if let Some(last) = out.last_mut() {
            if last.end == span.start && last.provenance_eq(&span) {
                last.end = span.end;
                continue;
            }
        }
        out.push(span);
    }
    out
}

/// Map a position from the text before a batch of changes onto the text after
/// the changes already applied. Positions in a batch are offsets in the text
/// before the batch, as CodeMirror reports them.
pub fn map_pos(pos: u64, applied: &[(u64, u64, u64)]) -> u64 {
    let mut delta: i64 = 0;
    for &(from, to, insert_len) in applied {
        let from = from.min(to);
        let delete_len = to.saturating_sub(from);
        if pos < from {
            break;
        }
        if pos == from {
            // An insert at this point stays before later text. A later insert
            // at the same original offset lands after it.
            if from == to {
                delta += insert_len as i64;
                continue;
            }
            continue;
        }
        if pos < to {
            return (from as i64 + delta).max(0) as u64;
        }
        delta += insert_len as i64 - delete_len as i64;
    }
    (pos as i64 + delta).max(0) as u64
}

/// Replace `[from, to)` with `insert_len` scalars of `template` provenance.
pub fn apply_change(
    spans: &[AttributionSpan],
    from: u64,
    to: u64,
    insert_len: u64,
    template: &AttributionSpan,
) -> Vec<AttributionSpan> {
    let from = from.min(to);
    let delete_len = to.saturating_sub(from);
    let delta = insert_len as i64 - delete_len as i64;
    let mut out = Vec::new();
    for span in spans {
        if span.end <= from {
            out.push(span.clone());
            continue;
        }
        if span.start >= to {
            let start = shift_tail(span.start, delta);
            let end = shift_tail(span.end, delta);
            if start < end {
                out.push(span.with_range(start, end));
            }
            continue;
        }
        if span.start < from {
            out.push(span.with_range(span.start, from));
        }
        if span.end > to {
            let start = shift_tail(to, delta);
            let end = shift_tail(span.end, delta);
            if start < end {
                out.push(span.with_range(start, end));
            }
        }
    }
    if insert_len > 0 {
        out.push(template.with_range(from, from + insert_len));
        out.sort_by_key(|s| s.start);
    }
    coalesce(out)
}

fn shift_tail(pos: u64, delta: i64) -> u64 {
    if delta >= 0 {
        pos + delta as u64
    } else {
        pos.saturating_sub((-delta) as u64)
    }
}

/// Copy `[src_start, src_start+len)` from `old` into dest starting at `dest_start`.
pub fn copy_range(
    old: &[AttributionSpan],
    src_start: u64,
    src_len: u64,
    dest_start: u64,
) -> Vec<AttributionSpan> {
    if src_len == 0 {
        return Vec::new();
    }
    let src_end = src_start + src_len;
    let mut out = Vec::new();
    for span in old {
        let a = span.start.max(src_start);
        let b = span.end.min(src_end);
        if a >= b {
            continue;
        }
        let start = dest_start + (a - src_start);
        let end = dest_start + (b - src_start);
        out.push(span.with_range(start, end));
    }
    out
}

pub fn counts(spans: &[AttributionSpan]) -> Vec<(AttributionSource, u64)> {
    let mut acc: Vec<(AttributionSource, u64)> = Vec::new();
    for span in spans {
        let n = span.end.saturating_sub(span.start);
        if let Some(row) = acc.iter_mut().find(|(s, _)| *s == span.source) {
            row.1 += n;
        } else {
            acc.push((span.source, n));
        }
    }
    acc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(start: u64, end: u64) -> AttributionSpan {
        AttributionSpan {
            start,
            end,
            source: AttributionSource::User,
            patch_id: None,
            job: None,
            session_id: None,
            checked_against_compendium: false,
            origin: None,
        }
    }

    fn paste(start: u64, end: u64) -> AttributionSpan {
        let mut s = user(start, end);
        s.source = AttributionSource::Paste;
        s
    }

    #[test]
    fn insert_in_middle_splits() {
        let spans = covering(10, AttributionSource::User);
        let t = paste(0, 0);
        let out = apply_change(&spans, 3, 3, 2, &t);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0], user(0, 3));
        assert_eq!(out[1].source, AttributionSource::Paste);
        assert_eq!((out[1].start, out[1].end), (3, 5));
        assert_eq!(out[2], user(5, 12));
    }

    #[test]
    fn delete_joins_neighbors() {
        let spans = vec![user(0, 3), paste(3, 5), user(5, 10)];
        let t = user(0, 0);
        let out = apply_change(&spans, 3, 5, 0, &t);
        assert_eq!(out, vec![user(0, 8)]);
    }

    #[test]
    fn empty_file() {
        assert!(covering(0, AttributionSource::Imported).is_empty());
        let out = apply_change(&[], 0, 0, 4, &user(0, 0));
        assert_eq!(out, vec![user(0, 4)]);
    }

    fn mcp_span(start: u64, end: u64, label: &str) -> AttributionSpan {
        let mut span = user(start, end);
        span.source = AttributionSource::ToolingLlm;
        span.job = Some(aa_ipc::JobName::Mcp);
        span.origin = Some(aa_ipc::PatchOrigin {
            kind: aa_ipc::PatchOriginKind::Mcp,
            connection_id: label.into(),
            connection_label: label.into(),
            client_name: None,
            client_version: None,
        });
        span
    }

    #[test]
    fn different_mcp_origins_do_not_coalesce() {
        let out = coalesce(vec![mcp_span(0, 3, "Cursor"), mcp_span(3, 6, "Claude")]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].origin.as_ref().unwrap().connection_label, "Cursor");
        assert_eq!(out[1].origin.as_ref().unwrap().connection_label, "Claude");
    }
}
