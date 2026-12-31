//! Create and open a universe folder.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use aa_ipc::{
    CommitChats, LibraryBookDto, LibraryCaseDto, LibraryShelfDto, ModelRef, RecentDto, Universe,
    UniverseDto, UniverseSettings,
};
use nw_format::atomic_write_str;
use nw_format::ProjectLock;
use serde_json::json;

use crate::error::{Error, Result};
use crate::id::{new_ulid, replica_folder_name};
use crate::jail::PathJail;
use crate::json::universe_to_canonical_json;
use crate::layout::{create_dirs, write_gitignore};
use crate::lock::UniverseLock;
use crate::recents;

pub const UNIVERSE_FILE: &str = "universe.json";

#[derive(Debug, Clone)]
pub struct OpenUniverse {
    pub jail: PathJail,
    pub lock: UniverseLock,
    pub universe: Universe,
    /// `nwProject.lock` tuples this session wrote, keyed by book slug.
    pub book_locks: HashMap<String, ProjectLock>,
}

impl OpenUniverse {
    pub fn root(&self) -> &Path {
        self.jail.root()
    }

    pub fn dto(&self) -> UniverseDto {
        UniverseDto {
            path: self.root().display().to_string(),
            universe: self.universe.clone(),
        }
    }

    pub fn recent(&self, opened_at: String) -> RecentDto {
        RecentDto {
            path: self.root().display().to_string(),
            name: self.universe.name.clone(),
            id: self.universe.id.clone(),
            opened_at,
        }
    }
}

pub fn universe_path(path: impl AsRef<Path>) -> Result<PathBuf> {
    let path = path.as_ref();
    if path.is_file() {
        if path.file_name().and_then(|n| n.to_str()) != Some(UNIVERSE_FILE) {
            return Err(Error::NotAUniverse(path.to_path_buf()));
        }
        return path
            .parent()
            .map(|p| p.to_path_buf())
            .ok_or_else(|| Error::NotAUniverse(path.to_path_buf()));
    }
    Ok(path.to_path_buf())
}

pub fn load_doc(root: impl AsRef<Path>) -> Result<Universe> {
    let file = root.as_ref().join(UNIVERSE_FILE);
    if !file.is_file() {
        return Err(Error::NotAUniverse(root.as_ref().to_path_buf()));
    }
    let text = fs::read_to_string(&file)?;
    let universe: Universe = serde_json::from_str(&text).map_err(|e| Error::Json(e.to_string()))?;
    if universe.schema_version != 1 {
        return Err(Error::UnsupportedSchema(universe.schema_version));
    }
    if universe.id.is_empty() || universe.name.is_empty() {
        return Err(Error::InvalidName);
    }
    Ok(universe)
}

pub fn save_doc(root: impl AsRef<Path>, universe: &Universe) -> Result<()> {
    let text = universe_to_canonical_json(universe)?;
    atomic_write_str(root.as_ref().join(UNIVERSE_FILE), &text)?;
    Ok(())
}

pub fn effective_settings(universe: &Universe) -> UniverseSettings {
    let s = universe.settings.clone().unwrap_or_default();
    UniverseSettings {
        generate_stub_notes: Some(s.generate_stub_notes.unwrap_or(false)),
        commit_chats: Some(s.commit_chats.unwrap_or(CommitChats::Research)),
        default_model: s.default_model,
        spell_enabled: Some(s.spell_enabled.unwrap_or(true)),
        spell_dialect: Some(s.spell_dialect.unwrap_or_default()),
        spell_words: Some(s.spell_words.unwrap_or_default()),
    }
}

pub fn commit_chats(universe: &Universe) -> CommitChats {
    universe
        .settings
        .as_ref()
        .and_then(|s| s.commit_chats)
        .unwrap_or(CommitChats::Research)
}

pub fn set_settings(
    open: &mut OpenUniverse,
    incoming: UniverseSettings,
) -> Result<UniverseSettings> {
    let mut s = open.universe.settings.clone().unwrap_or_default();
    if incoming.generate_stub_notes.is_some() {
        s.generate_stub_notes = incoming.generate_stub_notes;
    }
    if incoming.commit_chats.is_some() {
        s.commit_chats = incoming.commit_chats;
    }
    if incoming.default_model.is_some() {
        s.default_model = incoming.default_model;
    }
    if incoming.spell_enabled.is_some() {
        s.spell_enabled = incoming.spell_enabled;
    }
    if incoming.spell_dialect.is_some() {
        s.spell_dialect = incoming.spell_dialect;
    }
    if incoming.spell_words.is_some() {
        s.spell_words = incoming.spell_words;
    }
    open.universe.settings = Some(s);
    open.universe.updated_at = Some(rfc3339_now());
    save_doc(open.root(), &open.universe)?;
    Ok(effective_settings(&open.universe))
}

pub fn replica_path(universes_dir: impl AsRef<Path>, id: &str) -> Result<PathBuf> {
    Ok(universes_dir.as_ref().join(replica_folder_name(id)?))
}

/// Open an app-owned replica by `universe.json` id. `universes_dir` is the
/// app-data `universes/` folder, not a user-picked parent.
pub fn open_id(
    universes_dir: impl AsRef<Path>,
    id: &str,
    clear_lock: bool,
) -> Result<OpenUniverse> {
    open(replica_path(universes_dir, id)?, clear_lock)
}

pub fn open(path: impl AsRef<Path>, clear_lock: bool) -> Result<OpenUniverse> {
    let root = fs::canonicalize(universe_path(path)?)?;
    let universe = load_doc(&root)?;
    let lock = UniverseLock::current();
    UniverseLock::acquire(&root, &lock, clear_lock)?;
    let jail = PathJail::new(&root)?;
    let mut open = OpenUniverse {
        jail,
        lock,
        universe,
        book_locks: HashMap::new(),
    };
    crate::nwd::claim_book_locks(&mut open);
    // Best effort: a universe whose old typesetting data cannot be removed
    // still opens, and the next open tries again.
    let _ = crate::typesetting_cleanup::remove_typesetting_data(&mut open);
    PathJail::refuse_escaping_symlinks(&root)?;
    // The index is a cache. A read reuses it when it is newer than the
    // manuscript, and a write refreshes that book. Opening does not scan
    // every book.
    let _ = git_sync::ensure_repo(&root);
    crate::layout::upgrade_gitignore(&root)?;
    Ok(open)
}

pub fn create(parent: impl AsRef<Path>, name: &str) -> Result<OpenUniverse> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::InvalidName);
    }
    let parent = fs::canonicalize(parent.as_ref())?;
    let id = new_ulid()?;
    let root = parent.join(&id);
    if root.exists() {
        return Err(Error::AlreadyExists(root));
    }
    fs::create_dir_all(&root)?;
    create_dirs(&root)?;
    write_gitignore(&root)?;

    let now = rfc3339_now();
    let mut folders = serde_json::Map::new();
    folders.insert("character".into(), json!("characters"));
    folders.insert("location".into(), json!("locations"));
    folders.insert("object".into(), json!("objects"));
    folders.insert("lore".into(), json!("lore"));

    let universe = Universe {
        schema_version: 1,
        id,
        name: name.to_string(),
        created_at: Some(now.clone()),
        updated_at: Some(now),
        books: vec![],
        series: None,
        compendium_types: Some(vec![
            "character".into(),
            "location".into(),
            "object".into(),
            "lore".into(),
        ]),
        compendium_folders: Some(folders),
        settings: Some(UniverseSettings {
            generate_stub_notes: Some(false),
            commit_chats: Some(CommitChats::Research),
            default_model: Some(ModelRef {
                provider: "xai".into(),
                id: "grok-4".into(),
            }),
            ..Default::default()
        }),
        extra: Default::default(),
    };
    save_doc(&root, &universe)?;
    crate::lease::save_empty(&root)?;
    git_sync::init(&root)?;

    let lock = UniverseLock::current();
    UniverseLock::acquire(&root, &lock, false)?;
    let jail = PathJail::new(&root)?;
    Ok(OpenUniverse {
        jail,
        lock,
        universe,
        book_locks: HashMap::new(),
    })
}

/// Move a finished download into the app's `universes/` folder under its own
/// id, and open it. `staged` must sit on the same disk as `universes_dir` and
/// outside it, so the Library never lists a half-made folder.
///
/// Nothing is ever merged or overwritten: a folder already under that id
/// refuses the whole thing. Every refusal leaves `staged` where it was.
pub fn adopt(staged: &Path, universes_dir: &Path) -> Result<OpenUniverse> {
    let universe = load_doc(staged)?;
    let dest = replica_path(universes_dir, &universe.id)?;
    // `symlink_metadata`, so a dangling link also counts as taken.
    if fs::symlink_metadata(&dest).is_ok() {
        return Err(Error::AlreadyExists(dest));
    }
    let jail = PathJail::new(staged)?;
    PathJail::refuse_escaping_symlinks(staged)?;
    for book in &universe.books {
        jail.resolve(&book.path)?;
    }
    fs::rename(staged, &dest)?;
    match open(&dest, false) {
        Ok(opened) => Ok(opened),
        Err(err) => {
            let _ = fs::rename(&dest, staged);
            Err(err)
        }
    }
}

struct ReplicaHit {
    path: String,
    name: String,
    id: String,
    opened_at: String,
    shelves: Vec<LibraryShelfDto>,
}

fn library_book(book: &aa_ipc::BookRef) -> LibraryBookDto {
    LibraryBookDto {
        id: book.id.clone(),
        title: book.title.clone(),
    }
}

/// Shelves for one universe.
/// Absent or empty `series` is one unnamed shelf in story order.
/// A book id is drawn on the first shelf that lists it. Unknown ids are skipped.
/// Books that no shelf lists follow on one unnamed shelf, in story order; that
/// shelf is left out when it would be empty. Holdings is not in `books[]`.
fn library_shelves(universe: &Universe) -> Vec<LibraryShelfDto> {
    let mut books = universe.books.clone();
    books.sort_by_key(|book| book.order);
    let Some(series) = universe.series.as_ref().filter(|rows| !rows.is_empty()) else {
        return vec![LibraryShelfDto {
            id: String::new(),
            name: String::new(),
            books: books.iter().map(library_book).collect(),
        }];
    };
    let mut by_id: HashMap<&str, &aa_ipc::BookRef> = HashMap::new();
    for book in &books {
        by_id.entry(book.id.as_str()).or_insert(book);
    }
    let mut used = std::collections::HashSet::<String>::new();
    let mut shelves: Vec<LibraryShelfDto> = series
        .iter()
        .map(|shelf| {
            let mut shelf_books = Vec::new();
            for id in &shelf.book_ids {
                if !used.insert(id.clone()) {
                    continue;
                }
                if let Some(book) = by_id.get(id.as_str()) {
                    shelf_books.push(library_book(book));
                }
            }
            LibraryShelfDto {
                id: shelf.id.clone(),
                name: shelf.name.clone(),
                books: shelf_books,
            }
        })
        .collect();
    let loose: Vec<LibraryBookDto> = books
        .iter()
        .filter(|book| !used.contains(&book.id))
        .map(library_book)
        .collect();
    if !loose.is_empty() {
        shelves.push(LibraryShelfDto {
            id: String::new(),
            name: String::new(),
            books: loose,
        });
    }
    shelves
}

/// One directory scan. `load_doc` reads `universe.json` only.
fn replica_hits(dir: &Path, recents: &[RecentDto]) -> Result<Vec<ReplicaHit>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if !ty.is_dir() {
            continue;
        }
        let root = entry.path();
        let Ok(universe) = load_doc(&root) else {
            continue;
        };
        if replica_folder_name(&universe.id).is_err() {
            continue;
        }
        let opened_at = recents
            .iter()
            .find(|r| r.id == universe.id)
            .map(|r| r.opened_at.clone())
            .unwrap_or_default();
        let shelves = library_shelves(&universe);
        found.push(ReplicaHit {
            path: root.display().to_string(),
            name: universe.name,
            id: universe.id,
            opened_at,
            shelves,
        });
    }
    found.sort_by(|a, b| {
        let ia = recents.iter().position(|r| r.id == a.id);
        let ib = recents.iter().position(|r| r.id == b.id);
        match (ia, ib) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        }
    });
    Ok(found)
}

/// Universes that actually live under the app-owned `universes/` directory.
/// Recents order wins; leftover user-folder paths are dropped.
pub fn list_replicas(
    universes_dir: impl AsRef<Path>,
    recents: &[RecentDto],
) -> Result<Vec<RecentDto>> {
    Ok(replica_hits(universes_dir.as_ref(), recents)?
        .into_iter()
        .map(|hit| RecentDto {
            path: hit.path,
            name: hit.name,
            id: hit.id,
            opened_at: hit.opened_at,
        })
        .collect())
}

/// Bookcases for the library. Shelves come from `universe.json` only.
pub fn list_library(
    universes_dir: impl AsRef<Path>,
    recents: &[RecentDto],
) -> Result<Vec<LibraryCaseDto>> {
    Ok(replica_hits(universes_dir.as_ref(), recents)?
        .into_iter()
        .map(|hit| LibraryCaseDto {
            name: hit.name,
            id: hit.id,
            opened_at: hit.opened_at,
            shelves: hit.shelves,
        })
        .collect())
}

pub fn close(open: &OpenUniverse) -> Result<()> {
    release_session_book_locks(open);
    UniverseLock::release(open.root(), &open.lock)
}

/// Drop AuthorAssist `nwProject.lock` files on this host. Leave a foreign
/// (or other-machine) lock in place.
fn release_session_book_locks(open: &OpenUniverse) {
    for book in &open.universe.books {
        if let Ok(root) = open.jail.resolve(&book.path) {
            release_project_lock(open, &root);
        }
    }
    if let Ok(root) = open.jail.resolve("holdings") {
        if root.is_dir() {
            release_project_lock(open, &root);
        }
    }
}

fn release_project_lock(open: &OpenUniverse, root: &Path) {
    let path = ProjectLock::path(root);
    match ProjectLock::read_file(&path) {
        Ok(existing) if existing.is_authorassist_on_host(&open.lock.host) => {
            let _ = fs::remove_file(&path);
        }
        _ => {}
    }
}

pub fn touch_recents(
    recents_path: impl AsRef<Path>,
    open: &OpenUniverse,
) -> Result<Vec<RecentDto>> {
    recents::record(recents_path, open.recent(rfc3339_now()))
}

pub fn now_rfc3339() -> String {
    rfc3339_now()
}

pub(crate) fn rfc3339_now() -> String {
    let stamp = nw_format::now_timestamp();
    format!("{}T{}Z", &stamp[..10], &stamp[11..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-uni-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn create_then_reopen() {
        let parent = tmp();
        let created = create(&parent, "Ember Sea").unwrap();
        let root = created.root().to_path_buf();
        assert_eq!(
            root.file_name().and_then(|n| n.to_str()),
            Some(created.universe.id.as_str()),
            "replica folder is the universe id, not a slug"
        );
        assert!(root.join(UNIVERSE_FILE).is_file());
        assert!(root.join(crate::LEASE_FILE).is_file());
        assert!(root.join(".gitignore").is_file());
        let gi = fs::read_to_string(root.join(".gitignore")).unwrap();
        assert!(gi.contains(".pi/"));
        assert!(gi.contains("models.json"));
        assert!(root.join("compendium/characters").is_dir());
        assert!(root.join("books").is_dir());
        assert!(root.join("chats/imported").is_dir());
        assert!(root.join("patches/pending").is_dir());
        assert!(root.join(".authorassist").is_dir());
        assert!(root.join(".git").exists());
        assert_eq!(created.universe.name, "Ember Sea");
        assert_eq!(created.universe.schema_version, 1);
        assert!(created.universe.books.is_empty());
        assert!(matches!(
            created.jail.resolve("../../etc/passwd"),
            Err(Error::PathEscape(_))
        ));
        close(&created).unwrap();
        assert!(UniverseLock::read(&root).unwrap().is_none());

        let reopened = open(&root, false).unwrap();
        assert_eq!(reopened.universe.id, created.universe.id);
        assert_eq!(reopened.universe.name, "Ember Sea");
        let json = fs::read_to_string(root.join(UNIVERSE_FILE)).unwrap();
        assert!(!json.contains("<title>"));
        let parsed: Universe = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.id, created.universe.id);
        close(&reopened).unwrap();

        let by_id = open_id(&parent, &created.universe.id, false).unwrap();
        assert_eq!(by_id.universe.id, created.universe.id);
        close(&by_id).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn settings_persist_on_universe_json() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        let defaults = effective_settings(&uni.universe);
        assert_eq!(defaults.generate_stub_notes, Some(false));
        assert_eq!(defaults.commit_chats, Some(CommitChats::Research));
        let next = set_settings(
            &mut uni,
            UniverseSettings {
                generate_stub_notes: Some(true),
                commit_chats: Some(CommitChats::None),
                default_model: None,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(next.generate_stub_notes, Some(true));
        assert_eq!(next.commit_chats, Some(CommitChats::None));
        assert_eq!(
            next.default_model.as_ref().map(|m| m.provider.as_str()),
            Some("xai")
        );
        let root = uni.root().to_path_buf();
        close(&uni).unwrap();
        let reopened = open(&root, false).unwrap();
        let got = effective_settings(&reopened.universe);
        assert_eq!(got.generate_stub_notes, Some(true));
        assert_eq!(got.commit_chats, Some(CommitChats::None));
        let json = fs::read_to_string(reopened.root().join(UNIVERSE_FILE)).unwrap();
        assert!(json.contains("\"generateStubNotes\": true"));
        assert!(json.contains("\"commitChats\": \"none\""));
        assert_eq!(got.spell_enabled, Some(true));
        assert!(got.spell_words.as_ref().unwrap().is_empty());
        close(&reopened).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn spell_words_roundtrip_on_universe_json() {
        let parent = tmp();
        let mut uni = create(&parent, "Ember Sea").unwrap();
        crate::compendium::create(&mut uni, "character", "Qurthx Voss").unwrap();
        let names = crate::spell_lexicon(&uni);
        assert!(names.iter().any(|n| n == "Qurthx Voss"), "{names:?}");
        let saved = crate::add_spell_word(&mut uni, "blaster").unwrap();
        assert_eq!(
            saved.spell_words.as_deref(),
            Some(["blaster".to_string()].as_slice())
        );
        assert!(crate::add_spell_word(&mut uni, "Mara Sen").is_err());
        let root = uni.root().to_path_buf();
        close(&uni).unwrap();
        let mut reopened = open(&root, false).unwrap();
        let got = effective_settings(&reopened.universe);
        assert_eq!(
            got.spell_words.as_deref(),
            Some(["blaster".to_string()].as_slice())
        );
        let removed = crate::remove_spell_word(&mut reopened, "BLASTER").unwrap();
        assert!(removed.spell_words.as_ref().unwrap().is_empty());
        close(&reopened).unwrap();
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn open_id_rejects_traversal() {
        let dir = tmp();
        let err = open_id(&dir, "../etc", false).unwrap_err();
        assert!(matches!(err, Error::InvalidReplicaId));
        let _ = fs::remove_dir_all(&dir);
    }

    fn book_ref(id: &str, title: &str, order: u32) -> aa_ipc::BookRef {
        aa_ipc::BookRef {
            id: id.into(),
            slug: id.into(),
            title: title.into(),
            order,
            path: format!("books/{id}"),
            extra: Default::default(),
        }
    }

    fn series_ref(id: &str, name: &str, book_ids: &[&str]) -> aa_ipc::SeriesRef {
        aa_ipc::SeriesRef {
            id: id.into(),
            name: name.into(),
            book_ids: book_ids.iter().map(|id| (*id).to_string()).collect(),
            extra: Default::default(),
        }
    }

    fn shelf_titles(shelf: &LibraryShelfDto) -> Vec<&str> {
        shelf.books.iter().map(|book| book.title.as_str()).collect()
    }

    #[test]
    fn list_library_reads_titles_from_universe_json_only() {
        let home = tmp();
        let universes = home.join("universes");
        fs::create_dir_all(&universes).unwrap();
        let mut harbor = create(&universes, "Harbor").unwrap();
        harbor.universe.books = vec![
            book_ref("later", "Later", 2),
            book_ref("earlier", "Earlier", 1),
        ];
        save_doc(harbor.root(), &harbor.universe).unwrap();
        let manuscript = harbor.root().join("books/earlier/content/scene.nwd");
        fs::create_dir_all(manuscript.parent().unwrap()).unwrap();
        fs::write(&manuscript, "MANUSCRIPT-BODY-NOT-FOR-LIBRARY").unwrap();
        close(&harbor).unwrap();

        let idle = create(&universes, "Idle").unwrap();
        let idle_root = idle.root().to_path_buf();
        close(&idle).unwrap();

        let listed = list_library(&universes, &[]).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "Harbor");
        assert_eq!(listed[0].shelves.len(), 1);
        assert!(listed[0].shelves[0].name.is_empty());
        assert_eq!(
            shelf_titles(&listed[0].shelves[0]),
            vec!["Earlier", "Later"]
        );
        assert!(listed[0].shelves[0]
            .books
            .iter()
            .all(|book| book.id != "scene"));
        assert_eq!(listed[1].shelves.len(), 1);
        assert!(listed[1].shelves[0].books.is_empty());
        let dumped = format!("{listed:?}");
        assert!(!dumped.contains("MANUSCRIPT-BODY-NOT-FOR-LIBRARY"));
        assert!(!dumped.contains("books/earlier"));
        let idle_text = fs::read_to_string(idle_root.join(UNIVERSE_FILE)).unwrap();
        assert!(!idle_text.contains("\"series\""));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn list_library_draws_one_shelf_per_series() {
        let home = tmp();
        let universes = home.join("universes");
        fs::create_dir_all(&universes).unwrap();
        let mut harbor = create(&universes, "Harbor").unwrap();
        harbor.universe.books = vec![
            book_ref("later", "Later", 3),
            book_ref("aside", "Aside", 2),
            book_ref("earlier", "Earlier", 1),
        ];
        harbor.universe.series = Some(vec![
            series_ref("s-harbor", "Harbor", &["earlier", "earlier"]),
            series_ref("s-winter", "Winter", &[]),
            series_ref("s-inland", "Inland", &["missing", "later"]),
        ]);
        save_doc(harbor.root(), &harbor.universe).unwrap();
        let root = harbor.root().to_path_buf();
        let manuscript = root.join("books/earlier/content/scene.nwd");
        fs::create_dir_all(manuscript.parent().unwrap()).unwrap();
        fs::write(&manuscript, "MANUSCRIPT-BODY-NOT-FOR-LIBRARY").unwrap();
        fs::write(
            root.join("books/earlier/work.json"),
            r#"{"form":"serial","title":"NOT-A-SHELF"}"#,
        )
        .unwrap();
        close(&harbor).unwrap();

        let saved = load_doc(&root).unwrap();
        let series = saved
            .series
            .expect("series round-trips through universe.json");
        assert_eq!(
            series[0].book_ids,
            vec!["earlier".to_string(), "earlier".to_string()]
        );
        assert!(series[1].book_ids.is_empty());
        assert!(!fs::read_to_string(root.join(UNIVERSE_FILE))
            .unwrap()
            .contains("work.json"));

        let listed = list_library(&universes, &[]).unwrap();
        assert_eq!(listed.len(), 1);
        let shelves = &listed[0].shelves;
        assert_eq!(shelves.len(), 4);
        assert_eq!(shelves[0].id, "s-harbor");
        assert_eq!(shelves[0].name, "Harbor");
        assert_eq!(shelf_titles(&shelves[0]), vec!["Earlier"]);
        assert_eq!(shelves[1].name, "Winter");
        assert!(shelves[1].books.is_empty());
        assert_eq!(shelves[2].name, "Inland");
        assert_eq!(shelf_titles(&shelves[2]), vec!["Later"]);
        let dumped = format!("{listed:?}");
        assert!(!dumped.contains("MANUSCRIPT-BODY-NOT-FOR-LIBRARY"));
        assert!(!dumped.contains("books/earlier"));
        assert!(!dumped.contains("NOT-A-SHELF"));
        // A book no shelf lists sits on the unnamed shelf, not off the case.
        assert!(shelves[3].id.is_empty() && shelves[3].name.is_empty());
        assert_eq!(shelf_titles(&shelves[3]), vec!["Aside"]);
        // Shelf ids travel so the Library can act on a shelf; it never shows them.
        assert_eq!(
            shelves.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["s-harbor", "s-winter", "s-inland", ""]
        );
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn list_replicas_ignores_user_folder_recents() {
        let home = tmp();
        let universes = home.join("universes");
        fs::create_dir_all(&universes).unwrap();
        let created = create(&universes, "Live").unwrap();
        let id = created.universe.id.clone();
        close(&created).unwrap();

        let recents = vec![RecentDto {
            path: home.join("old-dogfood").display().to_string(),
            name: "Stranded".into(),
            id: "not-imported".into(),
            opened_at: "t0".into(),
        }];
        let listed = list_replicas(&universes, &recents).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, id);
        assert_eq!(listed[0].name, "Live");
        let _ = fs::remove_dir_all(&home);
    }

    /// A finished universe in a staging folder beside an empty `universes/`.
    fn staged(home: &Path) -> (PathBuf, PathBuf, String) {
        let universes = home.join("universes");
        let other = home.join("other");
        fs::create_dir_all(&universes).unwrap();
        fs::create_dir_all(&other).unwrap();
        let made = create(&other, "Harbor").unwrap();
        let id = made.universe.id.clone();
        close(&made).unwrap();
        let staged = home.join("staged");
        fs::rename(made.root(), &staged).unwrap();
        (universes, staged, id)
    }

    #[test]
    fn adopt_moves_the_folder_under_its_id() {
        let home = tmp();
        let (universes, staged, id) = staged(&home);
        let adopted = adopt(&staged, &universes).unwrap();
        assert_eq!(adopted.universe.id, id);
        assert!(universes.join(&id).join(UNIVERSE_FILE).is_file());
        assert!(!staged.exists());
        close(&adopted).unwrap();
        assert_eq!(list_replicas(&universes, &[]).unwrap().len(), 1);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn adopt_never_overwrites_an_existing_id() {
        let home = tmp();
        let (universes, staged, id) = staged(&home);
        // Even an empty folder, which a bare rename would replace.
        fs::create_dir_all(universes.join(&id)).unwrap();
        let err = adopt(&staged, &universes).unwrap_err();
        assert!(matches!(err, Error::AlreadyExists(_)), "{err}");
        assert!(staged.join(UNIVERSE_FILE).is_file());
        assert_eq!(fs::read_dir(universes.join(&id)).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn adopt_refuses_an_id_or_book_path_that_leaves_the_folder() {
        let home = tmp();
        let (universes, staged, id) = staged(&home);
        let mut doc = load_doc(&staged).unwrap();
        doc.id = "../x".into();
        save_doc(&staged, &doc).unwrap();
        assert!(matches!(
            adopt(&staged, &universes),
            Err(Error::InvalidReplicaId)
        ));
        doc.id = id;
        doc.books = vec![book_ref("out", "Out", 1)];
        doc.books[0].path = "../outside".into();
        save_doc(&staged, &doc).unwrap();
        assert!(matches!(
            adopt(&staged, &universes),
            Err(Error::PathEscape(_))
        ));
        assert!(staged.join(UNIVERSE_FILE).is_file());
        assert_eq!(fs::read_dir(&universes).unwrap().count(), 0);
        assert!(!home.join("x").exists());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn adopt_refuses_a_folder_that_is_not_a_universe() {
        let home = tmp();
        let universes = home.join("universes");
        let staged = home.join("staged");
        fs::create_dir_all(&universes).unwrap();
        fs::create_dir_all(&staged).unwrap();
        fs::write(staged.join("notes.txt"), "text").unwrap();
        assert!(matches!(
            adopt(&staged, &universes),
            Err(Error::NotAUniverse(_))
        ));
        assert!(staged.join("notes.txt").is_file());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn adopt_moves_back_a_folder_that_will_not_open() {
        let home = tmp();
        let (universes, staged, _) = staged(&home);
        // A lock file from somewhere else refuses the open.
        UniverseLock::acquire(&staged, &UniverseLock::unknown(), true).unwrap();
        assert!(adopt(&staged, &universes).is_err());
        assert!(staged.join(UNIVERSE_FILE).is_file());
        assert_eq!(fs::read_dir(&universes).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn open_missing_is_not_a_universe() {
        let dir = tmp();
        let err = open(&dir, false).unwrap_err();
        assert!(matches!(err, Error::NotAUniverse(_)));
        let _ = fs::remove_dir_all(&dir);
    }
}
