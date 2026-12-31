//! A push the server refuses must not be reported as saved.

use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

use crate::Harness;

fn str_at<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{pointer} missing in {value}"))
}

fn git(dir: &Path, args: &[&str]) -> String {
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
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn write_doc(h: &Harness, rel: &str, text: &str) {
    let read = h.call("nwd_read", json!({"rel": rel}));
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": text, "expectedHash": str_at(&read, "/hash")}),
    );
}

struct GitDaemon(std::process::Child);

impl Drop for GitDaemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn git_daemon(root: &Path, repo: &str) -> (GitDaemon, String) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let child = Command::new("git")
        .args([
            "daemon",
            "--reuseaddr",
            "--listen=127.0.0.1",
            &format!("--port={port}"),
            &format!("--base-path={}", root.display()),
            "--export-all",
            "--enable=receive-pack",
            root.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let daemon = GitDaemon(child);
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    (daemon, format!("git://127.0.0.1:{port}/{repo}"))
}

fn refuse_pushes(origin: &Path) {
    let hook = origin.join("hooks/pre-receive");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(
        &hook,
        "#!/bin/sh\necho 'error: File exceeds the file size limit' >&2\nexit 1\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn a_refused_push_is_not_reported_as_saved() {
    let h = Harness::new("push-refuse");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call("book_create", json!({"title": "Tidewater", "slug": ""}));
    let docs = h.call("book_list_docs", json!({"bookId": str_at(&book, "/id")}));
    let rel = str_at(&docs, "/0/rel").to_owned();
    write_doc(&h, &rel, "### One\n\nBase line.\n");

    let origin = h.scratch.path().join("origin.git");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-q", "-b", "main"]);
    git(&origin, &["config", "daemon.receivepack", "true"]);
    std::fs::write(origin.join("git-daemon-export-ok"), "").unwrap();
    let (_daemon, url) = git_daemon(h.scratch.path(), "origin.git");

    h.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
    h.call("sync_set_remote", json!({"url": url}));
    h.call("sync_run", json!({"mode": "sync"}));
    let tip = git(&origin, &["rev-parse", "main"]);

    refuse_pushes(&origin);
    write_doc(&h, &rel, "### One\n\nA day of writing.\n");

    for mode in ["save-to-remote", "sync"] {
        let err = h
            .registry
            .invoke(&h.engine, "sync_run", json!({"mode": mode}))
            .expect_err(mode);
        assert!(
            err.message.contains("File exceeds the file size limit")
                || err.message.contains("pre-receive")
                || err.message.contains("push refused"),
            "{mode}: {} ({})",
            err.message,
            err.code
        );
        assert_eq!(git(&origin, &["rev-parse", "main"]), tip, "{mode}");
        let remote = git(&origin, &["show", &format!("main:{rel}")]);
        assert!(!remote.contains("A day of writing."), "{mode}: {remote}");
        let read = h.call("nwd_read", json!({"rel": rel}));
        let local = str_at(&read, "/text");
        assert!(local.contains("A day of writing."), "{local}");
        let status = h.call("sync_status", Value::Null);
        assert_eq!(status["chip"], "ahead", "{mode}: {status}");
    }
}
