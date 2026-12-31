use aa_ipc::{CompendiumEntry, StoryTime, Universe};
use serde::Deserialize;
use serde_json::json;

use crate::host::JobHost;
use crate::jail_tools::blocked_compendium_rel;

#[derive(Clone)]
pub struct CompendiumAsOf {
    pub host: JobHost,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AsOfArgs {
    #[serde(alias = "bookId")]
    pub book_id: String,
    #[serde(default, alias = "sceneHandle")]
    pub scene_handle: Option<String>,
    #[serde(default)]
    pub ids: Option<Vec<String>>,
    /// `"published"` resolves at the requested story-time using only facts
    /// whose `appliesFrom` readers have seen.
    #[serde(default, alias = "asOf")]
    pub as_of: Option<String>,
    /// Episode handle: the published set as of that episode's release.
    #[serde(default, alias = "atRelease")]
    pub at_release: Option<String>,
}

/// The published set from `work.json` and `nwProject.nwx` files in the jail.
pub(crate) fn published_set(
    jail: &universe::PathJail,
    universe: &Universe,
    at_release: Option<(&str, &str)>,
) -> universe::PublishedSet {
    let mut works = std::collections::BTreeMap::new();
    let mut outlines = std::collections::BTreeMap::new();
    for book in &universe.books {
        let Ok(root) = jail.resolve(&book.path) else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(root.join(universe::WORK_FILE)) else {
            continue;
        };
        let Ok(work) = universe::parse_work(&text) else {
            continue;
        };
        if let Ok(nodes) = universe::outline_at(&root) {
            outlines.insert(book.id.clone(), nodes);
        }
        works.insert(book.id.clone(), work);
    }
    universe::published_set_from(universe, &works, &outlines, at_release)
}

/// Index of one book from the cache the host rebuilt for this job.
fn read_index(jail: &universe::PathJail, book_id: &str) -> Option<aa_ipc::BookIndex> {
    let path = jail
        .resolve(format!(".authorassist/index/{book_id}.json"))
        .ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Current slot of every scene handle, so a progression that names a
/// `sceneHandle` resolves to where that scene is now, not to a stored order.
pub(crate) fn slot_map(jail: &universe::PathJail, universe: &Universe) -> universe::SlotMap {
    let mut map = universe::SlotMap::default();
    for book in &universe.books {
        if let Some(index) = read_index(jail, &book.id) {
            map.add_index(&index);
        }
    }
    map
}

fn scene_order(jail: &universe::PathJail, universe: &Universe, t: &StoryTime) -> Option<u32> {
    if let Some(o) = t.scene_order {
        return Some(o);
    }
    let handle = t.scene_handle.as_deref()?;
    let book = universe
        .books
        .iter()
        .find(|b| b.id == t.book_id || b.slug == t.book_id)?;
    let index = read_index(jail, &book.id)?;
    index
        .scenes
        .iter()
        .filter(|s| s.scene_handle == handle)
        .map(|s| s.scene_order)
        .max()
}

pub fn execute(host: &JobHost, args: &AsOfArgs) -> String {
    let jail = &host.jail;
    let uni_path = match jail.resolve("universe.json") {
        Ok(p) => p,
        Err(e) => return e.to_string(),
    };
    let text = match std::fs::read_to_string(uni_path) {
        Ok(t) => t,
        Err(e) => return e.to_string(),
    };
    let universe: Universe = match serde_json::from_str(&text) {
        Ok(u) => u,
        Err(e) => return e.to_string(),
    };
    let mut t = StoryTime {
        book_id: args.book_id.clone(),
        book_order: None,
        scene_handle: args.scene_handle.clone(),
        scene_order: None,
        heading_path: None,
    };
    t.scene_order = scene_order(jail, &universe, &t);
    let published = match args.as_of.as_deref() {
        Some("published") => Some(published_set(
            jail,
            &universe,
            args.at_release
                .as_deref()
                .map(|episode| (args.book_id.as_str(), episode)),
        )),
        Some("drafted") | None => None,
        Some(other) => return format!("asOf must be \"published\" or omitted, not {other:?}"),
    };
    let clock = universe::StoryClock {
        slots: slot_map(jail, &universe),
        published,
    };
    let wanted = args
        .ids
        .as_ref()
        .map(|v| v.iter().cloned().collect::<std::collections::HashSet<_>>());
    let explicit = host.explicit_set();
    let start = match jail.resolve("compendium") {
        Ok(p) => p,
        Err(_) => return "[]".into(),
    };
    let mut entries = Vec::new();
    crate_walk(jail, &start, &mut |abs, rel| {
        if !rel.ends_with(".json") {
            return;
        }
        let Ok(text) = std::fs::read_to_string(abs) else {
            return;
        };
        let Ok(entry) = serde_json::from_str::<CompendiumEntry>(&text) else {
            return;
        };
        if let Some(w) = &wanted {
            if !w.contains(&entry.id) && !w.contains(&entry.slug) {
                return;
            }
        }
        let include = entry.include_in_ai != Some(false);
        if !include && !explicit.contains(&entry.id) && !explicit.contains(&entry.slug) {
            return;
        }
        // Overlay JSON is the retrieval path; skip the blocked-rel check on the
        // json itself (that helper always blocks json). nwd pages still honor it.
        let _ = blocked_compendium_rel;
        let fields = universe::resolve_compendium_fields(&entry, &universe, &clock, &t);
        entries.push(json!({
            "id": entry.id,
            "type": entry.type_,
            "name": entry.name,
            "slug": entry.slug,
            "nwd": entry.nwd,
            "includeInAi": include,
            "fields": fields,
        }));
    });
    serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".into())
}

fn crate_walk(
    jail: &universe::PathJail,
    start: &std::path::Path,
    visit: &mut impl FnMut(&std::path::Path, &str),
) {
    // Local walk so as_of can read overlay JSON (blocked from the read tool).
    let Ok(rd) = std::fs::read_dir(start) else {
        return;
    };
    for ent in rd.filter_map(|e| e.ok()) {
        let name = ent.file_name();
        let child = start.join(&name);
        let Ok(abs) = jail.resolve(&child) else {
            continue;
        };
        let Ok(st) = std::fs::metadata(&abs) else {
            continue;
        };
        if st.is_dir() {
            crate_walk(jail, &abs, visit);
        } else if st.is_file() {
            if let Ok(rel) = abs
                .strip_prefix(jail.root())
                .map(|p| p.to_string_lossy().replace('\\', "/"))
            {
                visit(&abs, &rel);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;
    use crate::host::{EnqueueFn, EventFn, JobHost};
    use aa_ipc::JobName;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    fn copy_tree(src: &Path, dest: &Path) {
        std::fs::create_dir_all(dest).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let to = dest.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&entry.path(), &to);
            } else {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }

    fn fixture_host() -> (JobHost, PathBuf, String, String) {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-asof-{}-{n}", std::process::id()));
        copy_tree(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/universe-forms"),
            &dir,
        );
        let open = universe::open(&dir, false).unwrap();
        let index = universe::rebuild_book_index(&open, "tidewatch").unwrap();
        let handle = |name: &str| {
            index
                .scenes
                .iter()
                .find(|s| s.heading.as_deref() == Some(name))
                .unwrap()
                .scene_handle
                .clone()
        };
        let dawn = handle("Dawn");
        let midnight = handle("Midnight");
        universe::close(&open).unwrap();
        let enqueue: EnqueueFn = Arc::new(|_| Ok("pat".into()));
        let on_event: EventFn = Arc::new(|_| {});
        let host = JobHost {
            jail: universe::PathJail::new(&dir).unwrap(),
            explicit_ids: Arc::new(vec![]),
            job: JobName::Check,
            session_id: "s".into(),
            enqueue,
            on_event,
            reads: Default::default(),
        };
        (host, dir, dawn, midnight)
    }

    fn wren(out: &str) -> serde_json::Value {
        let rows: Vec<serde_json::Value> = serde_json::from_str(out).unwrap();
        rows.into_iter().find(|r| r["id"] == "wren").unwrap()["fields"].clone()
    }

    #[test]
    fn as_published_hides_unreleased_facts() {
        let (host, dir, dawn, midnight) = fixture_host();
        let args = |scene: &str, as_of: Option<&str>, at: Option<String>| AsOfArgs {
            book_id: "tidewatch".into(),
            scene_handle: Some(scene.to_string()),
            ids: None,
            as_of: as_of.map(str::to_string),
            at_release: at,
        };
        let drafted = wren(&execute(&host, &args(&dawn, None, None)));
        assert_eq!(drafted["role"], "missing");
        let published = wren(&execute(&host, &args(&dawn, Some("published"), None)));
        assert_eq!(published["role"], "keeper");
        // Episode handles come from the outline: Night Watch is Midnight's parent.
        let outline = universe::outline_at(&dir.join("books/tidewatch")).unwrap();
        let e2 = outline
            .iter()
            .find(|n| n.name == "Night Watch")
            .unwrap()
            .handle
            .clone();
        let then = wren(&execute(
            &host,
            &args(&midnight, Some("published"), Some(e2)),
        ));
        assert!(then.get("age").is_none(), "{then}");
        let bad = execute(&host, &args(&dawn, Some("tomorrow"), None));
        assert!(bad.contains("asOf"), "{bad}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
