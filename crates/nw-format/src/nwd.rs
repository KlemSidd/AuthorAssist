use std::fs;
use std::path::Path;

use crate::atomic::atomic_write_str;
use crate::error::{Error, Result};
use crate::handle::is_handle;
use crate::nwx::{ItemClass, ItemLayout};

/// An item name is one header line. Line breaks become spaces.
pub fn one_line_name(name: &str) -> String {
    name.replace("\r\n", " ")
        .replace(['\n', '\r'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryHeader {
    pub name: Option<String>,
    pub path: Option<String>,
    pub kind: Option<String>,
    pub hash: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NwdDocument {
    /// Stem of the file if it is a valid 13-hex handle.
    pub handle: Option<String>,
    pub recovery: RecoveryHeader,
    /// Body without `%%~` recovery lines.
    pub body: String,
    pub raw: String,
}

impl NwdDocument {
    pub fn parse(raw: &str, handle: Option<String>) -> Self {
        let mut recovery = RecoveryHeader::default();
        let mut body_lines: Vec<&str> = Vec::new();
        let mut in_header = true;
        for line in raw.split('\n') {
            if in_header {
                if let Some(rest) = line.strip_prefix("%%~") {
                    if let Some((key, value)) = rest.split_once(':') {
                        let value = value.trim().to_string();
                        match key.trim() {
                            "name" => recovery.name = Some(value),
                            "path" => recovery.path = Some(value),
                            "kind" => recovery.kind = Some(value),
                            "hash" => recovery.hash = Some(value),
                            "date" => recovery.date = Some(value),
                            _ => {}
                        }
                    }
                    continue;
                }
            }
            in_header = false;
            body_lines.push(line);
        }
        let body = body_lines.join("\n");
        Self {
            handle,
            recovery,
            body,
            raw: raw.to_string(),
        }
    }

    pub fn read_file(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if path.extension().is_some_and(|e| e == "md") {
            return Err(Error::MdNotSupported);
        }
        let handle = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| is_handle(s))
            .map(str::to_string);
        let raw = fs::read_to_string(path)?;
        Ok(Self::parse(&raw, handle))
    }

    /// Restore `%%~name` / `%%~path` / `%%~kind` and Unix newlines.
    pub fn render(
        &self,
        name: &str,
        parent: Option<&str>,
        class: ItemClass,
        layout: Option<ItemLayout>,
    ) -> String {
        let body = unix_newlines(&self.body);
        let handle = self.handle.as_deref().unwrap_or("");
        let parent = parent.unwrap_or("None");
        let layout = layout.unwrap_or(ItemLayout::Document).as_str();
        let mut out = String::new();
        out.push_str("%%~name: ");
        out.push_str(&one_line_name(name));
        out.push('\n');
        out.push_str("%%~path: ");
        out.push_str(parent);
        out.push('/');
        out.push_str(handle);
        out.push('\n');
        out.push_str("%%~kind: ");
        out.push_str(class.as_str());
        out.push('/');
        out.push_str(layout);
        out.push('\n');
        out.push_str(&body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
        out
    }

    pub fn write_file(
        &self,
        path: impl AsRef<Path>,
        name: &str,
        parent: Option<&str>,
        class: ItemClass,
        layout: Option<ItemLayout>,
    ) -> Result<()> {
        let path = path.as_ref();
        if path.extension().is_some_and(|e| e == "md") {
            return Err(Error::MdNotSupported);
        }
        atomic_write_str(path, &self.render(name, parent, class, layout))?;
        Ok(())
    }
}

pub fn unix_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Handles of `.nwd` files in `content/`. Errors if any `.md` document is present.
pub fn scan_content(content_dir: impl AsRef<Path>) -> Result<Vec<String>> {
    let mut handles = Vec::new();
    let dir = content_dir.as_ref();
    if !dir.is_dir() {
        return Ok(handles);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        match path.extension().and_then(|e| e.to_str()) {
            Some("md") => return Err(Error::MdNotSupported),
            Some("nwd") => {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or_else(|| Error::InvalidHandle(path.display().to_string()))?;
                if !is_handle(stem) {
                    continue;
                }
                handles.push(stem.to_string());
            }
            _ => {}
        }
    }
    handles.sort();
    Ok(handles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_then_body() {
        let raw = "%%~name: Opening\n%%~kind: NOVEL/DOCUMENT\n### Opening\n\nHi\n";
        let doc = NwdDocument::parse(raw, Some("bbbbbbbbbbbbb".into()));
        assert_eq!(doc.recovery.name.as_deref(), Some("Opening"));
        assert_eq!(doc.recovery.kind.as_deref(), Some("NOVEL/DOCUMENT"));
        assert_eq!(doc.body, "### Opening\n\nHi\n");
    }

    #[test]
    fn percent_comments_are_body() {
        let raw = "%synopsis: A beat\nHello\n";
        let doc = NwdDocument::parse(raw, None);
        assert!(doc.recovery.name.is_none());
        assert!(doc.body.starts_with("%synopsis:"));
    }

    #[test]
    fn double_percent_without_tilde_is_body() {
        let raw = "%%not-recovery\ntext\n";
        let doc = NwdDocument::parse(raw, None);
        assert_eq!(doc.body, raw);
    }

    #[test]
    fn render_restores_headers_and_unix_newlines() {
        let mut doc = NwdDocument::parse("### Opening\r\n\r\nHi\r\n", Some("bbbbbbbbbbbbb".into()));
        doc.body = unix_newlines(&doc.body);
        let out = doc.render(
            "Opening",
            Some("aaaaaaaaaaaaa"),
            ItemClass::Novel,
            Some(ItemLayout::Document),
        );
        assert_eq!(
            out,
            "%%~name: Opening\n%%~path: aaaaaaaaaaaaa/bbbbbbbbbbbbb\n%%~kind: NOVEL/DOCUMENT\n### Opening\n\nHi\n"
        );
        assert!(!out.contains('\r'));
    }
}
