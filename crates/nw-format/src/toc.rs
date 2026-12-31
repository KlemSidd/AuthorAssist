//! Human-readable `ToC.txt` column layout.

use std::fs;
use std::path::Path;

use crate::error::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocEntry {
    pub path: String,
    pub class: String,
    pub layout: String,
    pub label: String,
}

pub fn parse_toc(text: &str) -> Vec<TocEntry> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if !line.starts_with("content/") {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(path) = parts.next() else { continue };
        let class = parts.next().unwrap_or("").to_string();
        let layout = parts.next().unwrap_or("").to_string();
        let label = parts.collect::<Vec<_>>().join(" ");
        out.push(TocEntry {
            path: path.to_string(),
            class,
            layout,
            label,
        });
    }
    out
}

pub fn read_toc_file(path: impl AsRef<Path>) -> Result<Vec<TocEntry>> {
    let text = fs::read_to_string(path)?;
    Ok(parse_toc(&text))
}

/// Column layout matching the 1.5 `ToC.txt` golden.
pub fn format_toc(entries: &[TocEntry]) -> String {
    let mut lines = Vec::with_capacity(entries.len());
    let mut max_len = 0usize;
    for e in entries {
        let line = format!(
            "{:<25}  {:<9}  {:<8}  {}",
            e.path, e.class, e.layout, e.label
        );
        max_len = max_len.max(line.len());
        lines.push(line);
    }
    let header = format!(
        "{:<25}  {:<9}  {:<8}  {}",
        "File Name", "Class", "Layout", "Document Label"
    );
    max_len = max_len.max(62);
    let mut out = String::new();
    out.push('\n');
    out.push_str("Table of Contents\n");
    out.push_str("=================\n");
    out.push('\n');
    out.push_str(&header);
    out.push('\n');
    out.push_str(&"-".repeat(max_len));
    out.push('\n');
    if !lines.is_empty() {
        out.push_str(&lines.join("\n"));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_columns() {
        let text = "\nTable of Contents\n=================\n\n\
File Name                  Class      Layout    Document Label\n\
--------------------------------------------------------------\n\
content/bbbbbbbbbbbbb.nwd  NOVEL      DOCUMENT  Opening\n";
        let entries = parse_toc(text);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "content/bbbbbbbbbbbbb.nwd");
        assert_eq!(entries[0].class, "NOVEL");
        assert_eq!(entries[0].layout, "DOCUMENT");
        assert_eq!(entries[0].label, "Opening");
    }

    #[test]
    fn format_matches_tiny_fixture_layout() {
        let text = format_toc(&[TocEntry {
            path: "content/bbbbbbbbbbbbb.nwd".into(),
            class: "NOVEL".into(),
            layout: "DOCUMENT".into(),
            label: "Opening".into(),
        }]);
        assert!(text.starts_with("\nTable of Contents\n=================\n\n"));
        assert!(text.contains("File Name                  Class      Layout    Document Label\n"));
        assert!(text.contains("content/bbbbbbbbbbbbb.nwd  NOVEL      DOCUMENT  Opening\n"));
        let dash = text.lines().find(|l| l.starts_with('-')).unwrap();
        assert_eq!(dash.len(), 62);
    }
}
