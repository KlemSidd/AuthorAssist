//! Copy a whole universe to a folder the writer picks (#675).
//!
//! Two steps, so the write lock covers only the first: [`stage_export`] copies
//! the replica to a scratch folder, and [`StagedExport::place`] copies that to
//! the writer's folder, which may be a slow or removable disk.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::export::{copy_tree, export_universe, is_universe_export};
use crate::open::{load_doc, OpenUniverse};
use crate::replica::with_closed_universe;

/// A finished copy of one universe, not yet in the writer's folder.
pub struct StagedExport {
    root: PathBuf,
    id: String,
    folder: String,
}

/// Copy the open universe under `work`, a private scratch folder.
pub fn stage_export(open: &OpenUniverse, work: &Path) -> Result<StagedExport> {
    let root = export_universe(open, work)?;
    // The lease is Sync's, and names this device. Opening ignores it anyway.
    match fs::remove_file(root.join("lease.json")) {
        Err(err) if err.kind() != ErrorKind::NotFound => return Err(err.into()),
        _ => {}
    }
    let folder = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or(Error::InvalidName)?;
    Ok(StagedExport {
        root,
        id: open.universe.id.clone(),
        folder,
    })
}

/// [`stage_export`] for a universe in the Library that is not open. Takes its
/// lock for the copy, so one in use elsewhere is refused.
pub fn stage_closed_export(universes_dir: &Path, id: &str, work: &Path) -> Result<StagedExport> {
    with_closed_universe(universes_dir, id, |open| stage_export(open, work))
}

impl StagedExport {
    /// Put the copy at `parent/<name>` and return that path.
    ///
    /// An earlier export of the same universe is [`Error::ExportExists`] unless
    /// `replace`. Anything else in the way is [`Error::ExportDestExists`] and is
    /// never touched. The new copy is complete before the old one moves, and a
    /// failure leaves the old one in place.
    pub fn place(&self, parent: &Path, replace: bool) -> Result<PathBuf> {
        let parent = fs::canonicalize(parent)?;
        let dest = parent.join(&self.folder);
        let taken = match fs::symlink_metadata(&dest) {
            Err(err) if err.kind() == ErrorKind::NotFound => false,
            Err(err) => return Err(err.into()),
            Ok(meta) if !meta.is_dir() => return Err(Error::ExportDestExists(dest)),
            Ok(_) if fs::read_dir(&dest)?.next().is_none() => true,
            Ok(_) if !is_universe_export(&dest, &self.id)? => {
                return Err(Error::ExportDestExists(dest));
            }
            Ok(_) if !replace => return Err(Error::ExportExists(dest)),
            Ok(_) => true,
        };
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let beside = |what: &str| {
            parent.join(format!(
                ".{}.{what}-{}-{nanos}",
                self.folder,
                std::process::id()
            ))
        };
        let new = beside("new");
        let copied = copy_tree(&self.root, &new, |_| false).and_then(|()| load_doc(&new));
        if let Err(err) = copied {
            let _ = fs::remove_dir_all(&new);
            return Err(err);
        }
        let old = beside("old");
        let swapped = (|| {
            if taken {
                fs::rename(&dest, &old)?;
            }
            fs::rename(&new, &dest).inspect_err(|_| {
                if taken {
                    let _ = fs::rename(&old, &dest);
                }
            })
        })();
        if let Err(err) = swapped {
            let _ = fs::remove_dir_all(&new);
            return Err(err.into());
        }
        if taken {
            let _ = fs::remove_dir_all(&old);
        }
        Ok(dest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{close, create, UNIVERSE_FILE};

    struct Dir(PathBuf);
    impl Dir {
        fn new(label: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "aa-folder-export-{label}-{}-{nanos}",
                std::process::id()
            ));
            for name in ["universes", "work", "out"] {
                fs::create_dir_all(dir.join(name)).unwrap();
            }
            Self(dir)
        }
        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
        /// Names in the writer's folder, so a leftover shows.
        fn out(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(self.at("out"))
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn an_earlier_export_is_replaced_only_when_asked() {
        let dir = Dir::new("again");
        let uni = create(dir.at("universes"), "Ember Sea").unwrap();
        fs::write(uni.root().join("lease.json"), "{}").unwrap();
        let staged = stage_export(&uni, &dir.at("work")).unwrap();
        let dest = staged.place(&dir.at("out"), false).unwrap();
        assert!(dest.ends_with("ember-sea"));
        assert!(!dest.join("lease.json").exists());

        fs::write(dest.join("books/mine.txt"), "edited").unwrap();
        // The file managers' own files do not make it someone else's folder.
        fs::write(dest.join(".DS_Store"), "x").unwrap();
        let err = staged.place(&dir.at("out"), false).unwrap_err();
        assert_eq!(err.code(), "export-exists");
        assert!(dest.join("books/mine.txt").is_file());

        staged.place(&dir.at("out"), true).unwrap();
        assert!(!dest.join("books/mine.txt").exists());
        assert!(dest.join(UNIVERSE_FILE).is_file());
        assert_eq!(dir.out(), ["ember-sea"]);
        close(&uni).unwrap();
    }

    #[test]
    fn another_universe_or_folder_is_never_replaced() {
        let dir = Dir::new("foreign");
        let first = create(dir.at("universes"), "Ember Sea").unwrap();
        let second = create(dir.at("universes"), "Ember Sea").unwrap();
        let dest = stage_export(&first, &dir.at("work/1"))
            .unwrap()
            .place(&dir.at("out"), false)
            .unwrap();
        let staged = stage_export(&second, &dir.at("work/2")).unwrap();
        for replace in [false, true] {
            let err = staged.place(&dir.at("out"), replace).unwrap_err();
            assert_eq!(err.code(), "export-dest-exists");
        }
        assert_eq!(load_doc(&dest).unwrap().id, first.universe.id);

        fs::remove_dir_all(&dest).unwrap();
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("notes.md"), "keep").unwrap();
        assert!(staged.place(&dir.at("out"), true).is_err());
        assert!(dest.join("notes.md").is_file());
        assert_eq!(dir.out(), ["ember-sea"]);

        fs::remove_file(dest.join("notes.md")).unwrap();
        staged.place(&dir.at("out"), false).unwrap();
        assert_eq!(load_doc(&dest).unwrap().id, second.universe.id);
        close(&first).unwrap();
        close(&second).unwrap();
    }

    #[test]
    fn a_closed_universe_exports_and_a_locked_one_is_refused() {
        let dir = Dir::new("closed");
        let uni = create(dir.at("universes"), "Ember Sea").unwrap();
        let id = uni.universe.id.clone();
        let err = stage_closed_export(&dir.at("universes"), &id, &dir.at("work/1"))
            .err()
            .unwrap();
        assert_eq!(err.code(), "locked");
        close(&uni).unwrap();
        for work in ["work/2", "work/3"] {
            // Twice: the first one let the lock go.
            stage_closed_export(&dir.at("universes"), &id, &dir.at(work)).unwrap();
        }
    }
}
