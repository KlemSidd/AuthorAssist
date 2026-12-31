//! IDML for InDesign, Affinity Publisher, and DesignCraft (#564).
//!
//! The book is one threaded story (`book_flow`) in one text frame on the
//! first page, so the writer flows it into their own layout. Each paragraph
//! carries the style of its structural role, named as in the Word export,
//! and emphasis is a character style. The page size comes from the Export
//! window and is not stored on the book.
//!
//! The package is written with `craft-idml` (storytold/craft-libs).

use std::path::Path;

use craft_idml::model::{
    default_languages, LayerColorValue, LayerValues, PathGeometry, SectionValues, StoryPreference,
};
use craft_idml::value::{escape_id, num};
use craft_idml::{
    designmap_include, designmap_root, designmap_xml, part_root, part_xml, prop, with_props, El,
    Node, CONTAINER_XML,
};
use serde::{Deserialize, Serialize};

use crate::book_flow::{
    run_style, Flow, Role, BOLD_ITALIC_STYLE, BOLD_STYLE, ITALIC_STYLE, STRIKE_STYLE,
};
use crate::error::{Error, Result};

/// The trim size of the document's pages, in inches.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageSize {
    pub width_in: f64,
    pub height_in: f64,
}

impl Default for PageSize {
    /// 6 × 9 in, the common trade paperback.
    fn default() -> Self {
        PageSize {
            width_in: 6.0,
            height_in: 9.0,
        }
    }
}

/// The smallest and largest side a page may have, in inches.
pub const PAGE_SIDE_MIN_IN: f64 = 2.0;
pub const PAGE_SIDE_MAX_IN: f64 = 24.0;

impl PageSize {
    /// Refuses a side that is not a number or is outside 2–24 in.
    pub fn check(self) -> Result<Self> {
        let ok = |v: f64| v.is_finite() && (PAGE_SIDE_MIN_IN..=PAGE_SIDE_MAX_IN).contains(&v);
        if ok(self.width_in) && ok(self.height_in) {
            Ok(self)
        } else {
            Err(Error::InvalidPageSize)
        }
    }

    fn points(self) -> (f64, f64) {
        (self.width_in * 72.0, self.height_in * 72.0)
    }
}

/// Margins in points: top, bottom, inside, outside.
const MARGINS: (f64, f64, f64, f64) = (54.0, 54.0, 54.0, 36.0);

const STORY: &str = "u_story";
const LAYER: &str = "u_layer";
const MASTER: &str = "u_master";
const SPREAD: &str = "u_spread";
const PAGE: &str = "u_page";
const FRAME: &str = "u_frame";

const NO_PARA: &str = "ParagraphStyle/$ID/[No paragraph style]";
const BASIC_PARA: &str = "ParagraphStyle/$ID/NormalParagraphStyle";
const FOOTNOTE_PARA: &str = "Footnote Text";
const NO_CHAR: &str = "CharacterStyle/$ID/[No character style]";
const TEXT_FRAME_STYLE: &str = "ObjectStyle/$ID/[Normal Text Frame]";

/// The `Self` id of a paragraph style named by a role.
pub fn paragraph_style_id(name: &str) -> String {
    format!("ParagraphStyle/{}", escape_id(name))
}

/// The `Self` id of a character style.
pub fn character_style_id(name: &str) -> String {
    format!("CharacterStyle/{}", escape_id(name))
}

pub fn write(dest: &Path, flow: &Flow, title: &str, page: PageSize) -> Result<()> {
    let bytes = package(flow, title, page.check()?)?;
    // Temp then rename: a link planted at `dest` is replaced, never followed.
    nw_format::atomic_write(dest, &bytes)?;
    Ok(())
}

/// The IDML package as bytes.
pub fn package(flow: &Flow, title: &str, page: PageSize) -> Result<Vec<u8>> {
    let story_part = format!("Stories/Story_{STORY}.xml");
    let master_part = format!("MasterSpreads/MasterSpread_{MASTER}.xml");
    let spread_part = format!("Spreads/Spread_{SPREAD}.xml");
    let parts: Vec<(String, Vec<u8>)> = vec![
        (
            "META-INF/container.xml".into(),
            CONTAINER_XML.as_bytes().to_vec(),
        ),
        (
            "designmap.xml".into(),
            designmap(title, &master_part, &spread_part, &story_part),
        ),
        ("Resources/Graphic.xml".into(), part_xml(&graphic())),
        ("Resources/Fonts.xml".into(), part_xml(&part_root("Fonts"))),
        (
            "Resources/Styles.xml".into(),
            part_xml(&styles(has_notes(flow))),
        ),
        (
            "Resources/Preferences.xml".into(),
            part_xml(&preferences(page)),
        ),
        (master_part, part_xml(&master_spread(page))),
        (spread_part, part_xml(&spread(page))),
        (story_part, part_xml(&story(flow))),
    ];
    craft_idml::write_package(&parts).map_err(|e| Error::Io(std::io::Error::other(e.to_string())))
}

fn designmap(title: &str, master: &str, spread: &str, story: &str) -> Vec<u8> {
    let name = format!("{}.indd", title.trim());
    let mut root = designmap_root("d", STORY, &name, "0 0", LAYER);
    for lang in default_languages() {
        root.push(lang);
    }
    root.push(designmap_include("Graphic", "Resources/Graphic.xml"));
    root.push(designmap_include("Fonts", "Resources/Fonts.xml"));
    root.push(designmap_include("Styles", "Resources/Styles.xml"));
    root.push(designmap_include(
        "Preferences",
        "Resources/Preferences.xml",
    ));
    root.push(
        LayerValues {
            self_id: LAYER.into(),
            name: "Layer 1".into(),
            visible: true,
            locked: false,
            ignore_wrap: false,
            show_guides: true,
            lock_guides: false,
            printable: true,
            color: LayerColorValue::Named("LightBlue".into()),
        }
        .to_el(),
    );
    root.push(designmap_include("MasterSpread", master));
    root.push(designmap_include("Spread", spread));
    root.push(
        SectionValues {
            self_id: "u_section".into(),
            length: 1,
            name: String::new(),
            continue_numbering: false,
            include_section_prefix: false,
            page_number_start: Some(1),
            marker: String::new(),
            page_start: PAGE.into(),
            section_prefix: String::new(),
            alternate_layout: None,
            page_number_style: "Arabic".into(),
        }
        .to_el(),
    );
    root.push(designmap_include("Story", story));
    designmap_xml(&root)
}

fn graphic() -> El {
    let color = |id: &str, name: &str, model: &str, value: &str, special: &str| {
        El::new("Color")
            .with_attr("Self", id)
            .with_attr("Model", model)
            .with_attr("Space", "CMYK")
            .with_attr("ColorValue", value)
            .with_attr("ColorOverride", special)
            .with_attr("AlternateSpace", "NoAlternateColor")
            .with_attr("AlternateColorValue", "")
            .with_attr("Name", name)
            .with_attr("ColorEditable", "false")
            .with_attr("ColorRemovable", "false")
            .with_attr("Visible", "true")
            .with_attr("SwatchCreatorID", "7937")
    };
    part_root("Graphic")
        .with_child(color(
            "Color/Black",
            "Black",
            "Process",
            "0 0 0 100",
            "Specialblack",
        ))
        .with_child(color(
            "Color/Paper",
            "Paper",
            "Process",
            "0 0 0 0",
            "Specialpaper",
        ))
        .with_child(color(
            "Color/Registration",
            "Registration",
            "Registration",
            "100 100 100 100",
            "Specialregistration",
        ))
        .with_child(
            El::new("Swatch")
                .with_attr("Self", "Swatch/None")
                .with_attr("Name", "None")
                .with_attr("ColorEditable", "false")
                .with_attr("ColorRemovable", "false")
                .with_attr("Visible", "true")
                .with_attr("SwatchCreatorID", "7937"),
        )
}

/// Paragraph attributes of each role's style, as (attribute, value).
fn role_attrs(role: Role) -> Vec<(&'static str, &'static str)> {
    let heading = |size: &'static str, before: &'static str| {
        vec![
            ("PointSize", size),
            ("Justification", "CenterAlign"),
            ("SpaceBefore", before),
            ("SpaceAfter", "36"),
            ("StartParagraph", "NextPage"),
            ("KeepWithNext", "2"),
            ("Hyphenation", "false"),
        ]
    };
    match role {
        Role::BookTitle => heading("26", "144"),
        Role::PartTitle => heading("20", "144"),
        Role::ChapterTitle | Role::FrontMatterHeading | Role::BackMatterHeading => {
            heading("16", "72")
        }
        Role::ChapterSubtitle => vec![
            ("Justification", "CenterAlign"),
            ("SpaceAfter", "36"),
            ("KeepWithNext", "2"),
            ("FontStyle", "Italic"),
            ("Hyphenation", "false"),
        ],
        Role::SceneBreak => vec![
            ("Justification", "CenterAlign"),
            ("SpaceBefore", "12"),
            ("SpaceAfter", "12"),
            ("KeepWithNext", "2"),
        ],
        Role::FirstParagraph => vec![("FirstLineIndent", "0")],
        Role::Body => vec![("FirstLineIndent", "18")],
        Role::Epigraph => vec![
            ("LeftIndent", "36"),
            ("RightIndent", "36"),
            ("SpaceAfter", "12"),
            ("FontStyle", "Italic"),
        ],
        Role::BlockQuote => vec![
            ("LeftIndent", "36"),
            ("RightIndent", "36"),
            ("SpaceBefore", "6"),
            ("SpaceAfter", "6"),
        ],
    }
}

fn next_style(role: Role) -> Role {
    match role {
        Role::FirstParagraph | Role::Body | Role::BlockQuote => Role::Body,
        _ => Role::FirstParagraph,
    }
}

fn has_notes(flow: &Flow) -> bool {
    flow.paras
        .iter()
        .flat_map(|p| p.lines.iter().flatten())
        .any(|run| run.note.is_some())
}

fn styles(notes: bool) -> El {
    let mut chars = El::new("RootCharacterStyleGroup").with_attr("Self", "u_chars");
    chars.push(
        El::new("CharacterStyle")
            .with_attr("Self", NO_CHAR)
            .with_attr("Imported", "false")
            .with_attr("Name", "$ID/[No character style]"),
    );
    for (name, attrs) in [
        (ITALIC_STYLE, vec![("FontStyle", "Italic")]),
        (BOLD_STYLE, vec![("FontStyle", "Bold")]),
        (BOLD_ITALIC_STYLE, vec![("FontStyle", "Bold Italic")]),
        (STRIKE_STYLE, vec![("StrikeThru", "true")]),
    ] {
        let mut el = El::new("CharacterStyle")
            .with_attr("Self", character_style_id(name))
            .with_attr("Imported", "false")
            .with_attr("Name", name);
        for (key, value) in attrs {
            el.set_attr(key, value);
        }
        chars.push(with_props(
            el,
            vec![prop("BasedOn", "string", "$ID/[No character style]")],
        ));
    }

    let mut paras = El::new("RootParagraphStyleGroup").with_attr("Self", "u_paras");
    paras.push(
        El::new("ParagraphStyle")
            .with_attr("Self", NO_PARA)
            .with_attr("Name", "$ID/[No paragraph style]")
            .with_attr("Imported", "false"),
    );
    paras.push(with_props(
        El::new("ParagraphStyle")
            .with_attr("Self", BASIC_PARA)
            .with_attr("Name", "$ID/NormalParagraphStyle")
            .with_attr("Imported", "false")
            .with_attr("NextStyle", BASIC_PARA)
            .with_attr("PointSize", "11")
            .with_attr("Justification", "LeftAlign")
            .with_attr("Hyphenation", "true"),
        vec![
            prop("BasedOn", "string", "$ID/[No paragraph style]"),
            prop("Leading", "unit", "15"),
        ],
    ));
    for role in Role::ALL {
        let name = role.style_name();
        let mut el = El::new("ParagraphStyle")
            .with_attr("Self", paragraph_style_id(name))
            .with_attr("Name", name)
            .with_attr("Imported", "false")
            .with_attr(
                "NextStyle",
                paragraph_style_id(next_style(role).style_name()),
            );
        for (key, value) in role_attrs(role) {
            el.set_attr(key, value);
        }
        paras.push(with_props(el, vec![prop("BasedOn", "object", BASIC_PARA)]));
    }
    if notes {
        let id = paragraph_style_id(FOOTNOTE_PARA);
        let el = El::new("ParagraphStyle")
            .with_attr("Self", &id)
            .with_attr("Name", FOOTNOTE_PARA)
            .with_attr("Imported", "false")
            .with_attr("NextStyle", &id)
            .with_attr("PointSize", "9");
        paras.push(with_props(el, vec![prop("BasedOn", "object", BASIC_PARA)]));
    }

    let mut objects = El::new("RootObjectStyleGroup").with_attr("Self", "u_objects");
    objects.push(
        El::new("ObjectStyle")
            .with_attr("Self", "ObjectStyle/$ID/[None]")
            .with_attr("Name", "$ID/[None]"),
    );
    objects.push(with_props(
        El::new("ObjectStyle")
            .with_attr("Self", TEXT_FRAME_STYLE)
            .with_attr("Name", "$ID/[Normal Text Frame]"),
        vec![prop("BasedOn", "object", "ObjectStyle/$ID/[None]")],
    ));

    part_root("Styles")
        .with_child(chars)
        .with_child(paras)
        .with_child(objects)
}

fn column_width(page: PageSize) -> f64 {
    let (w, _) = page.points();
    w - MARGINS.2 - MARGINS.3
}

fn margins() -> El {
    // Facing pages: Left is the inside margin and Right the outside.
    El::new("MarginPreference")
        .with_attr("ColumnCount", "1")
        .with_attr("ColumnGutter", "12")
        .with_attr("Top", num(MARGINS.0))
        .with_attr("Bottom", num(MARGINS.1))
        .with_attr("Left", num(MARGINS.2))
        .with_attr("Right", num(MARGINS.3))
        .with_attr("ColumnDirection", "Horizontal")
}

fn margins_for(page: PageSize) -> El {
    margins().with_attr("ColumnsPositions", format!("0 {}", num(column_width(page))))
}

fn preferences(page: PageSize) -> El {
    let (w, h) = page.points();
    let document = El::new("DocumentPreference")
        .with_attr("PageWidth", num(w))
        .with_attr("PageHeight", num(h))
        .with_attr("PagesPerDocument", "1")
        .with_attr("FacingPages", "true")
        .with_attr("PageBinding", "LeftToRight")
        .with_attr("DocumentBleedTopOffset", "0")
        .with_attr("DocumentBleedBottomOffset", "0")
        .with_attr("DocumentBleedInsideOrLeftOffset", "0")
        .with_attr("DocumentBleedOutsideOrRightOffset", "0")
        .with_attr("Intent", "PrintIntent");
    part_root("Preferences")
        .with_child(document)
        .with_child(margins_for(page))
        .with_child(
            StoryPreference {
                optical_margin_alignment: false,
                optical_margin_size: 12.0,
                vertical: false,
                right_to_left: false,
            }
            .to_el(),
        )
}

/// A page whose top left corner sits at `x` in spread coordinates (the
/// spine is at 0 and the spread's vertical middle at 0).
fn page_el(id: &str, name: &str, master: &str, x: f64, page: PageSize) -> El {
    let (w, h) = page.points();
    El::new("Page")
        .with_attr("Self", id)
        .with_attr("Name", name)
        .with_attr("AppliedMaster", master)
        .with_attr("OverrideList", "")
        .with_attr("GeometricBounds", format!("0 0 {} {}", num(h), num(w)))
        .with_attr(
            "ItemTransform",
            format!("1 0 0 1 {} {}", num(x), num(-h / 2.0)),
        )
        .with_child(margins_for(page))
}

fn master_spread(page: PageSize) -> El {
    let (w, _) = page.points();
    let spread = El::new("MasterSpread")
        .with_attr("Self", MASTER)
        .with_attr("Name", "A-Parent")
        .with_attr("NamePrefix", "A")
        .with_attr("BaseName", "Parent")
        .with_attr("ShowMasterItems", "true")
        .with_attr("PageCount", "2")
        .with_attr("ItemTransform", "1 0 0 1 0 0")
        .with_child(page_el("u_master_left", "A", "n", -w, page))
        .with_child(page_el("u_master_right", "A", "n", 0.0, page));
    part_root("MasterSpread").with_child(spread)
}

/// The first spread: one right-hand page with the story's text frame
/// inside its margins.
fn spread(page: PageSize) -> El {
    let bounds = frame_bounds(page);
    let frame = with_props(
        El::new("TextFrame")
            .with_attr("Self", FRAME)
            .with_attr("ParentStory", STORY)
            .with_attr("PreviousTextFrame", "n")
            .with_attr("NextTextFrame", "n")
            .with_attr("ContentType", "TextType")
            .with_attr("Name", "$ID/")
            .with_attr("ItemLayer", LAYER)
            .with_attr("Visible", "true")
            .with_attr("Locked", "false")
            .with_attr("AppliedObjectStyle", TEXT_FRAME_STYLE)
            .with_attr("ItemTransform", "1 0 0 1 0 0"),
        vec![PathGeometry::rectangle(bounds).to_el()],
    )
    .with_child(
        El::new("TextFramePreference")
            .with_attr("TextColumnCount", "1")
            .with_attr("TextColumnFixedWidth", num(column_width(page)))
            .with_attr("UseFixedColumnWidth", "false"),
    );
    let spread = El::new("Spread")
        .with_attr("Self", SPREAD)
        .with_attr("PageCount", "1")
        .with_attr("BindingLocation", "0")
        .with_attr("AllowPageShuffle", "true")
        .with_attr("ShowMasterItems", "true")
        .with_attr("ItemTransform", "1 0 0 1 0 0")
        .with_attr("FlattenerOverride", "Default")
        .with_child(page_el(PAGE, "1", MASTER, 0.0, page))
        .with_child(frame);
    part_root("Spread").with_child(spread)
}

fn story(flow: &Flow) -> El {
    let mut story = El::new("Story")
        .with_attr("Self", STORY)
        .with_attr("AppliedTOCStyle", "n")
        .with_attr("TrackChanges", "false")
        .with_attr("StoryTitle", "$ID/")
        .with_attr("AppliedNamedGrid", "n")
        .with_child(
            StoryPreference {
                optical_margin_alignment: false,
                optical_margin_size: 12.0,
                vertical: false,
                right_to_left: false,
            }
            .to_el(),
        );
    let last = flow.paras.len().saturating_sub(1);
    for (index, para) in flow.paras.iter().enumerate() {
        let mut range = El::new("ParagraphStyleRange").with_attr(
            "AppliedParagraphStyle",
            paragraph_style_id(para.role.style_name()),
        );
        // The style starts the page. Only a paragraph that should not break
        // says so, which is the one override in the file.
        if para.role.starts_page() && !para.page_break {
            range.set_attr("StartParagraph", "Anywhere");
        }
        // Runs of one character style, lines joined by a forced line break.
        let mut spans: Vec<Span> = Vec::new();
        for (i, line) in para.lines.iter().enumerate() {
            if i > 0 {
                push_text(&mut spans, None, "\u{2028}");
            }
            for run in line {
                match &run.note {
                    Some(note) => spans.push(Span::Note(footnote(note))),
                    None => push_text(&mut spans, run_style(run), &run.text),
                }
            }
        }
        // The paragraph's end is never part of a superscript note number.
        if !matches!(spans.last(), Some(Span::Text(..))) {
            spans.push(Span::Text(None, String::new()));
        }
        let count = spans.len();
        for (i, span) in spans.into_iter().enumerate() {
            let mut chars = span_el(span);
            if i + 1 == count && index != last {
                chars.push(El::new("Br"));
            }
            range.push(chars);
        }
        story.push(range);
    }
    part_root("Story").with_child(story)
}

/// Text of one character style, or a `Footnote` element.
enum Span {
    Text(Option<&'static str>, String),
    Note(El),
}

fn char_range(style: Option<&'static str>) -> El {
    El::new("CharacterStyleRange").with_attr(
        "AppliedCharacterStyle",
        style.map_or_else(|| NO_CHAR.to_string(), character_style_id),
    )
}

fn span_el(span: Span) -> El {
    match span {
        Span::Text(style, text) if text.is_empty() => char_range(style),
        Span::Text(style, text) => char_range(style).with_child(El::new("Content").with_text(text)),
        Span::Note(note) => char_range(None)
            .with_attr("Position", "Superscript")
            .with_child(note),
    }
}

/// A footnote in place: its number, a tab, and its words.
fn footnote(note: &str) -> El {
    let number = El::new("Content")
        .with_node(Node::Pi {
            target: "ACE".into(),
            data: "4".into(),
        })
        .with_text("\t");
    let mut spans = Vec::new();
    for run in crate::prose::inline(note) {
        push_text(&mut spans, run_style(&run), &run.text);
    }
    let mut para = El::new("ParagraphStyleRange")
        .with_attr("AppliedParagraphStyle", paragraph_style_id(FOOTNOTE_PARA))
        .with_child(char_range(None).with_child(number));
    for span in spans {
        para.push(span_el(span));
    }
    El::new("Footnote").with_child(para)
}

fn push_text(spans: &mut Vec<Span>, style: Option<&'static str>, text: &str) {
    if text.is_empty() {
        return;
    }
    // Control characters other than tab cannot be written in XML 1.0.
    let clean: String = text
        .chars()
        .filter(|c| *c == '\t' || !c.is_control())
        .collect();
    match spans.last_mut() {
        Some(Span::Text(last, buf)) if *last == style => buf.push_str(&clean),
        _ => spans.push(Span::Text(style, clean)),
    }
}

/// The text frame's corners inside the page margins, as `top left bottom
/// right` in spread coordinates.
fn frame_bounds(page: PageSize) -> [f64; 4] {
    let (w, h) = page.points();
    let (top, bottom, inside, outside) = MARGINS;
    [-h / 2.0 + top, inside, h / 2.0 - bottom, w - outside]
}
