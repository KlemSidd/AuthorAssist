//! Cross-instance lock at `.authorassist/universe.lock`.
//! `{hostname};AuthorAssist;{semver};{unix_secs}` — no PID.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use nw_format::atomic_write_str;

use crate::error::{Error, Result};

pub const LOCK_FILE: &str = "universe.lock";
pub const LOCK_DIR: &str = ".authorassist";
pub const APP_FIELD: &str = "AuthorAssist";
pub const ERROR_FIELD: &str = "ERROR";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniverseLock {
    pub host: String,
    pub app: String,
    pub semver: String,
    pub unix_secs: String,
}

impl UniverseLock {
    pub fn current() -> Self {
        // Two sessions that compare equal would share the lock and let a second
        // instance in. Nanoseconds keep processes apart, and never repeating a
        // value keeps sessions in this process apart on a coarse clock.
        static LAST: AtomicU64 = AtomicU64::new(0);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
        let next = |last: u64| now.max(last.saturating_add(1));
        let stamp = match LAST.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |l| Some(next(l)))
        {
            Ok(last) | Err(last) => next(last),
        };
        Self {
            host: hostname(),
            app: APP_FIELD.into(),
            semver: env!("CARGO_PKG_VERSION").into(),
            unix_secs: stamp.to_string(),
        }
    }

    pub fn parse(text: &str) -> Self {
        let parts: Vec<&str> = text.trim().split(';').collect();
        let [host, app, semver, unix_secs] = parts.as_slice() else {
            return Self::unknown();
        };
        Self {
            host: (*host).to_string(),
            app: (*app).to_string(),
            semver: (*semver).to_string(),
            unix_secs: (*unix_secs).to_string(),
        }
    }

    pub fn unknown() -> Self {
        Self {
            host: ERROR_FIELD.into(),
            app: ERROR_FIELD.into(),
            semver: ERROR_FIELD.into(),
            unix_secs: ERROR_FIELD.into(),
        }
    }

    pub fn line(&self) -> String {
        format!(
            "{};{};{};{}\n",
            self.host, self.app, self.semver, self.unix_secs
        )
    }

    pub fn path(root: impl AsRef<Path>) -> std::path::PathBuf {
        root.as_ref().join(LOCK_DIR).join(LOCK_FILE)
    }

    pub fn read(root: impl AsRef<Path>) -> Result<Option<Self>> {
        let path = Self::path(root);
        match fs::read_to_string(&path) {
            Ok(text) => Ok(Some(Self::parse(&text))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Take the lock. If another session holds it, refuse unless `force`.
    pub fn acquire(root: impl AsRef<Path>, session: &Self, force: bool) -> Result<()> {
        let root = root.as_ref();
        fs::create_dir_all(root.join(LOCK_DIR))?;
        match Self::read(root)? {
            None => {}
            Some(existing) if existing == *session => return Ok(()),
            Some(_) if force => {}
            Some(existing) => return Err(Error::locked(&existing)),
        }
        atomic_write_str(Self::path(root), &session.line())?;
        Ok(())
    }

    pub fn release(root: impl AsRef<Path>, session: &Self) -> Result<()> {
        let root = root.as_ref();
        let path = Self::path(root);
        match Self::read(root)? {
            Some(existing) if existing == *session => {
                fs::remove_file(path)?;
                Ok(())
            }
            Some(_) => Ok(()),
            None => Ok(()),
        }
    }

    pub fn clear(root: impl AsRef<Path>) -> Result<()> {
        let path = Self::path(root);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

pub(crate) fn hostname() -> String {
    if let Ok(h) = std::env::var("HOSTNAME") {
        if !h.is_empty() {
            return h;
        }
    }
    if let Ok(h) = std::env::var("COMPUTERNAME") {
        if !h.is_empty() {
            return h;
        }
    }
    fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> std::path::PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-ulock-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sessions_started_together_never_compare_equal() {
        let threads: Vec<_> = (0..4)
            .map(|_| {
                std::thread::spawn(|| {
                    (0..1000)
                        .map(|_| UniverseLock::current().unix_secs)
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let all: Vec<_> = threads
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .collect();
        let unique: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(unique.len(), all.len());
    }

    #[test]
    fn second_session_is_refused() {
        let dir = tmp();
        let a = UniverseLock {
            host: "host".into(),
            app: APP_FIELD.into(),
            semver: "0.1.0".into(),
            unix_secs: "1".into(),
        };
        let b = UniverseLock {
            host: "host".into(),
            app: APP_FIELD.into(),
            semver: "0.1.0".into(),
            unix_secs: "2".into(),
        };
        UniverseLock::acquire(&dir, &a, false).unwrap();
        let err = UniverseLock::acquire(&dir, &b, false).unwrap_err();
        assert!(matches!(err, Error::Locked { .. }));
        UniverseLock::acquire(&dir, &a, false).unwrap();
        UniverseLock::release(&dir, &a).unwrap();
        UniverseLock::acquire(&dir, &b, false).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn force_clears_foreign_lock() {
        let dir = tmp();
        let a = UniverseLock {
            host: "a".into(),
            app: APP_FIELD.into(),
            semver: "0.1.0".into(),
            unix_secs: "1".into(),
        };
        let b = UniverseLock {
            host: "b".into(),
            app: APP_FIELD.into(),
            semver: "0.1.0".into(),
            unix_secs: "2".into(),
        };
        UniverseLock::acquire(&dir, &a, false).unwrap();
        UniverseLock::acquire(&dir, &b, true).unwrap();
        assert_eq!(UniverseLock::read(&dir).unwrap().unwrap(), b);
        let _ = fs::remove_dir_all(&dir);
    }
}
