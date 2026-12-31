//! Series shelves in `universe.json` `series`: add, rename, remove, and the
//! books on each. A shelf lists `books[].id` values in shelf order. A book is
//! on at most one shelf. Shelf order never changes story order
//! (`books[].order`); **Place in story order** on a new work does that.

use aa_ipc::SeriesRef;

use crate::error::{Error, Result};
use crate::open::{rfc3339_now, save_doc, OpenUniverse};

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        Err(Error::InvalidName)
    } else {
        Ok(name.replace(['\n', '\r'], " "))
    }
}

/// Run `change` on the shelves and save. A failed save leaves the shelves
/// and the clock as they were.
fn with_series<T>(
    open: &mut OpenUniverse,
    change: impl FnOnce(&mut Vec<SeriesRef>) -> Result<T>,
) -> Result<T> {
    let before = open.universe.series.clone();
    let updated = open.universe.updated_at.clone();
    let mut shelves = before.clone().unwrap_or_default();
    let out = change(&mut shelves)?;
    open.universe.series = Some(shelves);
    open.universe.updated_at = Some(rfc3339_now());
    if let Err(e) = save_doc(open.root(), &open.universe) {
        open.universe.series = before;
        open.universe.updated_at = updated;
        return Err(e);
    }
    Ok(out)
}

fn shelf_mut<'a>(shelves: &'a mut [SeriesRef], series_id: &str) -> Result<&'a mut SeriesRef> {
    shelves
        .iter_mut()
        .find(|s| s.id == series_id)
        .ok_or_else(|| Error::UnknownSeries(series_id.to_string()))
}

/// The universe's shelves, empty when it has none.
pub fn series_list(open: &OpenUniverse) -> Vec<SeriesRef> {
    open.universe.series.clone().unwrap_or_default()
}

/// Add an empty shelf at the end. Returns it.
pub fn series_create(open: &mut OpenUniverse, name: &str) -> Result<SeriesRef> {
    let name = clean_name(name)?;
    let id = format!("s-{}", crate::id::new_ulid()?.to_lowercase());
    with_series(open, |shelves| {
        let shelf = SeriesRef {
            id,
            name,
            book_ids: Vec::new(),
            extra: Default::default(),
        };
        shelves.push(shelf.clone());
        Ok(shelf)
    })
}

/// Rename a shelf. Its books and their order stay.
pub fn series_rename(open: &mut OpenUniverse, series_id: &str, name: &str) -> Result<SeriesRef> {
    let name = clean_name(name)?;
    with_series(open, |shelves| {
        let shelf = shelf_mut(shelves, series_id)?;
        shelf.name = name;
        Ok(shelf.clone())
    })
}

/// Remove a shelf. Its books stay in the universe and the Library shows them
/// on the unnamed shelf with every other book that has no series.
pub fn series_remove(open: &mut OpenUniverse, series_id: &str) -> Result<()> {
    with_series(open, |shelves| {
        let at = shelves
            .iter()
            .position(|s| s.id == series_id)
            .ok_or_else(|| Error::UnknownSeries(series_id.to_string()))?;
        shelves.remove(at);
        Ok(())
    })
}

/// Where position `index` among the books the Library draws on shelf `k` falls
/// in that shelf's raw `book_ids`. The Library skips ids that are not books and
/// ids an earlier shelf already drew, so the two lists can differ. `None` or a
/// position past the drawn books is the raw end.
fn raw_insert_at(
    shelves: &[SeriesRef],
    k: usize,
    live: &std::collections::HashSet<String>,
    index: Option<usize>,
) -> usize {
    let mut seen = std::collections::HashSet::<&str>::new();
    for shelf in shelves.iter().take(k) {
        for id in &shelf.book_ids {
            seen.insert(id.as_str());
        }
    }
    let Some(shelf) = shelves.get(k) else {
        return 0;
    };
    let drawn: Vec<usize> = shelf
        .book_ids
        .iter()
        .enumerate()
        .filter(|(_, id)| live.contains(id.as_str()) && seen.insert(id.as_str()))
        .map(|(i, _)| i)
        .collect();
    index
        .and_then(|v| drawn.get(v).copied())
        .unwrap_or(shelf.book_ids.len())
}

/// Put a book on a shelf at `index` among the books the Library draws there
/// (the end when `None` or past them), or take it off every shelf when
/// `series_id` is `None`. A book is on one shelf at
/// most, so this also moves it off any other. On its own shelf this is a
/// reorder. `books[].order` is not touched.
pub fn series_place_book(
    open: &mut OpenUniverse,
    book_id: &str,
    series_id: Option<&str>,
    index: Option<usize>,
) -> Result<Vec<SeriesRef>> {
    let id = open
        .universe
        .books
        .iter()
        .find(|b| b.id == book_id || b.slug == book_id)
        .map(|b| b.id.clone())
        .ok_or_else(|| Error::UnknownBook(book_id.to_string()))?;
    let series_id = series_id.filter(|s| !s.is_empty());
    let live: std::collections::HashSet<String> =
        open.universe.books.iter().map(|b| b.id.clone()).collect();
    with_series(open, |shelves| {
        if let Some(series_id) = series_id {
            shelf_mut(shelves, series_id)?;
        }
        for shelf in shelves.iter_mut() {
            shelf.book_ids.retain(|b| *b != id);
        }
        if let Some(series_id) = series_id {
            let k = shelves
                .iter()
                .position(|s| s.id == series_id)
                .ok_or_else(|| Error::UnknownSeries(series_id.to_string()))?;
            let at = raw_insert_at(shelves, k, &live, index);
            shelf_mut(shelves, series_id)?
                .book_ids
                .insert(at, id.clone());
        }
        Ok(shelves.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::{create_book, delete_book};
    use crate::open::{close, create, open as reopen};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-series-{}-{n}-{seq}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn orders(open: &OpenUniverse) -> Vec<(String, u32)> {
        open.universe
            .books
            .iter()
            .map(|b| (b.id.clone(), b.order))
            .collect()
    }

    #[test]
    fn a_move_counts_only_the_books_the_library_draws() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let a = create_book(&mut uni, "A", "").unwrap().id;
        let b = create_book(&mut uni, "B", "").unwrap().id;
        uni.universe.series = Some(vec![
            SeriesRef {
                id: "s-1".into(),
                name: "One".into(),
                book_ids: vec![b.clone()],
                extra: Default::default(),
            },
            SeriesRef {
                id: "s-2".into(),
                name: "Two".into(),
                // A stale id and B, which shelf One already draws: Two shows [A].
                book_ids: vec!["missing".into(), a.clone(), b.clone()],
                extra: Default::default(),
            },
        ]);
        // Shelf One shows [B]. Moving A there "before B" (position 0) lands first.
        series_place_book(&mut uni, &a, Some("s-1"), Some(0)).unwrap();
        assert_eq!(series_list(&uni)[0].book_ids, vec![a.clone(), b.clone()]);
        // Shelf One shows [A, B]. Move A later: position 1 is after B.
        series_place_book(&mut uni, &a, Some("s-1"), Some(1)).unwrap();
        assert_eq!(series_list(&uni)[0].book_ids, vec![b.clone(), a.clone()]);
        // On Two, which draws nothing but has raw ids, position 0 still sits
        // before the hidden ids' end: the drawn order is what counts.
        series_place_book(&mut uni, &a, Some("s-2"), Some(0)).unwrap();
        let two = &series_list(&uni)[1];
        assert_eq!(two.book_ids.last(), Some(&a));
        close(&uni).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn shelves_add_rename_place_reorder_and_remove() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let wake = create_book(&mut uni, "The Wake", "").unwrap();
        let tide = create_book(&mut uni, "The Tide", "").unwrap();
        let reef = create_book(&mut uni, "The Reef", "").unwrap();
        let story_order = orders(&uni);

        let sea = series_create(&mut uni, "  Sea ").unwrap();
        assert_eq!(sea.name, "Sea");
        assert!(sea.id.starts_with("s-"));
        let land = series_create(&mut uni, "Land").unwrap();
        assert!(matches!(
            series_create(&mut uni, "  "),
            Err(Error::InvalidName)
        ));

        series_place_book(&mut uni, &wake.id, Some(&sea.id), None).unwrap();
        series_place_book(&mut uni, &tide.id, Some(&sea.id), None).unwrap();
        // Reorder on the same shelf.
        series_place_book(&mut uni, &tide.id, Some(&sea.id), Some(0)).unwrap();
        assert_eq!(
            series_list(&uni)[0].book_ids,
            vec![tide.id.clone(), wake.id.clone()]
        );
        // One shelf at most: moving to Land takes it off Sea.
        series_place_book(&mut uni, &tide.id, Some(&land.id), Some(9)).unwrap();
        let shelves = series_list(&uni);
        assert_eq!(shelves[0].book_ids, vec![wake.id.clone()]);
        assert_eq!(shelves[1].book_ids, vec![tide.id.clone()]);
        // Take it off every shelf.
        series_place_book(&mut uni, &tide.id, None, None).unwrap();
        assert!(series_list(&uni)[1].book_ids.is_empty());
        assert!(matches!(
            series_place_book(&mut uni, &reef.id, Some("s-missing"), None),
            Err(Error::UnknownSeries(_))
        ));
        assert!(matches!(
            series_place_book(&mut uni, "missing", Some(&sea.id), None),
            Err(Error::UnknownBook(_))
        ));

        let renamed = series_rename(&mut uni, &sea.id, "Open Sea").unwrap();
        assert_eq!(renamed.book_ids, vec![wake.id.clone()]);
        series_remove(&mut uni, &sea.id).unwrap();
        assert_eq!(uni.universe.books.len(), 3);
        assert_eq!(orders(&uni), story_order);

        let root = uni.root().to_path_buf();
        close(&uni).unwrap();
        let mut again = reopen(&root, false).unwrap();
        let shelves = series_list(&again);
        assert_eq!(shelves.len(), 1);
        assert_eq!(shelves[0].name, "Land");
        assert_eq!(orders(&again), story_order);
        assert!(matches!(
            series_rename(&mut again, &sea.id, "Gone"),
            Err(Error::UnknownSeries(_))
        ));
        delete_book(&mut again, &wake.id).unwrap();
        close(&again).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }
}
