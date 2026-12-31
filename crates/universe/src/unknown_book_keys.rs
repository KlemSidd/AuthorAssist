//! #154: keys on a `universe.json` `books[]` entry that this build does not
//! know must survive every path that rewrites `universe.json`. An older build
//! on a second device otherwise drops a newer build's per-book fields.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open::{close, create as create_universe, load_doc, OpenUniverse, UNIVERSE_FILE};

fn tmp() -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-book-extra-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Scalar, nested object, and array values, with names that sort before,
/// between, and after the schema keys.
fn unknown_keys() -> Map<String, Value> {
    let Value::Object(m) = json!({
        "aaFutureScalar": 7,
        "futureFlag": true,
        "mFutureNested": {
            "form": "novella",
            "levels": { "chapter": "Part", "scene": null },
            "targets": [12000, 40000]
        },
        "zzFutureList": [1, "two", { "three": 3 }, null, [4.5]]
    }) else {
        unreachable!()
    };
    m
}

fn raw(root: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(root.join(UNIVERSE_FILE)).unwrap()).unwrap()
}

/// Write unknown keys onto the named books straight into `universe.json`,
/// as a newer build would, then load it the way this build does.
fn seed(open: &mut OpenUniverse, book_ids: &[&str]) {
    let mut doc = raw(open.root());
    for book in doc["books"].as_array_mut().unwrap() {
        let id = book["id"].as_str().unwrap().to_string();
        if book_ids.contains(&id.as_str()) {
            let m = book.as_object_mut().unwrap();
            for (k, v) in unknown_keys() {
                m.insert(k, v);
            }
        }
    }
    fs::write(
        open.root().join(UNIVERSE_FILE),
        serde_json::to_string(&doc).unwrap(),
    )
    .unwrap();
    open.universe = load_doc(open.root()).unwrap();
}

fn assert_kept(root: &Path, book_ids: &[&str]) {
    let doc = raw(root);
    for id in book_ids {
        let book = doc["books"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["id"] == **id)
            .unwrap_or_else(|| panic!("book {id} missing"));
        for (k, v) in unknown_keys() {
            assert_eq!(book.get(&k), Some(&v), "book {id} lost {k}: {book}");
        }
    }
}

fn novel_root(open: &OpenUniverse, book_id: &str) -> String {
    crate::items::tree(open, book_id)
        .unwrap()
        .into_iter()
        .find(|i| i.item_type == "ROOT" && i.class == "NOVEL")
        .unwrap()
        .handle
}

fn write_body(open: &mut OpenUniverse, rel: &str, body: &str) {
    let hash = crate::nwd::read_nwd(open, rel).unwrap().hash;
    crate::nwd::write_nwd(open, rel, body, &hash, false).unwrap();
}

#[test]
fn rename_keeps_unknown_book_keys_and_survives_reopen() {
    let parent = tmp();
    let mut uni = create_universe(&parent, "Ember Sea").unwrap();
    let book = crate::book::create_book(&mut uni, "The Wake", "").unwrap();
    seed(&mut uni, &[&book.id]);
    assert_eq!(uni.universe.books[0].extra, unknown_keys());

    let root = novel_root(&uni, &book.id);
    crate::items::rename_item(&mut uni, &book.id, &root, "The Long Wake", false).unwrap();
    let doc = raw(uni.root());
    assert_eq!(doc["books"][0]["title"], "The Long Wake");
    assert_kept(uni.root(), &[&book.id]);

    close(&uni).unwrap();
    let mut reopened = crate::open::open(uni.root(), false).unwrap();
    assert_eq!(reopened.universe.books[0].extra, unknown_keys());
    crate::open::set_settings(
        &mut reopened,
        aa_ipc::UniverseSettings {
            generate_stub_notes: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    assert_kept(reopened.root(), &[&book.id]);
    close(&reopened).unwrap();
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn add_import_and_remove_book_keep_other_books_unknown_keys() {
    let parent = tmp();
    let mut uni = create_universe(&parent, "Ember Sea").unwrap();
    let first = crate::book::create_book(&mut uni, "The Wake", "").unwrap();
    let second = crate::book::create_book(&mut uni, "The Tide", "").unwrap();
    seed(&mut uni, &[&first.id, &second.id]);

    let third = crate::book::create_book(&mut uni, "The Shoal", "").unwrap();
    assert_kept(uni.root(), &[&first.id, &second.id]);
    assert!(uni
        .universe
        .books
        .iter()
        .find(|b| b.id == third.id)
        .unwrap()
        .extra
        .is_empty());

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nw-1.5");
    crate::book::import_nw(&mut uni, fixtures.join("tiny"), "").unwrap();
    assert_kept(uni.root(), &[&first.id, &second.id]);

    crate::book::delete_book(&mut uni, &third.id).unwrap();
    assert_kept(uni.root(), &[&first.id, &second.id]);
    crate::book::delete_book(&mut uni, &first.id).unwrap();
    assert_kept(uni.root(), &[&second.id]);

    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn book_from_collection_keeps_unknown_book_keys() {
    let parent = tmp();
    let mut uni = create_universe(&parent, "Ember Sea").unwrap();
    let book = crate::book::create_book(&mut uni, "The Wake", "").unwrap();
    seed(&mut uni, &[&book.id]);

    let collection = crate::holdings::create_collection(&mut uni, "Shorts").unwrap();
    let snippet = crate::holdings::create_snippet(&mut uni, &collection.handle, "One").unwrap();
    write_body(
        &mut uni,
        snippet.rel.as_deref().unwrap(),
        "### One\n\nThe first quill.\n",
    );
    let (made, _) = crate::holdings::book_from_collection(
        &mut uni,
        &collection.handle,
        "Shorts",
        aa_ipc::WorkPreset::Novel,
    )
    .unwrap();
    assert_ne!(made.id, book.id);
    assert_kept(uni.root(), &[&book.id]);

    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn export_keeps_unknown_book_keys() {
    let parent = tmp();
    let mut uni = create_universe(&parent, "Ember Sea").unwrap();
    let book = crate::book::create_book(&mut uni, "The Wake", "").unwrap();
    let scene = crate::items::tree(&uni, &book.id)
        .unwrap()
        .into_iter()
        .find(|i| i.heading.as_deref() == Some("H3"))
        .unwrap();
    write_body(
        &mut uni,
        scene.rel.as_deref().unwrap(),
        "### Night watch\n\nOnly the lamps.\n",
    );
    seed(&mut uni, &[&book.id]);

    // The reading copy writes nothing back except a renamed title.
    crate::epub::export_epub(&mut uni, &book.id, parent.join("ebook"), Some("en-US")).unwrap();
    assert_kept(uni.root(), &[&book.id]);

    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn canonical_save_puts_unknown_book_keys_sorted_after_schema_keys() {
    let parent = tmp();
    let mut uni = create_universe(&parent, "Ember Sea").unwrap();
    let book = crate::book::create_book(&mut uni, "The Wake", "").unwrap();
    seed(&mut uni, &[&book.id]);
    crate::open::save_doc(uni.root(), &uni.universe).unwrap();
    let text = fs::read_to_string(uni.root().join(UNIVERSE_FILE)).unwrap();
    let at = |k: &str| text.find(&format!("\"{k}\"")).unwrap();
    assert!(at("title") < at("path"));
    assert!(at("path") < at("aaFutureScalar"));
    assert!(at("aaFutureScalar") < at("futureFlag"));
    assert!(at("futureFlag") < at("mFutureNested"));
    assert!(at("mFutureNested") < at("zzFutureList"));
    // Saving what was just saved is byte-identical.
    let again = load_doc(uni.root()).unwrap();
    crate::open::save_doc(uni.root(), &again).unwrap();
    assert_eq!(
        fs::read_to_string(uni.root().join(UNIVERSE_FILE)).unwrap(),
        text
    );
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&parent);
}
