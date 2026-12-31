//! Path jail: `realpath` of the target must stay under the universe root
//! with a path-separator boundary. Deny `~`, abs paths outside, symlink escape.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub struct PathJail {
    root: PathBuf,
}

impl PathJail {
    pub fn new(root: impl AsRef<Path>) -> Result<Self> {
        let root = fs::canonicalize(root.as_ref())?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve `requested` to a canonical path that is inside the universe.
    /// The final file need not exist yet; existing prefixes are canonicalized
    /// so symlinks cannot walk out.
    pub fn resolve(&self, requested: impl AsRef<Path>) -> Result<PathBuf> {
        let requested = requested.as_ref();
        let raw = requested.to_string_lossy();
        if raw.starts_with('~') {
            return Err(Error::PathEscape(raw.into_owned()));
        }
        if raw.contains('\0') {
            return Err(Error::PathEscape(raw.into_owned()));
        }

        let mut current = if requested.is_absolute() {
            PathBuf::new()
        } else {
            self.root.clone()
        };

        for comp in requested.components() {
            match comp {
                Component::Prefix(p) => current.push(p.as_os_str()),
                Component::RootDir => current.push(std::path::MAIN_SEPARATOR_STR),
                Component::CurDir => {}
                Component::ParentDir => {
                    current.pop();
                }
                Component::Normal(s) => current.push(s),
            }
            if current.exists() {
                current = fs::canonicalize(&current)?;
                // Ancestors of the root (for example `/`) are not an escape.
                // A path that is neither inside the root nor an ancestor of it is.
                if !is_under(&self.root, &current) && !is_under(&current, &self.root) {
                    return Err(Error::PathEscape(requested.display().to_string()));
                }
            }
        }

        let check = existing_prefix(&current)?;
        if !is_under(&self.root, &check) {
            return Err(Error::PathEscape(requested.display().to_string()));
        }
        Ok(current)
    }

    /// Refuse any symlink in the universe whose target is outside the root.
    pub fn refuse_escaping_symlinks(root: &Path) -> Result<()> {
        let root = fs::canonicalize(root)?;
        walk_symlinks(&root, &root)
    }

    pub fn resolve_relative(&self, requested: impl AsRef<Path>) -> Result<PathBuf> {
        let abs = self.resolve(requested)?;
        abs.strip_prefix(&self.root)
            .map(|p| p.to_path_buf())
            .map_err(|_| Error::PathEscape(abs.display().to_string()))
    }
}

fn walk_symlinks(root: &Path, dir: &Path) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            match fs::canonicalize(&path) {
                Ok(target) if is_under(root, &target) => {}
                _ => return Err(Error::PathEscape(path.display().to_string())),
            }
            continue;
        }
        if meta.is_dir() {
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            walk_symlinks(root, &path)?;
        }
    }
    Ok(())
}

fn existing_prefix(path: &Path) -> Result<PathBuf> {
    let mut p = path.to_path_buf();
    loop {
        if p.exists() {
            return Ok(fs::canonicalize(p)?);
        }
        if !p.pop() {
            return Err(Error::PathEscape(path.display().to_string()));
        }
    }
}

fn is_under(root: &Path, path: &Path) -> bool {
    path.starts_with(root)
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
        let dir = std::env::temp_dir().join(format!("aa-jail-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn allows_relative_inside() {
        let dir = tmp();
        fs::create_dir_all(dir.join("compendium/characters")).unwrap();
        let jail = PathJail::new(&dir).unwrap();
        let p = jail.resolve("compendium/characters/mara.json").unwrap();
        assert!(p.starts_with(&jail.root));
        assert!(p.ends_with("mara.json"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn denies_tilde_and_etc() {
        let dir = tmp();
        let jail = PathJail::new(&dir).unwrap();
        assert!(matches!(
            jail.resolve("~/.ssh/id_rsa"),
            Err(Error::PathEscape(_))
        ));
        assert!(matches!(
            jail.resolve("/etc/passwd"),
            Err(Error::PathEscape(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn denies_dotdot_escape() {
        let dir = tmp();
        let jail = PathJail::new(&dir).unwrap();
        assert!(matches!(
            jail.resolve("../../etc/passwd"),
            Err(Error::PathEscape(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn denies_symlink_escape() {
        let dir = tmp();
        let link = dir.join("escape");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", &link).unwrap();
            let jail = PathJail::new(&dir).unwrap();
            assert!(matches!(
                jail.resolve("escape/passwd"),
                Err(Error::PathEscape(_))
            ));
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
