//! Build outline and scene-list edits must keep the writer's notes and empty chapters.

use serde_json::json;

use crate::Harness;

fn scenes_rel(h: &Harness, book: &str) -> String {
    let status = h.call("plan_get", json!({"bookId": book}));
    status["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["id"] == "scenes")
        .unwrap()["noteRel"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn write_note(h: &Harness, rel: &str, text: &str) {
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": read["hash"]}),
    );
}

fn typed_list(seed: &str) -> String {
    format!(
        "{}\n\n## Chapter One\n\nMara learns the harbor is mined; keep this from Ines.\n\n### Dawn\n%Synopsis: Mara cuts the rope.\n\n## Chapter Two\n\nStill open: who lights the fire?\n",
        seed.trim_end()
    )
}

#[test]
fn build_keeps_the_writers_scene_list_notes() {
    let h = Harness::new("scene-notes-build");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    h.call(
        "plan_start",
        json!({"spec": {"bookId": book, "steps": ["sentence", "scenes"]}}),
    );
    let rel = scenes_rel(&h, &book);
    let seed = h.call("nwd_read", json!({"rel": rel}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    let typed = typed_list(&seed);
    write_note(&h, &rel, &typed);
    h.call("plan_build_outline", json!({"bookId": book}));
    let after = h.call("nwd_read", json!({"rel": rel}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        after.contains("the harbor is mined") && after.contains("who lights the fire"),
        "Build outline deleted the writer's notes:\n{after}"
    );
    assert!(
        after.contains("## Chapter Two"),
        "Build outline dropped an empty chapter:\n{after}"
    );
}

#[test]
fn editing_the_grid_keeps_the_writers_scene_list_notes() {
    let h = Harness::new("scene-notes-grid");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewater", "slug": "tidewater"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    h.call(
        "plan_start",
        json!({"spec": {"bookId": book, "steps": ["sentence", "scenes"]}}),
    );
    let rel = scenes_rel(&h, &book);
    let seed = h.call("nwd_read", json!({"rel": rel}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    write_note(&h, &rel, &typed_list(&seed));
    let rows = h.call("plan_scene_list", json!({"bookId": book}));
    h.call("plan_set_scene_rows", json!({"bookId": book, "rows": rows}));
    let after = h.call("nwd_read", json!({"rel": rel}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        after.contains("the harbor is mined") && after.contains("who lights the fire"),
        "editing the grid deleted the writer's notes:\n{after}"
    );
    assert!(
        after.contains("## Chapter Two"),
        "editing the grid dropped an empty chapter:\n{after}"
    );
}
