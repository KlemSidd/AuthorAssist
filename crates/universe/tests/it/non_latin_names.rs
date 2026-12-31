#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! Titles without Latin letters still make a book or a Compendium page.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::InterchangeImportSpec;
use universe::{
    close, create, create_book, create_compendium, interchange_import, InterchangeFormat,
};

fn tmp(tag: &str) -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-slug-{tag}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn safe_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

#[test]
fn cyrillic_japanese_and_symbols_make_books_and_pages() {
    let dir = tmp("names");
    let mut uni = create(&dir, "Ember Sea").unwrap();
    let war = create_book(&mut uni, "Война и мир", "").unwrap();
    let tokyo = create_book(&mut uni, "東京", "").unwrap();
    let symbols = create_book(&mut uni, "***", "").unwrap();
    assert_eq!(war.title, "Война и мир");
    assert_eq!(tokyo.title, "東京");
    assert_eq!(symbols.title, "***");
    assert!(safe_slug(&war.slug), "{}", war.slug);
    assert!(safe_slug(&tokyo.slug), "{}", tokyo.slug);
    assert!(safe_slug(&symbols.slug), "{}", symbols.slug);
    assert_ne!(war.slug, tokyo.slug);
    assert_ne!(war.slug, symbols.slug);
    assert_ne!(tokyo.slug, symbols.slug);

    let natasha = create_compendium(&mut uni, "character", "Наташа").unwrap();
    assert_eq!(natasha.entry.name, "Наташа");
    assert!(safe_slug(&natasha.entry.slug), "{}", natasha.entry.slug);

    let src = dir.join("n.md");
    fs::write(&src, "# Анна Каренина\n\n## Один\n\nТекст.\n").unwrap();
    let imported = interchange_import(
        &mut uni,
        InterchangeFormat::Md,
        &src,
        &InterchangeImportSpec {
            place: "book".into(),
            book_id: None,
            parent: None,
            title: None,
            split_scenes: true,
            comp_type: Some("lore".into()),
        },
    )
    .unwrap();
    let book = uni
        .universe
        .books
        .iter()
        .find(|book| Some(book.id.as_str()) == imported.book_id.as_deref())
        .unwrap();
    assert_eq!(book.title, "Анна Каренина");
    assert!(safe_slug(&book.slug), "{}", book.slug);
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
}
