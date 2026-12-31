//! Export and import. Export writes a copy outside the replica.
//! It does not write a PDF or an EPUB (`epub_export` does), and it does not
//! take an ISBN.
//! Import places a document with the same function as File → Import.

use std::path::Path;

use attribution::Store;
use serde::Deserialize;
use universe::OpenUniverse;

/// `interchange_preview` arguments for the engine command. Refuses PDF, EPUB, ISBN, and HTML.
pub fn preview_args(args: &str) -> Result<serde_json::Value, String> {
    let body: PreviewArgs = parse(args)?;
    interchange_format(&body.format, true)?;
    Ok(serde_json::json!({ "format": body.format.trim().to_ascii_lowercase(), "src": body.src }))
}

/// `interchange_export` arguments for the engine command. Refuses PDF, EPUB, and ISBN.
pub fn export_args(args: &str) -> Result<serde_json::Value, String> {
    let body: ExportArgs = parse(args)?;
    interchange_format(&body.format, false)?;
    Ok(serde_json::json!({
        "format": body.format.trim().to_ascii_lowercase(),
        "dest": body.dest,
        "keys": body.keys,
        "page": body.page,
        "language": body.language,
        "subtitle": body.subtitle,
        "hideHidden": true,
    }))
}

/// `attribution_export` arguments for the engine command. The caller checks
/// [`outside_replica`] first.
pub fn attribution_args(args: &str) -> Result<serde_json::Value, String> {
    let body: DestArgs = parse(args)?;
    Ok(serde_json::json!({ "dest": body.dest }))
}

/// `interchange_import` arguments for the engine command. Refuses PDF, EPUB, ISBN, and HTML.
pub fn import_args(args: &str) -> Result<serde_json::Value, String> {
    let body: ImportArgs = parse(args)?;
    interchange_format(&body.format, true)?;
    Ok(serde_json::json!({
        "format": body.format.trim().to_ascii_lowercase(),
        "src": body.src,
        "spec": import_spec(body),
    }))
}

fn import_spec(body: ImportArgs) -> aa_ipc::InterchangeImportSpec {
    aa_ipc::InterchangeImportSpec {
        place: body.place,
        book_id: body.book_id,
        parent: body.parent,
        title: body.title,
        split_scenes: body.split_scenes,
        comp_type: body.comp_type,
    }
}

pub fn preview(open: &OpenUniverse, args: &str) -> Result<String, String> {
    let body: PreviewArgs = parse(args)?;
    let format = interchange_format(&body.format, true)?;
    let preview =
        universe::interchange_preview(open, format, &body.src).map_err(|err| err.to_string())?;
    json(&preview)
}

pub fn export_copy(open: &OpenUniverse, args: &str) -> Result<String, String> {
    let body: ExportArgs = parse(args)?;
    let format = interchange_format(&body.format, false)?;
    let options = universe::ExportOptions {
        page: body.page,
        language: body.language,
        subtitle: body.subtitle,
    };
    let path = universe::interchange_export_with(open, format, &body.dest, &body.keys, &options)
        .map_err(|err| err.to_string())?;
    Ok(path.display().to_string())
}

pub fn export_attribution(
    open: &OpenUniverse,
    store: &Store,
    args: &str,
) -> Result<String, String> {
    let body: DestArgs = parse(args)?;
    let dest = Path::new(&body.dest);
    outside_replica(open, dest)?;
    let path = store.export_to(dest).map_err(|err| err.to_string())?;
    Ok(path.display().to_string())
}

pub fn import(
    open: &mut OpenUniverse,
    args: &str,
) -> Result<aa_ipc::InterchangeImportResult, String> {
    let body: ImportArgs = parse(args)?;
    let format = interchange_format(&body.format, true)?;
    let src = body.src.clone();
    let spec = import_spec(body);
    universe::interchange_import(open, format, &src, &spec).map_err(|err| err.to_string())
}

fn interchange_format(raw: &str, reading: bool) -> Result<universe::InterchangeFormat, String> {
    let name = raw.trim().to_ascii_lowercase();
    if matches!(name.as_str(), "pdf" | "epub") || name.contains("isbn") {
        return Err("export does not write a PDF, an EPUB, or an ISBN".into());
    }
    if reading
        && matches!(
            name.as_str(),
            "html"
                | "htm"
                | "word-styled"
                | "docx-styled"
                | "idml"
                | "indesign"
                | "pandoc"
                | "pandoc-markdown"
        )
    {
        return Err("import reads Markdown, plain text, OpenDocument, or Word".into());
    }
    universe::InterchangeFormat::parse(&name).map_err(|_| {
        "format must be markdown, plain text, HTML, OpenDocument, Word, word-styled, idml, or pandoc".into()
    })
}

/// Refuses a destination inside the replica.
pub fn outside_replica(open: &OpenUniverse, dest: &Path) -> Result<(), String> {
    let root = std::fs::canonicalize(open.root()).map_err(|err| err.to_string())?;
    let probe = if dest.exists() {
        std::fs::canonicalize(dest).map_err(|err| err.to_string())?
    } else {
        dest.to_path_buf()
    };
    if probe.starts_with(&root) {
        return Err(format!("path escapes the universe: {}", dest.display()));
    }
    Ok(())
}

fn parse<T: for<'a> Deserialize<'a>>(args: &str) -> Result<T, String> {
    serde_json::from_str(args).map_err(|err| err.to_string())
}

fn json(value: &impl serde::Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|err| err.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewArgs {
    format: String,
    src: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExportArgs {
    format: String,
    dest: String,
    keys: Vec<String>,
    /// IDML only: the page size in inches (6 x 9 when left out).
    #[serde(default)]
    page: Option<universe::PageSize>,
    /// Pandoc Markdown only: the `lang` tag (`en` when left out).
    #[serde(default)]
    language: Option<String>,
    /// Pandoc Markdown only: the subtitle.
    #[serde(default)]
    subtitle: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DestArgs {
    dest: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportArgs {
    format: String,
    src: String,
    place: String,
    #[serde(default)]
    book_id: Option<String>,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    split_scenes: bool,
    #[serde(default)]
    comp_type: Option<String>,
}
