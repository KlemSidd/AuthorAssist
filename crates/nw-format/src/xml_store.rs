//! Slice-preserving edits of `nwProject.nwx`.
//! Unrelated elements keep their original bytes (comments, attr order, unknown nodes).

use std::ops::Range;

use quick_xml::events::Event;
use quick_xml::Reader;
use quick_xml::XmlVersion;

use crate::error::{Error, Result};

pub fn set_root_attr(raw: &str, key: &str, value: &str) -> Result<String> {
    let span = find_start_tag(raw, "novelWriterXML", None)?;
    let next = rewrite_start_tag(&raw[span.clone()], key, value);
    Ok(replace_range(raw, span, &next))
}

pub fn bump_project_save_count(raw: &str) -> Result<String> {
    let span = find_start_tag(raw, "project", None)?;
    let tag = &raw[span.clone()];
    let n = attr_value(tag, "saveCount")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0)
        .saturating_add(1);
    let next = rewrite_start_tag(tag, "saveCount", &n.to_string());
    Ok(replace_range(raw, span, &next))
}

pub fn set_item_name(raw: &str, handle: &str, name: &str) -> Result<String> {
    let text = find_item_name_text(raw, handle)?;
    Ok(replace_range(raw, text, &xml_escape(name)))
}

/// Replace the text of `<project><name>` without touching items or settings.
pub fn set_project_name(raw: &str, name: &str) -> Result<String> {
    let span = extract_balanced_span(raw, "project", None)
        .ok_or_else(|| Error::Xml("project element missing".into()))?;
    let slice = &raw[span.clone()];
    let open = "<name>";
    let close = "</name>";
    let Some(rel) = slice.find(open) else {
        return Err(Error::Xml("project <name> missing".into()));
    };
    let start = span.start + rel + open.len();
    let Some(end_rel) = raw[start..span.end].find(close) else {
        return Err(Error::Xml("project </name> missing".into()));
    };
    let end = start + end_rel;
    Ok(replace_range(raw, start..end, &xml_escape(name)))
}

pub fn set_item_meta_attrs(raw: &str, handle: &str, updates: &[(&str, &str)]) -> Result<String> {
    let span = find_item_child_start(raw, handle, "meta")?;
    let next = rewrite_start_tag_many(&raw[span.clone()], updates);
    Ok(replace_range(raw, span, &next))
}

/// Rewrite attributes on an item's `<name>` tag. `remove` drops those keys.
pub fn set_item_name_attrs(
    raw: &str,
    handle: &str,
    updates: &[(&str, &str)],
    remove: &[&str],
) -> Result<String> {
    let span = find_item_child_start(raw, handle, "name")?;
    let next = rewrite_start_tag_edit(&raw[span.clone()], updates, remove);
    Ok(replace_range(raw, span, &next))
}

pub fn set_content_totals(
    raw: &str,
    items: u32,
    novel_words: u64,
    notes_words: u64,
    novel_chars: u64,
    notes_chars: u64,
) -> Result<String> {
    let span = find_start_tag(raw, "content", None)?;
    let items = items.to_string();
    let novel_words = novel_words.to_string();
    let notes_words = notes_words.to_string();
    let novel_chars = novel_chars.to_string();
    let notes_chars = notes_chars.to_string();
    let tag = rewrite_start_tag_many(
        &raw[span.clone()],
        &[
            ("items", &items),
            ("novelWords", &novel_words),
            ("notesWords", &notes_words),
            ("novelChars", &novel_chars),
            ("notesChars", &notes_chars),
        ],
    );
    Ok(replace_range(raw, span, &tag))
}

pub fn extract_item<'a>(raw: &'a str, handle: &str) -> Option<&'a str> {
    extract_balanced(raw, "item", Some(handle))
}

pub fn item_span(raw: &str, handle: &str) -> Option<Range<usize>> {
    extract_balanced_span(raw, "item", Some(handle))
}

pub fn set_item_attrs(raw: &str, handle: &str, updates: &[(&str, &str)]) -> Result<String> {
    let span = find_start_tag(raw, "item", Some(handle))?;
    let next = rewrite_start_tag_many(&raw[span.clone()], updates);
    Ok(replace_range(raw, span, &next))
}

/// Insert `xml` (already indented) after `after_handle`, or before `</content>`.
pub fn insert_item_xml(raw: &str, xml: &str, after_handle: Option<&str>) -> Result<String> {
    let at = if let Some(h) = after_handle {
        item_span(raw, h)
            .ok_or_else(|| Error::ItemNotFound(h.to_string()))?
            .end
    } else {
        find_content_close(raw)?
    };
    let insert = format!("\n{xml}");
    Ok(replace_range(raw, at..at, &insert))
}

pub fn remove_item(raw: &str, handle: &str) -> Result<String> {
    let span = item_span(raw, handle).ok_or_else(|| Error::ItemNotFound(handle.to_string()))?;
    let start = line_start(raw, span.start);
    Ok(replace_range(raw, start..span.end, ""))
}

fn line_start(raw: &str, i: usize) -> usize {
    raw[..i].rfind('\n').map(|n| n + 1).unwrap_or(0)
}

fn find_content_close(raw: &str) -> Result<usize> {
    walk(raw, |ev| match ev {
        Walk::End { name, range } if name == "content" => Some(range.start),
        _ => None,
    })?
    .ok_or_else(|| Error::Xml("</content> not found".into()))
}

fn replace_range(raw: &str, range: Range<usize>, insert: &str) -> String {
    let mut out = String::with_capacity(raw.len() + insert.len());
    out.push_str(&raw[..range.start]);
    out.push_str(insert);
    out.push_str(&raw[range.end..]);
    out
}

/// Escape text for XML 1.0. Control characters other than tab, LF, and CR
/// become spaces, so a name or a line of prose cannot make the file invalid.
pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c.is_control() => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

fn rewrite_start_tag(tag: &str, key: &str, value: &str) -> String {
    rewrite_start_tag_many(tag, &[(key, value)])
}

fn rewrite_start_tag_many(tag: &str, updates: &[(&str, &str)]) -> String {
    rewrite_start_tag_edit(tag, updates, &[])
}

fn rewrite_start_tag_edit(tag: &str, updates: &[(&str, &str)], remove: &[&str]) -> String {
    let empty = tag.trim_end().ends_with("/>");
    let space_before_slash = tag.contains(" />");
    let name_end = tag
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(tag.len());
    let name = tag[1..name_end].trim();
    let mut attrs = parse_attrs(tag);
    if !remove.is_empty() {
        attrs.retain(|(k, _)| !remove.iter().any(|d| k == d));
    }
    for (key, value) in updates {
        if let Some((_, v)) = attrs.iter_mut().find(|(k, _)| k == key) {
            *v = (*value).to_string();
        } else {
            attrs.push(((*key).to_string(), (*value).to_string()));
        }
    }
    let mut out = String::from("<");
    out.push_str(name);
    for (k, v) in attrs {
        out.push(' ');
        out.push_str(&k);
        out.push_str("=\"");
        out.push_str(&xml_escape(&v));
        out.push('"');
    }
    if empty {
        if space_before_slash {
            out.push_str(" />");
        } else {
            out.push_str("/>");
        }
    } else {
        out.push('>');
    }
    out
}

fn parse_attrs(tag: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = tag.as_bytes();
    let mut i = 1;
    while bytes
        .get(i)
        .is_some_and(|b| !b.is_ascii_whitespace() && *b != b'>' && *b != b'/')
    {
        i += 1;
    }
    while i < bytes.len() {
        while bytes.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
            i += 1;
        }
        if bytes.get(i).is_none_or(|b| *b == b'>' || *b == b'/') {
            break;
        }
        let key_start = i;
        while bytes
            .get(i)
            .is_some_and(|b| *b != b'=' && !b.is_ascii_whitespace())
        {
            i += 1;
        }
        let Some(key_bytes) = bytes.get(key_start..i) else {
            break;
        };
        let key = String::from_utf8_lossy(key_bytes).into_owned();
        while bytes.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
            i += 1;
        }
        if bytes.get(i) == Some(&b'=') {
            i += 1;
        }
        while bytes.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
            i += 1;
        }
        let Some(quote) = bytes.get(i).copied() else {
            break;
        };
        if quote != b'"' && quote != b'\'' {
            break;
        }
        i += 1;
        let val_start = i;
        while bytes.get(i).is_some_and(|b| *b != quote) {
            i += 1;
        }
        let Some(raw_bytes) = bytes.get(val_start..i) else {
            break;
        };
        let raw_val = String::from_utf8_lossy(raw_bytes).into_owned();
        attrs.push((key, unescape_attr(&raw_val)));
        if i < bytes.len() {
            i += 1;
        }
    }
    attrs
}

fn unescape_attr(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn attr_value(tag: &str, key: &str) -> Option<String> {
    parse_attrs(tag)
        .into_iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
}

fn find_start_tag(raw: &str, local: &str, handle: Option<&str>) -> Result<Range<usize>> {
    walk(raw, |ev| match ev {
        Walk::Start {
            name,
            range,
            handle: h,
        } if name == local && handle_ok(handle, h.as_deref()) => Some(range),
        Walk::Empty {
            name,
            range,
            handle: h,
        } if name == local && handle_ok(handle, h.as_deref()) => Some(range),
        _ => None,
    })?
    .ok_or_else(|| Error::Xml(format!("<{local}> start tag not found")))
}

fn find_item_name_text(raw: &str, handle: &str) -> Result<Range<usize>> {
    let mut in_item = false;
    let mut name_at: Option<usize> = None;
    walk(raw, |ev| {
        match ev {
            Walk::Start {
                name, handle: h, ..
            } if name == "item" => {
                in_item = h.as_deref() == Some(handle);
            }
            Walk::End { name, .. } if name == "item" => {
                in_item = false;
                name_at = None;
            }
            Walk::Start { name, range, .. } if in_item && name == "name" => {
                name_at = Some(range.end);
            }
            Walk::End { name, range, .. } if name == "name" => {
                if let Some(start) = name_at.take() {
                    return Some(start..range.start);
                }
            }
            _ => {}
        }
        None
    })?
    .ok_or_else(|| Error::ItemNotFound(handle.to_string()))
}

fn find_item_child_start(raw: &str, handle: &str, child: &str) -> Result<Range<usize>> {
    let mut in_item = false;
    walk(raw, |ev| match ev {
        Walk::Start {
            name, handle: h, ..
        } if name == "item" => {
            in_item = h.as_deref() == Some(handle);
            None
        }
        Walk::End { name, .. } if name == "item" => {
            in_item = false;
            None
        }
        Walk::Start { name, range, .. } | Walk::Empty { name, range, .. }
            if in_item && name == child =>
        {
            Some(range)
        }
        _ => None,
    })?
    .ok_or_else(|| Error::ItemNotFound(handle.to_string()))
}

enum Walk {
    Start {
        name: String,
        range: Range<usize>,
        handle: Option<String>,
    },
    Empty {
        name: String,
        range: Range<usize>,
        handle: Option<String>,
    },
    End {
        name: String,
        range: Range<usize>,
    },
}

fn handle_ok(want: Option<&str>, have: Option<&str>) -> bool {
    match want {
        None => true,
        Some(w) => have == Some(w),
    }
}

fn local_name(name: &str) -> String {
    name.to_string()
}

fn walk<F, T>(raw: &str, mut f: F) -> Result<Option<T>>
where
    F: FnMut(Walk) -> Option<T>,
{
    let mut reader = Reader::from_str(raw);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut pos = 0usize;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(event) => {
                let next = reader.buffer_position() as usize;
                let range = pos..next;
                let found = match &event {
                    Event::Start(e) => {
                        let name = local_name(e.local_name().as_ref());
                        let handle = e
                            .attributes()
                            .filter_map(|a| a.ok())
                            .find(|a| a.key.local_name().as_ref() == "handle")
                            .and_then(|a| a.normalized_value(XmlVersion::Implicit1_0).ok())
                            .map(|v| v.into_owned());
                        f(Walk::Start {
                            name,
                            range,
                            handle,
                        })
                    }
                    Event::Empty(e) => {
                        let name = local_name(e.local_name().as_ref());
                        let handle = e
                            .attributes()
                            .filter_map(|a| a.ok())
                            .find(|a| a.key.local_name().as_ref() == "handle")
                            .and_then(|a| a.normalized_value(XmlVersion::Implicit1_0).ok())
                            .map(|v| v.into_owned());
                        f(Walk::Empty {
                            name,
                            range,
                            handle,
                        })
                    }
                    Event::End(e) => {
                        let name = local_name(e.local_name().as_ref());
                        f(Walk::End { name, range })
                    }
                    Event::Eof => break,
                    _ => None,
                };
                if let Some(v) = found {
                    return Ok(Some(v));
                }
                pos = next;
                buf.clear();
            }
            Err(e) => return Err(Error::Xml(e.to_string())),
        }
    }
    Ok(None)
}

pub fn extract_balanced_span(raw: &str, local: &str, handle: Option<&str>) -> Option<Range<usize>> {
    let mut reader = Reader::from_str(raw);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut pos = 0usize;
    let mut start_at = None;
    let mut depth = 0i32;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let next = reader.buffer_position() as usize;
                let name = local_name(e.local_name().as_ref());
                let h = e
                    .attributes()
                    .filter_map(|a| a.ok())
                    .find(|a| a.key.local_name().as_ref() == "handle")
                    .and_then(|a| a.normalized_value(XmlVersion::Implicit1_0).ok())
                    .map(|v| v.into_owned());
                if name == local && depth == 0 && handle_ok(handle, h.as_deref()) {
                    start_at = Some(pos);
                    depth = 1;
                } else if depth > 0 && name == local {
                    depth += 1;
                }
                pos = next;
            }
            Ok(Event::Empty(e)) => {
                let next = reader.buffer_position() as usize;
                let name = local_name(e.local_name().as_ref());
                let h = e
                    .attributes()
                    .filter_map(|a| a.ok())
                    .find(|a| a.key.local_name().as_ref() == "handle")
                    .and_then(|a| a.normalized_value(XmlVersion::Implicit1_0).ok())
                    .map(|v| v.into_owned());
                if name == local && depth == 0 && handle_ok(handle, h.as_deref()) {
                    return Some(pos..next);
                }
                pos = next;
            }
            Ok(Event::End(e)) => {
                let next = reader.buffer_position() as usize;
                let name = local_name(e.local_name().as_ref());
                if name == local && depth > 0 {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(s) = start_at {
                            return Some(s..next);
                        }
                    }
                }
                pos = next;
            }
            Ok(Event::Eof) => break,
            Ok(_) => {
                pos = reader.buffer_position() as usize;
            }
            Err(_) => break,
        }
        buf.clear();
    }
    None
}

pub fn extract_balanced<'a>(raw: &'a str, local: &str, handle: Option<&str>) -> Option<&'a str> {
    extract_balanced_span(raw, local, handle).map(|r| &raw[r])
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINY: &str = r#"<?xml version='1.0' encoding='utf-8'?>
<novelWriterXML fileVersion="1.5" timeStamp="2026-09-02 12:00:00">
  <project id="aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee" saveCount="1">
    <name>Tiny Book</name>
  </project>
  <settings>
    <autoReplace>
      <entry key="A">B</entry>
    </autoReplace>
  </settings>
  <content items="2">
    <item handle="aaaaaaaaaaaaa" parent="None" type="ROOT" class="NOVEL">
      <name status="s000001">Novel</name>
    </item>
    <item handle="bbbbbbbbbbbbb" parent="aaaaaaaaaaaaa" type="FILE" class="NOVEL" layout="DOCUMENT">
      <meta charCount="11" wordCount="3" />
      <name status="s000001" active="yes">Opening</name>
    </item>
  </content>
</novelWriterXML>
"#;

    #[test]
    fn rename_preserves_settings() {
        let next = set_item_name(TINY, "bbbbbbbbbbbbb", "Prologue").unwrap();
        assert_eq!(
            extract_balanced(TINY, "settings", None),
            extract_balanced(&next, "settings", None)
        );
        assert_eq!(
            extract_balanced(TINY, "item", Some("aaaaaaaaaaaaa")),
            extract_balanced(&next, "item", Some("aaaaaaaaaaaaa"))
        );
        let item = extract_balanced(&next, "item", Some("bbbbbbbbbbbbb")).unwrap();
        assert!(item.contains(">Prologue</name>"));
        assert!(!item.contains(">Opening</name>"));
    }

    #[test]
    fn project_name_is_escaped_and_items_stay() {
        let next = set_project_name(TINY, "A & B").unwrap();
        assert!(next.contains("<name>A &amp; B</name>"));
        assert!(!next.contains("<name>Tiny Book</name>"));
        assert!(next.contains(">Novel</name>"));
        assert!(next.contains(">Opening</name>"));
        assert_eq!(
            extract_balanced(TINY, "settings", None),
            extract_balanced(&next, "settings", None)
        );
        assert_eq!(
            extract_balanced(TINY, "item", Some("bbbbbbbbbbbbb")),
            extract_balanced(&next, "item", Some("bbbbbbbbbbbbb"))
        );
    }

    #[test]
    fn timestamp_only_changes_that_attr() {
        let next = set_root_attr(TINY, "timeStamp", "2026-09-02 13:00:00").unwrap();
        assert!(next.contains("timeStamp=\"2026-09-02 13:00:00\""));
        assert!(next.contains("fileVersion=\"1.5\""));
        assert_eq!(
            extract_balanced(TINY, "settings", None),
            extract_balanced(&next, "settings", None)
        );
    }

    #[test]
    fn meta_rewrite_keeps_space_before_slash() {
        let next = set_item_meta_attrs(TINY, "bbbbbbbbbbbbb", &[("wordCount", "4")]).unwrap();
        let item = extract_item(&next, "bbbbbbbbbbbbb").unwrap();
        assert!(item.contains("<meta charCount=\"11\" wordCount=\"4\" />"));
    }

    #[test]
    fn insert_and_remove_item_preserves_settings() {
        let xml = "    <item handle=\"ccccccccccccc\" parent=\"aaaaaaaaaaaaa\" type=\"FOLDER\" class=\"NOVEL\">\n      <meta expanded=\"yes\"/>\n      <name status=\"s000001\" import=\"i000001\">Ch</name>\n    </item>";
        let next = insert_item_xml(TINY, xml, Some("aaaaaaaaaaaaa")).unwrap();
        assert!(extract_item(&next, "ccccccccccccc")
            .unwrap()
            .contains(">Ch</name>"));
        assert_eq!(
            extract_balanced(TINY, "settings", None),
            extract_balanced(&next, "settings", None)
        );
        let gone = remove_item(&next, "ccccccccccccc").unwrap();
        assert!(extract_item(&gone, "ccccccccccccc").is_none());
        assert!(extract_item(&gone, "bbbbbbbbbbbbb").is_some());
    }

    #[test]
    fn rename_replaces_a_name_that_contains_an_entity() {
        let next = set_item_name(TINY, "bbbbbbbbbbbbb", "A & B").unwrap();
        let again = set_item_name(&next, "bbbbbbbbbbbbb", "After").unwrap();
        let item = extract_balanced(&again, "item", Some("bbbbbbbbbbbbb")).unwrap();
        assert!(item.contains(">After</name>"));
        assert!(!item.contains("&amp;"));
    }

    #[test]
    fn xml_escape_drops_characters_xml_forbids() {
        assert_eq!(xml_escape("The \u{c}Tide\u{b}Now"), "The  Tide Now");
        assert_eq!(xml_escape("A & B"), "A &amp; B");
    }
}
