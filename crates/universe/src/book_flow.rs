//! The structure of a finished book for the typesetting exports (#553):
//! Word with named styles (#563), and later IDML, DesignCraft, and Pandoc
//! Markdown. Each export writes the same list of paragraphs, and each
//! paragraph carries one structural role. A role has one style name that
//! every export uses.
//!
//! The form rules are the reading-copy EPUB's (`form_book`). Recap and
//! author-note documents are left out. A serial omnibus follows the work's
//! omnibus order, and its seasons are parts and its episodes are chapters.
//! A compiled collection reads its members in place. A collection story is a
//! chapter, or a part when the story has chapters of its own. A short single
//! work has no chapter page breaks.
//!
//! Inside a document: `#` is a part title, `##` a chapter title, and `###`
//! a scene, which becomes a scene break after the first scene of a chapter.
//! `####` section headings are left out. `***`, `* * *`, and `---` are scene
//! breaks. A centered line (`>> text <<`) directly under a chapter or part
//! title is the chapter subtitle. An indented paragraph (`> text`) before
//! the body text of a chapter is an epigraph; later in the chapter it is a
//! block quote. Comments, synopses, and `@` tags are left out. A footnote's
//! words travel in the run that refers to it.
//!
//! Nothing here writes the replica.

use std::collections::{BTreeSet, HashSet};

use aa_ipc::{NodeRole, WorkMeta};
use nw_format::{ItemClass, ItemLayout, ItemType, NwProject, NwxItem};

use crate::error::{Error, Result};
use crate::form_book::FormPlan;
use crate::open::OpenUniverse;
use crate::prose::{self, Run};

/// The text of a scene-break paragraph. A typesetting tool replaces it with
/// its own ornament through the Scene Break style.
pub const SCENE_BREAK_TEXT: &str = "*";

/// One structural role. Every typesetting export names its paragraph styles
/// with [`Role::style_name`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    BookTitle,
    PartTitle,
    ChapterTitle,
    ChapterSubtitle,
    SceneBreak,
    /// The first paragraph after a heading or a scene break (no indent).
    FirstParagraph,
    Body,
    Epigraph,
    BlockQuote,
    FrontMatterHeading,
    BackMatterHeading,
}

impl Role {
    pub const ALL: [Role; 11] = [
        Role::BookTitle,
        Role::PartTitle,
        Role::ChapterTitle,
        Role::ChapterSubtitle,
        Role::SceneBreak,
        Role::FirstParagraph,
        Role::Body,
        Role::Epigraph,
        Role::BlockQuote,
        Role::FrontMatterHeading,
        Role::BackMatterHeading,
    ];

    /// The paragraph style name. `Title`, `First Paragraph`, `Body Text`, and
    /// `Block Text` are the names Word and Pandoc already use.
    pub fn style_name(self) -> &'static str {
        match self {
            Role::BookTitle => "Title",
            Role::PartTitle => "Part Title",
            Role::ChapterTitle => "Chapter Title",
            Role::ChapterSubtitle => "Chapter Subtitle",
            Role::SceneBreak => "Scene Break",
            Role::FirstParagraph => "First Paragraph",
            Role::Body => "Body Text",
            Role::Epigraph => "Epigraph",
            Role::BlockQuote => "Block Text",
            Role::FrontMatterHeading => "Front Matter Heading",
            Role::BackMatterHeading => "Back Matter Heading",
        }
    }

    /// Roles that start a new page in a book with chapter breaks.
    pub fn starts_page(self) -> bool {
        matches!(
            self,
            Role::BookTitle
                | Role::PartTitle
                | Role::ChapterTitle
                | Role::FrontMatterHeading
                | Role::BackMatterHeading
        )
    }
}

/// Character styles for emphasis, named the same in every export.
pub const ITALIC_STYLE: &str = "Emphasis";
pub const BOLD_STYLE: &str = "Strong";
pub const BOLD_ITALIC_STYLE: &str = "Bold Italic";
pub const STRIKE_STYLE: &str = "Strikethrough";

/// The character style of a run, or `None` for plain text.
pub fn run_style(run: &Run) -> Option<&'static str> {
    match (run.bold, run.italic, run.strike) {
        (_, _, true) => Some(STRIKE_STYLE),
        (true, true, false) => Some(BOLD_ITALIC_STYLE),
        (true, false, false) => Some(BOLD_STYLE),
        (false, true, false) => Some(ITALIC_STYLE),
        (false, false, false) => None,
    }
}

/// One paragraph of the finished book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Para {
    pub role: Role,
    /// Lines joined by a line break inside the paragraph.
    pub lines: Vec<Vec<Run>>,
    /// Starts a new page. False for the first paragraph of the file and for
    /// chapters of a short single work.
    pub page_break: bool,
}

impl Para {
    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(|line| prose::plain(line))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The selected books, in universe order, as styled paragraphs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flow {
    pub paras: Vec<Para>,
    /// The works the paragraphs come from, in order.
    pub works: Vec<Work>,
    /// Members left out of a compiled collection, and similar notes.
    pub warnings: Vec<String>,
}

/// A work in the flow: its id, printed title, and the authors in its
/// project file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Work {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
}

/// Build the flow for `keys`: `book:{id}` (the whole work, with its title)
/// or `item:{bookId}:{handle}` (that item and everything under it). Other
/// keys are not part of a typeset book and are refused.
pub fn book_flow(open: &OpenUniverse, keys: &[String]) -> Result<Flow> {
    let mut whole: BTreeSet<String> = BTreeSet::new();
    let mut items: BTreeSet<(String, String)> = BTreeSet::new();
    for raw in keys {
        let key = raw.trim();
        if key.is_empty() {
            continue;
        }
        if let Some(id) = key.strip_prefix("book:") {
            whole.insert(id.to_string());
        } else if let Some((book, handle)) =
            key.strip_prefix("item:").and_then(|r| r.split_once(':'))
        {
            items.insert((book.to_string(), handle.to_string()));
        } else {
            return Err(Error::InvalidName);
        }
    }
    if whole.is_empty() && items.is_empty() {
        return Err(Error::EmptySelection);
    }
    let mut flow = Flow::default();
    for book in &open.universe.books {
        let is_whole = whole.contains(&book.id) || whole.contains(&book.slug);
        let seeds: HashSet<String> = items
            .iter()
            .filter(|(b, _)| b == &book.id || b == &book.slug)
            .map(|(_, h)| h.clone())
            .collect();
        if !is_whole && seeds.is_empty() {
            continue;
        }
        let root = open.jail.resolve(&book.path)?;
        let project = NwProject::open(&root)?;
        let work = crate::work::load_stored(open, &book.id)?;
        let mut plan = crate::form_book::plan_for(open, &book.id)?;
        let shaped = match plan.as_mut() {
            Some(p) => {
                let (shaped, notes) = crate::form_book::shape_for(open, &book.id, p, &project)?;
                flow.warnings.extend(notes);
                Some(shaped)
            }
            None => None,
        };
        let project = shaped.as_ref().unwrap_or(&project);
        // The EPUB's title: the outline's agreed name can be ahead of the book's.
        let printed = crate::epub::package_title(&book.title, project);
        flow.works.push(Work {
            id: book.id.clone(),
            title: printed.clone(),
            authors: project
                .tree
                .project
                .authors
                .iter()
                .map(|a| a.trim().to_string())
                .filter(|a| !a.is_empty())
                .collect(),
        });
        let title = is_whole.then_some(printed);
        let selection = (!is_whole).then(|| descendants(&project.tree.items, &seeds));
        let mut builder = Builder {
            project,
            plan: plan.as_ref(),
            work: work.as_ref(),
            selection: selection.as_ref(),
            out: Vec::new(),
            fresh: true,
            first_pending: true,
        };
        builder.book(title.as_deref());
        flow.paras.extend(builder.finish());
    }
    if flow.paras.is_empty() {
        return Err(Error::EmptySelection);
    }
    if let Some(first) = flow.paras.first_mut() {
        first.page_break = false;
    }
    Ok(flow)
}

/// `seeds` and every item under them.
fn descendants(items: &[NwxItem], seeds: &HashSet<String>) -> HashSet<String> {
    let mut out = seeds.clone();
    let mut grew = true;
    while grew {
        grew = false;
        for item in items {
            if item.parent.as_deref().is_some_and(|p| out.contains(p))
                && out.insert(item.handle.clone())
            {
                grew = true;
            }
        }
    }
    out
}

struct Builder<'a> {
    project: &'a NwProject,
    plan: Option<&'a FormPlan>,
    work: Option<&'a WorkMeta>,
    /// `None` is the whole book.
    selection: Option<&'a HashSet<String>>,
    out: Vec<Para>,
    /// No body text since the last heading: a scene heading here is the
    /// chapter's first scene and gets no break, and an indented paragraph is
    /// an epigraph.
    fresh: bool,
    /// The next body paragraph is a First Paragraph.
    first_pending: bool,
}

/// How a paragraph sits on the page in the `.nwd` text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Plain,
    Centered,
    Indented,
}

impl<'a> Builder<'a> {
    fn short(&self) -> bool {
        self.plan.is_some_and(|p| p.short)
    }

    fn selected(&self, handle: &str) -> bool {
        self.selection.is_none_or(|s| s.contains(handle))
    }

    fn book(&mut self, title: Option<&str>) {
        let items = &self.project.tree.items;
        let Some(novel) = items
            .iter()
            .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Novel)
        else {
            return;
        };
        let title_page = title_page(self.project, &novel.handle);
        if let Some(title) = title {
            self.heading(Role::BookTitle, prose::inline(title));
        } else if let Some(handle) = title_page.as_deref().filter(|h| self.selected(h)) {
            // A title page picked on its own: its first heading is the title.
            let body = body_of(self.project, handle);
            let text = body
                .lines()
                .find_map(|l| prose::heading(l.trim_start_matches('\u{feff}')))
                .map(|(_, _, text)| text)
                .unwrap_or_default();
            if !text.trim().is_empty() {
                let notes = prose::footnote_lines(body);
                self.heading(Role::BookTitle, prose::inline_notes(&text, &notes));
            }
        }
        for child in children(items, &novel.handle) {
            self.walk(child, &novel.handle, title_page.as_deref(), None);
        }
    }

    fn walk(
        &mut self,
        item: &NwxItem,
        novel: &str,
        title_page: Option<&str>,
        matter: Option<NodeRole>,
    ) {
        if item.class != ItemClass::Novel {
            return;
        }
        let matter = match self.work.and_then(|w| w.role(&item.handle)) {
            Some(role @ (NodeRole::FrontMatter | NodeRole::BackMatter)) => Some(role),
            _ => matter,
        };
        let skipped = item.active == Some(false)
            || item.layout == Some(ItemLayout::Note)
            || !self.selected(&item.handle);
        if !skipped {
            match item.item_type {
                ItemType::Folder if item.parent.as_deref() == Some(novel) => {
                    if self.has_prose(item, title_page) {
                        let role = if self.plan.is_some_and(|p| p.stories.contains(&item.handle))
                            && !self.has_chapters(item)
                        {
                            Role::ChapterTitle
                        } else {
                            Role::PartTitle
                        };
                        self.heading(role, prose::inline(&item.name));
                    }
                }
                ItemType::File => {
                    self.document(item, matter, title_page == Some(item.handle.as_str()))
                }
                _ => {}
            }
        }
        for child in children(&self.project.tree.items, &item.handle) {
            self.walk(child, novel, title_page, matter);
        }
    }

    /// Any active prose document under `item`.
    fn has_prose(&self, item: &NwxItem, title_page: Option<&str>) -> bool {
        children(&self.project.tree.items, &item.handle)
            .into_iter()
            .any(|child| {
                let usable = child.class == ItemClass::Novel
                    && child.active != Some(false)
                    && child.layout != Some(ItemLayout::Note)
                    && title_page != Some(child.handle.as_str());
                (usable && child.item_type == ItemType::File && self.selected(&child.handle))
                    || self.has_prose(child, title_page)
            })
    }

    /// A chapter (`##`) document somewhere under `item`.
    fn has_chapters(&self, item: &NwxItem) -> bool {
        children(&self.project.tree.items, &item.handle)
            .into_iter()
            .any(|child| {
                (child.item_type == ItemType::File
                    && child.active != Some(false)
                    && rank(child, body_of(self.project, &child.handle)) == 2)
                    || self.has_chapters(child)
            })
    }

    fn document(&mut self, item: &NwxItem, matter: Option<NodeRole>, title_page: bool) {
        let body = body_of(self.project, &item.handle);
        let notes = prose::footnote_lines(body);
        let has_heading = body
            .lines()
            .any(|l| prose::heading(l.trim_start_matches('\u{feff}')).is_some());
        if !has_heading && !title_page {
            // The outline level stands in for a missing heading line.
            match rank(item, body) {
                1 | 2 => {
                    self.title_heading(rank(item, body), prose::inline(&item.name), matter);
                }
                3 => self.scene(),
                _ => {}
            }
        }
        let mut para: Vec<Vec<Run>> = Vec::new();
        let mut shape = Shape::Plain;
        let mut skip_title = title_page;
        for raw in nw_format::unix_newlines(body).lines() {
            let line = raw.trim_start_matches('\u{feff}');
            let escaped =
                line.trim_start().starts_with("\\%") || line.trim_start().starts_with("\\@");
            let line = prose::visible_line(line);
            let trimmed = line.trim();
            if !escaped && (prose::is_meta(trimmed) || is_layout_code(trimmed)) {
                continue;
            }
            if trimmed.is_empty() {
                self.paragraph(std::mem::take(&mut para), shape);
                continue;
            }
            if let Some((level, _, text)) = prose::heading(line) {
                self.paragraph(std::mem::take(&mut para), shape);
                if skip_title && level == 1 {
                    skip_title = false;
                    continue;
                }
                match level {
                    1 | 2 => {
                        self.title_heading(level, prose::inline_notes(&text, &notes), matter);
                    }
                    3 => self.scene(),
                    _ => {}
                }
                continue;
            }
            if prose::is_break(trimmed) {
                self.paragraph(std::mem::take(&mut para), shape);
                self.scene();
                continue;
            }
            let (text, line_shape) = take_shape(trimmed);
            if para.is_empty() {
                shape = line_shape;
            }
            for piece in prose::split_br(text) {
                para.push(prose::inline_notes(piece, &notes));
            }
        }
        self.paragraph(para, shape);
    }

    fn title_heading(&mut self, level: u8, runs: Vec<Run>, matter: Option<NodeRole>) {
        let role = match (matter, level) {
            (Some(NodeRole::FrontMatter), _) => Role::FrontMatterHeading,
            (Some(NodeRole::BackMatter), _) => Role::BackMatterHeading,
            (_, 1) => Role::PartTitle,
            _ => Role::ChapterTitle,
        };
        self.heading(role, runs);
    }

    fn heading(&mut self, role: Role, runs: Vec<Run>) {
        self.trim_trailing_break();
        let page_break = match role {
            Role::BookTitle => true,
            _ => !self.short(),
        };
        self.out.push(Para {
            role,
            lines: vec![runs],
            page_break,
        });
        self.fresh = true;
        self.first_pending = true;
    }

    fn scene(&mut self) {
        if self.fresh || matches!(self.out.last(), Some(p) if p.role == Role::SceneBreak) {
            return;
        }
        self.out.push(Para {
            role: Role::SceneBreak,
            lines: vec![vec![Run {
                text: SCENE_BREAK_TEXT.into(),
                ..Run::default()
            }]],
            page_break: false,
        });
        self.first_pending = true;
    }

    fn paragraph(&mut self, lines: Vec<Vec<Run>>, shape: Shape) {
        if lines.iter().all(|l| prose::is_blank(l)) {
            return;
        }
        let after_title = matches!(
            self.out.last(),
            Some(p) if matches!(p.role, Role::ChapterTitle | Role::PartTitle)
        );
        let role = match shape {
            Shape::Centered if after_title => Role::ChapterSubtitle,
            Shape::Indented if self.fresh => Role::Epigraph,
            Shape::Indented => Role::BlockQuote,
            _ if self.first_pending => Role::FirstParagraph,
            _ => Role::Body,
        };
        if matches!(role, Role::FirstParagraph | Role::Body | Role::BlockQuote) {
            self.fresh = false;
            self.first_pending = matches!(role, Role::BlockQuote);
        }
        self.out.push(Para {
            role,
            lines,
            page_break: false,
        });
    }

    fn trim_trailing_break(&mut self) {
        while matches!(self.out.last(), Some(p) if p.role == Role::SceneBreak) {
            self.out.pop();
        }
    }

    fn finish(mut self) -> Vec<Para> {
        self.trim_trailing_break();
        self.out
    }
}

/// novelWriter layout codes that have no place in a typeset flow.
fn is_layout_code(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower == "[newpage]" || lower == "[new page]" || lower.starts_with("[vspace")
}

/// `>> text <<` is centered; `> text` (with or without a closing `<`) is
/// indented. Right- and left-aligned lines read as plain text.
fn take_shape(line: &str) -> (&str, Shape) {
    if let Some(inner) = line.strip_prefix(">>").and_then(|r| r.strip_suffix("<<")) {
        if !inner.trim().is_empty() {
            return (inner.trim(), Shape::Centered);
        }
    }
    if let Some(rest) = line.strip_prefix(">>") {
        return (rest.trim(), Shape::Plain);
    }
    if let Some(rest) = line.strip_suffix("<<") {
        return (rest.trim(), Shape::Plain);
    }
    if let Some(rest) = line.strip_prefix('>') {
        let rest = rest.strip_suffix('<').unwrap_or(rest);
        if !rest.trim().is_empty() {
            return (rest.trim(), Shape::Indented);
        }
    }
    (line, Shape::Plain)
}

/// The book's title page: the first active `#` document under the Novel root.
fn title_page(project: &NwProject, novel: &str) -> Option<String> {
    children(&project.tree.items, novel)
        .into_iter()
        .find_map(|item| {
            let usable = item.item_type == ItemType::File
                && item.class == ItemClass::Novel
                && item.layout != Some(ItemLayout::Note)
                && item.active != Some(false);
            (usable && rank(item, body_of(project, &item.handle)) == 1).then(|| item.handle.clone())
        })
}

fn children<'a>(items: &'a [NwxItem], parent: &str) -> Vec<&'a NwxItem> {
    let mut kids: Vec<_> = items
        .iter()
        .filter(|i| i.parent.as_deref() == Some(parent))
        .collect();
    kids.sort_by(|a, b| a.order.cmp(&b.order).then(a.handle.cmp(&b.handle)));
    kids
}

fn body_of<'a>(project: &'a NwProject, handle: &str) -> &'a str {
    project
        .documents
        .iter()
        .find(|d| d.handle.as_deref() == Some(handle))
        .map(|d| d.body.as_str())
        .unwrap_or("")
}

/// Heading rank from the outline, or from the body when the outline has none.
fn rank(item: &NwxItem, body: &str) -> u8 {
    let label = item
        .meta
        .heading
        .as_deref()
        .filter(|s| matches!(*s, "H0" | "H1" | "H2" | "H3" | "H4"))
        .unwrap_or_else(|| nw_format::first_heading(body));
    match label {
        "H1" => 1,
        "H2" => 2,
        "H3" => 3,
        "H4" => 4,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_follow_novelwriter_alignment() {
        assert!(matches!(
            take_shape(">> Book One <<"),
            ("Book One", Shape::Centered)
        ));
        assert!(matches!(
            take_shape("> Quoted line"),
            ("Quoted line", Shape::Indented)
        ));
        assert!(matches!(
            take_shape("> both sides <"),
            ("both sides", Shape::Indented)
        ));
        assert!(matches!(take_shape(">> right"), ("right", Shape::Plain)));
        assert!(matches!(take_shape("plain"), ("plain", Shape::Plain)));
    }

    #[test]
    fn run_styles_cover_every_mix() {
        let run = |bold, italic, strike| Run {
            text: "x".into(),
            bold,
            italic,
            strike,
            note: None,
        };
        assert_eq!(run_style(&run(false, false, false)), None);
        assert_eq!(run_style(&run(false, true, false)), Some(ITALIC_STYLE));
        assert_eq!(run_style(&run(true, false, false)), Some(BOLD_STYLE));
        assert_eq!(run_style(&run(true, true, false)), Some(BOLD_ITALIC_STYLE));
    }

    #[test]
    fn every_role_has_its_own_style_name() {
        let names: HashSet<&str> = Role::ALL.iter().map(|r| r.style_name()).collect();
        assert_eq!(names.len(), Role::ALL.len());
    }
}
