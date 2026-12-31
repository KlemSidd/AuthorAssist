//! Book list and outline for the read-only server.
//!
//! A missing `work.json` means `form: novel` with today's labels and no release
//! data. This crate does not read or write that file. Counted length is not
//! available yet, so `lengthCategory` is null.

use aa_ipc::{BookIndex, Universe};
use serde::Serialize;

pub const UNIVERSE_URI: &str = "authorassist://universe";
pub const OUTLINE_TEMPLATE: &str = "authorassist://book/{bookId}/outline";

const FORM_NOVEL: &str = "novel";

#[derive(Clone, Copy, Serialize)]
struct Level {
    label: &'static str,
    /// Today's books can use every heading slot.
    #[serde(rename = "use")]
    used: bool,
}

#[derive(Clone, Copy, Serialize)]
struct Levels {
    group: Level,
    title: Level,
    unit: Level,
    scene: Level,
    section: Level,
}

/// Today's heading labels. The `work.json` reader replaces this function.
fn novel_levels() -> Levels {
    Levels {
        group: Level {
            label: "Act",
            used: true,
        },
        title: Level {
            label: "Title page",
            used: true,
        },
        unit: Level {
            label: "Chapter",
            used: true,
        },
        scene: Level {
            label: "Scene",
            used: true,
        },
        section: Level {
            label: "Section",
            used: true,
        },
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BookRow<'a> {
    id: &'a str,
    slug: &'a str,
    title: &'a str,
    order: u32,
    path: &'a str,
    form: &'static str,
    levels: Levels,
    length_category: Option<String>,
    release_index: Option<u32>,
    published_through: Option<String>,
}

#[derive(Serialize)]
struct UniverseView<'a> {
    id: &'a str,
    name: &'a str,
    books: Vec<BookRow<'a>>,
    /// Library shelves: `{ id, name, bookIds }` in shelf order.
    series: Vec<SeriesRow<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SeriesRow<'a> {
    id: &'a str,
    name: &'a str,
    book_ids: &'a [String],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OutlineNode {
    handle: String,
    kind: &'static str,
    label: &'static str,
    heading_path: Vec<String>,
    scene_order: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Outline {
    book_id: String,
    title: String,
    form: &'static str,
    nodes: Vec<OutlineNode>,
}

fn rows(universe: &Universe) -> Vec<BookRow<'_>> {
    universe
        .books
        .iter()
        .map(|book| BookRow {
            id: &book.id,
            slug: &book.slug,
            title: &book.title,
            order: book.order,
            path: &book.path,
            form: FORM_NOVEL,
            levels: novel_levels(),
            length_category: None,
            release_index: None,
            published_through: None,
        })
        .collect()
}

pub fn books_json(universe: &Universe) -> Result<String, String> {
    serde_json::to_string_pretty(&rows(universe)).map_err(|e| e.to_string())
}

pub fn universe_json(universe: &Universe) -> Result<String, String> {
    let view = UniverseView {
        id: &universe.id,
        name: &universe.name,
        books: rows(universe),
        series: universe
            .series
            .iter()
            .flatten()
            .map(|shelf| SeriesRow {
                id: &shelf.id,
                name: &shelf.name,
                book_ids: &shelf.book_ids,
            })
            .collect(),
    };
    serde_json::to_string_pretty(&view).map_err(|e| e.to_string())
}

/// Scene slots from [`universe::get_book_index`]. No project XML.
pub fn outline_json(universe: &Universe, index: &BookIndex) -> Result<String, String> {
    let book = universe
        .books
        .iter()
        .find(|b| b.id == index.book_id)
        .ok_or_else(|| format!("book not in universe: {}", index.book_id))?;
    let outline = Outline {
        book_id: book.id.clone(),
        title: book.title.clone(),
        form: FORM_NOVEL,
        nodes: index
            .scenes
            .iter()
            .map(|scene| OutlineNode {
                handle: scene.scene_handle.clone(),
                kind: "scene",
                label: novel_levels().scene.label,
                heading_path: scene.heading_path.clone(),
                scene_order: scene.scene_order,
            })
            .collect(),
    };
    serde_json::to_string_pretty(&outline).map_err(|e| e.to_string())
}

pub fn outline_uri(book_id: &str) -> String {
    format!("authorassist://book/{book_id}/outline")
}

pub fn book_id_from_uri(uri: &str) -> Option<&str> {
    let rest = uri.strip_prefix("authorassist://book/")?;
    let id = rest.strip_suffix("/outline")?;
    if id.is_empty() || id.contains(['/', '\\', '.', '{', '}']) {
        return None;
    }
    Some(id)
}
