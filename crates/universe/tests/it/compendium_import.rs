#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! Compendium import keeps every source line, including repeated labels.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use aa_ipc::InterchangeImportSpec;
use universe::{
    close, create, interchange_import, list_compendium, read_compendium, InterchangeFormat,
};

fn tmp(tag: &str) -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-comp-imp-{tag}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn spec(comp_type: &str) -> InterchangeImportSpec {
    InterchangeImportSpec {
        place: "compendium".into(),
        book_id: None,
        parent: None,
        title: None,
        split_scenes: false,
        comp_type: Some(comp_type.into()),
    }
}

fn import_page(tag: &str, name: &str, text: &str, comp_type: &str) -> (String, String) {
    let dir = tmp(tag);
    let mut uni = create(&dir, "Ember Sea").unwrap();
    let src = dir.join(name);
    fs::write(&src, text).unwrap();
    interchange_import(&mut uni, InterchangeFormat::Md, &src, &spec(comp_type)).unwrap();
    let id = list_compendium(&uni).unwrap()[0].id.clone();
    let got = read_compendium(&uni, &id).unwrap();
    let fields = serde_json::to_string(&got.entry.fields).unwrap();
    let page = got.nwd;
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dir);
    (page, fields)
}

#[test]
fn repeated_label_keeps_every_value() {
    let (page, fields) = import_page(
        "scar",
        "mara.md",
        "# Mara Voss\n\nA harbor pilot.\n\nScar: left hand, from the winch.\nScar: throat, from her brother.\n",
        "character",
    );
    let all = format!("{page}\n{fields}");
    assert!(all.contains("from the winch"), "{all}");
    assert!(all.contains("from her brother"), "{all}");
}

#[test]
fn dialogue_page_stays_prose() {
    let (page, fields) = import_page(
        "oath",
        "oath.md",
        "# The Oath Scene\n\nMara: I will not go back to the harbor.\nJon: Then we both drown.\nMara: Better that than kneel.\n",
        "lore",
    );
    let all = format!("{page}\n{fields}");
    assert!(all.contains("I will not go back to the harbor"), "{all}");
    assert!(all.contains("Then we both drown"), "{all}");
    assert!(all.contains("Better that than kneel"), "{all}");
    assert!(
        page.contains("Mara: I will not go back to the harbor."),
        "dialogue was peeled into fields:\npage:\n{page}\nfields: {fields}"
    );
}
