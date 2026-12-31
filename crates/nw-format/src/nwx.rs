use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::str;

use quick_xml::events::{BytesRef, BytesStart, BytesText, Event};
use quick_xml::Reader;
use quick_xml::XmlVersion;

use crate::error::{Error, Result};
use crate::handle::is_handle;

pub const FILE_VERSION: &str = "1.5";
pub const HEX_VERSION: &str = "0x0";
pub const FILE_REVISION: u32 = 6;

pub fn app_version() -> String {
    format!("AuthorAssist {}", env!("CARGO_PKG_VERSION"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemType {
    Root,
    Folder,
    File,
}

impl ItemType {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ROOT" => Some(Self::Root),
            "FOLDER" => Some(Self::Folder),
            "FILE" => Some(Self::File),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Root => "ROOT",
            Self::Folder => "FOLDER",
            Self::File => "FILE",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemClass {
    Novel,
    Plot,
    Character,
    World,
    Timeline,
    Object,
    Entity,
    Custom,
    Archive,
    Trash,
    Template,
}

impl ItemClass {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "NOVEL" => Some(Self::Novel),
            "PLOT" => Some(Self::Plot),
            "CHARACTER" => Some(Self::Character),
            "WORLD" => Some(Self::World),
            "TIMELINE" => Some(Self::Timeline),
            "OBJECT" => Some(Self::Object),
            "ENTITY" => Some(Self::Entity),
            "CUSTOM" => Some(Self::Custom),
            "ARCHIVE" => Some(Self::Archive),
            "TRASH" => Some(Self::Trash),
            "TEMPLATE" => Some(Self::Template),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Novel => "NOVEL",
            Self::Plot => "PLOT",
            Self::Character => "CHARACTER",
            Self::World => "WORLD",
            Self::Timeline => "TIMELINE",
            Self::Object => "OBJECT",
            Self::Entity => "ENTITY",
            Self::Custom => "CUSTOM",
            Self::Archive => "ARCHIVE",
            Self::Trash => "TRASH",
            Self::Template => "TEMPLATE",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemLayout {
    Document,
    Note,
}

impl ItemLayout {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "DOCUMENT" => Some(Self::Document),
            "NOTE" => Some(Self::Note),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Document => "DOCUMENT",
            Self::Note => "NOTE",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItemMeta {
    pub expanded: Option<bool>,
    pub heading: Option<String>,
    pub char_count: Option<u64>,
    pub word_count: Option<u64>,
    pub para_count: Option<u64>,
    pub cursor_pos: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NwxItem {
    pub handle: String,
    pub parent: Option<String>,
    pub root: Option<String>,
    pub order: i32,
    pub item_type: ItemType,
    pub class: ItemClass,
    pub layout: Option<ItemLayout>,
    pub name: String,
    pub status: Option<String>,
    pub importance: Option<String>,
    pub active: Option<bool>,
    pub meta: ItemMeta,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContentTotals {
    pub items: Option<u32>,
    pub novel_words: Option<u64>,
    pub notes_words: Option<u64>,
    pub novel_chars: Option<u64>,
    pub notes_chars: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProjectMeta {
    pub id: Option<String>,
    pub name: Option<String>,
    pub authors: Vec<String>,
    pub save_count: Option<u32>,
    pub auto_count: Option<u32>,
    pub edit_time: Option<u64>,
}

/// Typed view over `nwProject.nwx`. Raw XML is kept for the PR 2b writer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NwxTree {
    pub raw: String,
    pub app_version: Option<String>,
    pub hex_version: Option<String>,
    pub file_version: String,
    pub file_revision: Option<u32>,
    pub time_stamp: Option<String>,
    pub project: ProjectMeta,
    pub content: ContentTotals,
    pub items: Vec<NwxItem>,
}

impl NwxTree {
    pub fn parse(raw: &str) -> Result<Self> {
        let mut reader = Reader::from_reader(Cursor::new(raw.as_bytes()));
        // 0.41 emits each entity reference as its own event. Trimming every text
        // piece would delete the spaces around `&amp;`. Trim the finished value.
        reader.config_mut().trim_text(false);

        let mut buf = Vec::new();
        let mut app_version = None;
        let mut hex_version = None;
        let mut file_version = None;
        let mut file_revision = None;
        let mut time_stamp = None;
        let mut project = ProjectMeta::default();
        let mut content = ContentTotals::default();
        let mut items = Vec::new();

        let mut in_project = false;
        let mut in_content = false;
        let mut current_item: Option<NwxItem> = None;
        let mut current_child: Option<String> = None;
        let mut text_buf = String::new();
        let mut seen_root = false;

        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => {
                    start_tag(
                        &e,
                        &mut seen_root,
                        &mut app_version,
                        &mut hex_version,
                        &mut file_version,
                        &mut file_revision,
                        &mut time_stamp,
                        &mut project,
                        &mut content,
                        &mut in_project,
                        &mut in_content,
                        &mut current_item,
                        &mut current_child,
                        &mut text_buf,
                    )?;
                }
                Ok(Event::Empty(e)) => {
                    start_tag(
                        &e,
                        &mut seen_root,
                        &mut app_version,
                        &mut hex_version,
                        &mut file_version,
                        &mut file_revision,
                        &mut time_stamp,
                        &mut project,
                        &mut content,
                        &mut in_project,
                        &mut in_content,
                        &mut current_item,
                        &mut current_child,
                        &mut text_buf,
                    )?;
                    let name = qname(&e);
                    if name == "item" {
                        if let Some(item) = current_item.take() {
                            items.push(item);
                        }
                    }
                    if current_child.as_deref() == Some(name.as_str()) {
                        current_child = None;
                    }
                }
                Ok(Event::Text(t)) => push_text(&mut text_buf, &t)?,
                Ok(Event::GeneralRef(r)) => push_ref(&mut text_buf, &r)?,
                Ok(Event::End(e)) => {
                    let name = e.local_name().as_ref().to_string();
                    match name.as_str() {
                        "project" => in_project = false,
                        "content" => in_content = false,
                        "item" => {
                            if let Some(item) = current_item.take() {
                                items.push(item);
                            }
                        }
                        "name" => {
                            let value = text_buf.trim().to_string();
                            if let Some(item) = current_item.as_mut() {
                                item.name = value;
                            } else if in_project {
                                project.name = Some(value);
                            }
                            current_child = None;
                        }
                        "author" if in_project => {
                            let value = text_buf.trim();
                            if !value.is_empty() {
                                project.authors.push(value.to_string());
                            }
                            current_child = None;
                        }
                        _ => {
                            if current_child.as_deref() == Some(name.as_str()) {
                                current_child = None;
                            }
                        }
                    }
                    text_buf.clear();
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(Error::Xml(e.to_string())),
                _ => {}
            }
            buf.clear();
        }

        if !seen_root {
            return Err(Error::NotNwx);
        }
        let file_version =
            file_version.ok_or_else(|| Error::UnsupportedFileVersion(String::new()))?;
        if file_version != FILE_VERSION {
            return Err(Error::UnsupportedFileVersion(file_version));
        }

        Ok(Self {
            raw: raw.to_string(),
            app_version,
            hex_version,
            file_version,
            file_revision,
            time_stamp,
            project,
            content,
            items,
        })
    }

    pub fn read_file(path: impl AsRef<Path>) -> Result<Self> {
        let raw = fs::read_to_string(path)?;
        Self::parse(&raw)
    }

    pub fn item(&self, handle: &str) -> Option<&NwxItem> {
        self.items.iter().find(|i| i.handle == handle)
    }

    pub fn write_file(&self, path: impl AsRef<Path>) -> Result<()> {
        crate::atomic::atomic_write_str(path, &self.raw)?;
        Ok(())
    }

    pub fn rename_item(&mut self, handle: &str, name: &str) -> Result<()> {
        let raw = crate::xml_store::set_item_name(&self.raw, handle, name)?;
        self.apply_raw(raw)
    }

    pub fn set_project_name(&mut self, name: &str) -> Result<()> {
        let raw = crate::xml_store::set_project_name(&self.raw, name)?;
        self.apply_raw(raw)
    }

    /// Update `timeStamp` and increment `saveCount`. Does not change
    /// `appVersion` / `hexVersion` on imported files.
    pub fn touch_save(&mut self, timestamp: &str) -> Result<()> {
        let raw = crate::xml_store::set_root_attr(&self.raw, "timeStamp", timestamp)?;
        let raw = crate::xml_store::bump_project_save_count(&raw)?;
        self.apply_raw(raw)
    }

    pub fn set_file_counts(
        &mut self,
        handle: &str,
        counts: crate::count::TextCounts,
        heading: &str,
    ) -> Result<()> {
        let chars = counts.chars.to_string();
        let words = counts.words.to_string();
        let paras = counts.paras.to_string();
        let raw = crate::xml_store::set_item_meta_attrs(
            &self.raw,
            handle,
            &[
                ("charCount", &chars),
                ("wordCount", &words),
                ("paraCount", &paras),
                ("heading", heading),
            ],
        )?;
        self.apply_raw(raw)
    }

    pub fn set_content_totals(&mut self, totals: &ContentTotals) -> Result<()> {
        let raw = crate::xml_store::set_content_totals(
            &self.raw,
            totals.items.unwrap_or(self.items.len() as u32),
            totals.novel_words.unwrap_or(0),
            totals.notes_words.unwrap_or(0),
            totals.novel_chars.unwrap_or(0),
            totals.notes_chars.unwrap_or(0),
        )?;
        self.apply_raw(raw)
    }

    pub fn recompute_content_totals(&self) -> ContentTotals {
        recompute_content_totals(&self.items)
    }

    /// `set_file_counts` then `set_content_totals`, with one parse instead of two.
    /// Both are string edits on `raw` (unrelated bytes stay); the totals are
    /// computed from the items with `handle`'s new counts applied.
    pub(crate) fn set_file_counts_and_totals(
        &mut self,
        handle: &str,
        counts: crate::count::TextCounts,
        heading: &str,
    ) -> Result<()> {
        let chars = counts.chars.to_string();
        let words = counts.words.to_string();
        let paras = counts.paras.to_string();
        let mut items = self.items.clone();
        if let Some(item) = items.iter_mut().find(|i| i.handle == handle) {
            item.meta.char_count = Some(counts.chars);
            item.meta.word_count = Some(counts.words);
            item.meta.para_count = Some(counts.paras);
            item.meta.heading = Some(heading.to_string());
        }
        let totals = recompute_content_totals(&items);
        let raw = crate::xml_store::set_item_meta_attrs(
            &self.raw,
            handle,
            &[
                ("charCount", &chars),
                ("wordCount", &words),
                ("paraCount", &paras),
                ("heading", heading),
            ],
        )?;
        let raw = crate::xml_store::set_content_totals(
            &raw,
            totals.items.unwrap_or(items.len() as u32),
            totals.novel_words.unwrap_or(0),
            totals.notes_words.unwrap_or(0),
            totals.novel_chars.unwrap_or(0),
            totals.notes_chars.unwrap_or(0),
        )?;
        self.apply_raw(raw)
    }

    pub(crate) fn apply_raw(&mut self, raw: String) -> Result<()> {
        #[cfg(test)]
        APPLY_RAW_CALLS.with(|c| c.set(c.get() + 1));
        *self = Self::parse(&raw)?;
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    /// Per-thread count of `apply_raw` calls (each one a full nwx parse).
    pub(crate) static APPLY_RAW_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Debug, Clone)]
pub struct ItemSpec {
    pub parent: Option<String>,
    pub item_type: ItemType,
    pub class: ItemClass,
    pub layout: Option<ItemLayout>,
    pub name: String,
    /// Seed heading for a new FILE (`H1` title, `H2` chapter, `H3` scene). Ignored for ROOT/FOLDER.
    pub heading: Option<String>,
}

pub fn format_item_xml(
    handle: &str,
    root: &str,
    order: i32,
    spec: &ItemSpec,
    counts: Option<(crate::count::TextCounts, &str)>,
) -> String {
    let parent = spec.parent.as_deref().unwrap_or("None");
    let mut out = format!(
        "    <item handle=\"{handle}\" parent=\"{parent}\" root=\"{root}\" order=\"{order}\" type=\"{}\" class=\"{}\"",
        spec.item_type.as_str(),
        spec.class.as_str()
    );
    if spec.item_type == ItemType::File {
        let layout = spec.layout.unwrap_or(ItemLayout::Document).as_str();
        out.push_str(" layout=\"");
        out.push_str(layout);
        out.push('"');
    }
    out.push_str(">\n");
    if spec.item_type == ItemType::File {
        let (c, heading) = counts.unwrap_or((crate::count::TextCounts::default(), "H3"));
        out.push_str(&format!(
            "      <meta heading=\"{heading}\" charCount=\"{}\" wordCount=\"{}\" paraCount=\"{}\" cursorPos=\"0\"/>\n",
            c.chars, c.words, c.paras
        ));
    } else {
        out.push_str("      <meta expanded=\"yes\"/>\n");
    }
    let active = if spec.item_type == ItemType::File {
        " active=\"yes\""
    } else {
        ""
    };
    out.push_str(&format!(
        "      <name status=\"s000001\" import=\"i000001\"{active}>{}</name>\n",
        crate::xml_store::xml_escape(&spec.name)
    ));
    out.push_str("    </item>");
    out
}

pub fn recompute_content_totals(items: &[NwxItem]) -> ContentTotals {
    let mut novel_words = 0u64;
    let mut notes_words = 0u64;
    let mut novel_chars = 0u64;
    let mut notes_chars = 0u64;
    for item in items {
        match item.layout {
            Some(ItemLayout::Note) => {
                notes_words += item.meta.word_count.unwrap_or(0);
                notes_chars += item.meta.char_count.unwrap_or(0);
            }
            Some(ItemLayout::Document) => {
                novel_words += item.meta.word_count.unwrap_or(0);
                novel_chars += item.meta.char_count.unwrap_or(0);
            }
            None => {}
        }
    }
    ContentTotals {
        items: Some(items.len() as u32),
        novel_words: Some(novel_words),
        notes_words: Some(notes_words),
        novel_chars: Some(novel_chars),
        notes_chars: Some(notes_chars),
    }
}

#[allow(clippy::too_many_arguments)]
fn start_tag(
    e: &BytesStart<'_>,
    seen_root: &mut bool,
    app_version: &mut Option<String>,
    hex_version: &mut Option<String>,
    file_version: &mut Option<String>,
    file_revision: &mut Option<u32>,
    time_stamp: &mut Option<String>,
    project: &mut ProjectMeta,
    content: &mut ContentTotals,
    in_project: &mut bool,
    in_content: &mut bool,
    current_item: &mut Option<NwxItem>,
    current_child: &mut Option<String>,
    text_buf: &mut String,
) -> Result<()> {
    let name = qname(e);
    match name.as_str() {
        "novelWriterXML" => {
            *seen_root = true;
            let a = attrs(e)?;
            *app_version = a.get("appVersion").cloned();
            *hex_version = a.get("hexVersion").cloned();
            *file_version = a.get("fileVersion").cloned();
            *file_revision = a.get("fileRevision").and_then(|s| s.parse().ok());
            *time_stamp = a.get("timeStamp").cloned();
        }
        "project" if !*in_content => {
            *in_project = true;
            let a = attrs(e)?;
            project.id = a.get("id").cloned();
            project.save_count = a.get("saveCount").and_then(|s| s.parse().ok());
            project.auto_count = a.get("autoCount").and_then(|s| s.parse().ok());
            project.edit_time = a.get("editTime").and_then(|s| s.parse().ok());
        }
        "content" => {
            *in_content = true;
            let a = attrs(e)?;
            content.items = a.get("items").and_then(|s| s.parse().ok());
            content.novel_words = a.get("novelWords").and_then(|s| s.parse().ok());
            content.notes_words = a.get("notesWords").and_then(|s| s.parse().ok());
            content.novel_chars = a.get("novelChars").and_then(|s| s.parse().ok());
            content.notes_chars = a.get("notesChars").and_then(|s| s.parse().ok());
        }
        "item" if *in_content => {
            *current_item = Some(parse_item_start(e)?);
            *current_child = None;
        }
        "name" | "meta" | "author" | "title" => {
            *current_child = Some(name.clone());
            text_buf.clear();
            if name == "name" || name == "meta" {
                if let Some(item) = current_item.as_mut() {
                    apply_name_or_meta(item, &name, e)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn qname(e: &BytesStart<'_>) -> String {
    e.local_name().as_ref().to_string()
}

fn attrs(e: &BytesStart<'_>) -> Result<HashMap<String, String>> {
    let mut map = HashMap::new();
    for attr in e.attributes() {
        let attr = attr.map_err(|e| Error::Xml(e.to_string()))?;
        let key = attr.key.local_name().as_ref().to_string();
        let value = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|e| Error::Xml(e.to_string()))?
            .into_owned();
        map.insert(key, value);
    }
    Ok(map)
}

fn push_text(buf: &mut String, text: &BytesText<'_>) -> Result<()> {
    buf.push_str(text);
    Ok(())
}

fn push_ref(buf: &mut String, reference: &BytesRef<'_>) -> Result<()> {
    if let Some(ch) = reference
        .resolve_char_ref()
        .map_err(|e| Error::Xml(e.to_string()))?
    {
        buf.push(ch);
        return Ok(());
    }
    let name = reference.as_ref();
    match quick_xml::escape::resolve_predefined_entity(name) {
        Some(value) => {
            buf.push_str(value);
            Ok(())
        }
        None => Err(Error::Xml(format!("unknown entity &{name};"))),
    }
}

fn parse_yes_no(raw: &str) -> Option<bool> {
    match raw {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

fn parse_item_start(e: &BytesStart<'_>) -> Result<NwxItem> {
    let a = attrs(e)?;
    let handle = a
        .get("handle")
        .cloned()
        .ok_or_else(|| Error::Xml("item missing handle".into()))?;
    if !is_handle(&handle) {
        return Err(Error::InvalidHandle(handle));
    }
    let parent = a.get("parent").cloned().filter(|p| p != "None");
    let item_type = a
        .get("type")
        .and_then(|t| ItemType::parse(t))
        .ok_or_else(|| Error::Xml(format!("unknown item type on {handle}")))?;
    let class = a
        .get("class")
        .and_then(|c| ItemClass::parse(c))
        .ok_or_else(|| Error::Xml(format!("unknown item class on {handle}")))?;
    let layout = a.get("layout").and_then(|l| ItemLayout::parse(l));
    Ok(NwxItem {
        handle,
        parent,
        root: a.get("root").cloned().filter(|r| r != "None"),
        order: a.get("order").and_then(|s| s.parse().ok()).unwrap_or(0),
        item_type,
        class,
        layout,
        name: String::new(),
        status: None,
        importance: None,
        active: None,
        meta: ItemMeta::default(),
    })
}

fn apply_name_or_meta(item: &mut NwxItem, tag: &str, e: &BytesStart<'_>) -> Result<()> {
    let a = attrs(e)?;
    if tag == "name" {
        item.status = a.get("status").cloned();
        item.importance = a.get("import").cloned();
        item.active = a.get("active").and_then(|s| parse_yes_no(s));
    } else if tag == "meta" {
        item.meta.expanded = a.get("expanded").and_then(|s| parse_yes_no(s));
        item.meta.heading = a.get("heading").cloned();
        item.meta.char_count = a.get("charCount").and_then(|s| s.parse().ok());
        item.meta.word_count = a.get("wordCount").and_then(|s| s.parse().ok());
        item.meta.para_count = a.get("paraCount").and_then(|s| s.parse().ok());
        item.meta.cursor_pos = a.get("cursorPos").and_then(|s| s.parse().ok());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keep_escaped_ampersands() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<novelWriterXML fileVersion="1.5" hexVersion="0x0" fileRevision="6">
<project><name>A &amp; B</name><author> Tom &#38; Ann </author></project>
<content>
<item handle="aaaaaaaaaaaaa" parent="None" type="ROOT" class="NOVEL"><name>Tom &amp; Jerry</name></item>
</content>
</novelWriterXML>
"#;
        let tree = NwxTree::parse(xml).unwrap();
        assert_eq!(tree.project.name.as_deref(), Some("A & B"));
        assert_eq!(tree.project.authors, vec!["Tom & Ann".to_string()]);
        assert_eq!(tree.items[0].name, "Tom & Jerry");
    }
}
