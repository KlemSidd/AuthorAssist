//! Writer journeys (#767): whole workflows through the command registry, from an empty app
//! to what the writer ends up with. Each test chains features that other tests cover one at
//! a time. The model and the S3 bucket are local stand-ins; nothing leaves the machine.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::story::{fake_model, pending_patches, use_model, Reply};
use crate::{Harness, Scratch};

fn s<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{pointer} missing in {value}"))
}

/// Creates a universe and one novel. Returns `(universe id, book id)`.
fn new_novel(h: &Harness) -> (String, String) {
    let universe = h.call("universe_create", json!({"name": "Ember Sea"}));
    let book = h.call("book_create", json!({"title": "Tidewater", "slug": ""}));
    (
        s(&universe, "/universe/id").to_owned(),
        s(&book, "/id").to_owned(),
    )
}

fn novel_root(h: &Harness, book: &str) -> String {
    let tree = h.call("book_tree", json!({"bookId": book}));
    let root = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["itemType"] == "ROOT" && item["class"] == "NOVEL")
        .unwrap_or_else(|| panic!("no Novel root in {tree}"));
    s(root, "/handle").to_owned()
}

/// Adds a document under the Novel root. Returns `(handle, rel)`.
fn new_doc(h: &Harness, book: &str, name: &str, heading: &str) -> (String, String) {
    let parent = novel_root(h, book);
    let item = h.call(
        "item_create",
        json!({"bookId": book, "spec": {
            "parent": parent,
            "itemType": "FILE",
            "class": "NOVEL",
            "layout": "DOCUMENT",
            "name": name,
            "heading": heading
        }}),
    );
    (s(&item, "/handle").to_owned(), s(&item, "/rel").to_owned())
}

fn text(h: &Harness, rel: &str) -> String {
    s(&h.call("nwd_read", json!({"rel": rel})), "/text").to_owned()
}

/// Types `added` at the end of a document the way the editor does: the typed span is
/// recorded as the writer's, then the document is saved. Returns the saved text.
fn type_at_end(h: &Harness, rel: &str, added: &str) -> String {
    let read = h.call("nwd_read", json!({"rel": rel}));
    let before = s(&read, "/text");
    let after = format!("{before}{added}");
    let at = before.chars().count();
    h.call(
        "attribution_apply",
        json!({"path": rel, "body": after, "changes": [{
            "from": at, "to": at, "insertLen": added.chars().count(), "source": "user"
        }]}),
    );
    h.call(
        "nwd_write",
        json!({"rel": rel, "contents": after, "expectedHash": s(&read, "/hash")}),
    );
    after
}

/// Words from `source` in one document, from the report the writer sees.
fn words(h: &Harness, book: &str, rel: &str, source: &str) -> u64 {
    let report = h.call("attribution_report", json!({"bookId": book}));
    let file = report["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == rel)
        .unwrap_or_else(|| panic!("{rel} is not in {report}"));
    assert_eq!(file["stale"], false, "{file}");
    file["words"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|count| count["source"] == source)
        .map(|count| count["words"].as_u64().unwrap())
        .sum()
}

/// Exports a book as HTML, the copy for readers, and returns what is in the file. Plain text
/// and Markdown keep the scene markup, synopsis lines included.
fn export_html(h: &Harness, book: &str) -> String {
    let dest = Scratch::new("journey-out");
    let file = h.call(
        "interchange_export",
        json!({
            "format": "html",
            "dest": dest.path().display().to_string(),
            "keys": [format!("book:{book}")]
        }),
    );
    std::fs::read_to_string(file.as_str().unwrap()).unwrap()
}

/// Every phrase is in `text`, in this order.
fn assert_in_order(text: &str, phrases: &[&str]) {
    let mut from = 0;
    for phrase in phrases {
        let at = text[from..]
            .find(phrase)
            .unwrap_or_else(|| panic!("{phrase:?} is missing or out of order in:\n{text}"));
        from += at + phrase.len();
    }
}

#[test]
fn write_a_book_close_it_come_back_and_export_it() {
    let h = Harness::new("journey-write");
    let (universe, book) = new_novel(&h);
    let (_, harbor) = new_doc(&h, &book, "Harbor", "H2");
    let (storm, storm_rel) = new_doc(&h, &book, "Storm", "H2");
    let (_, landfall) = new_doc(&h, &book, "Landfall", "H2");
    type_at_end(&h, &harbor, "\n\nMara cut the rope.\n");
    type_at_end(&h, &storm_rel, "\n\nThe mast went over.\n");
    let landfall_text = type_at_end(&h, &landfall, "\n\nNobody met the boat.\n");
    assert_eq!(words(&h, &book, &harbor, "user"), 4);

    h.call("universe_close", Value::Null);
    h.call("universe_open", json!({"id": universe}));
    assert_eq!(text(&h, &landfall), landfall_text);

    // Second session: more writing, and Storm moves to the end of the book.
    type_at_end(&h, &harbor, "\nThe tide took it.\n");
    let tree = h.call("book_tree", json!({"bookId": book}));
    let last = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "Landfall")
        .unwrap()["order"]
        .as_i64()
        .unwrap();
    h.call(
        "item_move",
        json!({
            "bookId": book,
            "handle": storm,
            "newParent": novel_root(&h, &book),
            "newOrder": last
        }),
    );
    let story = [
        "Mara cut the rope.",
        "The tide took it.",
        "Nobody met the boat.",
        "The mast went over.",
    ];
    assert_in_order(&export_html(&h, &book), &story);
    // The writer's words are still the writer's after a restart.
    assert_eq!(words(&h, &book, &harbor, "user"), 8);

    // The order and the text survive one more restart, and the EPUB is written.
    h.call("universe_close", Value::Null);
    h.call("universe_open", json!({"id": universe}));
    assert_in_order(&export_html(&h, &book), &story);
    let out = Scratch::new("journey-epub");
    let epub = h.call(
        "epub_export",
        json!({"bookId": book, "dest": out.path().display().to_string()}),
    );
    assert_in_order(&zip_text(Path::new(s(&epub, "/epub")), ".xhtml"), &story);
}

/// The text of every zip entry whose name ends with `ext`, in archive order.
fn zip_text(path: &Path, ext: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        if entry.name().unwrap().ends_with(ext) {
            entry.read_to_string(&mut out).unwrap();
        }
    }
    out
}

/// A Word file as a writer would bring it: styled headings and paragraphs, one with a run
/// in italics.
fn word_file(path: &Path) {
    let para = |style: &str, runs: &str| {
        format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{runs}</w:p>")
    };
    let run = |text: &str| format!("<w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r>");
    let italic = |text: &str| format!("<w:r><w:rPr><w:i/></w:rPr><w:t>{text}</w:t></w:r>");
    let body = [
        para("Heading1", &run("Salt Road")),
        para("Heading2", &run("Harbor")),
        para(
            "Normal",
            &format!("{}{}{}", run("Mara "), italic("never"), run(" went back.")),
        ),
        para("Heading2", &run("Storm")),
        para("Normal", &run("The mast went over.")),
    ]
    .concat();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    zip.start_file(
        "word/document.xml",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(format!("<w:document><w:body>{body}</w:body></w:document>").as_bytes())
        .unwrap();
    zip.finish().unwrap();
}

#[test]
fn bring_in_a_word_manuscript_revise_it_and_export_it() {
    let h = Harness::new("journey-word");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let files = Scratch::new("journey-word-src");
    let src = files.path().join("salt-road.docx");
    word_file(&src);
    let src = src.display().to_string();

    let preview = h.call("interchange_preview", json!({"format": "docx", "src": src}));
    let chapters: Vec<&str> = preview["chapters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|chapter| s(chapter, "/name"))
        .collect();
    assert_eq!(chapters, ["Harbor", "Storm"], "{preview}");

    let imported = h.call(
        "interchange_import",
        json!({"format": "docx", "src": src, "spec": {"place": "book", "splitScenes": false}}),
    );
    let book = s(&imported, "/bookId").to_owned();
    let harbor = imported["rels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|rel| rel.as_str().unwrap())
        .find(|rel| text(&h, rel).contains("went back."))
        .unwrap()
        .to_owned();
    assert!(
        text(&h, &harbor).contains("Mara _never_ went back."),
        "the italics are kept: {}",
        text(&h, &harbor)
    );

    let before = words(&h, &book, &harbor, "imported");
    assert!(before >= 4, "{before} imported words");
    type_at_end(&h, &harbor, "\nShe sent the boat instead.\n");
    // Revising does not turn imported words into typed ones, or the reverse.
    assert_eq!(words(&h, &book, &harbor, "imported"), before);
    assert_eq!(words(&h, &book, &harbor, "user"), 5);

    let out = Scratch::new("journey-word-out");
    let file = h.call(
        "interchange_export",
        json!({
            "format": "docx",
            "dest": out.path().display().to_string(),
            "keys": [format!("book:{book}")]
        }),
    );
    let document = zip_text(Path::new(file.as_str().unwrap()), "word/document.xml");
    assert_in_order(
        &document,
        &[
            "Harbor",
            "never",
            "She sent the boat instead.",
            "Storm",
            "The mast went over.",
        ],
    );
}

/// Starts a job and waits for its end.
fn run_job(h: &Harness, spec: Value) {
    h.engine.events().drain();
    let id = s(&h.call("job_start", json!({"spec": spec})), "/id").to_owned();
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut end = Value::Null;
    loop {
        for event in h.engine.events().drain() {
            if event.name == "job:event" && event.payload["type"] == "job_end" {
                end = event.payload;
            } else if event.name == "job:ended" && event.payload["id"] == id.as_str() {
                assert!(end.is_object(), "no job_end before job:ended");
                assert_ne!(end["reason"], "failed", "{end}");
                return;
            }
        }
        assert!(Instant::now() < deadline, "the job did not end");
        h.engine.events().wait(Duration::from_millis(200));
    }
}

#[test]
fn extract_facts_accept_them_and_check_the_next_scene() {
    let h = Harness::new("journey-extract");
    let (_, book) = new_novel(&h);
    let (_, harbor) = new_doc(&h, &book, "Harbor", "H3");
    let (_, dawn) = new_doc(&h, &book, "Dawn", "H3");
    let harbor_text = type_at_end(&h, &harbor, "\n\nMara, the pilot, has grey eyes.\n");
    let dawn_text = type_at_end(&h, &dawn, "\n\nMara's brown eyes found the light.\n");
    let model_ref = json!({"provider": "custom", "id": "local-model"});

    // Extract proposes Mara. Nothing is in the Compendium until the writer accepts.
    let model = fake_model(
        vec![
            Reply::Tool(
                "propose_compendium_patch",
                json!({"summary": "Add Mara", "files": [
                    {"path": "compendium/characters/mara.json", "newFile": true, "set": {
                        "schemaVersion": 1, "id": "mara", "slug": "mara", "type": "character",
                        "name": "Mara", "nwd": "compendium/characters/mara.nwd",
                        "tags": ["Mara"], "fields": {"eyes": "grey"}
                    }},
                    {"path": "compendium/characters/mara.nwd", "newFile": true,
                     "nwd": "# Mara\n\nA harbor pilot.\n"}
                ]}),
            ),
            Reply::Text("Done."),
        ],
        false,
    );
    use_model(&h, &model);
    run_job(
        &h,
        json!({"job": "extract", "model": model_ref,
               "input": {"type": "extract", "scenePath": harbor}}),
    );
    let sent = model.bodies.lock().unwrap()[0].to_string();
    assert!(sent.contains("grey eyes"), "the model saw the scene");
    let pending = pending_patches(&h);
    assert_eq!(pending.len(), 1, "{pending:?}");
    h.fails("compendium_read", json!({"id": "mara"}));

    h.call("patch_apply", json!({"id": pending[0]["id"]}));
    assert!(pending_patches(&h).is_empty());
    let mara = h.call("compendium_read", json!({"id": "mara"}));
    assert!(s(&mara, "/nwd").contains("A harbor pilot."));
    assert_eq!(s(&mara, "/entry/fields/eyes"), "grey", "{mara}");

    // Check gets the accepted fact with the next scene, and proposes a fix.
    let fixed = dawn_text.replace("brown eyes", "grey eyes");
    let model = fake_model(
        vec![
            Reply::Tool(
                "propose_manuscript_patch",
                json!({"summary": "Mara's eyes are grey",
                       "files": [{"path": dawn, "nwd": fixed}]}),
            ),
            Reply::Text("Done."),
        ],
        false,
    );
    use_model(&h, &model);
    run_job(
        &h,
        json!({"job": "check", "model": model_ref, "explicitCompendiumIds": ["mara"],
               "input": {"type": "check", "scenePath": dawn}}),
    );
    let sent = model.bodies.lock().unwrap()[0].to_string();
    assert!(sent.contains("brown eyes"), "the model saw the scene");
    assert!(sent.contains("mara"), "the model was told about Mara");

    // The scene changes only on Accept, and only the accepted word is the model's.
    assert_eq!(text(&h, &dawn), dawn_text);
    let pending = pending_patches(&h);
    assert_eq!(pending.len(), 1, "{pending:?}");
    h.call("patch_apply", json!({"id": pending[0]["id"]}));
    assert_eq!(text(&h, &dawn), fixed);
    assert_eq!(text(&h, &harbor), harbor_text);
    // A word belongs to the source of its first letter (docs/addressing-ai.md).
    assert_eq!(words(&h, &book, &dawn, "tooling-llm"), 1);
    assert_eq!(words(&h, &book, &dawn, "user"), 5);
}

#[test]
fn plan_a_novel_build_its_outline_and_draft_it() {
    let h = Harness::new("journey-plan");
    let (universe, book) = new_novel(&h);
    let status = h.call(
        "plan_start",
        json!({"spec": {"bookId": book, "steps": ["sentence", "scenes"]}}),
    );
    let note = |id: &str| {
        let step = status["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["id"] == id)
            .unwrap();
        s(step, "/noteRel").to_owned()
    };
    type_at_end(
        &h,
        &note("sentence"),
        "\n\nA pilot must sink the ship she loves.\n",
    );
    type_at_end(
        &h,
        &note("scenes"),
        "\n\n## Harbor\n\n### Dawn\n%Synopsis: Mara cuts the rope.\n\n### Noon\n%Synopsis: Ines lies.\n\n## Open sea\n\n### Dusk\n%Synopsis: The ship burns.\n",
    );
    h.call(
        "plan_set_step",
        json!({"bookId": book, "step": "sentence", "stepState": "done"}),
    );

    let built = h.call("plan_build_outline", json!({"bookId": book}));
    let scenes = built["scenes"].as_array().unwrap();
    assert_eq!(scenes.len(), 3, "{built}");
    let rels: Vec<String> = scenes
        .iter()
        .map(|scene| s(scene, "/rel").to_owned())
        .collect();
    for (rel, synopsis) in rels
        .iter()
        .zip(["Mara cuts the rope.", "Ines lies.", "The ship burns."])
    {
        assert!(text(&h, rel).contains(synopsis), "{}", text(&h, rel));
    }

    type_at_end(&h, &rels[0], "\n\nThe rope parted.\n");
    type_at_end(&h, &rels[1], "\n\nInes smiled at the harbormaster.\n");
    type_at_end(&h, &rels[2], "\n\nBy dark there was only smoke.\n");

    // Building again does not make a second set of scenes or touch the draft.
    let again = h.call("plan_build_outline", json!({"bookId": book}));
    assert_eq!(again["scenes"], json!([]), "{again}");

    h.call("universe_close", Value::Null);
    h.call("universe_open", json!({"id": universe}));
    let plan = h.call("plan_get", json!({"bookId": book}));
    assert_eq!(plan["done"], 1, "{plan}");
    let exported = export_html(&h, &book);
    assert_in_order(
        &exported,
        &[
            "The rope parted.",
            "Ines smiled at the harbormaster.",
            "By dark there was only smoke.",
        ],
    );
    // Plan notes are not part of the book.
    assert!(!exported.contains("must sink the ship"), "{exported}");
    assert!(!exported.contains("Mara cuts the rope"), "{exported}");
}

fn identify(h: &Harness) {
    h.call(
        "sync_set_identity",
        json!({"name": "Ada", "email": "ada@example.com"}),
    );
}

fn sync(h: &Harness) -> Value {
    h.call("sync_run", json!({"mode": "sync"}))
}

#[test]
fn write_on_two_computers_and_settle_a_conflict() {
    let remote = Scratch::new("journey-remote");
    let made = std::process::Command::new("git")
        .args(["init", "--bare", "-q", "-b", "main"])
        .arg(remote.path())
        .status()
        .unwrap();
    assert!(made.success());
    let url = format!("file://{}", remote.path().display());

    // The desktop starts the book and saves it to the remote.
    let desktop = Harness::new("journey-desktop");
    let (universe, book) = new_novel(&desktop);
    let (_, harbor) = new_doc(&desktop, &book, "Harbor", "H2");
    let (_, storm) = new_doc(&desktop, &book, "Storm", "H2");
    let base = type_at_end(&desktop, &harbor, "\n\nMara waited.\n");
    identify(&desktop);
    desktop.call("sync_set_remote", json!({"url": url}));
    assert_eq!(sync(&desktop)["pushed"], true);
    desktop.call("universe_close", Value::Null);

    // The laptop gets it.
    let laptop = Harness::new("journey-laptop");
    laptop.call("universe_open_remote", json!({"url": url}));
    laptop.call("universe_open", json!({"id": universe}));
    identify(&laptop);
    assert_eq!(text(&laptop, &harbor), base);

    // Both change the same line before either sees the other's change. The desktop also
    // writes a scene the laptop does not touch.
    desktop.call("universe_open", json!({"id": universe}));
    let save = |h: &Harness, new: &str| {
        let read = h.call("nwd_read", json!({"rel": harbor}));
        h.call(
            "nwd_write",
            json!({"rel": harbor, "contents": new, "expectedHash": s(&read, "/hash")}),
        );
    };
    save(&desktop, &base.replace("Mara waited.", "Mara slept."));
    let storm_text = type_at_end(&desktop, &storm, "\n\nThe mast went over.\n");
    sync(&desktop);
    desktop.call("universe_close", Value::Null);

    save(&laptop, &base.replace("Mara waited.", "Mara ran."));
    let report = sync(&laptop);
    assert_eq!(report["status"]["chip"], "conflict", "{report}");

    // The writer sees both versions and keeps a line of their own.
    let files = laptop.call("sync_conflict_files", Value::Null);
    let files = files.as_array().unwrap();
    assert_eq!(files.len(), 1, "only the scene conflicts: {files:?}");
    assert_eq!(files[0]["path"], harbor.as_str());
    let sides = format!("{}{}", s(&files[0], "/ours"), s(&files[0], "/theirs"));
    assert!(sides.contains("Mara ran.") && sides.contains("Mara slept."));
    let settled = base.replace("Mara waited.", "Mara slept, then ran.");
    laptop.call(
        "sync_resolve_file",
        json!({"path": harbor, "text": settled}),
    );
    let merged = laptop.call("sync_commit_merge", Value::Null);
    assert_eq!(merged["pushed"], true, "{merged}");
    assert_eq!(text(&laptop, &harbor), settled);
    assert_eq!(text(&laptop, &storm), storm_text);
    laptop.call("universe_close", Value::Null);

    // The desktop ends up with the same book.
    desktop.call("universe_open", json!({"id": universe}));
    let last = sync(&desktop);
    assert_eq!(last["conflicts"], json!([]), "{last}");
    assert_eq!(text(&desktop, &harbor), settled);
    assert_eq!(text(&desktop, &storm), storm_text);
    assert_in_order(
        &export_html(&desktop, &book),
        &["Mara slept, then ran.", "The mast went over."],
    );
}

type Objects = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

fn etag(body: &[u8]) -> String {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(body, &mut hash);
    format!("\"{:x}\"", std::hash::Hasher::finish(&hash))
}

/// One S3 request against the in-memory bucket `novels`.
fn serve_s3(mut sock: TcpStream, objects: &Objects) -> std::io::Result<()> {
    sock.set_read_timeout(Some(Duration::from_secs(20)))?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let start = loop {
        let n = sock.read(&mut tmp)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..start]).into_owned();
    let header = |name: &str| {
        head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name)
                .then(|| value.trim().to_owned())
        })
    };
    let len: usize = header("content-length").map_or(0, |v| v.parse().unwrap());
    while buf.len() < start + len {
        let n = sock.read(&mut tmp)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let mut request = head.lines().next().unwrap_or("").split(' ');
    let method = request.next().unwrap_or("");
    let target = request.next().unwrap_or("");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let key = path
        .trim_start_matches("/novels")
        .trim_start_matches('/')
        .to_owned();

    let mut objects = objects.lock().unwrap();
    let (status, body) = if header("authorization").is_none() {
        ("403 Forbidden", Vec::new())
    } else if method == "PUT" {
        let now = objects.get(&key).map(|body| etag(body));
        let refused = (header("if-none-match").is_some() && now.is_some())
            || header("if-match").is_some_and(|tag| Some(tag) != now);
        if refused {
            ("412 Precondition Failed", Vec::new())
        } else {
            objects.insert(key.clone(), buf[start..start + len].to_vec());
            ("200 OK", Vec::new())
        }
    } else if key.is_empty() {
        let prefix = query
            .split('&')
            .find_map(|part| part.strip_prefix("prefix="))
            .unwrap_or("")
            .replace("%2F", "/");
        let keys: String = objects
            .keys()
            .filter(|key| key.starts_with(&prefix))
            .map(|key| format!("<Contents><Key>{key}</Key></Contents>"))
            .collect();
        (
            "200 OK",
            format!("<ListBucketResult>{keys}<IsTruncated>false</IsTruncated></ListBucketResult>")
                .into_bytes(),
        )
    } else {
        match objects.get(&key) {
            Some(body) => ("200 OK", body.clone()),
            None => ("404 Not Found", Vec::new()),
        }
    };
    let tag = objects
        .get(&key)
        .map_or(String::new(), |body| format!("ETag: {}\r\n", etag(body)));
    drop(objects);
    let head = format!(
        "HTTP/1.1 {status}\r\n{tag}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    sock.write_all(head.as_bytes())?;
    sock.write_all(&body)
}

/// Starts the bucket. Returns its endpoint and what it holds.
fn fake_s3() -> (String, Objects) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let objects = Objects::default();
    let held = Arc::clone(&objects);
    std::thread::spawn(move || {
        for sock in listener.incoming().flatten() {
            let _ = serve_s3(sock, &held);
        }
    });
    (endpoint, objects)
}

fn use_bucket(h: &Harness, endpoint: &str) {
    h.call(
        "s3_set",
        json!({
            "prefs": {"endpoint": endpoint, "bucket": "novels", "region": "us-east-1"},
            "accessKey": "journey-access",
            "secretKey": "journey-secret"
        }),
    );
}

#[test]
fn back_up_to_s3_and_carry_on_from_a_new_computer() {
    let (endpoint, objects) = fake_s3();
    let old = Harness::new("journey-old");
    let (universe, book) = new_novel(&old);
    let (_, harbor) = new_doc(&old, &book, "Harbor", "H2");
    let harbor_text = type_at_end(&old, &harbor, "\n\nMara cut the rope.\n");
    old.call(
        "compendium_create",
        json!({"type": "character", "name": "Mara"}),
    );
    use_bucket(&old, &endpoint);
    let backup = old.call("s3_backup", json!({}));
    assert_eq!(s(&backup, "/universeId"), universe);
    // The keys are in the app's settings, never in the backup.
    for (key, body) in objects.lock().unwrap().iter() {
        let leaked = body
            .windows(b"journey-secret".len())
            .any(|part| part == b"journey-secret");
        assert!(!leaked, "{key} holds the secret key");
    }

    // The old computer is gone. The new one has only the bucket settings.
    drop(old);
    let new = Harness::new("journey-new");
    use_bucket(&new, &endpoint);
    let listed = new.call("s3_list_universes", Value::Null);
    assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(s(&listed, "/0/name"), "Ember Sea");
    new.call(
        "s3_open_universe",
        json!({"key": listed[0]["key"], "universeId": universe}),
    );
    new.call("universe_open", json!({"id": universe}));
    assert_eq!(text(&new, &harbor), harbor_text);
    let mara = new.call("compendium_read", json!({"id": "mara"}));
    assert_eq!(s(&mara, "/entry/name"), "Mara");

    // Writing goes on: a change after a backup is undone by restoring that backup.
    type_at_end(&new, &harbor, "\nThe tide took it.\n");
    assert_in_order(
        &export_html(&new, &book),
        &["Mara cut the rope.", "The tide took it."],
    );
    new.call("s3_restore", json!({"confirm": true, "steal": true}));
    assert_eq!(text(&new, &harbor), harbor_text);
}
