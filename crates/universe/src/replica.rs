//! Rename or delete a universe from the Library, by id, while it is not the
//! open universe. Both take the universe lock first, so a universe open on
//! another computer (or in another app session) is refused with the same
//! message as opening it. Clearing that lock stays its own action.
//!
//! Delete removes the local replica only. The writer's Git remote, S3
//! snapshots, and Drive folder are not touched.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::lock::UniverseLock;
use crate::open::{close, load_doc, open_id, replica_path, rfc3339_now, save_doc, OpenUniverse};

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        Err(Error::InvalidName)
    } else {
        Ok(name.replace(['\n', '\r'], " "))
    }
}

/// The replica folder for `id`: a real directory (not a symlink) directly in
/// `universes/`, holding a universe with that id.
fn replica_root(universes_dir: &Path, id: &str) -> Result<PathBuf> {
    let root = replica_path(universes_dir, id)?;
    if !fs::symlink_metadata(&root)?.file_type().is_dir() {
        return Err(Error::InvalidReplicaId);
    }
    let doc = load_doc(&root)?;
    if doc.id != id {
        return Err(Error::InvalidReplicaId);
    }
    Ok(root)
}

/// Run `f` while holding the universe lock, then let it go.
fn with_lock<T>(root: &Path, f: impl FnOnce() -> Result<T>) -> Result<T> {
    let session = UniverseLock::current();
    UniverseLock::acquire(root, &session, false)?;
    let out = f();
    let _ = UniverseLock::release(root, &session);
    out
}

/// Run `f` on a universe in the Library that is not open, then close it.
pub(crate) fn with_closed_universe<T>(
    universes_dir: &Path,
    id: &str,
    f: impl FnOnce(&OpenUniverse) -> Result<T>,
) -> Result<T> {
    replica_root(universes_dir, id)?;
    let open = open_id(universes_dir, id, false)?;
    let out = f(&open);
    let _ = close(&open);
    out
}

/// Rename the open universe. Returns the stored name.
pub fn rename_open_universe(open: &mut OpenUniverse, name: &str) -> Result<String> {
    let name = clean_name(name)?;
    let before = std::mem::replace(&mut open.universe.name, name.clone());
    let updated = open.universe.updated_at.replace(rfc3339_now());
    if let Err(e) = save_doc(open.root(), &open.universe) {
        open.universe.name = before;
        open.universe.updated_at = updated;
        return Err(e);
    }
    Ok(name)
}

/// Rename a universe that is not open. Returns the stored name.
pub fn rename_universe(universes_dir: impl AsRef<Path>, id: &str, name: &str) -> Result<String> {
    let name = clean_name(name)?;
    let root = replica_root(universes_dir.as_ref(), id)?;
    with_lock(&root, || {
        let mut doc = load_doc(&root)?;
        doc.name = name.clone();
        doc.updated_at = Some(rfc3339_now());
        save_doc(&root, &doc)?;
        Ok(name.clone())
    })
}

/// Trash for deleted replicas: a sibling of `universes/`, so a rename stays on
/// one volume and the Library never lists what is in it.
fn trash_dir(universes_dir: &Path) -> PathBuf {
    universes_dir
        .parent()
        .unwrap_or(universes_dir)
        .join("universes-trash")
}

/// Delete the local replica of a universe that is not open. `confirm_name`
/// must match its name (trimmed), so a stray call cannot delete a universe.
///
/// The replica is first renamed into the trash in one step, so the universe
/// is either still whole in the Library or gone from it. If that rename
/// fails, nothing is deleted. Emptying the trash is best effort; whatever is
/// left is removed on the next delete.
pub fn delete_universe(
    universes_dir: impl AsRef<Path>,
    id: &str,
    confirm_name: &str,
) -> Result<()> {
    let universes_dir = universes_dir.as_ref();
    let root = replica_root(universes_dir, id)?;
    let doc = load_doc(&root)?;
    if confirm_name.trim() != doc.name.trim() {
        return Err(Error::ConfirmName);
    }
    let session = UniverseLock::current();
    UniverseLock::acquire(&root, &session, false)?;
    let trash = trash_dir(universes_dir);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let gone = trash.join(format!("{id}-{stamp}"));
    if let Err(e) = fs::create_dir_all(&trash).and_then(|()| fs::rename(&root, &gone)) {
        let _ = UniverseLock::release(&root, &session);
        return Err(e.into());
    }
    empty_trash(&trash);
    Ok(())
}

fn empty_trash(trash: &Path) {
    if let Ok(entries) = fs::read_dir(trash) {
        for entry in entries.flatten() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{close, create, list_library};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-replica-{}-{n}-{seq}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rename_and_delete_by_id_keep_other_universes() {
        let dir = tmp();
        let ember = create(&dir, "Ember Sea").unwrap();
        let ember_id = ember.universe.id.clone();
        close(&ember).unwrap();
        let glass = create(&dir, "Glass River").unwrap();
        let glass_id = glass.universe.id.clone();
        close(&glass).unwrap();

        assert_eq!(
            rename_universe(&dir, &ember_id, "  Ember Tide ").unwrap(),
            "Ember Tide"
        );
        assert!(matches!(
            rename_universe(&dir, &ember_id, " "),
            Err(Error::InvalidName)
        ));
        let names: Vec<_> = list_library(&dir, &[])
            .unwrap()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, vec!["Ember Tide", "Glass River"]);

        assert!(matches!(
            delete_universe(&dir, &ember_id, "Ember Sea"),
            Err(Error::ConfirmName)
        ));
        delete_universe(&dir, &ember_id, " Ember Tide").unwrap();
        assert!(!dir.join(&ember_id).exists());
        assert_eq!(fs::read_dir(trash_dir(&dir)).unwrap().count(), 0);
        assert!(dir.join(&glass_id).join(crate::UNIVERSE_FILE).is_file());
        assert!(matches!(
            delete_universe(&dir, "../escape", "x"),
            Err(Error::InvalidReplicaId)
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_replica_is_refused_and_its_target_untouched() {
        let base = tmp();
        let dir = base.join("universes");
        fs::create_dir_all(&dir).unwrap();
        let outside = create(&base, "Outside").unwrap();
        let id = outside.universe.id.clone();
        let target = outside.root().to_path_buf();
        close(&outside).unwrap();
        std::os::unix::fs::symlink(&target, dir.join(&id)).unwrap();
        assert!(matches!(
            delete_universe(&dir, &id, "Outside"),
            Err(Error::InvalidReplicaId)
        ));
        assert!(target.join(crate::UNIVERSE_FILE).is_file());
        assert!(UniverseLock::read(&target).unwrap().is_none());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_universe_open_elsewhere_is_refused_like_opening_it() {
        let dir = tmp();
        let open = create(&dir, "Ember Sea").unwrap();
        let id = open.universe.id.clone();
        // Still open: its lock belongs to another session.
        let err = delete_universe(&dir, &id, "Ember Sea").unwrap_err();
        assert!(matches!(err, Error::Locked { .. }), "{err:?}");
        let err = rename_universe(&dir, &id, "New").unwrap_err();
        assert!(matches!(err, Error::Locked { .. }), "{err:?}");
        assert!(dir.join(&id).join(crate::UNIVERSE_FILE).is_file());
        assert_eq!(load_doc(dir.join(&id)).unwrap().name, "Ember Sea");
        close(&open).unwrap();
        delete_universe(&dir, &id, "Ember Sea").unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
