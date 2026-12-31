//! Reading plan notes and the local step tests (`docs/snowflake-design.md`
//! § Plan note format, § Plan view, SD6). Deterministic, no model call.
//! Every result is a warning or a note, never a gate (SD10). The UI, the
//! in-app coach, and the MCP server all read these.

use std::collections::{BTreeMap, HashSet};

use aa_ipc::{PlanCheck, PlanCheckLevel, PlanSceneRow};

/// Prose lines only: no headings, comments, synopsis, or `@` metadata.
pub fn prose_of(text: &str) -> String {
    text.lines()
        .filter(|l| {
            let t = l.trim_start();
            !(t.starts_with('#') || t.starts_with('%') || t.starts_with('@'))
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

pub fn word_count(prose: &str) -> usize {
    let mut n = 0;
    let mut in_word = false;
    for c in prose.chars() {
        let w = is_word_char(c) || (in_word && matches!(c, '\'' | '’' | '-'));
        if w && !in_word {
            n += 1;
        }
        in_word = w;
    }
    n
}

/// Sentences: runs ending in `.`, `!`, or `?` (plus closing quotes), or at the end.
pub fn sentences(prose: &str) -> Vec<String> {
    let flat = prose.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = flat.chars().peekable();
    while let Some(c) = chars.next() {
        cur.push(c);
        if matches!(c, '.' | '!' | '?') {
            while let Some(&n) = chars.peek() {
                if matches!(n, '.' | '!' | '?' | '"' | '\'' | '”' | '’' | ')' | ']') {
                    cur.push(n);
                    chars.next();
                } else {
                    break;
                }
            }
            if word_count(&cur) > 0 {
                out.push(cur.trim().to_string());
            }
            cur.clear();
        }
    }
    if word_count(&cur) > 0 {
        out.push(cur.trim().to_string());
    }
    out
}

/// Blocks of prose separated by a blank line.
pub fn paragraphs(prose: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for line in prose.lines() {
        if line.trim().is_empty() {
            if word_count(&cur) > 0 {
                out.push(cur.trim().to_string());
            }
            cur.clear();
        } else {
            cur.push_str(line);
            cur.push('\n');
        }
    }
    if word_count(&cur) > 0 {
        out.push(cur.trim().to_string());
    }
    out
}

/// Rows of a scene-list note.
pub fn scene_rows(text: &str) -> Vec<PlanSceneRow> {
    let mut rows: Vec<PlanSceneRow> = Vec::new();
    let mut chapter: Option<String> = None;
    let mut in_row = false;
    for raw in text.lines() {
        let line = raw.trim();
        let hashes = line.chars().take_while(|c| *c == '#').count();
        if (1..=4).contains(&hashes) && line.chars().nth(hashes) == Some(' ') {
            let name = line.get(hashes + 1..).unwrap_or("").trim().to_string();
            match hashes {
                2 => {
                    chapter = Some(name);
                    in_row = false;
                }
                3 => {
                    rows.push(PlanSceneRow {
                        row_id: None,
                        chapter: chapter.clone(),
                        title: name,
                        pov: None,
                        synopsis: None,
                        plan: BTreeMap::new(),
                        notes: Vec::new(),
                    });
                    in_row = true;
                }
                1 => in_row = false,
                _ => {}
            }
            continue;
        }
        if !in_row {
            continue;
        }
        let Some(row) = rows.last_mut() else {
            continue;
        };
        if line
            .get(..5)
            .is_some_and(|p| p.eq_ignore_ascii_case("@pov:"))
        {
            let value = line.get(5..).unwrap_or("");
            let first = value
                .split('|')
                .next()
                .unwrap_or("")
                .split(',')
                .next()
                .unwrap_or("");
            row.pov = Some(first.trim().to_string()).filter(|s| !s.is_empty());
            continue;
        }
        if let Some(body) = line.strip_prefix('%') {
            let body = body.trim_start();
            if body.to_lowercase().starts_with("synopsis:") {
                let v = body.get("synopsis:".len()..).unwrap_or("").trim();
                row.synopsis = Some(v.to_string()).filter(|s| !s.is_empty());
                continue;
            }
            if body.len() > 5
                && body
                    .get(..5)
                    .is_some_and(|p| p.eq_ignore_ascii_case("plan."))
            {
                if let Some((key, value)) = body.get(5..).unwrap_or("").split_once(':') {
                    let key = key.trim().to_lowercase();
                    let value = value.trim().to_string();
                    if key == "row" {
                        row.row_id = Some(value).filter(|s| !s.is_empty());
                    } else if !key.is_empty() {
                        row.plan.insert(key, value);
                    }
                    continue;
                }
            }
        }
        if !line.is_empty() {
            row.notes.push(line.to_string());
        }
    }
    rows
}

/// The lines of a scene-list note before its first `##` or `###` heading
/// (the note's own heading and helper lines).
pub fn scene_list_preamble(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("## ") || t.starts_with("### ") {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    let trimmed = out.trim_end().to_string();
    if trimmed.is_empty() {
        "# Scene list".to_string()
    } else {
        trimmed
    }
}

fn heading_level(line: &str) -> Option<(usize, String)> {
    let line = line.trim();
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if (1..=4).contains(&hashes) && line.chars().nth(hashes) == Some(' ') {
        Some((
            hashes,
            line.get(hashes + 1..).unwrap_or("").trim().to_string(),
        ))
    } else {
        None
    }
}

/// Chapter headings and the lines under them that are not a scene row.
fn chapter_keeps(text: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut in_chapter = false;
    for raw in text.lines() {
        match heading_level(raw) {
            Some((2, name)) => {
                out.push((name, Vec::new()));
                in_chapter = true;
            }
            Some((3, _)) | Some((1, _)) => in_chapter = false,
            Some(_) => {}
            None if in_chapter => {
                if let Some((_, notes)) = out.last_mut() {
                    notes.push(raw.to_string());
                }
            }
            None => {}
        }
    }
    for (_, notes) in &mut out {
        while notes.first().is_some_and(|l| l.trim().is_empty()) {
            notes.remove(0);
        }
        while notes.last().is_some_and(|l| l.trim().is_empty()) {
            notes.pop();
        }
    }
    out
}

fn write_row(out: &mut String, row: &PlanSceneRow) {
    out.push_str(&format!("### {}\n", row.title.trim()));
    if let Some(pov) = row.pov.as_deref().filter(|p| !p.trim().is_empty()) {
        out.push_str(&format!("@pov: {}\n", pov.trim()));
    }
    if let Some(syn) = row.synopsis.as_deref().filter(|p| !p.trim().is_empty()) {
        out.push_str(&format!("%Synopsis: {}\n", syn.trim()));
    }
    for (k, v) in &row.plan {
        out.push_str(&format!("%Plan.{k}: {}\n", v.trim()));
    }
    if let Some(id) = &row.row_id {
        out.push_str(&format!("%Plan.row: {id}\n"));
    }
    for note in &row.notes {
        out.push_str(note);
        out.push('\n');
    }
    out.push('\n');
}

/// Write rows back as a scene-list note: the preamble, rows without a
/// chapter, then each chapter in first-seen order with its rows.
pub fn render_scene_rows(preamble: &str, rows: &[PlanSceneRow]) -> String {
    render_scene_list("", preamble, rows)
}

/// Rewrite a scene list from rows, keeping chapter notes and empty chapters
/// from `original`.
pub fn render_scene_list(original: &str, preamble: &str, rows: &[PlanSceneRow]) -> String {
    let keeps = chapter_keeps(original);
    let mut out = String::new();
    out.push_str(preamble.trim_end());
    out.push_str("\n\n");
    let mut chapters: Vec<Option<String>> = Vec::new();
    for (name, _) in &keeps {
        let chapter = Some(name.clone());
        if !chapters.contains(&chapter) {
            chapters.push(chapter);
        }
    }
    for row in rows {
        if !chapters.contains(&row.chapter) {
            chapters.push(row.chapter.clone());
        }
    }
    chapters.sort_by_key(|c| c.is_some());
    for chapter in chapters {
        if let Some(name) = &chapter {
            out.push_str(&format!("## {name}\n\n"));
            if let Some((_, notes)) = keeps.iter().find(|(n, _)| n == name) {
                for note in notes {
                    out.push_str(note);
                    out.push('\n');
                }
                if !notes.is_empty() {
                    out.push('\n');
                }
            }
        }
        for row in rows.iter().filter(|r| r.chapter == chapter) {
            write_row(&mut out, row);
        }
    }
    out.trim_end().to_string() + "\n"
}

/// Add a missing `%Plan.row:` to each scene, leaving every other line as typed.
pub fn stamp_row_ids(original: &str, rows: &[PlanSceneRow]) -> String {
    let mut lines: Vec<String> = original.lines().map(str::to_string).collect();
    let mut row_at = 0usize;
    let mut i = 0usize;
    while let Some(line) = lines.get(i) {
        if heading_level(line).is_some_and(|(level, _)| level == 3) {
            let start = i;
            i += 1;
            while lines
                .get(i)
                .is_some_and(|next| heading_level(next).is_none())
            {
                i += 1;
            }
            let has_id = lines.get(start..i).is_some_and(|block| {
                block.iter().any(|line| {
                    line.trim()
                        .get(..10)
                        .is_some_and(|p| p.eq_ignore_ascii_case("%plan.row:"))
                })
            });
            if !has_id {
                if let Some(id) = rows.get(row_at).and_then(|r| r.row_id.as_deref()) {
                    let mut insert = i;
                    while insert > start + 1
                        && lines
                            .get(insert - 1)
                            .is_some_and(|prev| prev.trim().is_empty())
                    {
                        insert -= 1;
                    }
                    lines.insert(insert, format!("%Plan.row: {id}"));
                    i += 1;
                }
            }
            row_at += 1;
            continue;
        }
        i += 1;
    }
    let mut out = lines.join("\n");
    if original.ends_with('\n') || !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// What the tests read besides the note itself.
pub struct CheckContext<'a> {
    pub targets: &'a BTreeMap<String, u64>,
    /// Compendium character names, aliases, and tags.
    pub names: &'a [String],
    /// Other step notes' text, by step id.
    pub step_texts: &'a BTreeMap<String, String>,
    /// Upstream steps that changed since this one was marked done.
    pub review_of: &'a [String],
    pub labels: &'a BTreeMap<String, String>,
    pub ignored: &'a [String],
}

fn range(t: &BTreeMap<String, u64>, key: &str) -> Option<(u64, u64)> {
    Some((
        *t.get(&format!("{key}.min"))?,
        *t.get(&format!("{key}.max"))?,
    ))
}

fn band((lo, hi): (u64, u64)) -> String {
    if lo == hi {
        lo.to_string()
    } else {
        format!("{lo}–{hi}")
    }
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("{n} {word}")
    } else {
        format!("{n} {word}s")
    }
}

/// Names that appear as whole words in `prose`, case-insensitive.
pub fn names_in(prose: &str, names: &[String]) -> Vec<String> {
    let hay: Vec<char> = prose.to_lowercase().chars().collect();
    let mut found: Vec<String> = Vec::new();
    for name in names {
        let n = name.trim();
        if n.chars().count() < 2 || found.iter().any(|f| f == n) {
            continue;
        }
        let needle: Vec<char> = n.to_lowercase().chars().collect();
        let hit = (0..hay.len().saturating_sub(needle.len() - 1)).any(|i| {
            hay.get(i..i + needle.len()) == Some(needle.as_slice())
                && (i == 0 || hay.get(i - 1).is_none_or(|c| !is_word_char(*c)))
                && hay.get(i + needle.len()).is_none_or(|c| !is_word_char(*c))
        });
        if hit {
            found.push(n.to_string());
        }
    }
    found
}

pub(crate) fn check(id: &str, level: PlanCheckLevel, text: String) -> PlanCheck {
    PlanCheck {
        id: id.to_string(),
        level,
        text,
        ignored: false,
    }
}

fn ok_or_warn(id: &str, good: bool, ok: String, warn: String) -> PlanCheck {
    if good {
        check(id, PlanCheckLevel::Ok, ok)
    } else {
        check(id, PlanCheckLevel::Warn, warn)
    }
}

/// The checks the writer picked for a step from the closed list (WM7).
/// `rows` is the work's scene list. An unknown kind is reported and
/// skipped; nothing is evaluated as code. Warnings only.
pub fn picked_checks(
    tests: &[aa_ipc::PlanTest],
    text: &str,
    rows: &[PlanSceneRow],
    names: &[String],
    ignored: &[String],
) -> Vec<PlanCheck> {
    let prose = prose_of(text);
    let mut out = Vec::new();
    let range = |id: &str, what: &str, n: u64, t: &aa_ipc::PlanTest| -> PlanCheck {
        let low = t.min.is_some_and(|m| n < m);
        let high = t.max.is_some_and(|m| n > m);
        let want = match (t.min, t.max) {
            (Some(a), Some(b)) => format!("{a}–{b}"),
            (Some(a), None) => format!("at least {a}"),
            (None, Some(b)) => format!("at most {b}"),
            (None, None) => "any number of".into(),
        };
        ok_or_warn(
            id,
            !low && !high,
            format!("{n} {what}"),
            format!("{n} {what}. You asked for {want}."),
        )
    };
    for t in tests {
        match t.kind.as_str() {
            "words" => out.push(range("pick.words", "words", word_count(&prose) as u64, t)),
            "sentences" => out.push(range(
                "pick.sentences",
                "sentences",
                sentences(&prose).len() as u64,
                t,
            )),
            "nonEmpty" => out.push(ok_or_warn(
                "pick.nonEmpty",
                word_count(&prose) > 0,
                "Written".into(),
                "You asked for this step to have something written.".into(),
            )),
            "column" => {
                let key = t.key.clone().unwrap_or_default();
                let missing = rows
                    .iter()
                    .filter(|r| r.plan.get(&key).is_none_or(|v| v.trim().is_empty()))
                    .count();
                out.push(ok_or_warn(
                    &format!("pick.column.{key}"),
                    missing == 0,
                    format!("Every row has {key}"),
                    format!("{missing} scene-list rows have no {key}."),
                ));
            }
            "names" => {
                let known: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
                let odd: Vec<String> = rows
                    .iter()
                    .filter_map(|r| r.pov.clone())
                    .filter(|p| !p.trim().is_empty() && !known.contains(&p.to_lowercase()))
                    .collect();
                out.push(ok_or_warn(
                    "pick.names",
                    odd.is_empty(),
                    "Every POV is a Compendium character".into(),
                    format!("Not in the Compendium: {}.", odd.join(", ")),
                ));
            }
            "swain" => {
                // Swain's scene (goal, conflict, disaster) and sequel
                // (reaction, dilemma, decision), as `%Plan` columns. A row
                // needs one of the two; off unless the writer turned it on.
                let has = |r: &PlanSceneRow, keys: [&str; 3]| {
                    keys.iter()
                        .all(|k| r.plan.get(*k).is_some_and(|v| !v.trim().is_empty()))
                };
                let neither = rows
                    .iter()
                    .filter(|r| {
                        !has(r, ["goal", "conflict", "disaster"])
                            && !has(r, ["reaction", "dilemma", "decision"])
                    })
                    .count();
                out.push(ok_or_warn(
                    "pick.swain",
                    neither == 0,
                    "Every row is a scene or a sequel".into(),
                    format!(
                        "{neither} rows have neither goal, conflict, and disaster nor reaction, dilemma, and decision."
                    ),
                ));
            }
            other => out.push(check(
                "pick.unknown",
                PlanCheckLevel::Info,
                format!("This build does not know the check \"{other}\"; it was skipped."),
            )),
        }
    }
    mark_ignored(out, ignored)
}

/// Checks for a step with no shipped pack under it: Review and an empty
/// note. The writer's own tests from the closed list come later (WM7).
pub fn generic_checks(_step: &str, text: &str, ctx: &CheckContext) -> Vec<PlanCheck> {
    let mut out = Vec::new();
    for up in ctx.review_of {
        let label = ctx.labels.get(up).cloned().unwrap_or_else(|| up.clone());
        out.push(check(
            "upstream.changed",
            PlanCheckLevel::Warn,
            format!("{label} changed since you marked this done."),
        ));
    }
    if word_count(&prose_of(text)) == 0 {
        out.push(check(
            "empty",
            PlanCheckLevel::Info,
            "Nothing written yet.".into(),
        ));
    }
    mark_ignored(out, ctx.ignored)
}

/// Local tests for one step's note. Ignored checks come back marked.
pub fn step_checks(step: &str, text: &str, ctx: &CheckContext) -> Vec<PlanCheck> {
    let mut out = Vec::new();
    for up in ctx.review_of {
        let label = ctx.labels.get(up).cloned().unwrap_or_else(|| up.clone());
        out.push(check(
            "upstream.changed",
            PlanCheckLevel::Warn,
            format!("{label} changed since you marked this done."),
        ));
    }
    let prose = prose_of(text);
    let label = |id: &str| {
        ctx.labels
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_string())
    };
    if step != "scenes" && word_count(&prose) == 0 {
        out.push(check(
            "empty",
            PlanCheckLevel::Info,
            "Nothing written yet.".into(),
        ));
        return mark_ignored(out, ctx.ignored);
    }
    let t = ctx.targets;
    match step {
        "sentence" => {
            let words = word_count(&prose);
            let max = t.get("sentence.words.max").copied().unwrap_or(15);
            out.push(ok_or_warn(
                "sentence.length",
                words as u64 <= max,
                format!("{words} words"),
                format!("{words} words. The method suggests {max} or fewer."),
            ));
            let count = sentences(&prose).len();
            out.push(ok_or_warn(
                "sentence.one",
                count <= 1,
                "One sentence".into(),
                format!("{count} sentences. The method suggests one."),
            ));
            let names = names_in(&prose, ctx.names);
            out.push(ok_or_warn(
                "sentence.no-names",
                names.is_empty(),
                "No character names".into(),
                format!(
                    "Names {}. The method suggests describing, not naming.",
                    names.join(", ")
                ),
            ));
        }
        "paragraph" => {
            let count = sentences(&prose).len() as u64;
            if let Some(r) = range(t, "paragraph.sentences") {
                out.push(ok_or_warn(
                    "paragraph.sentences",
                    count >= r.0 && count <= r.1,
                    format!("{count} sentences"),
                    format!(
                        "{count} sentences. About {} covers a setup, the disasters, and an ending.",
                        band(r)
                    ),
                ));
            }
            if let Some(d) = range(t, "paragraph.disasters") {
                out.push(check(
                    "paragraph.disasters",
                    PlanCheckLevel::Info,
                    format!(
                        "Sized for {} disaster{} and an ending.",
                        band(d),
                        if d.1 == 1 { "" } else { "s" }
                    ),
                ));
            }
            let first = word_count(&prose_of(
                ctx.step_texts
                    .get("sentence")
                    .map(String::as_str)
                    .unwrap_or(""),
            ));
            if first > 0 && word_count(&prose) <= first {
                out.push(check(
                    "paragraph.longer",
                    PlanCheckLevel::Warn,
                    "Not longer than the one-sentence step yet.".into(),
                ));
            }
        }
        "page" | "four-pages" => {
            let parent = if step == "page" { "paragraph" } else { "page" };
            let parent_text =
                prose_of(ctx.step_texts.get(parent).map(String::as_str).unwrap_or(""));
            let want = if step == "page" {
                sentences(&parent_text).len()
            } else {
                paragraphs(&parent_text).len()
            };
            let have = paragraphs(&prose).len();
            if want > 0 {
                out.push(ok_or_warn(
                    &format!("{step}.parts"),
                    have >= want,
                    format!("{have} paragraphs for {want} in {}", label(parent)),
                    format!("{have} paragraphs. {} has {want} to grow.", label(parent)),
                ));
            }
            if let Some(r) = range(t, &format!("{step}.words")) {
                let words = word_count(&prose) as u64;
                out.push(ok_or_warn(
                    &format!("{step}.length"),
                    words >= r.0 && words <= r.1,
                    format!("{words} words"),
                    format!("{words} words. Sized for about {}.", band(r)),
                ));
            }
        }
        "scenes" => {
            let rows = scene_rows(text);
            if rows.is_empty() {
                out.push(check(
                    "empty",
                    PlanCheckLevel::Info,
                    "No scenes yet. Add a ### heading per scene.".into(),
                ));
                return mark_ignored(out, ctx.ignored);
            }
            if let Some(r) = range(t, "scenes.rows") {
                let n = rows.len() as u64;
                out.push(ok_or_warn(
                    "scenes.rows",
                    n >= r.0 && n <= r.1,
                    plural(rows.len(), "scene"),
                    format!(
                        "{}. Sized for about {}.",
                        plural(rows.len(), "scene"),
                        band(r)
                    ),
                ));
            }
            let no_pov = rows.iter().filter(|r| r.pov.is_none()).count();
            out.push(ok_or_warn(
                "scenes.pov",
                no_pov == 0,
                "Every scene has a POV".into(),
                format!("{} without @pov:", plural(no_pov, "scene")),
            ));
            let no_what = rows.iter().filter(|r| r.synopsis.is_none()).count();
            if no_what > 0 {
                out.push(check(
                    "scenes.what",
                    PlanCheckLevel::Warn,
                    format!(
                        "{} without %Synopsis: (what happens)",
                        plural(no_what, "scene")
                    ),
                ));
            }
            if !ctx.names.is_empty() {
                let known: HashSet<String> = ctx.names.iter().map(|n| n.to_lowercase()).collect();
                let mut unknown: Vec<String> = Vec::new();
                for pov in rows.iter().filter_map(|r| r.pov.clone()) {
                    if !known.contains(&pov.to_lowercase()) && !unknown.contains(&pov) {
                        unknown.push(pov);
                    }
                }
                if !unknown.is_empty() {
                    out.push(check(
                        "scenes.pov-known",
                        PlanCheckLevel::Warn,
                        format!("Not in the Compendium: {}", unknown.join(", ")),
                    ));
                }
            }
            let no_conflict = rows
                .iter()
                .filter(|r| r.plan.get("conflict").is_some_and(|c| c.is_empty()))
                .count();
            if no_conflict > 0 {
                out.push(check(
                    "scenes.conflict",
                    PlanCheckLevel::Warn,
                    format!("{} with an empty conflict", plural(no_conflict, "scene")),
                ));
            }
        }
        _ => {}
    }
    mark_ignored(out, ctx.ignored)
}

pub(crate) fn mark_ignored(mut checks: Vec<PlanCheck>, ignored: &[String]) -> Vec<PlanCheck> {
    for c in &mut checks {
        c.ignored = ignored.iter().any(|i| i == &c.id);
    }
    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets() -> BTreeMap<String, u64> {
        [
            ("sentence.words.max", 15),
            ("paragraph.sentences.min", 4),
            ("paragraph.sentences.max", 6),
            ("paragraph.disasters.min", 3),
            ("paragraph.disasters.max", 3),
            ("page.words.min", 300),
            ("page.words.max", 900),
            ("scenes.rows.min", 3),
            ("scenes.rows.max", 8),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    }

    fn run(
        step: &str,
        text: &str,
        names: &[&str],
        texts: &[(&str, &str)],
        review: &[&str],
        ignored: &[&str],
    ) -> Vec<PlanCheck> {
        let t = targets();
        let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        let texts: BTreeMap<String, String> = texts
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let review: Vec<String> = review.iter().map(|s| s.to_string()).collect();
        let ignored: Vec<String> = ignored.iter().map(|s| s.to_string()).collect();
        let labels: BTreeMap<String, String> = [
            ("sentence", "One sentence"),
            ("paragraph", "One paragraph"),
            ("four-pages", "Four-page synopsis"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        step_checks(
            step,
            text,
            &CheckContext {
                targets: &t,
                names: &names,
                step_texts: &texts,
                review_of: &review,
                labels: &labels,
                ignored: &ignored,
            },
        )
    }

    fn warns(c: &[PlanCheck]) -> Vec<&str> {
        c.iter()
            .filter(|c| c.level == PlanCheckLevel::Warn)
            .map(|c| c.id.as_str())
            .collect()
    }

    #[test]
    fn parses_prose_sentences_and_paragraphs() {
        assert_eq!(prose_of("# H\n\n%Synopsis: x\n@pov: M\nA b c.\n"), "A b c.");
        assert_eq!(word_count("Teb's boat — it's gone."), 4);
        assert_eq!(sentences("One. Two! Three? “Four.” five").len(), 5);
        assert_eq!(paragraphs("a b\n\nc d\n\n\n e").len(), 3);
    }

    #[test]
    fn parses_scene_rows_with_columns_ids_and_notes() {
        let rows = scene_rows(
            "# Scene list\n\n## Chapter 1\n\n### The seizure\n@pov: Mara | Mara Sen\n%Synopsis: The guild impounds the boat.\n%Plan.conflict: Guild vs Mara\n%Plan.Location: Harbor\n%Plan.row: r1\nA stray note\n\n### Report\n%Synopsis: Voss reads.\n",
        );
        assert_eq!(rows.len(), 2);
        let first = &rows[0];
        assert_eq!(first.chapter.as_deref(), Some("Chapter 1"));
        assert_eq!(first.pov.as_deref(), Some("Mara"));
        assert_eq!(first.row_id.as_deref(), Some("r1"));
        assert_eq!(
            first.plan.get("location").map(String::as_str),
            Some("Harbor")
        );
        assert_eq!(first.notes, vec!["A stray note".to_string()]);
        assert!(rows[1].pov.is_none());
    }

    #[test]
    fn scene_rows_round_trip_through_render() {
        let text = "# Scene list\n\n%Synopsis: helper\n\n## Chapter 1\n\n### The seizure\n@pov: Mara\n%Synopsis: The guild impounds the boat.\n%Plan.conflict: Guild vs Mara\n%Plan.row: r1\nA stray note\n\n### Report\n%Synopsis: Voss reads.\n%Plan.row: r2\n";
        let rows = scene_rows(text);
        let pre = scene_list_preamble(text);
        assert_eq!(pre, "# Scene list\n\n%Synopsis: helper");
        let out = render_scene_rows(&pre, &rows);
        assert_eq!(scene_rows(&out), rows);
        assert!(out.contains("A stray note"));
    }

    #[test]
    fn step_one_suggestions_and_whole_word_names() {
        assert!(warns(&run(
            "sentence",
            "A rogue physicist travels back in time to kill the apostle Paul.",
            &[],
            &[],
            &[],
            &[]
        ))
        .is_empty());
        let c = run(
            "sentence",
            "Mara Sen, a harbor navigator who can hear drowned ships, has to guide one last run through the Graves. Then more.",
            &["Mara Sen", "Grave"],
            &[],
            &[],
            &[],
        );
        assert_eq!(
            warns(&c),
            vec!["sentence.length", "sentence.one", "sentence.no-names"]
        );
        assert!(c[2].text.contains("Mara Sen") && !c[2].text.contains("Grave,"));
    }

    #[test]
    fn empty_notes_upstream_and_ignored_checks() {
        assert_eq!(
            run(
                "page",
                "# One-page synopsis\n\n%Synopsis: helper\n",
                &[],
                &[],
                &[],
                &[]
            )[0]
            .id,
            "empty"
        );
        let c = run(
            "page",
            "Only one paragraph here.",
            &[],
            &[("paragraph", "A. B. C. D. E.")],
            &[],
            &["page.length"],
        );
        assert_eq!(warns(&c), vec!["page.parts", "page.length"]);
        assert!(c.iter().find(|x| x.id == "page.length").unwrap().ignored);
        let s = run(
            "scenes",
            "### A\n@pov: Mara\n%Synopsis: x\n### B\n%Synopsis: y\n",
            &["Mara"],
            &[],
            &["four-pages"],
            &[],
        );
        assert_eq!(
            warns(&s),
            vec!["upstream.changed", "scenes.rows", "scenes.pov"]
        );
        assert_eq!(
            s[0].text,
            "Four-page synopsis changed since you marked this done."
        );
    }
}
