#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

//! #161 performance check: index rebuild, board, and work status on a
//! 1M-word serial. Ignored by default; run with
//! `cargo test -p universe --release --test it serial_perf -- --ignored --nocapture`
//! and copy the printed numbers into the PR.

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const SEASONS: usize = 10;
const EPISODES: usize = 40;
const SCENES: usize = 3;
const WORDS_PER_SCENE: usize = 840;

fn handle(n: usize) -> String {
    format!("f{n:012x}")
}

fn prose(words: usize, seed: usize) -> String {
    const BASE: &[&str] = &[
        "the", "tide", "came", "in", "under", "the", "pier", "and", "gulls", "rose", "over",
        "salt", "flats", "while", "lamps", "went", "out",
    ];
    let mut out = String::new();
    for i in 0..words {
        if i > 0 && i % 120 == 0 {
            out.push_str(".\n\n");
        } else if i > 0 {
            out.push(' ');
        }
        out.push_str(BASE[(i + seed) % BASE.len()]);
    }
    out.push_str(".\n");
    out
}

#[test]
#[ignore = "measures a 1M-word serial; run by hand and record the numbers"]
fn million_word_serial() {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let parent = std::env::temp_dir().join(format!("aa-perf-{}-{n}", std::process::id()));
    fs::create_dir_all(&parent).unwrap();
    let mut uni = universe::create(&parent, "Perf").unwrap();
    let book =
        universe::create_work(&mut uni, "Long Serial", "long", aa_ipc::WorkPreset::Serial).unwrap();
    let root: PathBuf = uni.root().join(&book.path);

    // Write the outline and documents directly: generating 1,600 documents
    // through item_create would measure the generator, not the reader.
    let mut items = String::new();
    let mut count = 0usize;
    let mut words_total = 0usize;
    let root_h = handle(0);
    let push_item = |items: &mut String,
                     h: &str,
                     parent: &str,
                     order: usize,
                     kind: &str,
                     heading: Option<&str>,
                     name: &str,
                     words: usize| {
        let layout = if kind == "FILE" {
            " layout=\"DOCUMENT\""
        } else {
            ""
        };
        let meta = match heading {
            Some(hd) => format!("<meta expanded=\"no\" heading=\"{hd}\" charCount=\"{}\" wordCount=\"{words}\" paraCount=\"1\" cursorPos=\"0\"/>", words * 5),
            None => "<meta expanded=\"yes\"/>".to_string(),
        };
        let active = if kind == "FILE" {
            " active=\"yes\""
        } else {
            ""
        };
        let _ = write!(
            items,
            "    <item handle=\"{h}\" parent=\"{parent}\" root=\"{root_h}\" order=\"{order}\" type=\"{kind}\" class=\"NOVEL\"{layout}>\n      {meta}\n      <name status=\"s000001\" import=\"i000001\"{active}>{name}</name>\n    </item>\n"
        );
    };
    let content = root.join("content");
    for entry in fs::read_dir(&content).unwrap() {
        fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let mut next = 1usize;
    let doc = |h: &str, parent: &str, name: &str, body: &str| {
        let text =
            format!("%%~name: {name}\n%%~path: {parent}/{h}\n%%~kind: NOVEL/DOCUMENT\n{body}");
        fs::write(content.join(format!("{h}.nwd")), text).unwrap();
    };
    let title = handle(next);
    next += 1;
    push_item(
        &mut items,
        &title,
        &root_h,
        0,
        "FILE",
        Some("H1"),
        "Long Serial",
        2,
    );
    doc(&title, &root_h, "Long Serial", "#! Long Serial\n\n");
    count += 1;
    for s in 0..SEASONS {
        let season = handle(next);
        next += 1;
        push_item(
            &mut items,
            &season,
            &root_h,
            s + 1,
            "FOLDER",
            None,
            &format!("Season {}", s + 1),
            0,
        );
        count += 1;
        for e in 0..EPISODES {
            let ep = handle(next);
            next += 1;
            let name = format!("Episode {}", s * EPISODES + e + 1);
            push_item(&mut items, &ep, &season, e, "FILE", Some("H2"), &name, 2);
            doc(
                &ep,
                &season,
                &name,
                &format!("## {name}\n\n%Story.hook: hook {e}\n\n"),
            );
            count += 1;
            for c in 0..SCENES {
                let sc = handle(next);
                next += 1;
                let sname = format!("Scene {}", c + 1);
                push_item(
                    &mut items,
                    &sc,
                    &ep,
                    c,
                    "FILE",
                    Some("H3"),
                    &sname,
                    WORDS_PER_SCENE,
                );
                doc(
                    &sc,
                    &ep,
                    &sname,
                    &format!("### {sname}\n\n{}", prose(WORDS_PER_SCENE, next)),
                );
                words_total += WORDS_PER_SCENE;
                count += 1;
            }
        }
    }
    let xml = format!(
        "<?xml version='1.0' encoding='utf-8'?>\n<novelWriterXML appVersion=\"AuthorAssist 0.1.0\" hexVersion=\"0x0\" fileVersion=\"1.5\" fileRevision=\"6\" timeStamp=\"2026-11-29 12:00:00\">\n  <project id=\"perf\" saveCount=\"1\" autoCount=\"0\" editTime=\"0\">\n    <name>Long Serial</name>\n  </project>\n  <settings>\n    <status>\n      <entry key=\"s000001\" count=\"{c}\" color=\"#777777\" shape=\"SQUARE\">None</entry>\n    </status>\n    <importance>\n      <entry key=\"i000001\" count=\"{c}\" color=\"#777777\" shape=\"SQUARE\">None</entry>\n    </importance>\n  </settings>\n  <content items=\"{c}\" novelWords=\"{words_total}\" notesWords=\"0\" novelChars=\"0\" notesChars=\"0\">\n    <item handle=\"{root_h}\" parent=\"None\" root=\"{root_h}\" order=\"0\" type=\"ROOT\" class=\"NOVEL\">\n      <meta expanded=\"yes\"/>\n      <name status=\"s000001\" import=\"i000001\">Novel</name>\n    </item>\n{items}  </content>\n</novelWriterXML>\n",
        c = count + 1
    );
    fs::write(root.join("nwProject.nwx"), xml).unwrap();
    assert!(words_total >= 1_000_000, "{words_total}");

    let t = Instant::now();
    let index = universe::rebuild_book_index(&uni, &book.id).unwrap();
    let rebuild = t.elapsed();
    let t = Instant::now();
    let board = universe::book_board(&uni, &book.id).unwrap();
    let board_time = t.elapsed();
    let t = Instant::now();
    let status = universe::work_status(&uni, &book.id).unwrap();
    let status_time = t.elapsed();
    let t = Instant::now();
    let rows = universe::release_rows(&uni, &book.id).unwrap();
    let rows_time = t.elapsed();
    println!(
        "serial perf: {words_total} words, {count} items, {} slots, {} episodes",
        index.scenes.len(),
        rows.len()
    );
    println!("  rebuild_book_index: {rebuild:?}");
    println!(
        "  book_board:         {board_time:?} ({} bands)",
        board.bands.len()
    );
    println!(
        "  work_status:        {status_time:?} (counted {} words)",
        status.counted_words
    );
    println!("  release_rows:       {rows_time:?}");
    assert_eq!(index.scenes.len(), SEASONS * EPISODES * SCENES);
    universe::close(&uni).unwrap();
    let _ = fs::remove_dir_all(&parent);
}
