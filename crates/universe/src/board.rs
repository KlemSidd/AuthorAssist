//! Novel-root board: section bands, wrapping chapters, and stacked scene cards.
//!
//! The title page is one section among the act folders, in outline order. It does
//! not contain the chapters. Descriptions are one line from the document
//! (`%Synopsis:`, otherwise `%Short:`). Folder cards stay blank. The payload
//! does not include manuscript bodies.

use std::collections::HashMap;

use aa_ipc::{
    BoardBand, BoardCard, BoardChapter, BookBoard, ReleaseState, WorkLevelKind, WorkMeta,
};
use nw_format::{ItemClass, ItemLayout, ItemType, NwxItem};

use crate::error::Result;
use crate::open::OpenUniverse;

pub fn book_board(open: &OpenUniverse, book_id: &str) -> Result<BookBoard> {
    let book = open
        .universe
        .books
        .iter()
        .find(|b| b.id == book_id || b.slug == book_id)
        .ok_or_else(|| crate::error::Error::UnknownBook(book_id.to_string()))?
        .clone();
    let root = open.jail.resolve(&book.path)?;
    let project = nw_format::NwProject::open_outline(&root)?;
    let info = crate::work::info(open, &book.id)?;
    let stored = info.stored;
    let work = info.work;
    let mut lines = HashMap::new();
    let mut hooks = HashMap::new();
    let mut hashes = HashMap::new();
    for item in &project.tree.items {
        if item.item_type != ItemType::File {
            continue;
        }
        let rel = format!("{}/content/{}.nwd", book.path, item.handle);
        let Ok(doc) = crate::nwd::read_nwd(open, &rel) else {
            continue;
        };
        lines.insert(item.handle.clone(), description_line(&doc.text));
        if let Some(hook) = hook_line(&doc.text) {
            hooks.insert(item.handle.clone(), hook);
        }
        hashes.insert(item.handle.clone(), doc.hash);
    }
    let mut board = assemble(&project.tree.items, &book.path, &lines);
    let outline = crate::work::outline_nodes(&project.tree);
    decorate(&mut board, &work, &outline, &hooks, &hashes);
    board.stored = stored;
    Ok(board)
}

/// The `%Story.hook:` note of a document, if any (design § Serials).
pub(crate) fn hook_line(body: &str) -> Option<String> {
    body.lines().find_map(|line| {
        let (key, value) = tagged_value(line)?;
        (key.eq_ignore_ascii_case("story.hook") && !value.is_empty()).then(|| value.to_string())
    })
}

fn level_for_role(role: &str, flat: bool) -> WorkLevelKind {
    match role {
        "title" => WorkLevelKind::Title,
        "act" => WorkLevelKind::Group,
        "chapter" if flat => WorkLevelKind::Scene,
        "chapter" => WorkLevelKind::Unit,
        _ => WorkLevelKind::Scene,
    }
}

/// Labels, roles, words, targets, hooks, and release data on every card.
/// The structure (`bands`, `act`, `chapters`) does not change.
fn decorate(
    board: &mut BookBoard,
    work: &WorkMeta,
    outline: &[crate::work::OutlineNode],
    hooks: &HashMap<String, String>,
    hashes: &HashMap<String, String>,
) {
    let flat =
        !work.levels.unit.use_ && !outline.iter().any(|n| n.level == Some(WorkLevelKind::Unit));
    let words: HashMap<&str, u64> = outline
        .iter()
        .map(|n| (n.handle.as_str(), n.word_count))
        .collect();
    let numbered = work.levels.unit.numbered == Some(true);
    let numbers = crate::work::release_numbers(work, outline);
    let fill = |card: &mut BoardCard| {
        card.label = Some(
            work.levels
                .get(level_for_role(&card.role, flat))
                .label
                .clone(),
        );
        let node = work.nodes.get(&card.handle);
        card.work_role = node.and_then(|n| n.role);
        card.target_words = node.and_then(|n| n.target_words);
        card.hook = hooks.get(&card.handle).cloned();
        let own = words.get(card.handle.as_str()).copied().unwrap_or(0);
        card.words = Some(own);
        if let Some(release) = node.and_then(|n| n.release.as_ref()) {
            card.release_state = Some(release.state);
            if release.state == ReleaseState::Published {
                if let (Some(stored), Some(now)) =
                    (release.published_hash.as_deref(), hashes.get(&card.handle))
                {
                    card.published_edit = Some(stored.trim_start_matches("sha256:") != now);
                }
            }
        }
        if numbered {
            card.release_number = numbers.get(&card.handle).copied();
        }
    };
    if let Some(title) = board.title.as_mut() {
        fill(title);
    }
    for band in &mut board.bands {
        if let Some(act) = band.act.as_mut() {
            fill(act);
        }
        for chapter in &mut band.chapters {
            fill(&mut chapter.card);
            for scene in &mut chapter.scenes {
                fill(scene);
            }
            let inner: u64 = chapter.scenes.iter().filter_map(|s| s.words).sum();
            if let Some(w) = chapter.card.words.as_mut() {
                *w += inner;
            }
        }
        if let Some(act) = band.act.as_mut() {
            if act.role == "act" {
                let total: u64 = band.chapters.iter().filter_map(|c| c.card.words).sum();
                act.words = Some(total);
            }
        }
    }
    board.form = work.form;
    board.level_labels = Some(work.levels.clone());
    board.levels_in_use = crate::work::levels_in_use(work, outline);
    board.flat = flat;
}

fn assemble(items: &[NwxItem], book_path: &str, lines: &HashMap<String, String>) -> BookBoard {
    let Some(root) = items
        .iter()
        .find(|i| i.item_type == ItemType::Root && i.class == ItemClass::Novel)
    else {
        return BookBoard::default();
    };

    let mut title = None;
    let mut bands = Vec::new();
    let mut run = Vec::new();
    for child in children(items, &root.handle) {
        if title.is_none() && is_doc(child) && heading_is(child, "H1") {
            flush_run(&mut bands, &mut run);
            let card = doc_card(child, "title", book_path, lines);
            title = Some(card.clone());
            bands.push(BoardBand {
                act: Some(card),
                chapters: Vec::new(),
            });
            continue;
        }
        if child.item_type == ItemType::Folder && child.class == ItemClass::Novel {
            flush_run(&mut bands, &mut run);
            bands.push(BoardBand {
                act: Some(folder_card(child, "act")),
                chapters: chapters_in(items, &child.handle, book_path, lines),
            });
            continue;
        }
        if is_doc(child) && (heading_is(child, "H2") || heading_is(child, "H3")) {
            run.push(chapter_file(items, child, book_path, lines));
            continue;
        }
        flush_run(&mut bands, &mut run);
    }
    flush_run(&mut bands, &mut run);

    BookBoard {
        novel_root: root.handle.clone(),
        novel_name: root.name.clone(),
        title,
        bands,
        ..BookBoard::default()
    }
}

fn chapters_in(
    items: &[NwxItem],
    parent: &str,
    book_path: &str,
    lines: &HashMap<String, String>,
) -> Vec<BoardChapter> {
    let mut out = Vec::new();
    for child in children(items, parent) {
        if child.item_type == ItemType::Folder && child.class == ItemClass::Novel {
            out.push(BoardChapter {
                card: folder_card(child, "chapter"),
                scenes: scene_cards(items, &child.handle, book_path, lines),
            });
        } else if is_doc(child) && (heading_is(child, "H2") || heading_is(child, "H3")) {
            out.push(chapter_file(items, child, book_path, lines));
        }
    }
    out
}

fn chapter_file(
    items: &[NwxItem],
    item: &NwxItem,
    book_path: &str,
    lines: &HashMap<String, String>,
) -> BoardChapter {
    BoardChapter {
        card: doc_card(item, "chapter", book_path, lines),
        scenes: scene_cards(items, &item.handle, book_path, lines),
    }
}

fn scene_cards(
    items: &[NwxItem],
    parent: &str,
    book_path: &str,
    lines: &HashMap<String, String>,
) -> Vec<BoardCard> {
    children(items, parent)
        .into_iter()
        .filter(|child| is_doc(child) && heading_is(child, "H3"))
        .map(|child| doc_card(child, "scene", book_path, lines))
        .collect()
}

fn children<'a>(items: &'a [NwxItem], parent: &str) -> Vec<&'a NwxItem> {
    let mut kids: Vec<_> = items
        .iter()
        .filter(|i| i.parent.as_deref() == Some(parent))
        .collect();
    kids.sort_by(|a, b| a.order.cmp(&b.order).then(a.handle.cmp(&b.handle)));
    kids
}

fn flush_run(bands: &mut Vec<BoardBand>, run: &mut Vec<BoardChapter>) {
    if run.is_empty() {
        return;
    }
    bands.push(BoardBand {
        act: None,
        chapters: std::mem::take(run),
    });
}

fn is_doc(item: &NwxItem) -> bool {
    item.item_type == ItemType::File
        && item.class == ItemClass::Novel
        && item.layout != Some(ItemLayout::Note)
}

fn heading_is(item: &NwxItem, level: &str) -> bool {
    item.meta.heading.as_deref() == Some(level)
}

fn folder_card(item: &NwxItem, role: &str) -> BoardCard {
    BoardCard {
        handle: item.handle.clone(),
        role: role.to_string(),
        name: item.name.clone(),
        description: String::new(),
        rel: None,
        ..BoardCard::default()
    }
}

fn doc_card(
    item: &NwxItem,
    role: &str,
    book_path: &str,
    lines: &HashMap<String, String>,
) -> BoardCard {
    BoardCard {
        handle: item.handle.clone(),
        role: role.to_string(),
        name: item.name.clone(),
        description: lines.get(&item.handle).cloned().unwrap_or_default(),
        rel: Some(format!("{book_path}/content/{}.nwd", item.handle)),
        ..BoardCard::default()
    }
}

/// First non-empty `%Synopsis:` line, otherwise the first non-empty `%Short:` line.
pub(crate) fn description_line(body: &str) -> String {
    let mut short = None;
    for line in body.lines() {
        let Some((key, value)) = tagged_value(line) else {
            continue;
        };
        if value.is_empty() {
            continue;
        }
        if key.eq_ignore_ascii_case("synopsis") {
            return value.to_string();
        }
        if key.eq_ignore_ascii_case("short") && short.is_none() {
            short = Some(value.to_string());
        }
    }
    short.unwrap_or_default()
}

fn tagged_value(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim().strip_prefix('%')?.trim_start();
    let (key, value) = rest.split_once(':')?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    Some((key, value.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::create_book;
    use crate::items::{create_item, rename_item, tree};
    use crate::nwd::{read_nwd, write_nwd};
    use crate::open::{close, create as create_universe};
    use aa_ipc::ItemCreate;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> std::path::PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-board-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(open: &mut OpenUniverse, rel: &str, body: &str) {
        let read = read_nwd(open, rel).unwrap();
        write_nwd(open, rel, body, &read.hash, false).unwrap();
    }

    #[test]
    fn board_orders_root_chapters_before_an_act_and_reads_descriptions() {
        let parent = tmp();
        let mut uni = create_universe(&parent, "Shelf").unwrap();
        let book = create_book(&mut uni, "The Wake", "").unwrap();
        let rows = tree(&uni, &book.id).unwrap();
        let root = rows
            .iter()
            .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
            .unwrap()
            .clone();
        let title = rows
            .iter()
            .find(|i| i.heading.as_deref() == Some("H1"))
            .unwrap()
            .clone();
        let chapter = rows
            .iter()
            .find(|i| i.heading.as_deref() == Some("H2"))
            .unwrap()
            .clone();
        let scene = rows
            .iter()
            .find(|i| i.heading.as_deref() == Some("H3"))
            .unwrap()
            .clone();

        rename_item(&mut uni, &book.id, &chapter.handle, "Quay", false).unwrap();
        rename_item(&mut uni, &book.id, &scene.handle, "Watch", false).unwrap();
        put(
            &mut uni,
            title.rel.as_deref().unwrap(),
            "# The Wake\n\n%Synopsis: A harbor book\n",
        );
        put(
            &mut uni,
            chapter.rel.as_deref().unwrap(),
            "## Quay\n\n%synopsis: Night landing\n%Short: ignored\n",
        );
        put(
            &mut uni,
            scene.rel.as_deref().unwrap(),
            "### Watch\n\n%Synopsis:\n%Short: The watch\n",
        );

        let later = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(root.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Later".into(),
                heading: Some("H2".into()),
            },
            false,
        )
        .unwrap();
        put(
            &mut uni,
            later.rel.as_deref().unwrap(),
            "## Later\n\n%Synopsis:\n%Short:\n",
        );

        let act = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(root.handle.clone()),
                item_type: "FOLDER".into(),
                class: "NOVEL".into(),
                layout: None,
                name: "Act I".into(),
                heading: None,
            },
            false,
        )
        .unwrap();
        let market = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(act.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Market".into(),
                heading: Some("H2".into()),
            },
            false,
        )
        .unwrap();
        let day = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(market.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Day".into(),
                heading: Some("H3".into()),
            },
            false,
        )
        .unwrap();
        put(
            &mut uni,
            day.rel.as_deref().unwrap(),
            "### Day\n\n%Short: stalls\n%Synopsis: Market day\n",
        );
        let folded = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(act.handle.clone()),
                item_type: "FOLDER".into(),
                class: "NOVEL".into(),
                layout: None,
                name: "Folded".into(),
                heading: None,
            },
            false,
        )
        .unwrap();
        let inside = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(folded.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Inside".into(),
                heading: Some("H3".into()),
            },
            false,
        )
        .unwrap();
        put(
            &mut uni,
            inside.rel.as_deref().unwrap(),
            "### Inside\n\n%Short: A folded scene\n",
        );
        let loose = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(root.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Loose".into(),
                heading: Some("H3".into()),
            },
            false,
        )
        .unwrap();
        put(
            &mut uni,
            loose.rel.as_deref().unwrap(),
            "### Loose\n\n%Short: On its own\n",
        );
        let _beat = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(chapter.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("DOCUMENT".into()),
                name: "Beat".into(),
                heading: Some("H4".into()),
            },
            false,
        )
        .unwrap();
        let _scratch = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: Some(root.handle.clone()),
                item_type: "FILE".into(),
                class: "NOVEL".into(),
                layout: Some("NOTE".into()),
                name: "Scratch".into(),
                heading: Some("H3".into()),
            },
            false,
        )
        .unwrap();
        let _world = create_item(
            &mut uni,
            &book.id,
            ItemCreate {
                parent: None,
                item_type: "ROOT".into(),
                class: "WORLD".into(),
                layout: None,
                name: "World".into(),
                heading: None,
            },
            false,
        )
        .unwrap();

        let board = book_board(&uni, &book.id).unwrap();
        assert_eq!(board.novel_root, root.handle);
        assert_eq!(board.novel_name, "Novel");
        let title_card = board.title.expect("title");
        assert_eq!(title_card.role, "title");
        assert_eq!(title_card.name, "The Wake");
        assert_eq!(title_card.description, "A harbor book");
        assert!(title_card.rel.unwrap().ends_with(".nwd"));

        assert_eq!(board.bands.len(), 4);

        let title_band = &board.bands[0];
        let title_section = title_band.act.as_ref().expect("title section");
        assert_eq!(title_section.role, "title");
        assert_eq!(title_section.name, "The Wake");
        assert!(title_band.chapters.is_empty());

        let root_band = &board.bands[1];
        assert!(root_band.act.is_none());
        assert_eq!(root_band.chapters.len(), 2);
        assert_eq!(root_band.chapters[0].card.name, "Quay");
        assert_eq!(root_band.chapters[0].card.role, "chapter");
        assert_eq!(root_band.chapters[0].card.description, "Night landing");
        assert_eq!(root_band.chapters[0].scenes.len(), 1);
        assert_eq!(root_band.chapters[0].scenes[0].name, "Watch");
        assert_eq!(root_band.chapters[0].scenes[0].role, "scene");
        assert_eq!(root_band.chapters[0].scenes[0].description, "The watch");
        assert_eq!(root_band.chapters[1].card.name, "Later");
        assert_eq!(root_band.chapters[1].card.description, "");
        assert!(root_band.chapters[1].scenes.is_empty());

        let act_band = &board.bands[2];
        let act_card = act_band.act.as_ref().expect("act");
        assert_eq!(act_card.name, "Act I");
        assert_eq!(act_card.role, "act");
        assert_eq!(act_card.description, "");
        assert!(act_card.rel.is_none());
        assert_eq!(act_band.chapters.len(), 2);
        assert_eq!(act_band.chapters[0].card.name, "Market");
        assert_eq!(act_band.chapters[0].scenes.len(), 1);
        assert_eq!(act_band.chapters[0].scenes[0].name, "Day");
        assert_eq!(act_band.chapters[0].scenes[0].description, "Market day");
        assert_eq!(act_band.chapters[1].card.name, "Folded");
        assert_eq!(act_band.chapters[1].card.role, "chapter");
        assert_eq!(act_band.chapters[1].card.description, "");
        assert!(act_band.chapters[1].card.rel.is_none());
        assert_eq!(act_band.chapters[1].scenes.len(), 1);
        assert_eq!(act_band.chapters[1].scenes[0].name, "Inside");
        assert_eq!(act_band.chapters[1].scenes[0].description, "A folded scene");

        let loose_band = &board.bands[3];
        assert!(loose_band.act.is_none());
        assert_eq!(loose_band.chapters.len(), 1);
        assert_eq!(loose_band.chapters[0].card.name, "Loose");
        assert_eq!(loose_band.chapters[0].card.role, "chapter");
        assert_eq!(loose_band.chapters[0].card.description, "On its own");
        assert!(loose_band.chapters[0].scenes.is_empty());

        let names: Vec<&str> = board
            .bands
            .iter()
            .flat_map(|band| {
                band.act
                    .iter()
                    .map(|card| card.name.as_str())
                    .chain(band.chapters.iter().flat_map(|chapter| {
                        std::iter::once(chapter.card.name.as_str())
                            .chain(chapter.scenes.iter().map(|scene| scene.name.as_str()))
                    }))
            })
            .collect();
        assert!(!names.contains(&"Beat"));
        assert!(!names.contains(&"Scratch"));
        assert!(!names.contains(&"World"));
        let chapter_names: Vec<&str> = board
            .bands
            .iter()
            .flat_map(|band| {
                band.chapters
                    .iter()
                    .map(|chapter| chapter.card.name.as_str())
            })
            .collect();
        assert!(!chapter_names.contains(&"The Wake"));

        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }
}
