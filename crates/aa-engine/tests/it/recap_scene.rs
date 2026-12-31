//! A manuscript scene is never a recap, even if work.json says so.

use serde_json::json;

use crate::Harness;

fn episode(h: &Harness, book: &str) -> String {
    let tree = h.call("book_tree", json!({"bookId": book}));
    tree.as_array()
        .unwrap()
        .iter()
        .find(|item| item["heading"] == "H2")
        .unwrap()["handle"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn scene(h: &Harness, book: &str) -> (String, String) {
    let tree = h.call("book_tree", json!({"bookId": book}));
    let item = tree
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|item| item["heading"] == "H3")
        .unwrap();
    (
        item["rel"].as_str().unwrap().to_owned(),
        item["handle"].as_str().unwrap().to_owned(),
    )
}

#[test]
fn work_set_or_recap_refuses_a_scene_marked_recap() {
    let h = Harness::new("recap-scene");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call(
        "book_create",
        json!({"title": "Tidewatch", "slug": "tidewatch", "preset": "serial"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (rel, handle) = scene(&h, &book);
    h.call(
        "settings_provider_set",
        json!({"config": {
            "provider": "custom",
            "modelId": "local-model",
            "baseUrl": "http://127.0.0.1:9",
            "apiFamily": "openai-completions"
        }}),
    );
    let info = h.call("work_get", json!({"bookId": book}));
    let mut work = info["work"].clone();
    work["nodes"][&handle] = json!({"role": "recap"});
    let set = h
        .registry
        .invoke(&h.engine, "work_set", json!({"bookId": book, "work": work}));
    let started = h.registry.invoke(
        &h.engine,
        "job_start",
        json!({"spec": {
            "job": "recap",
            "model": {"provider": "custom", "id": "local-model"},
            "input": {
                "type": "recap",
                "bookId": book,
                "recapPath": rel,
                "forEpisode": episode(&h, &book)
            }
        }}),
    );
    assert!(
        set.is_err(),
        "work_set must refuse role recap on a manuscript scene: {set:?}"
    );
    assert!(
        started.is_err(),
        "Recap must refuse a manuscript scene: {started:?}"
    );
}
