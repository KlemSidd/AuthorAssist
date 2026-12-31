#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

//! A compiled collection export reports a member that is not in the universe.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use universe::{close, interchange_export_text, open, InterchangeFormat};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/universe-forms")
}

fn tmp() -> PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("aa-coll-miss-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_tree(src: &std::path::Path, dest: &std::path::Path) {
    fs::create_dir_all(dest).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dest.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

#[test]
fn compiled_collection_text_export_reports_a_missing_member() {
    let dest = tmp();
    copy_tree(&fixtures(), &dest);
    let work_path = dest.join("books/ember-stories/work.json");
    let mut work: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&work_path).unwrap()).unwrap();
    work["members"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"bookId": "missing-member"}));
    fs::write(&work_path, serde_json::to_string_pretty(&work).unwrap()).unwrap();
    let uni = open(&dest, false).unwrap();
    let out = dest.with_file_name(format!(
        "{}-out",
        dest.file_name().unwrap().to_string_lossy()
    ));
    fs::create_dir_all(&out).unwrap();
    let path = interchange_export_text(
        &uni,
        InterchangeFormat::Txt,
        &out,
        &["book:ember-stories".to_string()],
    )
    .unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let warnings =
        universe::interchange_export_warnings(&uni, &["book:ember-stories".to_string()]).unwrap();
    assert!(text.contains("Alpha") || text.contains("Salt") || !text.is_empty());
    assert!(
        warnings.iter().any(|w| w.contains("missing-member")),
        "text export did not report the missing member: {warnings:?}\n{text}"
    );
    close(&uni).unwrap();
    let _ = fs::remove_dir_all(&dest);
    let _ = fs::remove_dir_all(&out);
}
