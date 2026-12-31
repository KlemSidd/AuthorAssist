//! Compendium sheet reads for the MCP server.
//!
//! A sheet with `includeInAi: false` is omitted. Setting a portrait only
//! enqueues; this module does not copy the image.

use std::path::Path;

use aa_ipc::CompendiumEntry;
use serde::Serialize;
use universe::OpenUniverse;

const HIDDEN: &str = "that sheet is not available";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ResolveView {
    id: String,
    book_id: String,
    fields: serde_json::Map<String, serde_json::Value>,
    image: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImageView {
    path: Option<String>,
}

pub fn read_json(
    open: &OpenUniverse,
    tool: &str,
    id: &str,
    book_id: &str,
) -> Result<String, String> {
    let value = match tool {
        "compendium_list" => {
            let rows = universe::list_compendium(open).map_err(|err| err.to_string())?;
            let visible: Vec<_> = rows.into_iter().filter(|row| row.include_in_ai).collect();
            serde_json::to_value(visible).map_err(|err| err.to_string())?
        }
        "compendium_read" => {
            serde_json::to_value(visible_read(open, id)?).map_err(|err| err.to_string())?
        }
        "compendium_image_abs" => {
            let read = visible_read(open, id)?;
            let path = read
                .entry
                .image
                .as_ref()
                .and_then(|image| image.rel.clone());
            serde_json::to_value(ImageView { path }).map_err(|err| err.to_string())?
        }
        "compendium_resolve" => {
            let read = visible_read(open, id)?;
            let resolved =
                universe::resolve_compendium(open, id, book_id).map_err(|err| err.to_string())?;
            let image = read
                .entry
                .image
                .as_ref()
                .and_then(|image| image.rel.clone());
            serde_json::to_value(ResolveView {
                id: resolved.id,
                book_id: resolved.book_id,
                fields: resolved.fields,
                image,
            })
            .map_err(|err| err.to_string())?
        }
        _ => return Err(format!("{tool} is not available")),
    };
    serde_json::to_string(&value).map_err(|err| err.to_string())
}

pub fn image_extension_ok(source: &str) -> bool {
    let ext = Path::new(source)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif")
}

fn visible_read(open: &OpenUniverse, id: &str) -> Result<aa_ipc::CompendiumRead, String> {
    let read = universe::read_compendium(open, id).map_err(|_| HIDDEN.to_string())?;
    if !shown(&read.entry) {
        return Err(HIDDEN.to_string());
    }
    Ok(read)
}

fn shown(entry: &CompendiumEntry) -> bool {
    entry.include_in_ai.unwrap_or(true)
}
