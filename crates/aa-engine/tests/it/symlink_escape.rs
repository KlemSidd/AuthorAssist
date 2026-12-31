//! A remote must not plant a symlink that reaches outside the universe.

use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};

use crate::{Harness, Scratch};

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

fn ident(h: &Harness) {
    h.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
}

fn hostile(remote: &Scratch, plant: impl Fn(&Path, &str)) -> (Harness, String, String) {
    let origin = remote.path().join("novel.git");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-q", "-b", "main"]);
    let url = format!("file://{}", origin.display());

    let maker = Harness::new("symlink-maker");
    let id = str_at(
        &maker.call("universe_create", json!({"name": "Shared World"})),
        "/universe/id",
    )
    .to_owned();
    let book = maker.call("book_create", json!({"title": "Tidewater", "slug": ""}));
    let rel = str_at(
        &maker.call("book_list_docs", json!({"bookId": str_at(&book, "/id")})),
        "/2/rel",
    )
    .to_owned();
    ident(&maker);
    maker.call("sync_set_remote", json!({"url": url.clone()}));
    maker.call("sync_run", json!({"mode": "sync"}));
    maker.call("universe_close", Value::Null);

    let clone = remote.path().join("clone");
    git(
        remote.path(),
        &["clone", "-q", &url, clone.to_str().unwrap()],
    );
    plant(&clone, &rel);
    git(&clone, &["add", "-A", "-f"]);
    git(
        &clone,
        &[
            "-c",
            "user.name=M",
            "-c",
            "user.email=m@example.com",
            "commit",
            "-q",
            "-m",
            "x",
        ],
    );
    git(&clone, &["push", "-q", "origin", "HEAD:main"]);

    let victim = Harness::new("symlink-victim");
    (victim, id, url)
}

fn refuse_hostile_open(victim: &Harness, id: &str, url: &str) {
    match victim
        .registry
        .invoke(&victim.engine, "universe_open_remote", json!({"url": url}))
    {
        Err(err) => assert_eq!(err.code, "path-escape", "{}", err.message),
        Ok(_) => {
            let err = victim.fails("universe_open", json!({"id": id}));
            assert_eq!(err, "path-escape");
        }
    }
}

fn list_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[cfg(unix)]
#[test]
fn a_symlinked_scene_is_refused_and_the_outside_file_is_untouched() {
    let remote = Scratch::new("symlink-scene");
    let secret = remote.path().join("private-diary.txt");
    std::fs::write(&secret, "### Diary\n\nOUTSIDE-SECRET line.\n").unwrap();
    let target = secret.clone();
    let (victim, id, url) = hostile(&remote, move |clone, rel| {
        std::fs::remove_file(clone.join(rel)).unwrap();
        std::os::unix::fs::symlink(&target, clone.join(rel)).unwrap();
    });
    refuse_hostile_open(&victim, &id, &url);
    assert_eq!(
        std::fs::read_to_string(&secret).unwrap(),
        "### Diary\n\nOUTSIDE-SECRET line.\n"
    );
}

#[cfg(unix)]
#[test]
fn a_symlinked_content_folder_is_refused_and_outside_files_stay() {
    let remote = Scratch::new("symlink-content");
    let outside = remote.path().join("Documents/OtherNovel/content");
    std::fs::create_dir_all(&outside).unwrap();
    let target = outside.clone();
    let (victim, id, url) = hostile(&remote, move |clone, rel| {
        let content = clone.join(rel).parent().unwrap().to_path_buf();
        for entry in std::fs::read_dir(&content).unwrap() {
            let entry = entry.unwrap();
            std::fs::copy(entry.path(), target.join(entry.file_name())).unwrap();
        }
        std::fs::remove_dir_all(&content).unwrap();
        std::os::unix::fs::symlink(&target, &content).unwrap();
    });
    let before = list_names(&outside);
    refuse_hostile_open(&victim, &id, &url);
    assert_eq!(list_names(&outside), before);
}

#[cfg(unix)]
#[test]
fn sync_refuses_a_symlink_the_remote_adds_later() {
    let remote = Scratch::new("symlink-sync");
    let origin = remote.path().join("novel.git");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-q", "-b", "main"]);
    let url = format!("file://{}", origin.display());

    let a = Harness::new("symlink-sync-a");
    let id = str_at(
        &a.call("universe_create", json!({"name": "Shared World"})),
        "/universe/id",
    )
    .to_owned();
    let book = a.call("book_create", json!({"title": "Tidewater", "slug": ""}));
    let rel = str_at(
        &a.call("book_list_docs", json!({"bookId": str_at(&book, "/id")})),
        "/2/rel",
    )
    .to_owned();
    ident(&a);
    a.call("sync_set_remote", json!({"url": url.clone()}));
    a.call("sync_run", json!({"mode": "sync"}));
    a.call("universe_close", Value::Null);

    let b = Harness::new("symlink-sync-b");
    b.call("universe_open_remote", json!({"url": url.clone()}));
    b.call("universe_open", json!({"id": id.clone()}));
    ident(&b);
    b.call("universe_close", Value::Null);

    let secret = remote.path().join("private-diary.txt");
    std::fs::write(&secret, "OUTSIDE-SECRET\n").unwrap();
    let clone = remote.path().join("clone");
    git(
        remote.path(),
        &["clone", "-q", &url, clone.to_str().unwrap()],
    );
    std::fs::remove_file(clone.join(&rel)).unwrap();
    std::os::unix::fs::symlink(&secret, clone.join(&rel)).unwrap();
    git(&clone, &["add", "-A", "-f"]);
    git(
        &clone,
        &[
            "-c",
            "user.name=M",
            "-c",
            "user.email=m@example.com",
            "commit",
            "-q",
            "-m",
            "x",
        ],
    );
    git(&clone, &["push", "-q", "origin", "HEAD:main"]);

    b.call("universe_open", json!({"id": id}));
    let err = b.fails("sync_run", json!({"mode": "get-latest"}));
    assert_eq!(err, "path-escape");
    assert_eq!(
        std::fs::read_to_string(&secret).unwrap(),
        "OUTSIDE-SECRET\n"
    );
}
