//! Export of a Snowflake plan (`docs/snowflake-design.md` § Export and
//! sync): the plan notes in step order, and a Proposal (the one-sentence
//! summary, the one-page synopsis, and the character synopses).

use aa_ipc::{NodeRole, WorkMeta};

use crate::error::Result;
use crate::open::OpenUniverse;
use crate::work::{self, find_book};

fn note_text(open: &OpenUniverse, base: &str, work: &WorkMeta, step: &str) -> Option<String> {
    let handle = work
        .nodes
        .iter()
        .find(|(_, n)| n.role == Some(NodeRole::Plan) && n.plan_step.as_deref() == Some(step))
        .map(|(h, _)| h.clone())?;
    crate::nwd::read_nwd(open, &format!("{base}/content/{handle}.nwd"))
        .ok()
        .map(|d| d.text)
}

/// A plan note's body without its heading and helper line.
fn body_of(text: &str) -> String {
    let prose: Vec<&str> = text
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            !(t.starts_with("# ")
                || t.to_lowercase().starts_with("%synopsis:")
                || t.starts_with("%%~"))
        })
        .collect();
    prose.join("\n").trim().to_string()
}

fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// The scene list as a Markdown table, with `%Plan` columns as columns.
fn scene_table(text: &str) -> String {
    let rows = crate::plan_text::scene_rows(text);
    if rows.is_empty() {
        return "No scenes yet.".into();
    }
    let mut cols: Vec<String> = Vec::new();
    for r in &rows {
        for k in r.plan.keys() {
            if !cols.contains(k) && k != "source" && k != "carry" {
                cols.push(k.clone());
            }
        }
    }
    let mut out = String::from("| # | Chapter | Scene | POV | What happens |");
    for c in &cols {
        out.push_str(&format!(" {} |", cell(c)));
    }
    out.push_str("\n|---|---|---|---|---|");
    for _ in &cols {
        out.push_str("---|");
    }
    for (i, r) in rows.iter().enumerate() {
        out.push_str(&format!(
            "\n| {} | {} | {} | {} | {} |",
            i + 1,
            cell(r.chapter.as_deref().unwrap_or("")),
            cell(&r.title),
            cell(r.pov.as_deref().unwrap_or("")),
            cell(r.synopsis.as_deref().unwrap_or(""))
        ));
        for c in &cols {
            out.push_str(&format!(
                " {} |",
                cell(r.plan.get(c).map(String::as_str).unwrap_or(""))
            ));
        }
    }
    out
}

/// Chunks for `plan:{bookId}`: every plan note that is not off, in the
/// plan's order, each under its step's name.
pub fn plan_chunks(open: &OpenUniverse, book_id: &str) -> Result<Vec<String>> {
    let book = find_book(&open.universe, book_id)?.clone();
    let work = work::load(open, &book.id)?;
    let status = crate::plan::status(open, &book.id)?;
    let base = book.path.trim_end_matches('/').to_string();
    let mut out = vec![format!("# {} — plan", book.title)];
    for step in status
        .steps
        .iter()
        .filter(|s| s.state != aa_ipc::PlanStepState::Off)
    {
        let Some(text) = note_text(open, &base, &work, &step.id) else {
            continue;
        };
        let body = if step.id == "scenes" {
            scene_table(&text)
        } else {
            body_of(&text)
        };
        if body.is_empty() {
            continue;
        }
        out.push(format!("## {}\n\n{body}", step.label));
    }
    Ok(out)
}

/// Chunks for `proposal:{bookId}`: the one-sentence summary, the one-page
/// synopsis, and each cast member's character synopsis for this work.
pub fn proposal_chunks(open: &OpenUniverse, book_id: &str) -> Result<Vec<String>> {
    let book = find_book(&open.universe, book_id)?.clone();
    let work = work::load(open, &book.id)?;
    let status = crate::plan::status(open, &book.id)?;
    let base = book.path.trim_end_matches('/').to_string();
    let mut out = vec![format!("# {}", book.title)];
    if let Some(t) = note_text(open, &base, &work, "sentence")
        .map(|t| body_of(&t))
        .filter(|t| !t.is_empty())
    {
        out.push(t);
    }
    if let Some(t) = note_text(open, &base, &work, "page")
        .map(|t| body_of(&t))
        .filter(|t| !t.is_empty())
    {
        out.push(format!("## Synopsis\n\n{t}"));
    }
    let heading = format!("## Snowflake · {}", book.title);
    let mut people = Vec::new();
    for member in status.cast.iter().filter(|c| !c.missing) {
        let Ok(read) = crate::compendium::read(open, &member.id) else {
            continue;
        };
        // The work's section, then its "### Character synopsis" part.
        let mut in_section = false;
        let mut in_synopsis = false;
        let mut text = Vec::new();
        for line in read.nwd.lines() {
            let t = line.trim();
            if t.starts_with("## ") {
                in_section = t == heading;
                in_synopsis = false;
                continue;
            }
            if in_section && t.starts_with("### ") {
                in_synopsis = t.eq_ignore_ascii_case("### Character synopsis");
                continue;
            }
            if in_section && in_synopsis {
                text.push(line);
            }
        }
        let body = text.join("\n").trim().to_string();
        if !body.is_empty() {
            people.push(format!("### {}\n\n{body}", member.name));
        }
    }
    if !people.is_empty() {
        out.push(format!("## Characters\n\n{}", people.join("\n\n")));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use crate::open::{close, create};

    #[test]
    fn plan_and_proposal_export_in_step_order() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-plan-export-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut open = create(&dir, "Export").unwrap();
        let book = crate::book::create_book(&mut open, "Tide", "tide").unwrap();
        let mara = crate::compendium::create(&mut open, "character", "Mara").unwrap();
        let (status, _) = crate::plan::start(
            &mut open,
            &aa_ipc::PlanStart {
                book_id: book.id.clone(),
                compendium_ids: vec![mara.entry.id.clone()],
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        let rel = |id: &str| {
            status
                .steps
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .note_rel
                .clone()
                .unwrap()
        };
        for (step, body) in [
            ("sentence", "# One sentence\n\n%Synopsis: helper\n\nA navigator hears drowned ships.\n"),
            ("page", "# One-page synopsis\n\nShe takes the run. It goes wrong.\n"),
            ("scenes", "# Scene list\n\n## Harbor\n\n### The seizure\n@pov: Mara\n%Synopsis: The guild takes the boat.\n%Plan.pages: 8\n"),
        ] {
            let r = rel(step);
            let hash = crate::nwd::read_nwd(&open, &r).unwrap().hash;
            crate::nwd::write_nwd(&mut open, &r, body, &hash, false).unwrap();
        }
        let sheet = crate::compendium::read(&open, &mara.entry.id).unwrap();
        let nwd = format!("{}\n## Snowflake · Tide\n\n### Storyline\n\nShort.\n\n### Character synopsis\n\nMara thinks she can win.\n", sheet.nwd);
        crate::compendium::write_text(&mut open, &sheet.entry.id, &nwd, &sheet.hash).unwrap();

        let out = dir.join("out");
        let plan = crate::interchange::export_text(
            &open,
            crate::interchange::InterchangeFormat::Md,
            out.join("plan.md"),
            &[format!("plan:{}", book.id)],
        )
        .unwrap();
        let text = std::fs::read_to_string(plan).unwrap();
        let s = text.find("## One sentence").unwrap();
        let p = text.find("## One-page synopsis").unwrap();
        let t = text
            .find("| 1 | Harbor | The seizure | Mara | The guild takes the boat. | 8 |")
            .unwrap();
        assert!(s < p && p < t, "{text}");
        assert!(!text.contains("%Synopsis"), "{text}");

        let prop = crate::interchange::export_text(
            &open,
            crate::interchange::InterchangeFormat::Md,
            out.join("proposal.md"),
            &[format!("proposal:{}", book.id)],
        )
        .unwrap();
        let text = std::fs::read_to_string(prop).unwrap();
        assert!(text.contains("A navigator hears drowned ships."), "{text}");
        assert!(text.contains("## Synopsis"), "{text}");
        assert!(
            text.contains("### Mara\n\nMara thinks she can win."),
            "{text}"
        );
        close(&open).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
