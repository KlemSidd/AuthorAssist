//! Copy the replica out of app storage for a snapshot, and restore those
//! files. The destination is never the live copy.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use nw_format::{NwProject, PROJECT_FILE};

use crate::error::{Error, Result};
use crate::id::slugify;
use crate::open::{load_doc, OpenUniverse, UNIVERSE_FILE};

/// Replace live replica files from an exported tree.
///
/// Stages the snapshot under `.authorassist/restore-*`, validates it, then
/// swaps entries in by rename. Keeps `.git`, `.authorassist`, and the live
/// `lease.json` (the snapshot's `lease.json` is never copied). A failure
/// before or during the swap leaves the live replica as it was.
pub fn restore_replica_files(live: impl AsRef<Path>, src: impl AsRef<Path>) -> Result<()> {
    let live = live.as_ref();
    let src = src.as_ref();
    let doc = load_doc(src)?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    // Inside the replica, so every rename below stays on one filesystem.
    let work = live
        .join(".authorassist")
        .join(format!("restore-{}-{nanos}", std::process::id()));
    let new = work.join("new");
    let old = work.join("old");

    let staged = (|| -> Result<()> {
        fs::create_dir_all(&new)?;
        fs::create_dir_all(&old)?;
        failpoint("restore:copy")?;
        copy_tree(src, &new, skip_restore_rel)?;
        load_doc(&new)?;
        check_projects(&new, &doc.books)
    })();
    if let Err(err) = staged {
        let _ = fs::remove_dir_all(&work);
        return Err(err);
    }

    let mut moved_out: Vec<OsString> = Vec::new();
    let mut moved_in: Vec<OsString> = Vec::new();
    // Names are listed before any rename: renaming inside a directory that
    // is still being read is unspecified on Windows.
    let names = |dir: &Path| -> Result<Vec<OsString>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(dir)? {
            out.push(entry?.file_name());
        }
        Ok(out)
    };
    let swapped = (|| -> Result<()> {
        for name in names(live)? {
            if name == ".git" || name == ".authorassist" || name == "lease.json" {
                continue;
            }
            fs::rename(live.join(&name), old.join(&name))?;
            moved_out.push(name);
        }
        for name in names(&new)? {
            failpoint(&format!("restore:swap:{}", name.to_string_lossy()))?;
            fs::rename(new.join(&name), live.join(&name))?;
            moved_in.push(name);
        }
        Ok(())
    })();
    if let Err(err) = swapped {
        let mut first: Option<Error> = None;
        for name in moved_in.iter().rev() {
            let path = live.join(name);
            let gone = if path.is_dir() && !path.is_symlink() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            if let Err(undo) = gone {
                first.get_or_insert(undo.into());
            }
        }
        for name in moved_out.iter().rev() {
            if let Err(undo) = fs::rename(old.join(name), live.join(name)) {
                first.get_or_insert(undo.into());
            }
        }
        return match first {
            // Leave the work folder: `old/` holds what could not be put back.
            Some(undo) => Err(Error::RollbackFailed {
                cause: err.to_string(),
                rollback: undo.to_string(),
            }),
            None => {
                let _ = fs::remove_dir_all(&work);
                Err(err)
            }
        };
    }

    load_doc(live)?;
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Test-only fault injection: names of steps that should fail.
    static FAILPOINTS: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

#[cfg(test)]
fn failpoint(name: &str) -> Result<()> {
    if FAILPOINTS.with(|f| f.borrow().contains(name)) {
        return Err(Error::Io(std::io::Error::other(format!(
            "injected {name} failure"
        ))));
    }
    Ok(())
}

#[cfg(not(test))]
#[inline(always)]
fn failpoint(_name: &str) -> Result<()> {
    Ok(())
}

/// Every book project under `root` that has an `nwProject.nwx` opens.
fn check_projects(root: &Path, books: &[aa_ipc::BookRef]) -> Result<()> {
    for book in books {
        let book_dir = root.join(&book.path);
        if book_dir.join(PROJECT_FILE).is_file() {
            NwProject::open(&book_dir)?;
        }
    }
    Ok(())
}

fn skip_restore_rel(rel: &Path) -> bool {
    if rel == Path::new("lease.json") {
        return true;
    }
    skip_universe_rel(rel)
}

/// Export the replica tree under `parent/<slug>/` using the Sync gitignore
/// policy (no locks, secrets, caches, or `.git`).
pub fn export_universe(open: &OpenUniverse, parent: impl AsRef<Path>) -> Result<PathBuf> {
    crate::layout::upgrade_gitignore(open.root())?;
    let slug = slugify(&open.universe.name).unwrap_or_else(|_| open.universe.id.clone());
    let dest = export_destination(parent, &slug, open.root())?;
    materialize_export_dir(&dest)?;
    if let Err(e) = copy_tree(open.root(), &dest, skip_universe_rel) {
        let _ = fs::remove_dir_all(&dest);
        return Err(e);
    }
    if let Err(e) = load_doc(&dest) {
        let _ = fs::remove_dir_all(&dest);
        return Err(e);
    }
    if let Err(e) = check_projects(&dest, &open.universe.books) {
        let _ = fs::remove_dir_all(&dest);
        return Err(e);
    }
    Ok(dest)
}

/// Path for `parent/<slug>`. An empty directory or a previous snapshot is
/// replaced later. Any other existing path is refused before that folder is
/// touched.
fn export_destination(parent: impl AsRef<Path>, slug: &str, replica: &Path) -> Result<PathBuf> {
    fs::create_dir_all(parent.as_ref())?;
    let parent = fs::canonicalize(parent.as_ref())?;
    if parent.starts_with(replica) {
        return Err(Error::PathEscape(format!(
            "export destination is inside the live replica: {}",
            parent.display()
        )));
    }
    let dest = parent.join(slug);
    match fs::symlink_metadata(&dest) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            Err(Error::ExportDestExists(dest))
        }
        Ok(_) => {
            if reusable_export(&dest)? {
                Ok(dest)
            } else {
                Err(Error::ExportDestExists(dest))
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(dest),
        Err(e) => Err(e.into()),
    }
}

fn materialize_export_dir(dest: &Path) -> Result<()> {
    if dest.exists() {
        for entry in fs::read_dir(dest)? {
            let entry = entry?;
            let path = entry.path();
            let ty = entry.file_type()?;
            if ty.is_dir() && !ty.is_symlink() {
                fs::remove_dir_all(path)?;
            } else {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    } else {
        fs::create_dir_all(dest)?;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportKind {
    Book,
    Universe,
}

fn export_entry_kind(name: &str, is_dir: bool) -> Option<ExportKind> {
    if is_dir {
        return if matches!(name, "content" | "meta" | "cache") {
            Some(ExportKind::Book)
        } else if matches!(
            name,
            "books" | "holdings" | "compendium" | "chats" | "patches" | "codex" | "publish"
        ) {
            Some(ExportKind::Universe)
        } else {
            None
        };
    }
    if matches!(
        name,
        "nwProject.nwx" | "nwProject.bak" | "nwProject.lock" | "ToC.txt"
    ) {
        Some(ExportKind::Book)
    } else if matches!(name, "universe.json" | ".gitignore" | "lease.json") {
        Some(ExportKind::Universe)
    } else {
        None
    }
}

/// `dir` is an export of the universe `id` and holds nothing else.
pub(crate) fn is_universe_export(dir: &Path, id: &str) -> Result<bool> {
    Ok(dir.join(UNIVERSE_FILE).is_file()
        && reusable_export(dir)?
        && load_doc(dir).is_ok_and(|doc| doc.id == id))
}

/// Empty directories can be used. A previous export is one kind of tree and
/// carries its marker file. Anything else, including a symlink, stays put.
fn reusable_export(dest: &Path) -> Result<bool> {
    let mut kind: Option<ExportKind> = None;
    let mut marker = false;
    let mut empty = true;
    for entry in fs::read_dir(dest)? {
        empty = false;
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_symlink() {
            return Ok(false);
        }
        let Some(name) = entry.file_name().into_string().ok() else {
            return Ok(false);
        };
        // File managers leave these in any folder the writer looks at.
        if matches!(name.as_str(), ".DS_Store" | "Thumbs.db" | "desktop.ini") {
            continue;
        }
        let Some(this) = export_entry_kind(&name, ty.is_dir()) else {
            return Ok(false);
        };
        match kind {
            None => kind = Some(this),
            Some(current) if current == this => {}
            Some(_) => return Ok(false),
        }
        if !ty.is_dir()
            && ((this == ExportKind::Book && name == PROJECT_FILE)
                || (this == ExportKind::Universe && name == UNIVERSE_FILE))
        {
            marker = true;
        }
    }
    Ok(empty || marker)
}

pub(crate) fn copy_tree(src: &Path, dest: &Path, skip: fn(&Path) -> bool) -> Result<()> {
    copy_walk(src, dest, Path::new(""), skip)
}

fn copy_walk(src: &Path, dest: &Path, rel: &Path, skip: fn(&Path) -> bool) -> Result<()> {
    if !rel.as_os_str().is_empty() && skip(rel) {
        return Ok(());
    }
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        let child_rel = rel.join(&name);
        if skip(&child_rel) {
            continue;
        }
        let ty = entry.file_type()?;
        if ty.is_symlink() {
            return Err(Error::PathEscape(child_rel.display().to_string()));
        }
        let from = entry.path();
        let to = dest.join(&name);
        if ty.is_dir() {
            copy_walk(&from, &to, &child_rel, skip)?;
        } else if ty.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn skip_universe_rel(rel: &Path) -> bool {
    let parts: Vec<String> = rel
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    if parts.is_empty() {
        return false;
    }
    // novelWriter caches live under books/<slug>/meta and books/<slug>/cache.
    // A book whose folder is itself named cache or meta is manuscript, not a cache.
    if parts.len() >= 3
        && parts.first().is_some_and(|s| s == "books")
        && parts.get(2).is_some_and(|s| s == "meta" || s == "cache")
    {
        return true;
    }
    for n in &parts {
        if matches!(
            n.as_str(),
            ".git"
                | ".authorassist"
                | ".pi"
                | "nwProject.lock"
                | "nwProject.bak"
                | "universe.lock"
                | "auth.json"
                | "models.json"
                | ".env"
                | ".DS_Store"
                | "Thumbs.db"
                | "desktop.ini"
                | "id_rsa"
                | "id_ed25519"
        ) || n.starts_with(".env.")
            || n.ends_with('~')
            || n.ends_with(".bak")
            || n.ends_with(".swp")
            || n.ends_with(".pem")
            || n.ends_with(".sqlite")
            || n.ends_with(".sqlite-wal")
            || n.ends_with(".sqlite-shm")
            || n.contains(".tmp.")
        {
            return true;
        }
    }
    parts.first().is_some_and(|s| s == "chats")
        && (parts.get(1).is_some_and(|s| s == "scratch")
            || (parts.get(1).is_some_and(|s| s == "imported")
                && parts.get(2).is_some_and(|s| s == "raw")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::import_nw;
    use crate::open::{close, create, UNIVERSE_FILE};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nw-1.5")
    }

    fn tmp() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-export-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn export_universe_skips_locks_and_secrets() {
        let home = tmp();
        let mut uni = create(&home, "Ember Sea").unwrap();
        import_nw(&mut uni, fixtures().join("tiny"), "").unwrap();
        fs::write(uni.root().join("auth.json"), "secret").unwrap();
        fs::write(uni.root().join("models.json"), "{}").unwrap();
        fs::create_dir_all(uni.root().join("chats/scratch")).unwrap();
        fs::write(uni.root().join("chats/scratch/tmp.json"), "{}").unwrap();
        fs::write(uni.root().join("note.txt"), "keep").unwrap();

        let out = home.join("out");
        let dest = export_universe(&uni, &out).unwrap();
        assert_eq!(dest.file_name().and_then(|n| n.to_str()), Some("ember-sea"));
        assert!(dest.join(UNIVERSE_FILE).is_file());
        assert!(dest.join("books/tiny-book").join(PROJECT_FILE).is_file());
        assert!(dest.join("note.txt").is_file());
        assert!(!dest.join("auth.json").exists());
        assert!(!dest.join("models.json").exists());
        assert!(!dest.join("chats/scratch").exists());
        assert!(!dest.join(".authorassist").exists());
        assert!(!dest.join(".git").exists());
        load_doc(&dest).unwrap();
        NwProject::open(dest.join("books/tiny-book")).unwrap();

        assert!(uni.root().join("auth.json").is_file());
        assert_ne!(dest, uni.root());

        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn export_keeps_a_book_folder_named_cache_and_skips_book_caches() {
        let home = tmp();
        let mut uni = create(&home, "Ember Sea").unwrap();
        import_nw(&mut uni, fixtures().join("tiny"), "cache").unwrap();
        fs::create_dir_all(uni.root().join("books/cache/meta")).unwrap();
        fs::write(uni.root().join("books/cache/meta/index.json"), "{}").unwrap();
        let out = home.join("out");
        let dest = export_universe(&uni, &out).unwrap();
        assert!(dest.join("books/cache").join(PROJECT_FILE).is_file());
        assert!(!dest.join("books/cache/meta").exists());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn export_replaces_a_previous_export_and_keeps_a_foreign_folder() {
        let home = tmp();
        let mut uni = create(&home, "Ember Sea").unwrap();
        import_nw(&mut uni, fixtures().join("tiny"), "").unwrap();
        let out = home.join("out");
        let dest = export_universe(&uni, &out).unwrap();
        fs::write(dest.join("books/stale.txt"), "x").unwrap();
        let again = export_universe(&uni, &out).unwrap();
        assert_eq!(again, dest);
        assert!(!again.join("books/stale.txt").exists());
        assert!(again.join(UNIVERSE_FILE).is_file());

        let mixed = home.join("mixed");
        let folder = mixed.join("ember-sea");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("ember-sea.epub"), b"epub").unwrap();
        fs::write(folder.join("notes.md"), "keep").unwrap();
        let err = export_universe(&uni, &mixed).unwrap_err();
        assert!(matches!(err, Error::ExportDestExists(_)));
        assert_eq!(fs::read(folder.join("ember-sea.epub")).unwrap(), b"epub");
        assert_eq!(fs::read_to_string(folder.join("notes.md")).unwrap(), "keep");
        assert!(!folder.join(UNIVERSE_FILE).exists());

        let err = export_universe(&uni, uni.root()).unwrap_err();
        assert!(matches!(err, Error::PathEscape(_)));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn restore_keeps_git_and_skips_lease() {
        let home = tmp();
        let uni = create(&home, "Ember Sea").unwrap();
        fs::create_dir_all(uni.root().join(".git")).unwrap();
        fs::write(uni.root().join(".git/HEAD"), "ref").unwrap();
        let exported = export_universe(&uni, home.join("out")).unwrap();
        fs::write(exported.join("lease.json"), "from-snapshot\n").unwrap();
        fs::write(uni.root().join("scratch.txt"), "live-only").unwrap();
        restore_replica_files(uni.root(), &exported).unwrap();
        assert!(uni.root().join(".git/HEAD").is_file());
        assert!(!fs::read_to_string(uni.root().join("lease.json"))
            .unwrap_or_default()
            .contains("from-snapshot"));
        assert!(!uni.root().join("scratch.txt").exists());
        assert!(uni.root().join(UNIVERSE_FILE).is_file());
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&home);
    }

    fn set_failpoints(names: &[&str]) {
        FAILPOINTS.with(|f| {
            let mut set = f.borrow_mut();
            set.clear();
            set.extend(names.iter().map(|n| (*n).to_string()));
        });
    }

    /// A universe with a live marker and an export whose marker differs.
    fn marked() -> (PathBuf, OpenUniverse, PathBuf) {
        let home = tmp();
        let uni = create(&home, "Ember Sea").unwrap();
        fs::create_dir_all(uni.root().join("books")).unwrap();
        fs::write(uni.root().join("books/marker.txt"), "live").unwrap();
        let exported = export_universe(&uni, home.join("out")).unwrap();
        fs::write(exported.join("books/marker.txt"), "snap").unwrap();
        (home, uni, exported)
    }

    fn no_staging(uni: &OpenUniverse) -> bool {
        fs::read_dir(uni.root().join(".authorassist"))
            .unwrap()
            .filter_map(|e| e.ok())
            .all(|e| !e.file_name().to_string_lossy().starts_with("restore-"))
    }

    #[test]
    fn restore_copy_failure_keeps_live() {
        let (home, uni, exported) = marked();
        set_failpoints(&["restore:copy"]);
        assert!(restore_replica_files(uni.root(), &exported).is_err());
        set_failpoints(&[]);
        assert_eq!(
            fs::read_to_string(uni.root().join("books/marker.txt")).unwrap(),
            "live"
        );
        assert!(load_doc(uni.root()).is_ok());
        assert!(no_staging(&uni));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn restore_swap_failure_rolls_back() {
        let (home, uni, exported) = marked();
        // Live-only root files and every other top-level entry come back too.
        fs::write(uni.root().join("scratch.txt"), "live-only").unwrap();
        fs::write(
            exported.join(UNIVERSE_FILE).with_file_name("snap-only.txt"),
            "snap",
        )
        .unwrap();
        let before: std::collections::BTreeSet<_> = fs::read_dir(uni.root())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        set_failpoints(&["restore:swap:books"]);
        assert!(restore_replica_files(uni.root(), &exported).is_err());
        set_failpoints(&[]);
        assert_eq!(
            fs::read_to_string(uni.root().join("books/marker.txt")).unwrap(),
            "live"
        );
        assert_eq!(
            fs::read_to_string(uni.root().join("scratch.txt")).unwrap(),
            "live-only"
        );
        assert!(!uni.root().join("snap-only.txt").exists());
        let after: std::collections::BTreeSet<_> = fs::read_dir(uni.root())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(before, after);
        assert!(load_doc(uni.root()).is_ok());
        assert!(no_staging(&uni));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn restore_keeps_live_lease() {
        let (home, uni, exported) = marked();
        fs::write(uni.root().join("lease.json"), "live-lease\n").unwrap();
        restore_replica_files(uni.root(), &exported).unwrap();
        assert_eq!(
            fs::read_to_string(uni.root().join("lease.json")).unwrap(),
            "live-lease\n"
        );
        assert_eq!(
            fs::read_to_string(uni.root().join("books/marker.txt")).unwrap(),
            "snap"
        );
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn restore_success_leaves_no_staging() {
        let (home, uni, exported) = marked();
        restore_replica_files(uni.root(), &exported).unwrap();
        assert!(no_staging(&uni));
        close(&uni).unwrap();
        let _ = fs::remove_dir_all(&home);
    }
}
