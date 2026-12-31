//! Crossed folder moves must not hide both folders.

use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};

use crate::Harness;

fn str_at<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{pointer} missing in {value}"))
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn write_doc(h: &Harness, rel: &str, text: &str) {
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": str_at(&read, "/hash")}),
    );
}

fn novel_handle(h: &Harness, book: &str) -> String {
    let tree = h.call("book_tree", json!({"bookId": book}));
    tree.as_array()
        .unwrap()
        .iter()
        .find(|item| item["itemType"] == "ROOT" && item["class"] == "NOVEL")
        .unwrap()["handle"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn parent_of(tree: &Value, handle: &str) -> String {
    tree.as_array()
        .unwrap()
        .iter()
        .find(|item| item["handle"] == handle)
        .unwrap()["parent"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

#[test]
fn crossed_folder_moves_do_not_hide_scenes() {
    let remote = crate::Scratch::new("loop-remote");
    let origin = remote.path().join("novel.git");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-q", "-b", "main"]);
    let url = format!("file://{}", origin.display());

    let a = Harness::new("loop-a");
    let id = str_at(
        &a.call("universe_create", json!({"name": "Ember Sea"})),
        "/universe/id",
    )
    .to_owned();
    let book = a.call("book_create", json!({"title": "Tidewater", "slug": ""}));
    let book_id = str_at(&book, "/id").to_owned();
    let novel = novel_handle(&a, &book_id);
    let f1 = str_at(
        &a.call(
            "item_create",
            json!({"bookId": book_id, "spec": {"parent": novel, "itemType": "FOLDER", "class": "NOVEL", "name": "Part One"}}),
        ),
        "/handle",
    )
    .to_owned();
    let f2 = str_at(
        &a.call(
            "item_create",
            json!({"bookId": book_id, "spec": {"parent": novel, "itemType": "FOLDER", "class": "NOVEL", "name": "Part Two"}}),
        ),
        "/handle",
    )
    .to_owned();
    let scene = a.call(
        "item_create",
        json!({"bookId": book_id, "spec": {"parent": f1, "itemType": "FILE", "class": "NOVEL", "layout": "DOCUMENT", "name": "Scene in part one", "heading": "H3"}}),
    );
    write_doc(
        &a,
        str_at(&scene, "/rel"),
        "### Scene in part one\n\nKEEPSAKE prose.\n",
    );
    a.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
    a.call("sync_set_remote", json!({"url": url.clone()}));
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    let b = Harness::new("loop-b");
    b.call("universe_open_remote", json!({"url": url}));
    b.call("universe_open", json!({"id": id.clone()}));
    b.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
    b.call("sync_run", json!({"mode": "sync"}));
    b.call("universe_close", Value::Null);

    a.call("universe_open", json!({"id": id.clone()}));
    a.call(
        "item_move",
        json!({"bookId": book_id, "handle": f1, "newParent": f2, "newOrder": 0}),
    );
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    b.call("universe_open", json!({"id": id}));
    b.call(
        "item_move",
        json!({"bookId": book_id, "handle": f2, "newParent": f1, "newOrder": 0}),
    );
    let report = b.call("sync_run", json!({"mode": "sync"}));
    let tree = b.call("book_tree", json!({"bookId": book_id}));
    let looped = parent_of(&tree, &f1) == f2 && parent_of(&tree, &f2) == f1;
    assert!(
        report["conflicts"]
            .as_array()
            .is_some_and(|c| !c.is_empty())
            || !looped,
        "{report} {tree}"
    );
    assert!(!looped, "{tree}");
}

#[test]
fn an_existing_folder_loop_still_shows_the_folders() {
    let h = Harness::new("loop-existing");
    let id = str_at(
        &h.call("universe_create", json!({"name": "Ember Sea"})),
        "/universe/id",
    )
    .to_owned();
    let book = h.call("book_create", json!({"title": "Tidewater", "slug": ""}));
    let book_id = str_at(&book, "/id").to_owned();
    let novel = novel_handle(&h, &book_id);
    let f1 = str_at(
        &h.call(
            "item_create",
            json!({"bookId": book_id, "spec": {"parent": novel, "itemType": "FOLDER", "class": "NOVEL", "name": "Part One"}}),
        ),
        "/handle",
    )
    .to_owned();
    let f2 = str_at(
        &h.call(
            "item_create",
            json!({"bookId": book_id, "spec": {"parent": novel, "itemType": "FOLDER", "class": "NOVEL", "name": "Part Two"}}),
        ),
        "/handle",
    )
    .to_owned();
    let scene = h.call(
        "item_create",
        json!({"bookId": book_id, "spec": {"parent": f1, "itemType": "FILE", "class": "NOVEL", "layout": "DOCUMENT", "name": "Scene in part one", "heading": "H3"}}),
    );
    write_doc(
        &h,
        str_at(&scene, "/rel"),
        "### Scene in part one\n\nKEEPSAKE prose.\n",
    );

    let live = h.scratch.path().join("data/universes").join(&id);
    let nwx = live.join("books").join(&book_id).join("nwProject.nwx");
    let xml = std::fs::read_to_string(&nwx).unwrap();
    let xml = xml
        .replace(
            &format!("handle=\"{f1}\" parent=\"{novel}\""),
            &format!("handle=\"{f1}\" parent=\"{f2}\""),
        )
        .replace(
            &format!("handle=\"{f2}\" parent=\"{novel}\""),
            &format!("handle=\"{f2}\" parent=\"{f1}\""),
        );
    std::fs::write(&nwx, xml).unwrap();

    let tree = h.call("book_tree", json!({"bookId": book_id}));
    assert_eq!(parent_of(&tree, &f1), novel, "{tree}");
    assert_eq!(parent_of(&tree, &f2), novel, "{tree}");
    let index = h.call("book_get_index", json!({"bookId": book_id}));
    assert!(index.to_string().contains("Scene in part one"), "{index}");
}
