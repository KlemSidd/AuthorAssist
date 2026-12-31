//! The reading-copy EPUB. It is written outside the replica.
//!
//! Typesetting and print left the app (#562). The EPUB has no ISBN, cover, or
//! print matter; `language` is an export option and is not stored.

use serde::Deserialize;
use universe::OpenUniverse;

/// `epub_export` arguments for the engine command.
pub fn epub_args(args: &str) -> Result<serde_json::Value, String> {
    let body: EpubArgs = serde_json::from_str(args).map_err(|err| err.to_string())?;
    Ok(serde_json::json!({
        "bookId": body.book_id,
        "dest": body.dest,
        "language": body.language,
    }))
}

pub fn epub(open: &mut OpenUniverse, args: &str) -> Result<String, String> {
    let body: EpubArgs = serde_json::from_str(args).map_err(|err| err.to_string())?;
    let written = universe::export_epub(open, &body.book_id, &body.dest, body.language.as_deref())
        .map_err(|err| err.to_string())?;
    serde_json::to_string(&aa_ipc::EpubExport {
        epub: written.epub.display().to_string(),
        warnings: written.warnings,
    })
    .map_err(|err| err.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EpubArgs {
    book_id: String,
    dest: String,
    /// BCP 47 tag. Empty means `en`.
    #[serde(default)]
    language: Option<String>,
}
