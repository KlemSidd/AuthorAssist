//! Every export format follows the outline after chapters are reordered.

use std::process::Command;

use serde_json::{json, Value};

use crate::{Harness, Scratch};

fn s<'a>(v: &'a Value, p: &str) -> &'a str {
    v.pointer(p)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{p} missing in {v}"))
}

fn write(h: &Harness, rel: &str, text: &str) {
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": s(&read, "/hash")}),
    );
}

fn order_of(text: &str, words: &[&str]) -> Vec<String> {
    let mut at: Vec<(usize, String)> = words
        .iter()
        .filter_map(|w| text.find(w).map(|i| (i, (*w).to_string())))
        .collect();
    at.sort();
    at.into_iter().map(|(_, w)| w).collect()
}

fn export_text(h: &Harness, book: &str, fmt: &str) -> String {
    let dest = Scratch::new("out");
    let file = h.call(
        "interchange_export",
        json!({
            "format": fmt,
            "dest": dest.path().display().to_string(),
            "keys": [format!("book:{book}")],
            "page": null,
            "language": null,
            "subtitle": null
        }),
    );
    let file = file.as_str().unwrap();
    if matches!(fmt, "docx" | "odt" | "word-styled" | "idml") {
        String::from_utf8_lossy(
            &Command::new("unzip")
                .args(["-p", file])
                .output()
                .unwrap()
                .stdout,
        )
        .into_owned()
    } else {
        std::fs::read_to_string(file).unwrap()
    }
}

fn chapter_names(h: &Harness, book: &str, handles: &[String]) -> Vec<String> {
    let tree = h.call("book_tree", json!({"bookId": book}));
    let mut rows: Vec<(i64, String)> = tree
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| handles.iter().any(|h| item["handle"] == json!(h)))
        .map(|item| {
            (
                item["order"].as_i64().unwrap(),
                item["name"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, name)| name).collect()
}

#[test]
fn exports_follow_the_outline_after_chapters_are_reordered() {
    let h = Harness::new("export-order");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = s(
        &h.call("book_create", json!({"title": "Tidewater", "slug": ""})),
        "/id",
    )
    .to_owned();
    let tree = h.call("book_tree", json!({"bookId": book}));
    let novel = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["itemType"] == "ROOT" && item["class"] == "NOVEL")
        .unwrap()["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut handles = Vec::new();
    for word in ["ALPHA", "BRAVO", "CHARLIE"] {
        let item = h.call(
            "item_create",
            json!({"bookId": book, "spec": {
                "parent": novel,
                "itemType": "FILE",
                "class": "NOVEL",
                "layout": "DOCUMENT",
                "name": word,
                "heading": "H2"
            }}),
        );
        write(
            &h,
            s(&item, "/rel"),
            &format!("## {word}\n\nText of {word}.\n"),
        );
        handles.push(s(&item, "/handle").to_owned());
    }
    let first = h
        .call("book_tree", json!({"bookId": book}))
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["handle"] == json!(handles[0]))
        .unwrap()["order"]
        .as_i64()
        .unwrap();
    h.call(
        "item_move",
        json!({"bookId": book, "handle": handles[2], "newParent": novel, "newOrder": first}),
    );
    assert_eq!(
        chapter_names(&h, &book, &handles),
        ["CHARLIE", "ALPHA", "BRAVO"]
    );
    let want = vec![
        "Text of CHARLIE".to_string(),
        "Text of ALPHA".into(),
        "Text of BRAVO".into(),
    ];
    let words = ["Text of ALPHA", "Text of BRAVO", "Text of CHARLIE"];
    let mut wrong = Vec::new();
    for fmt in [
        "md",
        "txt",
        "html",
        "docx",
        "odt",
        "word-styled",
        "idml",
        "pandoc",
    ] {
        let got = order_of(&export_text(&h, &book, fmt), &words);
        if got != want {
            wrong.push(format!("{fmt}: {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "wrong chapter order in {wrong:?}");
}

#[test]
fn exports_follow_nested_folder_order() {
    let h = Harness::new("export-nested");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = s(
        &h.call("book_create", json!({"title": "Tidewater", "slug": ""})),
        "/id",
    )
    .to_owned();
    let tree = h.call("book_tree", json!({"bookId": book}));
    let novel = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["itemType"] == "ROOT" && item["class"] == "NOVEL")
        .unwrap()["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut folders = Vec::new();
    for (folder, scene) in [("EAST", "HARBOR"), ("WEST", "CLIFF")] {
        let folder_item = h.call(
            "item_create",
            json!({"bookId": book, "spec": {
                "parent": novel,
                "itemType": "FOLDER",
                "class": "NOVEL",
                "name": folder
            }}),
        );
        let scene_item = h.call(
            "item_create",
            json!({"bookId": book, "spec": {
                "parent": s(&folder_item, "/handle"),
                "itemType": "FILE",
                "class": "NOVEL",
                "layout": "DOCUMENT",
                "name": scene,
                "heading": "H3"
            }}),
        );
        write(
            &h,
            s(&scene_item, "/rel"),
            &format!("### {scene}\n\nText of {scene}.\n"),
        );
        folders.push(s(&folder_item, "/handle").to_owned());
    }
    let first = h
        .call("book_tree", json!({"bookId": book}))
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["handle"] == json!(folders[0]))
        .unwrap()["order"]
        .as_i64()
        .unwrap();
    h.call(
        "item_move",
        json!({"bookId": book, "handle": folders[1], "newParent": novel, "newOrder": first}),
    );
    let want = vec!["Text of CLIFF".to_string(), "Text of HARBOR".into()];
    let words = ["Text of HARBOR", "Text of CLIFF"];
    let mut wrong = Vec::new();
    for fmt in [
        "md",
        "txt",
        "html",
        "docx",
        "odt",
        "word-styled",
        "idml",
        "pandoc",
    ] {
        let got = order_of(&export_text(&h, &book, fmt), &words);
        if got != want {
            wrong.push(format!("{fmt}: {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "wrong nested order in {wrong:?}");
}
