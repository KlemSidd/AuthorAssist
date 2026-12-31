//! Reflowable EPUB 3.
//!
//! File → Export writes a reading copy: title page, then each active Novel
//! document. There is no retail edition: no cover, no copyright page, no ISBN
//! (#562). Writers make the finished ebook in their own typesetting tool.
//! An act folder under the Novel root becomes a part title. A scene nested
//! under a chapter stays in that chapter document. It is not its own spine
//! item and it is not a contents entry. A scene whose parent is a folder
//! stays in the spine and out of the contents.
//!
//! The package title is `books[].title`. Renaming the Novel root updates that
//! field and `<project><name>`. A rename that already happened, where the
//! root and the title page agree on a new name, is adopted when the EPUB is written.
//! The file is named from that title (`Book 1` is `book-1.epub`). The book
//! slug and `books/<slug>` folder stay as they are.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Component, Path, PathBuf};

use nw_format::{first_heading, ItemClass, ItemLayout, ItemType, NwProject, NwxItem};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::book::{book_at, book_at_mut};
use crate::error::{Error, Result};
use crate::id::slugify;
use crate::interchange::dest_inside_replica;
use crate::open::{rfc3339_now, save_doc, OpenUniverse};
use crate::prose::{self, footnote_lines, is_break, is_layout_code, split_marks, Mark};

/// A scene picture larger than this is named and left out. The rest of the book is still written.
const PICTURE_BYTE_LIMIT: u64 = 4 * 1024 * 1024;
/// UUID URL namespace. The ebook id is v5 over `universe id + book id`.
const EPUB_NAMESPACE: &str = "6ba7b811-9dad-11d1-80b4-00c04fd430c8";

/// The file written outside the replica.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpubWritten {
    pub epub: PathBuf,
    pub warnings: Vec<String>,
}

/// A reading copy of one book. `language` is a BCP 47 tag for this file only;
/// it is not stored. Empty or `None` is `en`.
///
/// A stale book title is updated when the Novel root and the title page
/// already agree on a new name. The slug and folder stay as they are.
/// The written file uses the title (`Book 1` → `book-1.epub`).
///
/// This is [`snapshot_epub`] then [`EpubSnapshot::write`] with a scratch copy
/// that it removes. A caller that holds a lock around the live replica calls
/// the two steps itself and drops the lock between them.
pub fn export_epub(
    open: &mut OpenUniverse,
    book_id: &str,
    dest: impl AsRef<Path>,
    language: Option<&str>,
) -> Result<EpubWritten> {
    let scratch = scratch_dir();
    let built = snapshot_epub(open, book_id, dest, language, &scratch)
        .and_then(|snapshot| snapshot.write());
    let _ = fs::remove_dir_all(&scratch);
    built
}

fn scratch_dir() -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "aa-epub-{}-{nanos}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Everything an EPUB is built from, read out of the live replica: the book
/// loaded into memory and its folder copied under the caller's scratch
/// directory (scene pictures are read from that copy). [`write`](Self::write)
/// never touches the live replica, so a caller can drop its write lock first.
pub struct EpubSnapshot {
    project: NwProject,
    plan: Option<crate::form_book::FormPlan>,
    title: String,
    lang: String,
    universe_id: String,
    book_id: String,
    warnings: BTreeSet<String>,
    dest: PathBuf,
    epub_path: PathBuf,
}

/// The reading half of an EPUB export: resolve the title, persist it on the
/// live book (the one mutation), then read the book and copy its folder to
/// `scratch/book`. Nothing here writes a byte of EPUB. `scratch` must be
/// outside the replica; the caller removes it after [`EpubSnapshot::write`].
pub fn snapshot_epub(
    open: &mut OpenUniverse,
    book_id: &str,
    dest: impl AsRef<Path>,
    language: Option<&str>,
    scratch: impl AsRef<Path>,
) -> Result<EpubSnapshot> {
    let lang = match language {
        Some(raw) => parse_language(raw)?,
        None => None,
    }
    .unwrap_or_else(|| "en".into());
    let book_index = book_index(open, book_id)?;
    let title_for_name = resolved_title(open, book_id)?;
    let stem = epub_file_stem(&open.universe.books, book_index, &title_for_name);
    let book_path = book_at(&open.universe.books, book_index)?.path.clone();
    let dest = dest.as_ref();
    let epub_path = dest.join(format!("{stem}.epub"));
    let root = fs::canonicalize(open.root())?;
    if dest_inside_replica(&root, &epub_path)? {
        return Err(Error::PathEscape(dest.display().to_string()));
    }

    let title = sync_book_title(open, book_id)?;
    let project_root = open.jail.resolve(&book_path)?;
    let project = NwProject::open(&project_root)?;
    let mut plan = crate::form_book::plan_for(open, book_id)?;
    let mut form_notes: Vec<String> = Vec::new();
    let shaped = match plan.as_mut() {
        Some(p) => {
            let (proj, notes) = crate::form_book::shape_for(open, book_id, p, &project)?;
            form_notes = notes;
            Some(proj)
        }
        None => None,
    };
    let mut project = shaped.unwrap_or(project);
    let book = &book_at(&open.universe.books, book_index)?;
    let universe_id = open.universe.id.clone();
    let id_for_uuid = book.id.clone();
    let mut warnings = BTreeSet::new();
    warnings.extend(form_notes.drain(..));
    // Pictures are the only files the build reads after this point.
    let copy = scratch.as_ref().join("book");
    crate::export::copy_tree(&project_root, &copy, |_| false)?;
    project.root = copy;
    Ok(EpubSnapshot {
        project,
        plan,
        title,
        lang,
        universe_id,
        book_id: id_for_uuid,
        warnings,
        dest: dest.to_path_buf(),
        epub_path,
    })
}

impl EpubSnapshot {
    /// Build the package and write the `.epub`. Reads only the snapshot.
    pub fn write(self) -> Result<EpubWritten> {
        let Self {
            project,
            plan,
            title,
            lang,
            universe_id,
            book_id,
            mut warnings,
            dest,
            epub_path,
        } = self;
        let edition = Edition {
            title: &title,
            lang: &lang,
            universe_id: &universe_id,
            book_id: &book_id,
        };
        let pieces = PieceSink::new();
        let look = BookLook {
            pieces: &pieces,
            form: plan.as_ref(),
        };
        let built = build_package(&project, &edition, &look, &mut warnings)?;
        fs::create_dir_all(&dest)?;
        write_epub(&epub_path, &built.files)?;
        Ok(EpubWritten {
            epub: epub_path,
            warnings: warnings.into_iter().collect(),
        })
    }
}

fn book_index(open: &OpenUniverse, book_id: &str) -> Result<usize> {
    open.universe
        .books
        .iter()
        .position(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))
}

/// `{stem}.epub`. `title` is the name export will
/// print, which can be ahead of `books[].title` until that field is saved.
///
/// The stem is the same slug a new book would get from this title. Two books
/// whose titles slugify the same way get `-` plus the folder slug so one
/// export does not overwrite the other. The folder itself is not renamed.
pub(crate) fn epub_file_stem(books: &[aa_ipc::BookRef], index: usize, title: &str) -> String {
    let Some(book) = books.get(index) else {
        return slugify(title).unwrap_or_else(|_| "book".into());
    };
    let slug = &book.slug;
    let preferred = slugify(title).unwrap_or_else(|_| slug.clone());
    let preferred_of = |book: &aa_ipc::BookRef| -> String {
        slugify(&book.title).unwrap_or_else(|_| book.slug.clone())
    };
    let taken = |skip: usize, stem: &str| {
        books
            .iter()
            .enumerate()
            .any(|(i, book)| i != skip && preferred_of(book) == stem)
    };
    if !taken(index, &preferred) {
        return preferred;
    }
    let qualified = format!("{preferred}-{slug}");
    if taken(index, &qualified) {
        format!("{qualified}-{}", book.id)
    } else {
        qualified
    }
}

/// Title to print. When the Novel root and the title page were both renamed
/// and `books[].title` was left behind, the agreed outline name wins.
pub(crate) fn package_title(stored: &str, project: &NwProject) -> String {
    let stored = stored.trim();
    if let Some(agreed) = agreed_root_and_title_page(project) {
        if agreed != stored {
            return agreed;
        }
    }
    if stored.is_empty() {
        "Untitled".to_string()
    } else {
        stored.to_string()
    }
}

fn agreed_root_and_title_page(project: &NwProject) -> Option<String> {
    let root = project
        .tree
        .items
        .iter()
        .find(|item| item.item_type == ItemType::Root && item.class == ItemClass::Novel)?;
    let root_name = root.name.trim();
    if root_name.is_empty() {
        return None;
    }
    let handle = title_file(project, &root.handle)?;
    let heading = first_heading_text(body_of(project, &handle))?;
    if heading == root_name {
        Some(root_name.to_string())
    } else {
        None
    }
}

fn first_heading_text(body: &str) -> Option<String> {
    for line in body.split('\n') {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() || crate::prose::is_meta(trimmed) {
            continue;
        }
        let Some((_, text)) = heading_level(trimmed) else {
            continue;
        };
        let plain = text.trim();
        if !plain.is_empty() {
            return Some(plain.to_string());
        }
    }
    None
}

pub(crate) fn resolved_title(open: &OpenUniverse, book_id: &str) -> Result<String> {
    let book_index = book_index(open, book_id)?;
    let stored = book_at(&open.universe.books, book_index)?.title.clone();
    let project_root = open
        .jail
        .resolve(&book_at(&open.universe.books, book_index)?.path)?;
    let project = NwProject::open(&project_root)?;
    Ok(package_title(&stored, &project))
}

/// Persist the package title onto the book and `<project><name>`.
pub(crate) fn sync_book_title(open: &mut OpenUniverse, book_id: &str) -> Result<String> {
    let book_index = book_index(open, book_id)?;
    let stored = book_at(&open.universe.books, book_index)?.title.clone();
    let book_path = book_at(&open.universe.books, book_index)?.path.clone();
    let project_root = open.jail.resolve(&book_path)?;
    let mut project = NwProject::open(&project_root)?;
    let title = package_title(&stored, &project);
    let project_name = project.tree.project.name.as_deref().map(str::trim);
    if project_name != Some(title.as_str()) {
        project.set_project_name(&title)?;
    }
    if book_at(&open.universe.books, book_index)?.title != title {
        book_at_mut(&mut open.universe.books, book_index)?.title = title.clone();
        open.universe.updated_at = Some(rfc3339_now());
        save_doc(open.root(), &open.universe)?;
    }
    Ok(title)
}

fn write_epub(path: &Path, files: &[(String, Vec<u8>)]) -> Result<()> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("mimetype", stored).map_err(zip_err)?;
        zip.write_all(b"application/epub+zip")?;
        for (name, bytes) in files {
            zip.start_file(name, deflated).map_err(zip_err)?;
            zip.write_all(bytes)?;
        }
        zip.finish().map_err(zip_err)?;
    }
    nw_format::atomic_write(path, &cursor.into_inner())?;
    Ok(())
}

pub(crate) fn parse_language(raw: &str) -> Result<Option<String>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let mut parts = raw.split('-');
    let primary = parts.next().unwrap_or("");
    let primary_ok = (primary.len() == 2 || primary.len() == 3)
        && primary.chars().all(|c| c.is_ascii_alphabetic());
    let sub_ok = parts.all(|sub| {
        !sub.is_empty() && sub.len() <= 8 && sub.chars().all(|c| c.is_ascii_alphanumeric())
    });
    if !primary_ok || !sub_ok {
        return Err(Error::InvalidLanguage);
    }
    Ok(Some(raw.to_string()))
}

fn uuid_urn(universe_id: &str, book_id: &str) -> String {
    let name = format!("authorassist:{universe_id}:{book_id}");
    let Ok(ns) = Uuid::parse_str(EPUB_NAMESPACE) else {
        return format!("urn:uuid:{name}");
    };
    format!("urn:uuid:{}", Uuid::new_v5(&ns, name.as_bytes()))
}

struct Built {
    files: Vec<(String, Vec<u8>)>,
}

struct Edition<'a> {
    title: &'a str,
    lang: &'a str,
    universe_id: &'a str,
    book_id: &'a str,
}

struct WalkOut<'a> {
    warnings: &'a mut BTreeSet<String>,
    docs: &'a mut Vec<Doc>,
    look: &'a BookLook<'a>,
}

/// Scene pictures and gathered footnotes for one compile.
pub(crate) struct PieceSink {
    pictures: RefCell<Vec<(String, Vec<u8>)>>,
    notes: RefCell<Vec<(u32, String)>>,
    book_notes: RefCell<Vec<(u32, String)>>,
    next_note: RefCell<u32>,
    next_pic: RefCell<u32>,
}

impl PieceSink {
    pub(crate) fn new() -> Self {
        Self {
            pictures: RefCell::new(Vec::new()),
            notes: RefCell::new(Vec::new()),
            book_notes: RefCell::new(Vec::new()),
            next_note: RefCell::new(0),
            next_pic: RefCell::new(0),
        }
    }

    fn take_pictures(&self) -> Vec<(String, Vec<u8>)> {
        self.pictures.borrow().clone()
    }

    /// One sink is reused for print and for the ebook. Each compile starts empty.
    fn reset(&self) {
        self.pictures.borrow_mut().clear();
        self.notes.borrow_mut().clear();
        self.book_notes.borrow_mut().clear();
        *self.next_note.borrow_mut() = 0;
        *self.next_pic.borrow_mut() = 0;
    }
}

/// Pieces and form rules for one compile.
pub(crate) struct BookLook<'a> {
    pub pieces: &'a PieceSink,
    /// Form rules from `work.json` (#162). `None` keeps today's book.
    pub form: Option<&'a crate::form_book::FormPlan>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DocKind {
    Part,
    /// A story folder in a collection written as one: a contents entry.
    Story,
    Chapter,
    Scene,
    Other,
}

struct Doc {
    id: String,
    handle: String,
    href: String,
    title: String,
    kind: DocKind,
    part_of: Option<String>,
    html: String,
}

struct NavNode {
    title: String,
    href: String,
    children: Vec<NavNode>,
}

struct BuiltBody {
    html: String,
    title: String,
}

fn build_package(
    project: &NwProject,
    edition: &Edition<'_>,
    look: &BookLook<'_>,
    warnings: &mut BTreeSet<String>,
) -> Result<Built> {
    look.pieces.reset();
    let title = edition.title;
    let lang = edition.lang;
    let items = &project.tree.items;
    let novel = items
        .iter()
        .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Novel)
        .ok_or_else(|| Error::Format(nw_format::Error::Xml("book has no Novel root".into())))?;
    let title_handle = title_file(project, &novel.handle);
    let mut docs = Vec::new();
    {
        let mut sink = WalkOut {
            warnings,
            docs: &mut docs,
            look,
        };
        for child in children(items, &novel.handle) {
            walk(
                project,
                child,
                &novel.handle,
                title_handle.as_deref(),
                None,
                lang,
                "ebook",
                &mut sink,
            );
        }
    }

    let title_inner = if let Some(handle) = title_handle.as_deref() {
        let item = items.iter().find(|i| i.handle == handle);
        let name = item.map(|i| i.name.as_str()).unwrap_or(title);
        document_body(
            name,
            1,
            body_of(project, handle),
            &project.root,
            "ebook",
            look,
            warnings,
        )
        .html
    } else {
        format!("<h1>{}</h1>\n", xml_escape(title))
    };

    let authors = &project.tree.project.authors;
    let identifier = uuid_urn(edition.universe_id, edition.book_id);
    let modified = rfc3339_now();
    let title_html = xhtml(lang, title, "title", &title_inner);

    retag_stories(&mut docs, look);
    let mut nav_nodes = nav_tree(&docs);
    if look.form.is_some_and(|f| f.short) {
        // A short single work: minimal navigation, one entry.
        nav_nodes.clear();
    }
    if nav_nodes.is_empty() {
        nav_nodes.push(NavNode {
            title: title.to_string(),
            href: "title.xhtml".into(),
            children: Vec::new(),
        });
    }
    push_book_notes(&mut docs, look, lang);
    let nav_html = xhtml(lang, "Contents", "nav", &nav_markup(&nav_nodes));

    let mut manifest = vec![
        man("nav", "nav.xhtml", "application/xhtml+xml", "nav", false),
        man("style", "style.css", "text/css", "", false),
        man(
            "titlepage",
            "title.xhtml",
            "application/xhtml+xml",
            "",
            true,
        ),
    ];
    for doc in &docs {
        manifest.push(man(&doc.id, &doc.href, "application/xhtml+xml", "", true));
    }
    let pictures = look.pieces.take_pictures();
    for (index, (file, _)) in pictures.iter().enumerate() {
        manifest.push(man(
            &format!("pic-{index}"),
            &format!("images/{file}"),
            picture_media(file),
            "",
            false,
        ));
    }

    let opf = content_opf(lang, title, &identifier, authors, &modified, &manifest);
    let mut files = vec![
        (
            "META-INF/container.xml".into(),
            CONTAINER.as_bytes().to_vec(),
        ),
        ("OEBPS/content.opf".into(), opf.into_bytes()),
        ("OEBPS/nav.xhtml".into(), nav_html.into_bytes()),
        ("OEBPS/style.css".into(), CSS.as_bytes().to_vec()),
        ("OEBPS/title.xhtml".into(), title_html.into_bytes()),
    ];
    for doc in docs {
        files.push((format!("OEBPS/{}", doc.href), doc.html.into_bytes()));
    }
    for (file, bytes) in pictures {
        files.push((format!("OEBPS/images/{file}"), bytes));
    }
    Ok(Built { files })
}

struct ManifestItem {
    id: String,
    href: String,
    media_type: &'static str,
    properties: &'static str,
    spine: bool,
}

fn picture_media(file: &str) -> &'static str {
    match file.rsplit('.').next().unwrap_or("") {
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => "image/jpeg",
    }
}

fn push_book_notes(docs: &mut Vec<Doc>, look: &BookLook<'_>, lang: &str) {
    let notes = look
        .pieces
        .book_notes
        .borrow_mut()
        .drain(..)
        .collect::<Vec<_>>();
    if notes.is_empty() {
        return;
    }
    docs.push(Doc {
        id: "notes".into(),
        handle: String::new(),
        href: "notes.xhtml".into(),
        title: "Notes".into(),
        kind: DocKind::Other,
        part_of: None,
        html: xhtml(lang, "Notes", "notes", &notes_section(&notes)),
    });
}

fn man(
    id: &str,
    href: &str,
    media_type: &'static str,
    properties: &'static str,
    spine: bool,
) -> ManifestItem {
    ManifestItem {
        id: id.to_string(),
        href: href.to_string(),
        media_type,
        properties,
        spine,
    }
}

fn title_file(project: &NwProject, novel: &str) -> Option<String> {
    children(&project.tree.items, novel)
        .into_iter()
        .find_map(|item| {
            if item.item_type != ItemType::File
                || item.class != ItemClass::Novel
                || item.layout == Some(ItemLayout::Note)
                || item.active == Some(false)
            {
                return None;
            }
            if heading_rank(item, body_of(project, &item.handle)) == 1 {
                Some(item.handle.clone())
            } else {
                None
            }
        })
}

#[allow(clippy::too_many_arguments)]
fn walk(
    project: &NwProject,
    item: &NwxItem,
    novel: &str,
    title_handle: Option<&str>,
    part_of: Option<&str>,
    lang: &str,
    medium: &str,
    sink: &mut WalkOut<'_>,
) {
    if item.class != ItemClass::Novel {
        return;
    }
    let inactive = item.active == Some(false);
    let note = item.layout == Some(ItemLayout::Note);
    let is_title = title_handle == Some(item.handle.as_str());
    let mut next_part = part_of.map(str::to_string);
    // A document owns the scenes nested under it. Those scenes are part of
    // this spine item, so the walk does not emit them again.
    let mut owns_children = false;
    if !inactive && !note && !is_title {
        if item.item_type == ItemType::Folder && item.parent.as_deref() == Some(novel) {
            let remains = body_remains(project, item, title_handle, None);
            if remains {
                let id = format!("part-{}", item.handle);
                let href = format!("{id}.xhtml");
                let html = xhtml(
                    lang,
                    &item.name,
                    "part",
                    &format!("<h1>{}</h1>\n", xml_escape(&item.name)),
                );
                push_doc(
                    sink,
                    Doc {
                        id,
                        handle: item.handle.clone(),
                        href,
                        title: item.name.clone(),
                        kind: DocKind::Part,
                        part_of: part_of.map(str::to_string),
                        html,
                    },
                );
                next_part = Some(item.handle.clone());
            }
        } else if item.item_type == ItemType::File {
            let rank = heading_rank(item, body_of(project, &item.handle));
            let body = document_body(
                &item.name,
                rank,
                body_of(project, &item.handle),
                &project.root,
                medium,
                sink.look,
                sink.warnings,
            );
            let (kind, class) = match rank {
                2 => (DocKind::Chapter, "chapter"),
                1 => (DocKind::Other, "section"),
                _ => (DocKind::Scene, "scene"),
            };
            let mut inner = body.html;
            inner.push_str(&descendant_html(
                project,
                &item.handle,
                medium,
                None,
                sink.look,
                sink.warnings,
            ));
            append_chapter_notes(&mut inner, sink.look);
            let id = format!("doc-{}", item.handle);
            let href = format!("{id}.xhtml");
            let html = xhtml(lang, &body.title, class, &inner);
            push_doc(
                sink,
                Doc {
                    id,
                    handle: item.handle.clone(),
                    href,
                    title: body.title,
                    kind,
                    part_of: part_of.map(str::to_string),
                    html,
                },
            );
            owns_children = true;
        }
    }
    if owns_children {
        return;
    }
    for child in children(&project.tree.items, &item.handle) {
        walk(
            project,
            child,
            novel,
            title_handle,
            next_part.as_deref(),
            lang,
            medium,
            sink,
        );
    }
}

/// Body HTML of the Novel documents nested under `parent`, in tree order.
/// Folders are transparent. An inactive document is skipped, and its active
/// children are still included.
fn descendant_html(
    project: &NwProject,
    parent: &str,
    medium: &str,
    epigraph: Option<&str>,
    look: &BookLook<'_>,
    warnings: &mut BTreeSet<String>,
) -> String {
    let mut html = String::new();
    for child in children(&project.tree.items, parent) {
        append_descendant(project, child, medium, epigraph, look, warnings, &mut html);
    }
    html
}

fn append_descendant(
    project: &NwProject,
    item: &NwxItem,
    medium: &str,
    epigraph: Option<&str>,
    look: &BookLook<'_>,
    warnings: &mut BTreeSet<String>,
    html: &mut String,
) {
    if item.class != ItemClass::Novel {
        return;
    }
    let inactive = item.active == Some(false);
    let note = item.layout == Some(ItemLayout::Note);
    let is_epigraph = epigraph == Some(item.handle.as_str());
    // Scenes under the epigraph document belong to that page, not the parent.
    if is_epigraph {
        return;
    }
    if !inactive && !note && item.item_type == ItemType::File {
        let rank = heading_rank(item, body_of(project, &item.handle));
        html.push_str(
            &document_body(
                &item.name,
                rank,
                body_of(project, &item.handle),
                &project.root,
                medium,
                look,
                warnings,
            )
            .html,
        );
    }
    for child in children(&project.tree.items, &item.handle) {
        append_descendant(project, child, medium, epigraph, look, warnings, html);
    }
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

fn heading_rank(item: &NwxItem, body: &str) -> u8 {
    let label = item
        .meta
        .heading
        .as_deref()
        .filter(|s| matches!(*s, "H0" | "H1" | "H2" | "H3" | "H4"))
        .unwrap_or_else(|| first_heading(body));
    match label {
        "H1" => 1,
        "H2" => 2,
        "H3" => 3,
        "H4" => 4,
        _ => 0,
    }
}

fn push_doc(sink: &mut WalkOut<'_>, doc: Doc) {
    sink.docs.push(doc);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Align {
    Inherit,
    Left,
    Right,
    Center,
    Justify,
}

enum Raw {
    Head {
        level: u8,
        text: String,
    },
    Para {
        text: String,
        align: Align,
    },
    Break,
    Picture {
        file: String,
        alt: String,
        max_pct: f64,
    },
}

fn parse_raw(
    root: &Path,
    doc_name: &str,
    body: &str,
    medium: &str,
    look: &BookLook<'_>,
    warnings: &mut BTreeSet<String>,
) -> Vec<Raw> {
    let mut raw = Vec::new();
    let footnotes = footnote_lines(body);
    for line in nw_format::unix_newlines(body).lines() {
        let escaped = line.trim_start().starts_with("\\%") || line.trim_start().starts_with("\\@");
        let trimmed = crate::prose::visible_line(line).trim();
        if trimmed.is_empty()
            || (!escaped
                && (crate::prose::is_meta(trimmed)
                    || trimmed.starts_with("%%~")
                    || is_layout_code(trimmed)))
        {
            continue;
        }
        let (aligned, align) = take_align(trimmed);
        // `>> * * * <<` is a break too, centered by hand.
        if is_scene_mark(aligned) {
            raw.push(Raw::Break);
            continue;
        }
        if let Some((level, text)) = heading_level(trimmed) {
            let (plain, extra) =
                line_bits(root, doc_name, text, &footnotes, medium, look, warnings);
            if !plain.trim().is_empty() {
                raw.push(Raw::Head {
                    level,
                    text: plain.trim().to_string(),
                });
            }
            raw.extend(extra);
            continue;
        }
        let (plain, extra) = line_bits(root, doc_name, aligned, &footnotes, medium, look, warnings);
        if !plain.trim().is_empty() {
            raw.push(Raw::Para {
                text: plain.trim().to_string(),
                align,
            });
        }
        raw.extend(extra);
    }
    raw
}

enum Bit {
    Text(String),
    Image { alt: String, src: String },
    Note(String),
}

/// Paragraph text, with pictures and page notes returned beside it.
/// Chapter and book notes are stored on the sink and marked in the text.
fn line_bits(
    root: &Path,
    doc_name: &str,
    input: &str,
    footnotes: &BTreeMap<String, String>,
    medium: &str,
    look: &BookLook<'_>,
    warnings: &mut BTreeSet<String>,
) -> (String, Vec<Raw>) {
    let mut text = String::new();
    let mut extra = Vec::new();
    for bit in split_bits(input) {
        match bit {
            Bit::Text(part) => text.push_str(&part),
            Bit::Note(note) => {
                let n = {
                    let mut next = look.pieces.next_note.borrow_mut();
                    *next += 1;
                    *next
                };
                // Older text holds the note itself in the brackets, not a key.
                let note = footnotes.get(&note).cloned().unwrap_or(note);
                // Notes gather at the end of their chapter.
                look.pieces.notes.borrow_mut().push((n, note));
                text.push('\u{E000}');
                text.push_str(&n.to_string());
                text.push('\u{E001}');
            }
            Bit::Image { alt, src } => {
                if let Some(picture) =
                    place_picture(root, doc_name, &alt, &src, medium, look, warnings)
                {
                    extra.push(picture);
                }
            }
        }
    }
    (text, extra)
}

fn place_picture(
    root: &Path,
    doc_name: &str,
    alt: &str,
    src: &str,
    medium: &str,
    look: &BookLook<'_>,
    warnings: &mut BTreeSet<String>,
) -> Option<Raw> {
    let Some(path) = picture_path(root, src) else {
        warnings.insert(format!(
            "Picture in {doc_name} was left out of the {medium}."
        ));
        return None;
    };
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(src);
    let len = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    if len > PICTURE_BYTE_LIMIT {
        warnings.insert(format!(
            "Picture {name} is larger than 4 MB and was left out of the {medium}."
        ));
        return None;
    }
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let ext = match ext.as_str() {
        "jpg" | "jpeg" => "jpg",
        "png" | "gif" | "webp" => ext.as_str(),
        _ => {
            warnings.insert(format!(
                "Picture in {doc_name} was left out of the {medium}."
            ));
            return None;
        }
    };
    let Ok(bytes) = fs::read(&path) else {
        warnings.insert(format!(
            "Picture in {doc_name} was left out of the {medium}."
        ));
        return None;
    };
    let mut next = look.pieces.next_pic.borrow_mut();
    *next += 1;
    let file = format!("pic-{}.{ext}", *next);
    drop(next);
    look.pieces
        .pictures
        .borrow_mut()
        .push((file.clone(), bytes));
    Some(Raw::Picture {
        file,
        alt: alt.to_string(),
        max_pct: 100.0,
    })
}

fn picture_path(root: &Path, src: &str) -> Option<PathBuf> {
    let src = src.trim();
    if src.is_empty() || src.contains("://") {
        return None;
    }
    let rel = Path::new(src);
    if rel.is_absolute()
        || rel
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let file = root.join(rel).canonicalize().ok()?;
    file.starts_with(&root).then_some(file)
}

fn split_bits(input: &str) -> Vec<Bit> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut i = 0;
    while let Some(ch) = chars.get(i).copied() {
        if ch == '!' && chars.get(i + 1).copied() == Some('[') {
            if let Some((alt, src, end)) = markdown_image_at(&chars, i) {
                push_bit_text(&mut out, &mut buf);
                out.push(Bit::Image { alt, src });
                i = end;
                continue;
            }
        }
        if ch == '[' {
            let rest: String = chars.get(i..).unwrap_or(&[]).iter().collect();
            let lower = rest.to_ascii_lowercase();
            if lower.starts_with("[footnote:") {
                if let Some(end) = rest.find(']') {
                    let note = rest
                        .get("[footnote:".len()..end)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    push_bit_text(&mut out, &mut buf);
                    if !note.is_empty() {
                        out.push(Bit::Note(note));
                    }
                    i += rest.get(..=end).unwrap_or(&rest).chars().count();
                    continue;
                }
            }
            if lower.starts_with("[image:") || lower.starts_with("[img:") {
                if let Some(end) = rest.find(']') {
                    let tag = if lower.starts_with("[image:") {
                        "[image:".len()
                    } else {
                        "[img:".len()
                    };
                    let src = rest.get(tag..end).unwrap_or("").trim().to_string();
                    push_bit_text(&mut out, &mut buf);
                    if !src.is_empty() {
                        out.push(Bit::Image {
                            alt: String::new(),
                            src,
                        });
                    }
                    i += rest.get(..=end).unwrap_or(&rest).chars().count();
                    continue;
                }
            }
        }
        buf.push(ch);
        i += 1;
    }
    push_bit_text(&mut out, &mut buf);
    out
}

fn push_bit_text(out: &mut Vec<Bit>, buf: &mut String) {
    if !buf.is_empty() {
        out.push(Bit::Text(std::mem::take(buf)));
    }
}

fn markdown_image_at(chars: &[char], start: usize) -> Option<(String, String, usize)> {
    let end = markdown_image_end(chars, start)?;
    let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
    let alt_end = slice.find(']')?;
    let open = slice.find('(')?;
    let close = slice.rfind(')')?;
    if close <= open {
        return None;
    }
    let src = slice.get(open + 1..close).unwrap_or("").trim().to_string();
    if src.is_empty() {
        return None;
    }
    Some((slice.get(2..alt_end).unwrap_or("").to_string(), src, end))
}

fn picture_html(file: &str, alt: &str, max_pct: f64) -> String {
    let width = if max_pct.is_finite() { max_pct } else { 100.0 };
    format!(
        "<figure class=\"scene-picture\"><img src=\"images/{file}\" alt=\"{}\" data-max=\"{width}\" style=\"max-width:{width}%;height:auto\"/></figure>\n",
        xml_escape(alt)
    )
}

fn paint_note_marks(html: &str) -> String {
    let chars: Vec<char> = html.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while let Some(ch) = chars.get(i).copied() {
        if ch == '\u{E000}' {
            let mut j = i + 1;
            let mut n = String::new();
            while j < chars.len() && chars.get(j).copied() != Some('\u{E001}') && n.len() < 8 {
                let Some(mark) = chars.get(j).copied() else {
                    break;
                };
                n.push(mark);
                j += 1;
            }
            if chars.get(j).copied() == Some('\u{E001}') && !n.is_empty() {
                out.push_str(&format!("<sup class=\"note-ref\">{n}</sup>"));
                i = j + 1;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn notes_section(notes: &[(u32, String)]) -> String {
    if notes.is_empty() {
        return String::new();
    }
    let mut html = String::from("<h2 class=\"notes\">Notes</h2>\n");
    for (n, text) in notes {
        html.push_str(&format!("<p class=\"note\">{n}. {}</p>\n", markup(text)));
    }
    html
}

fn append_chapter_notes(inner: &mut String, look: &BookLook<'_>) {
    let notes = look.pieces.notes.borrow_mut().drain(..).collect::<Vec<_>>();
    inner.push_str(&notes_section(&notes));
}

fn is_scene_mark(line: &str) -> bool {
    let t = line.trim();
    t == "#" || is_break(t)
}

fn take_align(line: &str) -> (&str, Align) {
    let t = line.trim();
    if let Some((inner, mark)) = split_marks(t) {
        let align = match mark {
            Mark::Center => Align::Center,
            Mark::Right => Align::Right,
            Mark::Left => Align::Left,
            Mark::Indent => Align::Inherit,
        };
        return (inner, align);
    }
    for (mark, align) in [
        ("><", Align::Center),
        ("<>", Align::Justify),
        (">>", Align::Right),
    ] {
        if let Some(rest) = t.strip_suffix(mark) {
            let rest = rest.trim_end();
            if !rest.is_empty() {
                return (rest, align);
            }
        }
    }
    for (mark, align) in [
        ("><", Align::Center),
        ("<>", Align::Justify),
        ("<<", Align::Left),
    ] {
        if let Some(rest) = t.strip_prefix(mark) {
            let rest = rest.trim_start();
            if !rest.is_empty() {
                return (rest, align);
            }
        }
    }
    (t, Align::Inherit)
}

fn document_body(
    name: &str,
    rank: u8,
    body: &str,
    root: &Path,
    medium: &str,
    look: &BookLook<'_>,
    warnings: &mut BTreeSet<String>,
) -> BuiltBody {
    let mut raw = parse_raw(root, name, body, medium, look, warnings);
    if !raw.iter().any(|piece| matches!(piece, Raw::Head { .. })) {
        let level = match rank {
            1 => 1,
            2 => 2,
            4 => 4,
            _ => 3,
        };
        raw.insert(
            0,
            Raw::Head {
                level,
                text: name.to_string(),
            },
        );
    }
    let title = raw
        .iter()
        .find_map(|piece| match piece {
            Raw::Head { text, .. } => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_else(|| name.to_string());
    let mut html = String::new();
    // A break is written only once something follows it, and never right
    // under a heading.
    let mut after_heading = true;
    let mut pending_break = false;
    for piece in raw {
        if !matches!(piece, Raw::Break) {
            if std::mem::take(&mut pending_break) {
                html.push_str("<p class=\"scene-break\">* * *</p>\n");
            }
            after_heading = matches!(piece, Raw::Head { .. });
        }
        match piece {
            Raw::Head { level, text } => {
                let tag = match level {
                    1 => "h1",
                    2 => "h2",
                    3 => "h3",
                    _ => "h4",
                };
                html.push_str(&format!(
                    "<{tag}>{}</{tag}>\n",
                    paint_note_marks(&markup(&text))
                ));
            }
            Raw::Para { text, align } => {
                let inner = paint_note_marks(&markup(&text));
                let html_para = match align {
                    Align::Inherit => format!("<p>{inner}</p>\n"),
                    Align::Left => {
                        format!("<p class=\"align-left\" style=\"text-align:left\">{inner}</p>\n")
                    }
                    Align::Right => {
                        format!("<p class=\"align-right\" style=\"text-align:right\">{inner}</p>\n")
                    }
                    Align::Center => format!(
                        "<p class=\"align-center\" style=\"text-align:center\">{inner}</p>\n"
                    ),
                    Align::Justify => format!(
                        "<p class=\"align-justify\" style=\"text-align:justify\">{inner}</p>\n"
                    ),
                };
                html.push_str(&html_para);
            }
            Raw::Break => pending_break = !after_heading,
            Raw::Picture { file, alt, max_pct } => {
                html.push_str(&picture_html(&file, &alt, max_pct));
            }
        }
    }
    BuiltBody { html, title }
}

fn heading_level(line: &str) -> Option<(u8, &str)> {
    let t = line.trim_start();
    for (n, marks) in [(4u8, "####"), (3, "###"), (2, "##"), (1, "#")] {
        let Some(rest) = t.strip_prefix(marks) else {
            continue;
        };
        let rest = rest.strip_prefix('!').unwrap_or(rest);
        if rest.is_empty() || rest.starts_with([' ', '\t']) {
            return Some((n, rest.trim()));
        }
        return None;
    }
    None
}

fn markdown_image_end(chars: &[char], start: usize) -> Option<usize> {
    let mut i = start + 2;
    while chars.get(i).is_some_and(|ch| *ch != ']') {
        i += 1;
    }
    chars.get(i)?;
    i += 1;
    if chars.get(i).copied() != Some('(') {
        return None;
    }
    i += 1;
    while chars.get(i).is_some_and(|ch| *ch != ')') {
        i += 1;
    }
    chars.get(i)?;
    Some(i + 1)
}

/// Text with its emphasis as XHTML. Struck words are omitted.
fn markup(text: &str) -> String {
    let mut out = String::new();
    let (mut bold, mut italic) = (false, false);
    let runs = prose::inline(text);
    let kept = runs.iter().filter(|run| !run.strike);
    for (text, b, i) in kept
        .map(|run| (run.text.as_str(), run.bold, run.italic))
        .chain([("", false, false)])
    {
        // `<em>` sits inside `<strong>`, so the tags always nest.
        if italic && (!i || b != bold) {
            out.push_str("</em>");
            italic = false;
        }
        if b != bold {
            out.push_str(if b { "<strong>" } else { "</strong>" });
            bold = b;
        }
        if i && !italic {
            out.push_str("<em>");
            italic = true;
        }
        out.push_str(&xml_escape(text));
    }
    out
}

/// Story folders of a collection written as one become `Story` contents
/// entries instead of acts.
fn retag_stories(docs: &mut [Doc], look: &BookLook<'_>) {
    let Some(plan) = look.form else {
        return;
    };
    for doc in docs.iter_mut() {
        if doc.kind == DocKind::Part && plan.stories.contains(&doc.handle) {
            doc.kind = DocKind::Story;
        }
    }
}

fn nav_tree(docs: &[Doc]) -> Vec<NavNode> {
    let mut roots = Vec::new();
    let mut current: Option<NavNode> = None;
    let mut current_handle: Option<String> = None;
    for doc in docs {
        match doc.kind {
            DocKind::Part | DocKind::Story => {
                if let Some(node) = current.take() {
                    roots.push(node);
                }
                current_handle = Some(doc.id.trim_start_matches("part-").to_string());
                current = Some(NavNode {
                    title: doc.title.clone(),
                    href: doc.href.clone(),
                    children: Vec::new(),
                });
            }
            DocKind::Chapter => {
                let node = NavNode {
                    title: doc.title.clone(),
                    href: doc.href.clone(),
                    children: Vec::new(),
                };
                let inside = doc.part_of.is_some() && doc.part_of == current_handle;
                if inside {
                    if let Some(part) = current.as_mut() {
                        part.children.push(node);
                        continue;
                    }
                }
                if let Some(part) = current.take() {
                    roots.push(part);
                    current_handle = None;
                }
                roots.push(node);
            }
            DocKind::Scene | DocKind::Other => {}
        }
    }
    if let Some(part) = current {
        roots.push(part);
    }
    roots
}

fn nav_markup(nodes: &[NavNode]) -> String {
    let mut ol = String::new();
    write_ol(&mut ol, nodes);
    format!("<nav epub:type=\"toc\" id=\"toc\">\n<h1>Contents</h1>\n{ol}</nav>\n")
}

fn write_ol(out: &mut String, nodes: &[NavNode]) {
    if nodes.is_empty() {
        return;
    }
    out.push_str("<ol>\n");
    for node in nodes {
        out.push_str("<li><a href=\"");
        out.push_str(&xml_escape(&node.href));
        out.push_str("\">");
        out.push_str(&xml_escape(&node.title));
        out.push_str("</a>");
        write_ol(out, &node.children);
        out.push_str("</li>\n");
    }
    out.push_str("</ol>\n");
}

fn content_opf(
    lang: &str,
    title: &str,
    identifier: &str,
    authors: &[String],
    modified: &str,
    items: &[ManifestItem],
) -> String {
    let mut meta = format!(
        "    <dc:identifier id=\"pub-id\">{}</dc:identifier>\n    <dc:title>{}</dc:title>\n    <dc:language>{}</dc:language>\n",
        xml_escape(identifier),
        xml_escape(title),
        xml_escape(lang)
    );
    for author in authors {
        let author = author.trim();
        if author.is_empty() {
            continue;
        }
        meta.push_str(&format!(
            "    <dc:creator>{}</dc:creator>\n",
            xml_escape(author)
        ));
    }
    meta.push_str(&format!(
        "    <meta property=\"dcterms:modified\">{modified}</meta>\n"
    ));
    meta.push_str("    <meta property=\"rendition:layout\">reflowable</meta>\n");

    let mut manifest = String::new();
    let mut spine = String::new();
    for item in items {
        let props = if item.properties.is_empty() {
            String::new()
        } else {
            format!(" properties=\"{}\"", item.properties)
        };
        manifest.push_str(&format!(
            "    <item id=\"{}\" href=\"{}\" media-type=\"{}\"{props}/>\n",
            xml_escape(&item.id),
            xml_escape(&item.href),
            item.media_type
        ));
        if item.spine {
            spine.push_str(&format!(
                "    <itemref idref=\"{}\"/>\n",
                xml_escape(&item.id)
            ));
        }
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"pub-id\" xml:lang=\"{lang}\" prefix=\"rendition: http://www.idpf.org/vocab/rendition/#\">\n\
         <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n{meta}</metadata>\n\
         <manifest>\n{manifest}</manifest>\n\
         <spine>\n{spine}</spine>\n\
         </package>\n",
        lang = xml_escape(lang)
    )
}

fn xhtml(lang: &str, title: &str, class: &str, inner: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\" lang=\"{lang}\">\n\
         <head>\n<title>{title}</title>\n\
         <link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n\
         </head>\n\
         <body class=\"{class}\">\n{inner}</body>\n</html>\n",
        lang = xml_escape(lang),
        title = xml_escape(title)
    )
}

fn xml_escape(s: &str) -> String {
    nw_format::xml_escape(s)
}

const CONTAINER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n\
  <rootfiles>\n\
    <rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\n\
  </rootfiles>\n\
</container>\n";

const CSS: &str = "\
body { font-family: Georgia, \"Liberation Serif\", serif; line-height: 1.45; margin: 1em; }\n\
body.part, body.chapter, body.title, body.copyright { break-before: page; page-break-before: always; }\n\
h1, h2 { text-align: center; font-weight: normal; }\n\
p { margin: 0 0 0.8em; }\n\
span.dropcap { float: left; font-size: 2.7em; line-height: 0.82; padding-right: 0.08em; }\n\
span.sc { font-variant: small-caps; letter-spacing: 0.04em; }\n\
p.scene-break { text-align: center; margin: 1.2em 0; }\n\
figure.scene-picture { margin: 0.8em 0; text-align: center; }\n\
figure.scene-picture img { height: auto; }\n\
h2.notes { font-weight: normal; }\n\
p.note { margin: 0 0 0.8em; }\n\
sup.note-ref { font-size: 0.75em; }\n\
p.align-left { text-align: left; }\n\
p.align-right { text-align: right; }\n\
p.align-center { text-align: center; }\n\
p.align-justify { text-align: justify; }\n\
";

fn zip_err(e: zip::result::ZipError) -> Error {
    Error::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        e.to_string(),
    ))
}

/// A root folder still has something to print when a file under it is not the
/// title page and not the epigraph document. Scenes under the epigraph document
/// ride on that page, so they do not keep an empty act sheet in the body.
fn body_remains(
    project: &NwProject,
    item: &NwxItem,
    title_handle: Option<&str>,
    epigraph: Option<&str>,
) -> bool {
    if item.class != ItemClass::Novel {
        return false;
    }
    if title_handle == Some(item.handle.as_str()) || epigraph == Some(item.handle.as_str()) {
        return false;
    }
    let inactive = item.active == Some(false);
    let note = item.layout == Some(ItemLayout::Note);
    if !inactive && !note && item.item_type == ItemType::File {
        return true;
    }
    children(&project.tree.items, &item.handle)
        .into_iter()
        .any(|child| body_remains(project, child, title_handle, epigraph))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::interchange::{export_text, InterchangeFormat};
    use crate::open::{close, create as create_universe};
    use aa_ipc::ItemCreate;
    use nw_format::NwProject;
    use std::fs::File;
    use std::io::Read;
    use std::time::{SystemTime, UNIX_EPOCH};
    use zip::ZipArchive;

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-epub-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_body(open: &mut OpenUniverse, rel: &str, body: &str) {
        let hash = crate::nwd::read_nwd(open, rel).unwrap().hash;
        crate::nwd::write_nwd(open, rel, body, &hash, false).unwrap();
    }

    #[test]
    fn text_after_a_note_with_curly_quotes_survives() {
        for tag in [
            "[footnote:\u{201c}neap\u{201d} tide]",
            "[image:caf\u{e9}.png]",
        ] {
            let bits = split_bits(&format!("Low water.{tag} Then the tide came in."));
            let last = bits.iter().rev().find_map(|bit| match bit {
                Bit::Text(text) => Some(text.as_str()),
                _ => None,
            });
            assert_eq!(last, Some(" Then the tide came in."), "{tag}");
        }
    }

    #[test]
    fn alignment_markers_follow_novelwriter() {
        let cases = [
            (">> text <<", "text", Align::Center),
            (">> text", "text", Align::Right),
            ("text <<", "text", Align::Left),
            ("> text <", "text", Align::Inherit),
            ("> text", "text", Align::Inherit),
            ("text <", "text", Align::Inherit),
            (">< text", "text", Align::Center),
            ("text ><", "text", Align::Center),
            ("<> text", "text", Align::Justify),
            ("text <>", "text", Align::Justify),
            ("text >>", "text", Align::Right),
            ("<< text", "text", Align::Left),
            ("a < b and b > a", "a < b and b > a", Align::Inherit),
            (">", ">", Align::Inherit),
            ("<<", "<<", Align::Inherit),
        ];
        for (line, text, align) in cases {
            let (got, got_align) = take_align(line);
            assert_eq!(got, text, "{line}");
            assert!(got_align == align, "{line}");
        }
    }

    /// The XHTML of the one chapter in a new book whose scene holds `body`.
    fn chapter_of(body: &str) -> String {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let book = create_book(&mut uni, "Book 1", "").unwrap();
        let tree = crate::items::tree(&uni, &book.id).unwrap();
        let scene = tree
            .iter()
            .find(|i| i.heading.as_deref() == Some("H3"))
            .unwrap();
        write_body(&mut uni, scene.rel.as_deref().unwrap(), body);

        let written = export_epub(&mut uni, &book.id, parent.join("out"), None).unwrap();
        let files = unzip(&written.epub);
        let opf = std::str::from_utf8(files.get("OEBPS/content.opf").unwrap()).unwrap();
        let hrefs = spine_hrefs(opf);
        let chapter = String::from_utf8(files[&format!("OEBPS/{}", hrefs[1])].clone()).unwrap();
        run_epubcheck(&written.epub);
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
        chapter
    }

    const BREAK: &str = "<p class=\"scene-break\">* * *</p>";

    #[test]
    fn a_scene_break_between_paragraphs_shows_once() {
        for mark in ["***", "* * *", "---", "****", "#", ">> * * * <<", ">> # <<"] {
            let xhtml = chapter_of(&format!("### Scene\n\nBefore.\n\n{mark}\n\nAfter.\n"));
            assert_eq!(xhtml.matches(BREAK).count(), 1, "{mark}");
            assert!(xhtml.contains(&format!("<p>Before.</p>\n{BREAK}\n<p>After.</p>")));
        }
    }

    #[test]
    fn a_leading_doubled_or_trailing_break_adds_nothing() {
        let xhtml = chapter_of("### Scene\n\n***\n\nBefore.\n\n***\n---\n\nAfter.\n\n***\n");
        assert_eq!(xhtml.matches(BREAK).count(), 1);
        assert!(xhtml.contains(&format!("<p>Before.</p>\n{BREAK}\n<p>After.</p>")));
    }

    #[test]
    fn layout_codes_are_not_printed() {
        let xhtml = chapter_of(
            "### Scene\n\n[NewPage]\n[new page]\n[vspace]\n[VSpace:2]\n\nText.\n\n[vspace:2] stays here.\n",
        );
        let lower = xhtml.to_ascii_lowercase();
        assert!(!lower.contains("newpage") && !lower.contains("new page"));
        assert!(xhtml.contains("<p>Text.</p>"));
        assert_eq!(lower.matches("vspace").count(), 1);
    }

    #[test]
    fn a_footnote_key_prints_its_footnote_line() {
        let xhtml = chapter_of(
            "### Scene\n\nLow water.[footnote:fa1b]\n\n%footnote.fa1b: The neap tide.\n",
        );
        assert!(xhtml.contains("<p class=\"note\">1. The neap tide.</p>"));
        assert!(!xhtml.contains("fa1b"));
    }

    #[test]
    fn a_footnote_without_a_footnote_line_prints_its_brackets() {
        let xhtml = chapter_of(
            "### Scene\n\nLow water.[footnote:Neap tide] High.[footnote:FA1B]\n\n%Footnote.fa1b: Other.\n",
        );
        assert!(xhtml.contains("<p class=\"note\">1. Neap tide</p>"));
        assert!(xhtml.contains("<p class=\"note\">2. FA1B</p>"));
    }

    #[test]
    fn shortcodes_become_emphasis() {
        assert_eq!(markup("[b]a[/b]"), "<strong>a</strong>");
        assert_eq!(markup("[i]a[/i] [u]b[/u]"), "<em>a</em> <em>b</em>");
        assert_eq!(markup("a [s]gone[/s]b"), "a b");
        assert_eq!(markup("[b][i]a[/i][/b]"), "<strong><em>a</em></strong>");
        assert_eq!(markup("**a _b_** c"), "<strong>a <em>b</em></strong> c");
        // Crossed marks still close in order, so the page is valid.
        for (crossed, html) in [
            ("[b][i]a[/b][/i]", "<strong><em>a</em></strong>"),
            ("**a *b** c*", "<strong>a <em>b</em></strong><em> c</em>"),
            ("_a [b]b_ c[/b]", "<em>a </em><strong><em>b</em> c</strong>"),
        ] {
            assert_eq!(markup(crossed), html);
        }
        assert_eq!(markup("*a ~~b* c~~ d"), "<em>a </em> d");
        for lone in ["[b]a", "a[/b]", "[s]a", "[i]a[/u]"] {
            assert_eq!(markup(lone), lone);
        }
    }

    #[test]
    fn emphasis_reads_the_same_as_in_the_other_exports() {
        for (line, html) in crate::prose::tests::EMPHASIS {
            assert_eq!(&markup(line), html, "{line}");
        }
    }

    #[test]
    fn export_keeps_a_nested_scene_inside_its_chapter() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember").unwrap();
        let book = create_book(&mut uni, "Book 1", "").unwrap();
        let tree = crate::items::tree(&uni, &book.id).unwrap();
        let scene = tree
            .iter()
            .find(|i| i.heading.as_deref() == Some("H3"))
            .unwrap();
        write_body(
            &mut uni,
            scene.rel.as_deref().unwrap(),
            "### Scene\n\nThis is a test\n",
        );

        let written = export_epub(&mut uni, &book.id, parent.join("out"), None).unwrap();
        let files = unzip(&written.epub);
        let opf = std::str::from_utf8(files.get("OEBPS/content.opf").unwrap()).unwrap();
        let hrefs = spine_hrefs(opf);
        assert_eq!(hrefs[0], "title.xhtml");
        assert_eq!(
            hrefs.len(),
            2,
            "title, then the chapter with its scene inside"
        );
        let chapter =
            std::str::from_utf8(files.get(&format!("OEBPS/{}", hrefs[1])).unwrap()).unwrap();
        assert!(chapter.contains("class=\"chapter\""));
        assert!(chapter.contains("<h2>Chapter</h2>"));
        assert!(chapter.contains("<h3>Scene</h3>"));
        assert!(chapter.contains("<p>This is a test</p>"));
        assert!(!files.contains_key(&format!("OEBPS/doc-{}.xhtml", scene.handle)));
        let nav = std::str::from_utf8(files.get("OEBPS/nav.xhtml").unwrap()).unwrap();
        assert!(nav.contains(">Chapter</a>"));
        assert!(!nav.contains(">Scene</a>"));
        let title_page = std::str::from_utf8(files.get("OEBPS/title.xhtml").unwrap()).unwrap();
        assert!(title_page.contains("<h1>Book 1</h1>"));
        run_epubcheck(&written.epub);

        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn export_writes_a_reading_copy_without_touching_the_project() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Ember Sea").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let tree = crate::items::tree(&uni, &book.id).unwrap();
        let root = tree
            .iter()
            .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
            .unwrap()
            .handle
            .clone();
        let title = tree
            .iter()
            .find(|i| i.heading.as_deref() == Some("H1"))
            .unwrap()
            .clone();
        let chapter = tree
            .iter()
            .find(|i| i.heading.as_deref() == Some("H2"))
            .unwrap()
            .clone();
        let scene = tree
            .iter()
            .find(|i| i.heading.as_deref() == Some("H3"))
            .unwrap()
            .clone();
        crate::items::rename_item(&mut uni, &book.id, &chapter.handle, "Harbor", false).unwrap();
        crate::items::rename_item(&mut uni, &book.id, &scene.handle, "Night watch", false).unwrap();
        write_body(
            &mut uni,
            title.rel.as_deref().unwrap(),
            "# The Wake\n\nA novel\n",
        );
        write_body(
            &mut uni,
            chapter.rel.as_deref().unwrap(),
            "\
## Harbor

The *emphasis* was **strong**.

%Synopsis: secret synopsis
% a comment
@char: Mara
%%~name: leaked header

>> The quay held.

She saw ![pier](media/pier.jpg) and [image:dock].
",
        );
        write_body(
            &mut uni,
            scene.rel.as_deref().unwrap(),
            "### Night watch\n\nOnly the lamps.\n",
        );

        let note = crate::items::create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(root.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("NOTE".into()),
                name: "Research note".into(),
                heading: Some("H3".into()),
            },
            false,
        )
        .unwrap();
        write_body(
            &mut uni,
            note.rel.as_deref().unwrap(),
            "### Research note\n\nDo not export this note.\n",
        );
        let skip = crate::items::create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(root.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Skip me".into(),
                heading: Some("H2".into()),
            },
            false,
        )
        .unwrap();
        write_body(
            &mut uni,
            skip.rel.as_deref().unwrap(),
            "## Skip me\n\nThis must not appear.\n",
        );
        let cut = crate::items::create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(root.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Cut scene".into(),
                heading: Some("H3".into()),
            },
            false,
        )
        .unwrap();
        write_body(
            &mut uni,
            cut.rel.as_deref().unwrap(),
            "### Cut scene\n\nThis was cut.\n",
        );
        crate::items::delete_item(&mut uni, &book.id, &cut.handle, false).unwrap();

        let act = crate::items::create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(root.clone()),
                item_type: "FOLDER".into(),
                class: "NOVEL".into(),
                layout: None,
                name: "The Crossing".into(),
                heading: None,
            },
            false,
        )
        .unwrap();
        let second = crate::items::create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(act.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Second Watch".into(),
                heading: Some("H2".into()),
            },
            false,
        )
        .unwrap();
        write_body(
            &mut uni,
            second.rel.as_deref().unwrap(),
            "## Second Watch\n\nThe second chapter.\n",
        );
        let pocket = crate::items::create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(act.handle.clone()),
                item_type: "FOLDER".into(),
                class: "NOVEL".into(),
                layout: None,
                name: "Pocket".into(),
                heading: None,
            },
            false,
        )
        .unwrap();
        let lamp = crate::items::create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(pocket.handle),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Lamplight".into(),
                heading: Some("H3".into()),
            },
            false,
        )
        .unwrap();
        write_body(
            &mut uni,
            lamp.rel.as_deref().unwrap(),
            "### Lamplight\n\nA lamp in the pocket.\n",
        );

        let nwx_path = uni.root().join("books/the-wake/nwProject.nwx");
        let mut nwx = fs::read_to_string(&nwx_path).unwrap();
        nwx = nwx.replacen(
            "  </project>",
            "    <author>Ada Quinn</author>\n  </project>",
            1,
        );
        nwx = nwx.replace(
            "active=\"yes\">Skip me</name>",
            "active=\"no\">Skip me</name>",
        );
        fs::write(&nwx_path, &nwx).unwrap();
        let nwx_bytes = fs::read(&nwx_path).unwrap();

        let replica = uni.root().to_path_buf();
        let err = export_epub(&mut uni, &book.id, &replica, None).unwrap_err();
        assert!(matches!(err, Error::PathEscape(_)));
        assert!(matches!(
            export_epub(&mut uni, &book.id, parent.join("bad"), Some("English")).unwrap_err(),
            Error::InvalidLanguage
        ));

        let dest = parent.join("out");
        let written = export_epub(&mut uni, &book.id, &dest, None).unwrap();
        assert_eq!(written.epub, dest.join("the-wake.epub"));
        assert!(written
            .warnings
            .iter()
            .any(|w| w.contains("Harbor") && w.contains("left out")));
        assert_eq!(fs::read(&nwx_path).unwrap(), nwx_bytes);
        let universe_before = fs::read(uni.root().join("universe.json")).unwrap();

        let md = export_text(
            &uni,
            InterchangeFormat::Md,
            dest.join("still.md"),
            &[format!("book:{}", book.id)],
        )
        .unwrap();
        let md_text = fs::read_to_string(md).unwrap();
        assert!(md_text.contains("secret synopsis"));
        assert!(md_text.contains("**strong**"));

        let files = unzip(&written.epub);
        assert_eq!(
            files.get("mimetype").map(Vec::as_slice),
            Some(b"application/epub+zip".as_slice())
        );
        let opf = std::str::from_utf8(files.get("OEBPS/content.opf").unwrap()).unwrap();
        assert!(opf.contains("version=\"3.0\""));
        assert!(opf.contains("<dc:title>The Wake</dc:title>"));
        assert!(opf.contains("<dc:language>en</dc:language>"));
        assert!(opf.contains("<dc:creator>Ada Quinn</dc:creator>"));
        let ident = identifier_of(opf);
        assert!(ident.starts_with("urn:uuid:"));
        assert!(!opf.contains("isbn"));
        assert!(opf.contains("rendition:layout\">reflowable"));
        assert!(opf.contains("properties=\"nav\""));
        assert!(!opf.contains("cover-image"));
        assert!(!opf.contains("<script"));
        assert!(!files.contains_key("OEBPS/copyright.xhtml"));
        assert!(!files.contains_key("OEBPS/cover.xhtml"));
        assert!(!files.contains_key("OEBPS/images/cover.jpg"));
        let hrefs = spine_hrefs(opf);
        assert_eq!(hrefs[0], "title.xhtml");
        let spine_text = hrefs
            .iter()
            .map(|href| {
                std::str::from_utf8(files.get(&format!("OEBPS/{href}")).unwrap())
                    .unwrap()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n");
        let harbor_at = spine_text.find("Harbor").unwrap();
        let night_at = spine_text.find("Night watch").unwrap();
        let crossing_at = spine_text.find("The Crossing").unwrap();
        let second_at = spine_text.find("Second Watch").unwrap();
        let lamp_at = spine_text.find("Lamplight").unwrap();
        assert!(harbor_at < night_at && night_at < crossing_at && crossing_at < second_at);
        assert!(second_at < lamp_at);
        assert!(spine_text.contains("<em>emphasis</em>"));
        assert!(spine_text.contains("<strong>strong</strong>"));
        assert!(spine_text.contains("The quay held."));
        assert!(!spine_text.contains(">>"));
        assert!(!spine_text.contains("secret synopsis"));
        assert!(!spine_text.contains("@char"));
        assert!(!spine_text.contains("leaked header"));
        assert!(!spine_text.contains("This must not appear"));
        assert!(!spine_text.contains("Do not export this note"));
        assert!(!spine_text.contains("This was cut"));
        assert!(!spine_text.contains("![pier]"));
        assert!(!spine_text.contains("[image:"));
        assert!(!spine_text.contains("<script"));
        assert!(!spine_text.contains("All rights reserved."));
        let nav = std::str::from_utf8(files.get("OEBPS/nav.xhtml").unwrap()).unwrap();
        assert!(nav.contains("epub:type=\"toc\""));
        assert!(nav.contains(">Harbor</a>"));
        assert!(nav.contains(">The Crossing</a>"));
        assert!(nav.contains(">Second Watch</a>"));
        let crossing = nav.find(">The Crossing</a>").unwrap();
        let second = nav.find(">Second Watch</a>").unwrap();
        assert!(crossing < second);
        assert!(nav[crossing..second].contains("<ol>"));
        assert!(!nav.contains("Night watch"));
        assert!(!nav.contains("Lamplight"));
        assert!(!nav.contains("Pocket"));
        assert!(!nav.contains("page"));
        assert!(!nav.to_ascii_lowercase().contains("page"));

        run_epubcheck(&written.epub);

        // A language given for one export is used for that file and not stored.
        let tagged = export_epub(&mut uni, &book.id, parent.join("tagged"), Some("en-US")).unwrap();
        let tagged_files = unzip(&tagged.epub);
        let tagged_opf =
            std::str::from_utf8(tagged_files.get("OEBPS/content.opf").unwrap()).unwrap();
        assert!(tagged_opf.contains("<dc:language>en-US</dc:language>"));
        assert_eq!(identifier_of(tagged_opf), ident);
        assert_eq!(
            fs::read(uni.root().join("universe.json")).unwrap(),
            universe_before
        );
        assert_eq!(fs::read(&nwx_path).unwrap(), nwx_bytes);

        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn renamed_outline_title_is_what_export_uses() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Shelf").unwrap();
        let book = create_book(&mut uni, "Untitled", "").unwrap();
        assert_eq!(book.slug, "untitled");
        let rows = crate::items::tree(&uni, &book.id).unwrap();
        let root = rows
            .iter()
            .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
            .unwrap()
            .clone();
        let title_item = rows
            .iter()
            .find(|i| i.heading.as_deref() == Some("H1"))
            .unwrap()
            .clone();
        let chapter = rows
            .iter()
            .find(|i| i.heading.as_deref() == Some("H2"))
            .unwrap()
            .clone();
        write_body(&mut uni, title_item.rel.as_deref().unwrap(), "# Book 1\n");
        let project_root = uni.root().join(&book.path);
        let mut project = NwProject::open(&project_root).unwrap();
        project.tree.rename_item(&root.handle, "Book 1").unwrap();
        project
            .tree
            .rename_item(&title_item.handle, "Book 1")
            .unwrap();
        project.save().unwrap();
        assert_eq!(uni.universe.books[0].title, "Untitled");
        assert_eq!(
            NwProject::open(&project_root)
                .unwrap()
                .tree
                .project
                .name
                .as_deref(),
            Some("Untitled")
        );

        let dest = parent.join("out");
        let written = export_epub(&mut uni, &book.id, &dest, None).unwrap();
        assert_eq!(written.epub, dest.join("book-1.epub"));
        assert_eq!(uni.universe.books[0].title, "Book 1");
        assert_eq!(uni.universe.books[0].slug, "untitled");
        assert_eq!(uni.universe.books[0].path, "books/untitled");
        assert_eq!(
            NwProject::open(&project_root)
                .unwrap()
                .tree
                .project
                .name
                .as_deref(),
            Some("Book 1")
        );
        let files = unzip(&written.epub);
        let opf = std::str::from_utf8(files.get("OEBPS/content.opf").unwrap()).unwrap();
        assert!(opf.contains("<dc:title>Book 1</dc:title>"));
        assert!(!opf.contains("Untitled"));
        let title_page = std::str::from_utf8(files.get("OEBPS/title.xhtml").unwrap()).unwrap();
        assert!(title_page.contains("Book 1"));
        assert!(!title_page.contains("Untitled"));

        crate::items::rename_item(&mut uni, &book.id, &chapter.handle, "Harbor", false).unwrap();
        assert_eq!(uni.universe.books[0].title, "Book 1");
        assert_eq!(
            NwProject::open(&project_root)
                .unwrap()
                .tree
                .project
                .name
                .as_deref(),
            Some("Book 1")
        );

        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    fn ref_book(id: &str, slug: &str, title: &str) -> aa_ipc::BookRef {
        aa_ipc::BookRef {
            id: id.into(),
            slug: slug.into(),
            title: title.into(),
            order: 0,
            path: format!("books/{slug}"),
            extra: Default::default(),
        }
    }

    #[test]
    fn epub_file_stem_follows_the_title_and_keeps_two_books_apart() {
        let only = vec![ref_book("UNTITLEDID", "untitled", "Untitled")];
        assert_eq!(epub_file_stem(&only, 0, "Book 1"), "book-1");
        assert_eq!(epub_file_stem(&only, 0, "The Wake"), "the-wake");
        assert_eq!(epub_file_stem(&only, 0, "***"), slugify("***").unwrap());

        let shared = vec![
            ref_book("AAA", "untitled", "Book 1"),
            ref_book("BBB", "book-1", "Book 1"),
        ];
        assert_eq!(epub_file_stem(&shared, 0, "Book 1"), "book-1-untitled");
        assert_eq!(epub_file_stem(&shared, 1, "Book 1"), "book-1-book-1");

        let overlap = vec![
            ref_book("AAA", "notes", "Book 1"),
            ref_book("BBB", "other", "Book 1"),
            ref_book("CCC", "zz", "Book 1 Notes"),
        ];
        assert_eq!(epub_file_stem(&overlap, 0, "Book 1"), "book-1-notes-AAA");
        assert_eq!(epub_file_stem(&overlap, 1, "Book 1"), "book-1-other");
        assert_eq!(epub_file_stem(&overlap, 2, "Book 1 Notes"), "book-1-notes");
    }

    fn unzip(path: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
        let file = File::open(path).unwrap();
        let mut zip = ZipArchive::new(file).unwrap();
        assert_eq!(zip.by_index(0).unwrap().name().unwrap(), "mimetype");
        assert_eq!(
            zip.by_index(0).unwrap().compression(),
            CompressionMethod::Stored
        );
        let mut out = std::collections::BTreeMap::new();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).unwrap();
            out.insert(name, buf);
        }
        out
    }

    fn spine_hrefs(opf: &str) -> Vec<String> {
        let mut id_to_href = std::collections::BTreeMap::new();
        for tag in opf.split("<item ").skip(1) {
            let tag = tag.split_once("/>").map(|(t, _)| t).unwrap_or(tag);
            if tag.contains("itemref") {
                continue;
            }
            let id = attr(tag, "id").unwrap().to_string();
            let href = attr(tag, "href").unwrap().to_string();
            id_to_href.insert(id, href);
        }
        let mut hrefs = Vec::new();
        for tag in opf.split("<itemref ").skip(1) {
            let tag = tag.split_once("/>").map(|(t, _)| t).unwrap_or(tag);
            let id = attr(tag, "idref").unwrap();
            hrefs.push(id_to_href.get(id).unwrap().clone());
        }
        hrefs
    }

    fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
        let key = format!("{name}=\"");
        let i = tag.find(&key)?;
        let rest = &tag[i + key.len()..];
        let end = rest.find('"')?;
        Some(&rest[..end])
    }

    fn identifier_of(opf: &str) -> String {
        let start = opf.find("<dc:identifier").unwrap();
        let rest = &opf[start..];
        let open = rest.find('>').unwrap();
        let close = rest.find("</dc:identifier>").unwrap();
        rest[open + 1..close].to_string()
    }

    fn run_epubcheck(epub: &Path) {
        let jar = std::env::var("EPUBCHECK_JAR").unwrap_or_default();
        if jar.is_empty() || !Path::new(&jar).is_file() {
            if std::env::var("CI").ok().as_deref() == Some("true") {
                panic!("CI requires EPUBCHECK_JAR pointing at epubcheck.jar");
            }
            return;
        }
        let output = std::process::Command::new("java")
            .arg("-jar")
            .arg(&jar)
            .arg(epub)
            .output()
            .expect("java");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "EPUBCheck failed\n{stdout}\n{stderr}"
        );
    }
}
