//! Interchange export: copies a writer can open elsewhere.
//! Live replica stays FileFormatSpec 1.5. Destination is never the replica.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use aa_ipc::ItemDto;

use crate::error::{Error, Result};
use crate::id::slugify;
use crate::nwd::read_nwd;
use crate::open::OpenUniverse;
use crate::typeset_idml::PageSize;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterchangeFormat {
    Txt,
    Md,
    Odt,
    Docx,
    /// Generic paste-ready HTML. Export only; comments and `@` lines are dropped.
    Html,
    /// Word for typesetting tools (#563): books and items only, one named
    /// style per structural role, the book's form rules. Export only.
    WordStyled,
    /// IDML for InDesign, Affinity Publisher, and DesignCraft (#564): the
    /// same structure and style names as `WordStyled`, as one threaded
    /// story. Export only.
    Idml,
    /// Pandoc Markdown (#566): one work with a YAML header, the same
    /// structure as `WordStyled`, scene breaks as `::: scene-break`.
    /// Export only.
    Pandoc,
}

impl InterchangeFormat {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "txt" | "text" => Ok(Self::Txt),
            "md" | "markdown" => Ok(Self::Md),
            "odt" | "opendocument" => Ok(Self::Odt),
            "docx" | "word" => Ok(Self::Docx),
            "html" | "htm" => Ok(Self::Html),
            "word-styled" | "docx-styled" => Ok(Self::WordStyled),
            "idml" | "indesign" => Ok(Self::Idml),
            "pandoc" | "pandoc-markdown" => Ok(Self::Pandoc),
            _ => Err(Error::InvalidName),
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Md | Self::Pandoc => "md",
            Self::Odt => "odt",
            Self::Docx | Self::WordStyled => "docx",
            Self::Html => "html",
            Self::Idml => "idml",
        }
    }
}

/// Export selected books/items/Compendium sheets as one UTF-8 text file.
/// `keys` are `book:{id}`, `item:{bookId}:{handle}`, `comp-type:{type}`, `comp:{id}`,
/// `plan:{bookId}` (the plan notes), `proposal:{bookId}` (a proposal
/// from the plan: sentence, synopsis, character synopses), and
/// `notes:{bookId}` (the book's other notes, after its manuscript).
pub fn export_text(
    open: &OpenUniverse,
    format: InterchangeFormat,
    dest: impl AsRef<Path>,
    keys: &[String],
) -> Result<PathBuf> {
    export_with(open, format, dest, keys, &ExportOptions::default())
}

/// Settings a typesetting export asks for in the Export window. None of
/// them is stored on the book.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportOptions {
    /// IDML: the page size (6 × 9 in when `None`).
    #[serde(default)]
    pub page: Option<PageSize>,
    /// Pandoc Markdown: the `lang` tag (`en` when `None`).
    #[serde(default)]
    pub language: Option<String>,
    /// Pandoc Markdown: the subtitle, if any.
    #[serde(default)]
    pub subtitle: Option<String>,
}

/// [`export_text`] with the settings a typesetting export uses. Other
/// formats ignore them.
pub fn export_with(
    open: &OpenUniverse,
    format: InterchangeFormat,
    dest: impl AsRef<Path>,
    keys: &[String],
    options: &ExportOptions,
) -> Result<PathBuf> {
    if keys.iter().all(|k| k.trim().is_empty()) {
        return Err(Error::EmptySelection);
    }
    if format == InterchangeFormat::Pandoc {
        let lang = match options.language.as_deref() {
            Some(raw) => crate::epub::parse_language(raw)?,
            None => None,
        }
        .unwrap_or_else(|| "en".into());
        let flow = crate::book_flow::book_flow(open, keys)?;
        let work = match flow.works.as_slice() {
            [work] => work.clone(),
            _ => return Err(Error::OneWork),
        };
        let stem = open
            .universe
            .books
            .iter()
            .find(|b| b.id == work.id)
            .map(|b| b.slug.clone())
            .unwrap_or_else(|| "export".into());
        let dest = resolve_dest_named(open, dest.as_ref(), &stem, format.ext())?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let subtitle = options
            .subtitle
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let text = crate::typeset_pandoc::markdown(&flow, &work, subtitle, &lang);
        nw_format::atomic_write(&dest, text.as_bytes())?;
        return Ok(dest);
    }
    if matches!(
        format,
        InterchangeFormat::WordStyled | InterchangeFormat::Idml
    ) {
        let page = options.page.unwrap_or_default().check()?;
        let flow = crate::book_flow::book_flow(open, keys)?;
        let dest = resolve_dest(open, dest.as_ref(), format.ext())?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        if format == InterchangeFormat::Idml {
            crate::typeset_idml::write(&dest, &flow, &open.universe.name, page)?;
        } else {
            crate::typeset_docx::write(&dest, &flow, &open.universe.name)?;
        }
        return Ok(dest);
    }
    export_chunks(open, format, dest, keys, false).map(|(path, _)| path)
}

/// Warnings a compiled-collection export should report, such as a missing member.
pub fn export_warnings(open: &OpenUniverse, keys: &[String]) -> Result<Vec<String>> {
    if keys.iter().any(|k| k.starts_with("book:")) {
        let flow = crate::book_flow::book_flow(open, keys)?;
        if !flow.warnings.is_empty() {
            return Ok(flow.warnings);
        }
    }
    collect_chunks(open, keys, false).map(|(_, _, warnings)| warnings)
}

/// Same as [`export_with`], and leave out Compendium pages hidden from AI.
pub fn export_hiding_hidden(
    open: &OpenUniverse,
    format: InterchangeFormat,
    dest: impl AsRef<Path>,
    keys: &[String],
    options: &ExportOptions,
) -> Result<(PathBuf, bool)> {
    let _ = options;
    export_chunks(open, format, dest, keys, true)
}

fn export_chunks(
    open: &OpenUniverse,
    format: InterchangeFormat,
    dest: impl AsRef<Path>,
    keys: &[String],
    hide_hidden: bool,
) -> Result<(PathBuf, bool)> {
    let (chunks, skipped, _) = collect_chunks(open, keys, hide_hidden)?;
    if chunks.is_empty() {
        return Err(Error::EmptySelection);
    }
    let body = chunks.join("\n\n");
    let dest = resolve_dest(open, dest.as_ref(), format.ext())?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = if body.ends_with('\n') {
        body
    } else {
        format!("{body}\n")
    };
    let text = nw_format::unix_newlines(&text);
    match format {
        InterchangeFormat::Txt | InterchangeFormat::Md | InterchangeFormat::Pandoc => {
            nw_format::atomic_write(&dest, text.as_bytes())?
        }
        InterchangeFormat::Odt => crate::ix_office::write_odt(&dest, &text)?,
        InterchangeFormat::Docx | InterchangeFormat::WordStyled | InterchangeFormat::Idml => {
            crate::ix_office::write_docx(&dest, &text)?
        }
        InterchangeFormat::Html => {
            // One document at a time: two scenes can use the same note key.
            let blocks: Vec<_> = chunks
                .iter()
                .flat_map(|c| crate::prose::blocks(c))
                .collect();
            let html = crate::prose::html_document(
                &open.universe.name,
                &crate::prose::blocks_to_html(&blocks),
            );
            nw_format::atomic_write(&dest, html.as_bytes())?;
        }
    }
    Ok((dest, skipped))
}

fn resolve_dest(open: &OpenUniverse, dest: &Path, ext: &str) -> Result<PathBuf> {
    let slug = slugify(&open.universe.name).unwrap_or_else(|_| "export".into());
    resolve_dest_named(open, dest, &slug, ext)
}

/// `dest` itself, or `{stem}.{ext}` inside it when it is a folder. Refused
/// inside the replica.
fn resolve_dest_named(open: &OpenUniverse, dest: &Path, stem: &str, ext: &str) -> Result<PathBuf> {
    let dest = if dest.is_dir() {
        dest.join(format!("{stem}.{ext}"))
    } else {
        dest.to_path_buf()
    };
    let root = fs::canonicalize(open.root())?;
    if dest_inside_replica(&root, &dest)? {
        return Err(Error::PathEscape(dest.display().to_string()));
    }
    Ok(dest)
}

pub(crate) fn dest_inside_replica(root: &Path, dest: &Path) -> Result<bool> {
    if dest.exists() {
        return Ok(fs::canonicalize(dest)?.starts_with(root));
    }
    let mut cur = dest.to_path_buf();
    while let Some(parent) = cur.parent() {
        if parent.as_os_str().is_empty() {
            break;
        }
        if parent.exists() {
            let rest = dest.strip_prefix(parent).unwrap_or(dest);
            let probe = fs::canonicalize(parent)?.join(rest);
            return Ok(probe.starts_with(root));
        }
        cur = parent.to_path_buf();
    }
    Ok(dest.starts_with(root))
}

fn collect_chunks(
    open: &OpenUniverse,
    keys: &[String],
    hide_hidden: bool,
) -> Result<(Vec<String>, bool, Vec<String>)> {
    let mut want_books: BTreeSet<String> = BTreeSet::new();
    let mut want_items: BTreeSet<(String, String)> = BTreeSet::new();
    let mut want_comp_types: BTreeSet<String> = BTreeSet::new();
    let mut want_comp: BTreeSet<String> = BTreeSet::new();
    let mut want_notes: BTreeSet<String> = BTreeSet::new();
    let mut plan_out: Vec<String> = Vec::new();
    for raw in keys {
        let key = raw.trim();
        if key.is_empty() {
            continue;
        }
        if let Some(id) = key.strip_prefix("book:") {
            want_books.insert(id.to_string());
        } else if let Some(rest) = key.strip_prefix("item:") {
            if let Some((book, handle)) = rest.split_once(':') {
                want_items.insert((book.to_string(), handle.to_string()));
            }
        } else if let Some(t) = key.strip_prefix("comp-type:") {
            want_comp_types.insert(t.to_string());
        } else if let Some(id) = key.strip_prefix("comp:") {
            want_comp.insert(id.to_string());
        } else if let Some(id) = key.strip_prefix("notes:") {
            want_notes.insert(id.to_string());
        } else if let Some(id) = key.strip_prefix("plan:") {
            plan_out.extend(crate::plan_export::plan_chunks(open, id)?);
        } else if let Some(id) = key.strip_prefix("proposal:") {
            plan_out.extend(crate::plan_export::proposal_chunks(open, id)?);
        } else {
            return Err(Error::InvalidName);
        }
    }

    let mut out = plan_out;
    let mut warnings = Vec::new();
    let mut seen_rel = BTreeSet::new();
    for book in &open.universe.books {
        let notes = want_notes.contains(&book.id) || want_notes.contains(&book.slug);
        if !notes && !want_books.contains(&book.id) && !want_books.contains(&book.slug) {
            let uses_book = want_items
                .iter()
                .any(|(b, _)| b == &book.id || b == &book.slug);
            if !uses_book {
                continue;
            }
        }
        let tree = crate::items::in_outline_order(&crate::items::tree(open, &book.id)?);
        let trash = trash_handles(&tree);
        let selected = expand_book_selection(&tree, &book.id, &book.slug, &want_books, &want_items);
        // A compiled collection (#165): its front matter, then each member
        // work under its title, read in place, then its back matter.
        let whole = want_books.contains(&book.id) || want_books.contains(&book.slug);
        let compiled = crate::work::load_stored(open, &book.id)?.filter(|w| w.is_compiled());
        let mut back_matter = Vec::new();
        for item in &tree {
            if let (true, Some(work)) = (whole, compiled.as_ref()) {
                if work.role(&item.handle) == Some(aa_ipc::NodeRole::BackMatter) {
                    back_matter.push(item.clone());
                    continue;
                }
            }
            if !selected.contains(&item.handle) {
                continue;
            }
            if trash.contains(&item.handle) {
                continue;
            }
            if item.item_type != "FILE" {
                continue;
            }
            if item.layout.as_deref() == Some("NOTE") {
                continue;
            }
            let Some(rel) = item.rel.as_deref() else {
                continue;
            };
            if !seen_rel.insert(rel.to_string()) {
                continue;
            }
            let nwd = read_nwd(open, rel)?;
            let hashes = heading_hashes(item.heading.as_deref());
            out.push(ensure_heading(&nwd.text, hashes, &item.name));
        }
        if let (true, Some(work)) = (whole, compiled.as_ref()) {
            for member in &work.members {
                let Some(mbook) = open.universe.books.iter().find(|b| {
                    (b.id == member.book_id || b.slug == member.book_id) && b.id != book.id
                }) else {
                    warnings.push(format!(
                        "Collection member {} is not in this universe and was left out.",
                        member.book_id
                    ));
                    continue;
                };
                if crate::work::load_stored(open, &mbook.id)?.is_some_and(|w| w.is_compiled()) {
                    warnings.push(format!(
                        "{} is a compiled collection; a collection does not nest another.",
                        mbook.title
                    ));
                    continue;
                }
                let title = member
                    .title_override
                    .clone()
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| mbook.title.clone());
                out.push(format!("# {title}\n"));
                let mtree = crate::items::in_outline_order(&crate::items::tree(open, &mbook.id)?);
                let mtrash = trash_handles(&mtree);
                let mut first_title = true;
                for item in &mtree {
                    if mtrash.contains(&item.handle)
                        || item.item_type != "FILE"
                        || item.layout.as_deref() == Some("NOTE")
                    {
                        continue;
                    }
                    if first_title && item.heading.as_deref() == Some("H1") {
                        // The member's own title page: the heading above stands for it.
                        first_title = false;
                        continue;
                    }
                    let Some(rel) = item.rel.as_deref() else {
                        continue;
                    };
                    if !seen_rel.insert(rel.to_string()) {
                        continue;
                    }
                    let nwd = read_nwd(open, rel)?;
                    let hashes = heading_hashes(item.heading.as_deref());
                    out.push(ensure_heading(&nwd.text, hashes, &item.name));
                }
            }
            for item in &back_matter {
                if trash.contains(&item.handle) || item.item_type != "FILE" {
                    continue;
                }
                let Some(rel) = item.rel.as_deref() else {
                    continue;
                };
                if !seen_rel.insert(rel.to_string()) {
                    continue;
                }
                let nwd = read_nwd(open, rel)?;
                let hashes = heading_hashes(item.heading.as_deref());
                out.push(ensure_heading(&nwd.text, hashes, &item.name));
            }
        }
        if notes {
            out.extend(note_chunks(open, &tree, &trash)?);
        }
    }

    let sheets = crate::compendium::list(open)?;
    let mut skipped = false;
    for meta in sheets {
        let take = want_comp.contains(&meta.id)
            || want_comp.contains(&meta.slug)
            || want_comp_types.contains(&meta.type_);
        if !take {
            continue;
        }
        if hide_hidden && !meta.include_in_ai {
            skipped = true;
            continue;
        }
        let read = crate::compendium::read(open, &meta.id)?;
        out.push(format_compendium(open, &read.entry, &read.nwd));
    }
    Ok((out, skipped, warnings))
}

/// A book's notes, under a heading for each root folder that has any. Plan
/// notes are left out: `plan:{bookId}` exports those.
fn note_chunks(
    open: &OpenUniverse,
    tree: &[ItemDto],
    trash: &BTreeSet<String>,
) -> Result<Vec<String>> {
    let by_handle: BTreeMap<&str, &ItemDto> = tree.iter().map(|i| (i.handle.as_str(), i)).collect();
    let root_of = |item: &ItemDto| {
        let mut at = by_handle.get(item.handle.as_str()).copied();
        // Bounded, so a damaged tree with a loop still ends.
        for _ in 0..tree.len() {
            match at
                .and_then(|i| i.parent.as_deref())
                .and_then(|p| by_handle.get(p))
            {
                Some(parent) => at = Some(parent),
                None => break,
            }
        }
        at.map(|root| (root.handle.clone(), root.name.clone()))
            .unwrap_or_default()
    };
    let mut groups: Vec<((String, String), Vec<String>)> = Vec::new();
    for item in tree {
        if item.item_type != "FILE"
            || item.layout.as_deref() != Some("NOTE")
            || trash.contains(&item.handle)
        {
            continue;
        }
        let Some(rel) = item.rel.as_deref() else {
            continue;
        };
        if crate::plan::is_plan_note(open, rel) {
            continue;
        }
        let nwd = read_nwd(open, rel)?;
        let text = ensure_heading(
            &nwd.text,
            heading_hashes(item.heading.as_deref()),
            &item.name,
        );
        let root = root_of(item);
        match groups.iter_mut().find(|(at, _)| *at == root) {
            Some((_, texts)) => texts.push(text),
            None => groups.push((root, vec![text])),
        }
    }
    Ok(groups
        .into_iter()
        .flat_map(|((_, name), texts)| std::iter::once(format!("# Notes: {name}")).chain(texts))
        .collect())
}

fn trash_handles(tree: &[ItemDto]) -> BTreeSet<String> {
    let trash_roots: BTreeSet<String> = tree
        .iter()
        .filter(|i| i.class == "TRASH")
        .map(|i| i.handle.clone())
        .collect();
    let mut out = trash_roots.clone();
    let mut grew = true;
    while grew {
        grew = false;
        for item in tree {
            let Some(parent) = item.parent.as_deref() else {
                continue;
            };
            if out.contains(parent) && out.insert(item.handle.clone()) {
                grew = true;
            }
        }
    }
    out
}

fn expand_book_selection(
    tree: &[ItemDto],
    book_id: &str,
    book_slug: &str,
    want_books: &BTreeSet<String>,
    want_items: &BTreeSet<(String, String)>,
) -> BTreeSet<String> {
    let whole = want_books.contains(book_id) || want_books.contains(book_slug);
    let mut selected = BTreeSet::new();
    if whole {
        for item in tree {
            selected.insert(item.handle.clone());
        }
        return selected;
    }
    let seeds: BTreeSet<String> = want_items
        .iter()
        .filter(|(b, _)| b == book_id || b == book_slug)
        .map(|(_, h)| h.clone())
        .collect();
    for seed in &seeds {
        selected.insert(seed.clone());
    }
    let mut grew = true;
    while grew {
        grew = false;
        for item in tree {
            let Some(parent) = item.parent.as_deref() else {
                continue;
            };
            if selected.contains(parent) && selected.insert(item.handle.clone()) {
                grew = true;
            }
        }
    }
    selected
}

fn heading_hashes(heading: Option<&str>) -> &'static str {
    match heading {
        Some("H1") => "#",
        Some("H2") => "##",
        Some("H3") => "###",
        _ => "#",
    }
}

pub(crate) fn ensure_heading(body: &str, hashes: &str, name: &str) -> String {
    let body = body.trim_start_matches('\u{feff}').trim_start();
    let want = format!("{hashes} {name}");
    let first = body.lines().next().unwrap_or("").trim();
    if heading_already_mapped(first, hashes, name) {
        return body.trim_end().to_string();
    }
    if body.is_empty() {
        return want;
    }
    format!("{want}\n\n{}", body.trim_end())
}

fn heading_already_mapped(first: &str, hashes: &str, name: &str) -> bool {
    let Some(rest) = first.strip_prefix(hashes) else {
        return false;
    };
    if rest.starts_with('#') {
        return false;
    }
    let title = rest.trim_start().trim_start_matches('!').trim();
    title == name
}

fn format_compendium(open: &OpenUniverse, entry: &aa_ipc::CompendiumEntry, nwd: &str) -> String {
    let body = nw_format::NwdDocument::parse(nwd, None).body;
    let mut parts = Vec::new();
    parts.push(ensure_heading(&body, "#", &entry.name));
    let mut fields = Vec::new();
    if !entry.aliases.is_empty() {
        fields.push(format!("Aliases: {}", entry.aliases.join(", ")));
    }
    if let Some(map) = &entry.fields {
        for (k, v) in map {
            let val = match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            if !val.is_empty() {
                fields.push(format!("{k}: {val}"));
            }
        }
    }
    for prg in &entry.progressions {
        let book = open
            .universe
            .books
            .iter()
            .find(|b| b.id == prg.applies_from.book_id || b.slug == prg.applies_from.book_id)
            .map(|b| b.title.as_str())
            .unwrap_or(prg.applies_from.book_id.as_str());
        let val = match &prg.value {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        fields.push(format!("Applies from {book}: {} = {val}", prg.field));
    }
    if !fields.is_empty() {
        parts.push(fields.join("\n"));
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::compendium::create as create_compendium;
    use crate::open::{close, create as create_universe};
    use aa_ipc::ItemCreate;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-ix-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn notes_export_only_when_asked_and_plan_notes_keep_their_own_choice() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        crate::plan::start(
            &mut uni,
            &aa_ipc::PlanStart {
                book_id: book.id.clone(),
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        let mut add = |parent: Option<String>, item_type: &str, class: &str, name: &str| {
            let note = item_type == "FILE";
            crate::items::create_item(
                &mut uni,
                &book.id,
                ItemCreate {
                    parent,
                    item_type: item_type.into(),
                    class: class.into(),
                    layout: note.then(|| "NOTE".into()),
                    name: name.into(),
                    heading: note.then(|| "H1".into()),
                },
                false,
            )
            .unwrap()
        };
        let people = add(None, "ROOT", "CHARACTER", "Characters");
        let crew = add(Some(people.handle.clone()), "FOLDER", "CHARACTER", "Crew");
        add(Some(crew.handle.clone()), "FILE", "CHARACTER", "Mara Vell");
        let places = add(None, "ROOT", "WORLD", "Places");
        add(Some(places.handle.clone()), "FILE", "WORLD", "Harbor Light");
        let gone = add(Some(places.handle.clone()), "FILE", "WORLD", "Old Pier");
        crate::items::delete_item(&mut uni, &book.id, &gone.handle, false).unwrap();

        let out = parent.join("out");
        fs::create_dir_all(&out).unwrap();
        let export = |format, keys: &[String]| {
            fs::read(export_text(&uni, format, &out, keys).unwrap()).unwrap()
        };
        let book_key = format!("book:{}", book.id);
        let notes_key = format!("notes:{}", book.id);
        let md = |keys: &[String]| String::from_utf8(export(InterchangeFormat::Md, keys)).unwrap();

        let plain = md(std::slice::from_ref(&book_key));
        assert!(!plain.contains("Mara Vell") && !plain.contains("# Notes"));
        let with = md(&[notes_key.clone(), book_key.clone()]);
        let rest = with
            .strip_prefix(plain.trim_end())
            .expect("the manuscript is unchanged");
        let at = |text: &str| rest.find(text).unwrap_or_else(|| panic!("{text}: {rest}"));
        assert!(at("# Notes: Characters") < at("# Mara Vell"));
        assert!(at("# Mara Vell") < at("# Notes: Places"));
        assert!(at("# Notes: Places") < at("# Harbor Light"));
        assert!(!rest.contains("Old Pier"), "a trashed note stays out");
        assert_eq!(
            rest.matches("# Notes: ").count(),
            2,
            "no plan notes: {rest}"
        );

        let plan = md(&[format!("plan:{}", book.id)]);
        assert!(!plan.trim().is_empty(), "the book does have plan notes");
        let only = md(std::slice::from_ref(&notes_key));
        assert!(only.starts_with("# Notes: Characters"), "{only}");
        let keys = [book_key, notes_key];
        for format in [InterchangeFormat::Txt, InterchangeFormat::Html] {
            let text = String::from_utf8(export(format, &keys)).unwrap();
            assert!(text.contains("Mara Vell") && text.contains("Harbor Light"));
        }
        for format in [InterchangeFormat::Docx, InterchangeFormat::Odt] {
            let path = export_text(&uni, format, &out, &keys).unwrap();
            let text = crate::ix_office::to_markdown(Path::new(&path)).unwrap();
            assert!(text.contains("Mara Vell") && text.contains("Harbor Light"));
        }
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn html_export_is_paste_ready_and_never_imports() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let tree = crate::items::tree(&uni, &book.id).unwrap();
        let scene = tree
            .iter()
            .find(|i| i.item_type == "FILE" && i.heading.as_deref() == Some("H3"))
            .unwrap();
        let rel = scene.rel.clone().unwrap();
        let read = crate::nwd::read_nwd(&uni, &rel).unwrap();
        crate::nwd::write_nwd(
            &mut uni,
            &rel,
            "### Scene\n\n%Synopsis: private note\n@pov: Mara\nThe <tide> _turned_.\n",
            &read.hash,
            false,
        )
        .unwrap();
        let out = parent.join("out");
        fs::create_dir_all(&out).unwrap();
        let path = export_text(
            &uni,
            InterchangeFormat::Html,
            &out,
            &[format!("book:{}", book.id)],
        )
        .unwrap();
        assert_eq!(path.extension().and_then(|e| e.to_str()), Some("html"));
        let html = fs::read_to_string(&path).unwrap();
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<h3>Scene</h3>"));
        assert!(html.contains("The &lt;tide&gt; <em>turned</em>."));
        assert!(!html.contains("private note"));
        assert!(!html.contains("Mara"));
        assert!(!html.contains("<script"));
        let inside = uni.root().join("exports");
        fs::create_dir_all(&inside).unwrap();
        assert!(export_text(
            &uni,
            InterchangeFormat::Html,
            &inside,
            &[format!("book:{}", book.id)]
        )
        .is_err());
        let err = crate::ix_import::preview(&uni, InterchangeFormat::Html, &path).unwrap_err();
        assert!(matches!(err, Error::InvalidName), "{err}");
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn export_scene_chapter_book_and_character_leaves_replica() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let tree = crate::items::tree(&uni, &book.id).unwrap();
        let scene = tree
            .iter()
            .find(|i| i.item_type == "FILE" && i.heading.as_deref() == Some("H3"))
            .expect("default scene");
        let scene_rel = scene.rel.clone().unwrap();
        let scene_hash = crate::nwd::read_nwd(&uni, &scene_rel).unwrap().hash;
        let chapter = crate::items::create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: scene.parent.clone(),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Harbor".into(),
                heading: Some("H2".into()),
            },
            false,
        )
        .unwrap();
        let sheet = create_compendium(&mut uni, "character", "Mara Sen").unwrap();

        let dest_dir = parent.join("out");
        fs::create_dir_all(&dest_dir).unwrap();

        let scene_path = export_text(
            &uni,
            InterchangeFormat::Md,
            dest_dir.join("scene.md"),
            &[format!("item:{}:{}", book.id, scene.handle)],
        )
        .unwrap();
        let scene_txt = fs::read_to_string(&scene_path).unwrap();
        assert!(scene_txt.starts_with("### Scene\n"));
        assert!(!scene_txt.contains('\r'));

        let default_chapter = tree
            .iter()
            .find(|i| {
                i.item_type == "FILE" && i.heading.as_deref() == Some("H2") && i.name == "Chapter"
            })
            .expect("default chapter");
        let nested_path = export_text(
            &uni,
            InterchangeFormat::Md,
            dest_dir.join("nested.md"),
            &[format!("item:{}:{}", book.id, default_chapter.handle)],
        )
        .unwrap();
        let nested_txt = fs::read_to_string(&nested_path).unwrap();
        assert!(nested_txt.contains("## Chapter"));
        assert!(nested_txt.contains("### Scene"));
        assert!(nested_txt.contains("## Harbor"));

        let chapter_path = export_text(
            &uni,
            InterchangeFormat::Txt,
            dest_dir.join("chapter.txt"),
            &[format!("item:{}:{}", book.id, chapter.handle)],
        )
        .unwrap();
        let chapter_txt = fs::read_to_string(&chapter_path).unwrap();
        assert!(chapter_txt.contains("## Harbor"));
        assert!(!chapter_txt.contains("### Scene"));

        let book_path = export_text(
            &uni,
            InterchangeFormat::Md,
            &dest_dir,
            &[format!("book:{}", book.id)],
        )
        .unwrap();
        assert_eq!(book_path.file_name().unwrap(), "ember-sea.md");
        let book_txt = fs::read_to_string(&book_path).unwrap();
        assert!(book_txt.contains("## Harbor"));
        assert!(book_txt.contains("### Scene"));

        let char_path = export_text(
            &uni,
            InterchangeFormat::Md,
            dest_dir.join("mara.md"),
            &[format!("comp:{}", sheet.entry.id)],
        )
        .unwrap();
        let char_txt = fs::read_to_string(&char_path).unwrap();
        assert!(char_txt.contains("# Mara Sen"));
        assert!(char_txt.contains("@tag:"));

        let odt_path = export_text(
            &uni,
            InterchangeFormat::Odt,
            dest_dir.join("book.odt"),
            &[format!("book:{}", book.id)],
        )
        .unwrap();
        let odt_md = crate::ix_office::to_markdown(&odt_path).unwrap();
        assert!(odt_md.contains("Harbor") || odt_md.contains("Scene"));
        let docx_path = export_text(
            &uni,
            InterchangeFormat::Docx,
            dest_dir.join("book.docx"),
            &[format!("book:{}", book.id)],
        )
        .unwrap();
        let docx_md = crate::ix_office::to_markdown(&docx_path).unwrap();
        assert!(docx_md.contains("Harbor") || docx_md.contains("Scene"));

        let after = crate::nwd::read_nwd(&uni, &scene_rel).unwrap();
        assert_eq!(after.hash, scene_hash);
        assert!(uni
            .root()
            .join("compendium/characters/mara-sen.nwd")
            .is_file());

        let inside = export_text(
            &uni,
            InterchangeFormat::Md,
            uni.root().join("nope.md"),
            &[format!("book:{}", book.id)],
        );
        assert!(matches!(inside, Err(Error::PathEscape(_))));

        let nested_inside = export_text(
            &uni,
            InterchangeFormat::Md,
            uni.root().join("nested").join("nope.md"),
            &[format!("book:{}", book.id)],
        );
        assert!(matches!(nested_inside, Err(Error::PathEscape(_))));

        let empty = export_text(&uni, InterchangeFormat::Md, dest_dir.join("empty.md"), &[]);
        assert!(matches!(empty, Err(Error::EmptySelection)));

        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn ensure_heading_inserts_mapped_level() {
        assert_eq!(
            ensure_heading("### Scene\n\nHi", "###", "Scene"),
            "### Scene\n\nHi"
        );
        assert_eq!(
            ensure_heading("The tide pulled.", "###", "Scene"),
            "### Scene\n\nThe tide pulled."
        );
        assert_eq!(
            ensure_heading("# Scene\n\nWrong level", "###", "Scene"),
            "### Scene\n\n# Scene\n\nWrong level"
        );
        assert_eq!(ensure_heading("", "##", "Harbor"), "## Harbor");
    }
}
