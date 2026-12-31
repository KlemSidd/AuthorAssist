//! Real Word footnotes for the Word exports. A file with no notes gets no
//! extra part or style.

use crate::prose::{self, Run};

const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

const TYPE: &str = r#"<Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/>"#;

const REL: &str = r#"<Relationship Id="rIdFootnotes" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/>"#;

const STYLES: &str = r#"<w:style w:type="paragraph" w:styleId="FootnoteText"><w:name w:val="footnote text"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/><w:ind w:firstLine="0"/></w:pPr><w:rPr><w:sz w:val="20"/></w:rPr></w:style><w:style w:type="character" w:styleId="FootnoteReference"><w:name w:val="footnote reference"/><w:rPr><w:vertAlign w:val="superscript"/></w:rPr></w:style>"#;

/// The footnotes of one Word file, in the order the text refers to them.
#[derive(Default)]
pub(crate) struct DocxNotes(Vec<String>);

impl DocxNotes {
    /// Adds a note and returns the run that refers to it. `run` writes one
    /// run the way the rest of the file does.
    pub fn refer(&mut self, note: &str, run: impl Fn(&Run) -> String) -> String {
        self.0.push(prose::inline(note).iter().map(run).collect());
        format!(
            "<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteReference w:id=\"{}\"/></w:r>",
            self.0.len()
        )
    }

    /// Adds the notes part, and its type, relationship, and styles.
    pub fn add_to(&self, parts: &mut Vec<(&'static str, String)>) {
        if self.0.is_empty() {
            return;
        }
        for (name, xml) in parts.iter_mut() {
            let (extra, close) = match *name {
                "[Content_Types].xml" => (TYPE, "</Types>"),
                "word/_rels/document.xml.rels" => (REL, "</Relationships>"),
                "word/styles.xml" => (STYLES, "</w:styles>"),
                _ => continue,
            };
            *xml = xml.replacen(close, &format!("{extra}{close}"), 1);
        }
        let mut notes = String::new();
        for (id, kind) in [(-1, "separator"), (0, "continuationSeparator")] {
            notes.push_str(&format!(
                "<w:footnote w:type=\"{kind}\" w:id=\"{id}\"><w:p><w:r><w:{kind}/></w:r></w:p></w:footnote>"
            ));
        }
        for (i, runs) in self.0.iter().enumerate() {
            notes.push_str(&format!(
                "<w:footnote w:id=\"{}\"><w:p><w:pPr><w:pStyle w:val=\"FootnoteText\"/></w:pPr><w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteRef/></w:r><w:r><w:t xml:space=\"preserve\"> </w:t></w:r>{runs}</w:p></w:footnote>",
                i + 1
            ));
        }
        parts.push((
            "word/footnotes.xml",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:footnotes xmlns:w=\"{W_NS}\">{notes}</w:footnotes>"
            ),
        ));
    }
}
