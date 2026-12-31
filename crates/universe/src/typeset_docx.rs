//! Word (.docx) for typesetting tools (#563): Vellum, Atticus, Affinity
//! Publisher, DesignCraft, and Word itself. Every paragraph carries the named
//! style of its structural role (`book_flow`), and emphasis is a character
//! style. Text carries no direct formatting. A chapter's page break comes
//! from its style, and a short single work turns it off per paragraph.
//!
//! This is separate from the standard manuscript export, which stays as it is.

use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::book_flow::{
    run_style, Flow, Role, BOLD_ITALIC_STYLE, BOLD_STYLE, ITALIC_STYLE, STRIKE_STYLE,
};
use crate::docx_notes::DocxNotes;
use crate::error::{Error, Result};
use crate::prose::{xml_escape, Run};

/// The Word style id of a style name: the name without spaces.
pub fn style_id(name: &str) -> String {
    name.chars().filter(|c| !c.is_whitespace()).collect()
}

pub fn write(dest: &Path, flow: &Flow, title: &str) -> Result<()> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut notes = DocxNotes::default();
    let document = document_xml(flow, &mut notes);
    let mut parts = vec![
        ("[Content_Types].xml", TYPES.to_string()),
        ("_rels/.rels", RELS.to_string()),
        ("docProps/core.xml", core_xml(title)),
        ("word/_rels/document.xml.rels", DOC_RELS.to_string()),
        ("word/styles.xml", styles_xml()),
        ("word/document.xml", document),
    ];
    notes.add_to(&mut parts);
    for (name, part) in parts {
        zip.start_file(name, opts).map_err(zip_err)?;
        zip.write_all(part.as_bytes())?;
    }
    let bytes = zip.finish().map_err(zip_err)?.into_inner();
    // Temp then rename: a link planted at `dest` is replaced, never followed.
    nw_format::atomic_write(dest, &bytes)?;
    Ok(())
}

fn zip_err(e: zip::result::ZipError) -> Error {
    match e {
        zip::result::ZipError::Io(io) => Error::Io(io),
        other => Error::Io(std::io::Error::other(other.to_string())),
    }
}

fn run_xml(run: &Run) -> String {
    let style = run_style(run).map_or_else(String::new, |name| {
        format!("<w:rPr><w:rStyle w:val=\"{}\"/></w:rPr>", style_id(name))
    });
    format!(
        "<w:r>{style}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
        xml_escape(&run.text)
    )
}

fn document_xml(flow: &Flow, notes: &mut DocxNotes) -> String {
    let mut body = String::new();
    for para in &flow.paras {
        let style = style_id(para.role.style_name());
        // The style starts the page. Only a paragraph that should not break
        // says so, which is the one override in the file.
        let no_break = para.role.starts_page() && !para.page_break;
        body.push_str("<w:p><w:pPr>");
        body.push_str(&format!("<w:pStyle w:val=\"{style}\"/>"));
        if no_break {
            body.push_str("<w:pageBreakBefore w:val=\"0\"/>");
        }
        body.push_str("</w:pPr>");
        for (i, line) in para.lines.iter().enumerate() {
            if i > 0 {
                body.push_str("<w:r><w:br/></w:r>");
            }
            for run in line {
                body.push_str(&match &run.note {
                    Some(note) => notes.refer(note, run_xml),
                    None => run_xml(run),
                });
            }
        }
        body.push_str("</w:p>");
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<w:document xmlns:w=\"{W_NS}\"><w:body>{body}<w:sectPr/></w:body></w:document>"
    )
}

const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// Paragraph properties and run properties of each role's style.
fn role_props(role: Role) -> (&'static str, &'static str) {
    match role {
        Role::BookTitle => (
            "<w:pageBreakBefore/><w:spacing w:before=\"2880\" w:after=\"480\"/><w:jc w:val=\"center\"/><w:outlineLvl w:val=\"0\"/>",
            "<w:sz w:val=\"52\"/>",
        ),
        Role::PartTitle => (
            "<w:keepNext/><w:pageBreakBefore/><w:spacing w:before=\"2880\" w:after=\"480\"/><w:jc w:val=\"center\"/><w:outlineLvl w:val=\"0\"/>",
            "<w:sz w:val=\"40\"/>",
        ),
        Role::ChapterTitle => (
            "<w:keepNext/><w:pageBreakBefore/><w:spacing w:before=\"1440\" w:after=\"480\"/><w:jc w:val=\"center\"/><w:outlineLvl w:val=\"1\"/>",
            "<w:sz w:val=\"32\"/>",
        ),
        Role::FrontMatterHeading | Role::BackMatterHeading => (
            "<w:keepNext/><w:pageBreakBefore/><w:spacing w:before=\"1440\" w:after=\"480\"/><w:jc w:val=\"center\"/><w:outlineLvl w:val=\"1\"/>",
            "<w:sz w:val=\"32\"/>",
        ),
        Role::ChapterSubtitle => (
            "<w:keepNext/><w:spacing w:after=\"480\"/><w:jc w:val=\"center\"/>",
            "<w:i/>",
        ),
        Role::SceneBreak => (
            "<w:keepNext/><w:spacing w:before=\"240\" w:after=\"240\"/><w:jc w:val=\"center\"/>",
            "",
        ),
        Role::FirstParagraph => ("<w:ind w:firstLine=\"0\"/>", ""),
        Role::Body => ("<w:ind w:firstLine=\"360\"/>", ""),
        Role::Epigraph => (
            "<w:spacing w:after=\"240\"/><w:ind w:left=\"720\" w:right=\"720\"/>",
            "<w:i/>",
        ),
        Role::BlockQuote => (
            "<w:spacing w:before=\"120\" w:after=\"120\"/><w:ind w:left=\"720\" w:right=\"720\"/>",
            "",
        ),
    }
}

fn styles_xml() -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    out.push_str(&format!("<w:styles xmlns:w=\"{W_NS}\">"));
    out.push_str(
        "<w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val=\"22\"/></w:rPr></w:rPrDefault>\
<w:pPrDefault><w:pPr><w:spacing w:after=\"0\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>",
    );
    out.push_str(
        "<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>",
    );
    out.push_str(
        "<w:style w:type=\"character\" w:default=\"1\" w:styleId=\"DefaultParagraphFont\"><w:name w:val=\"Default Paragraph Font\"/><w:uiPriority w:val=\"1\"/><w:semiHidden/></w:style>",
    );
    for role in Role::ALL {
        let name = role.style_name();
        let id = style_id(name);
        let (ppr, rpr) = role_props(role);
        let next = match role {
            Role::BookTitle
            | Role::PartTitle
            | Role::ChapterTitle
            | Role::ChapterSubtitle
            | Role::SceneBreak
            | Role::Epigraph
            | Role::FrontMatterHeading
            | Role::BackMatterHeading => "FirstParagraph",
            _ => "BodyText",
        };
        out.push_str(&format!(
            "<w:style w:type=\"paragraph\" w:customStyle=\"1\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"{next}\"/><w:qFormat/><w:pPr>{ppr}</w:pPr>"
        ));
        if !rpr.is_empty() {
            out.push_str(&format!("<w:rPr>{rpr}</w:rPr>"));
        }
        out.push_str("</w:style>");
    }
    for (name, rpr) in [
        (ITALIC_STYLE, "<w:i/>"),
        (BOLD_STYLE, "<w:b/>"),
        (BOLD_ITALIC_STYLE, "<w:b/><w:i/>"),
        (STRIKE_STYLE, "<w:strike/>"),
    ] {
        let id = style_id(name);
        out.push_str(&format!(
            "<w:style w:type=\"character\" w:customStyle=\"1\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"DefaultParagraphFont\"/><w:qFormat/><w:rPr>{rpr}</w:rPr></w:style>"
        ));
    }
    out.push_str("</w:styles>");
    out
}

fn core_xml(title: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title></cp:coreProperties>",
        xml_escape(title)
    )
}

const TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>
</Types>"#;

const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>
</Relationships>"#;

const DOC_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;
