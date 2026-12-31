//! Per-installment export (#164): one file per episode, in release order,
//! named `NNN-<slug>.<ext>` where NNN is the release number. Generic,
//! paste-ready Markdown, HTML, plain text, or Word (FDD12), with no
//! attribution summary (FDD13). Comments and `@` metadata are dropped.
//! Never written into the replica.

use std::fs;
use std::path::{Path, PathBuf};

use aa_ipc::{
    InstallmentFormat, InstallmentSelect, InstallmentSpec, InstallmentWritten, NodeRole,
    ReleaseState,
};

use crate::error::{Error, Result};
use crate::id::slugify;
use crate::interchange::dest_inside_replica;
use crate::open::OpenUniverse;
use crate::prose::{self, Block};
use crate::work::{book_outline, find_book, release_order_units, OutlineNode};

/// Zero-padded release number: at least three digits, wider when needed.
pub fn release_prefix(number: u32, total: usize) -> String {
    let width = total.to_string().len().max(3);
    format!("{number:0width$}")
}

fn docs_under<'a>(nodes: &'a [OutlineNode], unit: &str) -> Vec<&'a OutlineNode> {
    let mut inside = std::collections::HashSet::new();
    inside.insert(unit.to_string());
    let mut out = Vec::new();
    for node in nodes {
        let mine = node.handle == unit || node.parent.as_ref().is_some_and(|p| inside.contains(p));
        if mine {
            inside.insert(node.handle.clone());
            if node.is_file && !node.note && node.active {
                out.push(node);
            }
        }
    }
    out
}

/// Write the selected installments. Returns the files and the highest
/// release number written.
pub fn export_installments(
    open: &OpenUniverse,
    spec: &InstallmentSpec,
    dest: &Path,
) -> Result<InstallmentWritten> {
    let book = find_book(&open.universe, &spec.book_id)?.clone();
    let work = crate::work::load(open, &book.id)?;
    let nodes = book_outline(open, &book.id)?;
    let order = release_order_units(&work, &nodes);
    let total = order.len();
    let picked: Vec<(u32, String)> = order
        .iter()
        .enumerate()
        .map(|(i, h)| (i as u32 + 1, h.clone()))
        .filter(|(n, h)| match &spec.select {
            InstallmentSelect::Range { from, to } => n >= from && n <= to,
            InstallmentSelect::Scheduled => work
                .release(h)
                .is_some_and(|r| r.state == ReleaseState::Scheduled),
            InstallmentSelect::Since { after } => n > after,
        })
        .collect();
    if picked.is_empty() {
        return Err(Error::EmptySelection);
    }
    if !dest.is_dir() {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{} is not a folder", dest.display()),
        )));
    }
    let root = fs::canonicalize(open.root())?;
    if dest_inside_replica(&root, dest)? {
        return Err(Error::PathEscape(dest.display().to_string()));
    }
    let ext = match spec.format {
        InstallmentFormat::Md => "md",
        InstallmentFormat::Html => "html",
        InstallmentFormat::Txt => "txt",
        InstallmentFormat::Docx => "docx",
    };
    let unit_label = work.levels.unit.label.clone();
    let mut files = Vec::new();
    let mut last = None;
    for (number, unit) in picked {
        let docs = docs_under(&nodes, &unit);
        let name = nodes
            .iter()
            .find(|n| n.handle == unit)
            .map(|n| n.name.clone())
            .unwrap_or_default();
        let mut recaps = Vec::new();
        let mut story = Vec::new();
        let mut notes = Vec::new();
        for doc in docs {
            let role = work.role(&doc.handle);
            let rel = format!("{}/content/{}.nwd", book.path, doc.handle);
            let text = crate::nwd::read_nwd(open, &rel)?.text;
            match role {
                Some(NodeRole::Recap) => recaps.push(text),
                Some(NodeRole::AuthorNote) => notes.push(text),
                Some(NodeRole::FrontMatter | NodeRole::BackMatter) => {}
                _ => story.push(text),
            }
        }
        let mut blocks: Vec<Block> = Vec::new();
        if spec.recap_first {
            for text in &recaps {
                blocks.extend(prose::blocks(text));
            }
        }
        for (i, text) in story.iter().enumerate() {
            let mut parsed = prose::blocks(text);
            if i == 0 {
                // The episode heading carries the number readers see.
                if let Some(Block::Heading { level, text, .. }) = parsed.first_mut() {
                    if *level <= 2 && spec.numbered_titles {
                        *text = format!("{unit_label} {number}: {text}");
                    }
                }
            }
            blocks.extend(parsed);
        }
        if spec.author_notes {
            for text in &notes {
                blocks.extend(prose::blocks(text));
            }
        }
        let slug = slugify(&name).unwrap_or_else(|_| "episode".into());
        let path: PathBuf = dest.join(format!("{}-{slug}.{ext}", release_prefix(number, total)));
        match spec.format {
            InstallmentFormat::Md => fs::write(&path, prose::blocks_to_markdown(&blocks))?,
            InstallmentFormat::Txt => fs::write(&path, prose::blocks_to_text(&blocks))?,
            InstallmentFormat::Html => {
                let title = if spec.numbered_titles {
                    format!("{unit_label} {number}: {name}")
                } else {
                    name.clone()
                };
                fs::write(
                    &path,
                    prose::html_document(&title, &prose::blocks_to_html(&blocks)),
                )?;
            }
            InstallmentFormat::Docx => crate::ix_office::write_docx_blocks(&path, &blocks)?,
        }
        files.push(path.display().to_string());
        last = Some(last.map_or(number, |l: u32| l.max(number)));
    }
    Ok(InstallmentWritten {
        files,
        last_number: last,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_pads_to_three_or_more() {
        assert_eq!(release_prefix(7, 40), "007");
        assert_eq!(release_prefix(12, 999), "012");
        assert_eq!(release_prefix(12, 1200), "0012");
    }
}
