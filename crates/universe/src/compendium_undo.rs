//! Undo for a Compendium change applied at Act (docs/agent-grants-design.md).
//! It puts back the pages the change wrote and moves the notes it created to
//! Trash, and only while the pages still hold what the change wrote. Otherwise
//! it refuses, so the writer's later work is never overwritten.
//!
//! The snapshot is a file in app-data and is not trusted: it can name only
//! pages under `compendium/`.

use std::collections::BTreeMap;

use aa_ipc::{CompendiumEntry, ItemDto, PatchRecord};
use nw_format::{atomic_write_str, unix_newlines};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::nwd::{parse_book_nwd_rel, read_nwd};
use crate::open::OpenUniverse;
use crate::patch::{read_original, remove_if_present};
use crate::work::find_book;

/// What Undo needs to put one change back.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompendiumSnapshot {
    /// The files the change wrote, by path.
    pub pages: BTreeMap<String, PageText>,
    /// The notes it created in the works (`generateStubNotes`).
    #[serde(default)]
    pub notes: Vec<CreatedNote>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageText {
    /// `None` when the change created the file.
    pub before: Option<String>,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedNote {
    pub book_id: String,
    pub handle: String,
    pub rel: String,
    pub name: String,
    pub hash: String,
}

/// What Undo did.
#[derive(Debug, Clone, Default)]
pub struct Undone {
    /// Pages and notes on disk that changed.
    pub touched: Vec<String>,
    /// Notes left alone because the writer changed them.
    pub kept: Vec<CreatedNote>,
}

fn conflict(what: &str) -> Error {
    Error::UndoConflict(format!(
        "{what} after this, so nothing was undone. Undo the later change first, or edit the page by hand."
    ))
}

/// Refuse a path that is not a page file inside `compendium/`, by its text and
/// again after links are followed.
fn check_page(open: &OpenUniverse, rel: &str) -> Result<()> {
    let named = rel.starts_with("compendium/")
        && (rel.ends_with(".json") || rel.ends_with(".nwd"))
        && !rel.contains(['\\', '\0'])
        && rel.split('/').all(|part| !matches!(part, "" | "." | ".."));
    let abs = open.jail.resolve(rel)?;
    if named && abs.starts_with(open.root().join("compendium")) {
        Ok(())
    } else {
        Err(Error::NotCompendium(rel.to_string()))
    }
}

/// The snapshot of `rec` before it is applied as proposed. Refuses a record
/// Undo could not put back: a delete, or a file that is not a page.
pub fn snapshot(open: &OpenUniverse, rec: &PatchRecord) -> Result<CompendiumSnapshot> {
    let mut pages = BTreeMap::new();
    for file in &rec.files {
        check_page(open, &file.path)?;
        if file.delete_file {
            return Err(Error::InvalidPatch(format!(
                "{} would be deleted",
                file.path
            )));
        }
        let now = read_original(open, &file.path)?;
        pages.insert(
            file.path.clone(),
            PageText {
                before: (!now.missing).then_some(now.text),
                after: unix_newlines(&file.proposed_text),
            },
        );
    }
    Ok(CompendiumSnapshot {
        pages,
        notes: Vec::new(),
    })
}

/// The notes an apply created, from its `stub_rels`.
pub fn created_notes(open: &OpenUniverse, rels: &[String]) -> Vec<CreatedNote> {
    rels.iter()
        .filter_map(|rel| {
            let (slug, handle) = parse_book_nwd_rel(rel).ok()?;
            let book_id = find_book(&open.universe, &slug).ok()?.id.clone();
            let item = live_item(open, &book_id, &handle).ok()??;
            Some(CreatedNote {
                hash: read_nwd(open, rel).ok()?.hash,
                name: item.name,
                rel: rel.clone(),
                book_id,
                handle,
            })
        })
        .collect()
}

/// The item, or `None` when it is gone or in Trash.
fn live_item(open: &OpenUniverse, book_id: &str, handle: &str) -> Result<Option<ItemDto>> {
    let tree = crate::items::tree(open, book_id)?;
    if crate::agent_undo::trashed(&tree).contains(handle) {
        return Ok(None);
    }
    Ok(tree.into_iter().find(|item| item.handle == handle))
}

/// The name a page shows, from its entry now or from the entry the change wrote.
fn page_name(open: &OpenUniverse, snap: &CompendiumSnapshot, rel: &str) -> String {
    let json = rel
        .rsplit_once('.')
        .map_or_else(|| rel.to_string(), |(stem, _)| format!("{stem}.json"));
    let now = read_original(open, &json).ok().map(|file| file.text);
    let wrote = snap.pages.get(&json).map(|page| page.after.clone());
    [now, wrote]
        .into_iter()
        .flatten()
        .find_map(|text| serde_json::from_str::<CompendiumEntry>(&text).ok())
        .map_or_else(|| rel.to_string(), |entry| entry.name)
}

fn put(open: &OpenUniverse, rel: &str, text: Option<&str>) -> Result<()> {
    let abs = open.jail.resolve(rel)?;
    match text {
        Some(text) => Ok(atomic_write_str(abs, text)?),
        None => remove_if_present(&abs),
    }
}

/// Write one side of every page. On a failure, the pages already written go
/// back to the other side.
fn put_all(open: &OpenUniverse, snap: &CompendiumSnapshot, before: bool) -> Result<()> {
    let side = |page: &'_ PageText, before: bool| -> Option<String> {
        if before {
            page.before.clone()
        } else {
            Some(page.after.clone())
        }
    };
    let mut done = Vec::new();
    for (rel, page) in &snap.pages {
        done.push((rel, page));
        if let Err(cause) = put(open, rel, side(page, before).as_deref()) {
            // Every page is tried, even after one that fails.
            let mut failed = None;
            for (rel, page) in done.iter().rev() {
                if let Err(err) = put(open, rel, side(page, !before).as_deref()) {
                    failed = Some(err);
                }
            }
            return Err(match failed {
                Some(rollback) => Error::RollbackFailed {
                    cause: cause.to_string(),
                    rollback: rollback.to_string(),
                },
                None => cause,
            });
        }
    }
    Ok(())
}

/// Put back what one change wrote. Refuses, changing nothing, when a page was
/// changed or deleted since. A note the writer edited stays.
pub fn undo(open: &mut OpenUniverse, snap: &CompendiumSnapshot) -> Result<Undone> {
    // Every check first, so a refusal changes nothing.
    for (rel, page) in &snap.pages {
        check_page(open, rel)?;
        let now = read_original(open, rel)?;
        if now.missing {
            let name = page_name(open, snap, rel);
            return Err(conflict(&format!("“{name}” was deleted")));
        }
        if now.text != page.after {
            let name = page_name(open, snap, rel);
            return Err(conflict(&format!("“{name}” was changed")));
        }
    }
    let mut trash = Vec::new();
    let mut kept = Vec::new();
    for note in &snap.notes {
        // A work or a note that is gone needs nothing.
        let Ok(book) = find_book(&open.universe, &note.book_id).cloned() else {
            continue;
        };
        let Some(item) = live_item(open, &book.id, &note.handle)? else {
            continue;
        };
        // Only a note can be one the change made; a scene never is.
        let is_note = item.item_type == "FILE"
            && item.layout.as_deref() == Some("NOTE")
            && item.class != "NOVEL"
            && item.rel.as_deref() == Some(note.rel.as_str());
        if !is_note {
            continue;
        }
        if item.name != note.name || read_nwd(open, &note.rel)?.hash != note.hash {
            kept.push(note.clone());
            continue;
        }
        let root = open.jail.resolve(&book.path)?;
        crate::nwd::honor_book_lock(open, &book.slug, &root, false)?;
        trash.push(note);
    }

    put_all(open, snap, true)?;
    for note in &trash {
        if let Err(cause) = crate::items::delete_item(open, &note.book_id, &note.handle, false) {
            return Err(match put_all(open, snap, false) {
                Ok(()) => cause,
                Err(rollback) => Error::RollbackFailed {
                    cause: cause.to_string(),
                    rollback: rollback.to_string(),
                },
            });
        }
    }
    Ok(Undone {
        touched: snap
            .pages
            .keys()
            .cloned()
            .chain(trash.iter().map(|note| note.rel.clone()))
            .collect(),
        kept,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use super::*;
    use crate::book::create_book;
    use crate::patch;
    use aa_ipc::{JobName, PatchFile, PatchKind, PatchStatus};
    use std::fs;
    use std::path::PathBuf;

    const JSON: &str = "compendium/characters/mara.json";
    const PAGE: &str = "compendium/characters/mara.nwd";

    struct World {
        open: OpenUniverse,
        dir: PathBuf,
    }

    impl Drop for World {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    impl World {
        /// One work, and one page with text no writer of ours would produce,
        /// so a rewrite of it shows.
        fn new() -> Self {
            let id = crate::id::new_ulid().unwrap();
            let dir = std::env::temp_dir().join(format!("aa-cundo-{}-{id}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            let mut open = crate::open::create(&dir, "Undo test").unwrap();
            create_book(&mut open, "Wake", "wake").unwrap();
            fs::create_dir_all(open.root().join("compendium/characters")).unwrap();
            let world = Self { open, dir };
            world.write(JSON, &entry("mara", "Mara Voss", "pilot"));
            world.write(PAGE, "# Mara Voss\r\n\r\nKept   spacing, no last line end");
            world
        }

        fn with_stub_notes() -> Self {
            let mut world = Self::new();
            let mut settings = world.open.universe.settings.clone().unwrap_or_default();
            settings.generate_stub_notes = Some(true);
            world.open.universe.settings = Some(settings);
            let book = world.book();
            let roots = crate::items::tree(&world.open, &book).unwrap();
            if !roots
                .iter()
                .any(|i| i.item_type == "ROOT" && i.class == "CHARACTER")
            {
                crate::items::create_item(
                    &mut world.open,
                    &book,
                    aa_ipc::ItemCreate {
                        parent: None,
                        item_type: "ROOT".into(),
                        class: "CHARACTER".into(),
                        layout: None,
                        name: "Characters".into(),
                        heading: None,
                    },
                    false,
                )
                .unwrap();
            }
            world
        }

        fn book(&self) -> String {
            self.open.universe.books[0].id.clone()
        }

        fn write(&self, rel: &str, text: &str) {
            fs::write(self.open.root().join(rel), text).unwrap();
        }

        fn read(&self, rel: &str) -> Option<String> {
            fs::read_to_string(self.open.root().join(rel)).ok()
        }

        fn queue(&self, files: Vec<PatchFile>) -> PatchRecord {
            let rec = PatchRecord {
                schema_version: 1,
                id: String::new(),
                created_at: String::new(),
                job: JobName::StoryChat,
                status: PatchStatus::Pending,
                kind: PatchKind::Compendium,
                files,
                session_id: None,
                group_id: None,
                summary: Some("test".into()),
                findings: vec![],
                author: None,
                origin: None,
                structure: None,
            };
            patch::enqueue(&self.open, rec).unwrap()
        }

        /// Queue, snapshot, and apply, as Act does.
        fn act(&mut self, files: Vec<PatchFile>) -> CompendiumSnapshot {
            let rec = self.queue(files);
            let mut snap = snapshot(&self.open, &rec).unwrap();
            let out = patch::apply_detailed(&mut self.open, &rec.id, None).unwrap();
            snap.notes = created_notes(&self.open, &out.stub_rels);
            for (rel, page) in &snap.pages {
                assert_eq!(self.read(rel).as_ref(), Some(&page.after), "{rel}");
            }
            snap
        }

        fn notes(&self) -> Vec<ItemDto> {
            let tree = crate::items::tree(&self.open, &self.book()).unwrap();
            let gone = crate::agent_undo::trashed(&tree);
            tree.into_iter()
                .filter(|i| i.name == "Ines Vale" && !gone.contains(&i.handle))
                .collect()
        }
    }

    fn entry(slug: &str, name: &str, role: &str) -> String {
        format!(
            r#"{{"schemaVersion":1,"id":"{slug}","type":"character","name":"{name}","slug":"{slug}","nwd":"compendium/characters/{slug}.nwd","tags":["{name}"],"fields":{{"role":"{role}"}}}}"#
        )
    }

    fn file(path: &str, text: &str, new_file: bool) -> PatchFile {
        PatchFile {
            path: path.into(),
            base_hash: String::new(),
            proposed_text: text.into(),
            diff: None,
            new_file,
            delete_file: false,
        }
    }

    fn ines() -> Vec<PatchFile> {
        vec![
            file(
                "compendium/characters/ines-vale.json",
                &entry("ines-vale", "Ines Vale", "smuggler"),
                true,
            ),
            file("compendium/characters/ines-vale.nwd", "# Ines Vale\n", true),
        ]
    }

    #[test]
    fn compendium_undo_restores_an_edited_page_byte_for_byte_and_removes_a_created_one() {
        let mut w = World::new();
        let (json, page) = (w.read(JSON), w.read(PAGE));
        let mut files = ines();
        files.push(file(JSON, &entry("mara", "Mara Voss", "captain"), false));
        files.push(file(PAGE, "# Mara Voss\r\nNew text.", false));
        let snap = w.act(files);
        assert_ne!(w.read(PAGE), page);

        let done = undo(&mut w.open, &snap).unwrap();
        assert_eq!(done.touched.len(), 4);
        assert_eq!(w.read(JSON), json);
        assert_eq!(w.read(PAGE), page);
        assert_eq!(w.read("compendium/characters/ines-vale.json"), None);
        assert_eq!(w.read("compendium/characters/ines-vale.nwd"), None);
    }

    #[test]
    fn compendium_undo_refuses_after_a_later_edit_and_restores_nothing() {
        let mut w = World::new();
        let snap = w.act(vec![
            file(JSON, &entry("mara", "Mara Voss", "captain"), false),
            file(PAGE, "New text.\n", false),
        ]);
        w.write(PAGE, "The writer's text.\n");
        let json = w.read(JSON);
        let err = undo(&mut w.open, &snap).unwrap_err();
        assert_eq!(err.code(), "undo-conflict");
        assert!(err.to_string().contains("“Mara Voss” was changed"), "{err}");
        assert_eq!(w.read(JSON), json);
        assert_eq!(w.read(PAGE).unwrap(), "The writer's text.\n");

        fs::remove_file(w.open.root().join(PAGE)).unwrap();
        let err = undo(&mut w.open, &snap).unwrap_err();
        assert!(err.to_string().contains("“Mara Voss” was deleted"), "{err}");
        assert_eq!(w.read(PAGE), None);
    }

    #[test]
    fn compendium_undo_moves_an_unedited_note_to_trash() {
        let mut w = World::with_stub_notes();
        let snap = w.act(ines());
        assert_eq!(snap.notes.len(), 1);
        assert_eq!(w.notes().len(), 1);
        let done = undo(&mut w.open, &snap).unwrap();
        assert!(done.kept.is_empty());
        assert!(done.touched.contains(&snap.notes[0].rel));
        assert!(w.notes().is_empty());
        // In Trash, not gone.
        assert!(w.read(&snap.notes[0].rel).is_some());
    }

    #[test]
    fn compendium_undo_keeps_an_edited_note_and_still_removes_the_page() {
        let mut w = World::with_stub_notes();
        let snap = w.act(ines());
        let rel = &snap.notes[0].rel;
        let hash = read_nwd(&w.open, rel).unwrap().hash;
        crate::nwd::write_nwd(&mut w.open, rel, "# Ines Vale\n\nMine.\n", &hash, false).unwrap();
        let done = undo(&mut w.open, &snap).unwrap();
        assert_eq!(done.kept, snap.notes);
        assert_eq!(w.notes().len(), 1);
        assert!(read_nwd(&w.open, rel).unwrap().text.contains("Mine."));
        assert_eq!(w.read("compendium/characters/ines-vale.json"), None);
    }

    #[test]
    fn compendium_undo_ignores_a_note_the_writer_already_deleted() {
        let mut w = World::with_stub_notes();
        let snap = w.act(ines());
        let book = w.book();
        crate::items::delete_item(&mut w.open, &book, &snap.notes[0].handle, false).unwrap();
        let done = undo(&mut w.open, &snap).unwrap();
        assert!(done.kept.is_empty());
        assert_eq!(done.touched.len(), 2);
    }

    #[test]
    fn compendium_undo_leaves_a_note_that_was_there_before() {
        let mut w = World::with_stub_notes();
        let first = w.act(ines());
        // The change finds its note already in the work and creates none.
        let rel = first.notes[0].rel.clone();
        let snap = w.act(vec![file(
            "compendium/characters/ines-vale.json",
            &entry("ines-vale", "Ines Vale", "spy"),
            false,
        )]);
        assert!(snap.notes.is_empty());
        undo(&mut w.open, &snap).unwrap();
        assert_eq!(w.notes().len(), 1);
        assert_eq!(w.notes()[0].rel.as_deref(), Some(rel.as_str()));
    }

    #[test]
    fn compendium_undo_tracks_no_note_when_the_setting_is_off() {
        let mut w = World::new();
        let snap = w.act(ines());
        assert!(snap.notes.is_empty());
        assert!(w.notes().is_empty());
    }

    #[test]
    fn compendium_undo_refuses_a_tampered_path() {
        let mut w = World::new();
        let scene = crate::nwd::list_docs(&w.open, &w.book()).unwrap()[0]
            .rel
            .clone();
        let text = fs::read_to_string(w.open.root().join(&scene)).unwrap();
        for rel in [
            scene.clone(),
            format!("compendium/../{scene}"),
            "../outside.json".into(),
            "/etc/hostname.json".into(),
            "compendium\\..\\universe.json".into(),
            "universe.json".into(),
            "compendium/characters/mara.png".into(),
        ] {
            let mut snap = CompendiumSnapshot::default();
            let page = PageText {
                before: Some("overwritten".into()),
                after: text.clone(),
            };
            snap.pages.insert(rel.clone(), page);
            assert!(undo(&mut w.open, &snap).is_err(), "{rel}");
        }
        assert_eq!(w.read(&scene).unwrap(), text);
    }

    /// The jail allows a link that stays in the replica; Undo must not follow
    /// one out of `compendium/`.
    #[cfg(unix)]
    #[test]
    fn compendium_undo_refuses_a_link_into_a_book() {
        let mut w = World::new();
        let scene = crate::nwd::list_docs(&w.open, &w.book()).unwrap()[0]
            .rel
            .clone();
        let text = w.read(&scene).unwrap();
        let link = "compendium/characters/scene.nwd";
        std::os::unix::fs::symlink(w.open.root().join(&scene), w.open.root().join(link)).unwrap();
        let mut snap = CompendiumSnapshot::default();
        let page = PageText {
            before: Some("overwritten".into()),
            after: text.clone(),
        };
        snap.pages.insert(link.into(), page);
        assert!(undo(&mut w.open, &snap).is_err());
        assert_eq!(w.read(&scene).unwrap(), text);
    }

    #[test]
    fn compendium_undo_never_trashes_a_scene_a_tampered_log_names() {
        let mut w = World::new();
        let book = w.book();
        let doc = crate::nwd::list_docs(&w.open, &book).unwrap().remove(0);
        let handle = parse_book_nwd_rel(&doc.rel).unwrap().1;
        let item = live_item(&w.open, &book, &handle).unwrap().unwrap();
        let snap = CompendiumSnapshot {
            notes: vec![CreatedNote {
                book_id: book.clone(),
                handle: handle.clone(),
                rel: doc.rel.clone(),
                name: item.name,
                hash: read_nwd(&w.open, &doc.rel).unwrap().hash,
            }],
            ..CompendiumSnapshot::default()
        };
        undo(&mut w.open, &snap).unwrap();
        assert!(live_item(&w.open, &book, &handle).unwrap().is_some());
    }

    #[test]
    fn compendium_undo_has_no_snapshot_for_a_delete() {
        let w = World::new();
        let mut delete = file(PAGE, "", false);
        delete.delete_file = true;
        let rec = w.queue(vec![
            file(JSON, &entry("mara", "Mara Voss", "captain"), false),
            delete,
        ]);
        assert!(snapshot(&w.open, &rec).is_err());
    }
}
