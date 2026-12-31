//! `nwProject.lock` — not in FileFormatSpec 1.5.
//! Four fields: `{hostName};{osType};{kernelVer};{unixTimestamp}`

use std::fs;
use std::path::{Path, PathBuf};

use crate::atomic::atomic_write_str;
use crate::error::Result;

pub const ERROR_FIELD: &str = "ERROR";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectLock {
    pub host: String,
    pub os_or_app: String,
    pub kernel_or_semver: String,
    pub unix_secs: String,
}

impl ProjectLock {
    pub fn parse(text: &str) -> Self {
        let parts: Vec<&str> = text.trim().split(';').collect();
        let [host, os_or_app, kernel_or_semver, unix_secs] = parts.as_slice() else {
            return Self::unknown();
        };
        Self {
            host: (*host).to_string(),
            os_or_app: (*os_or_app).to_string(),
            kernel_or_semver: (*kernel_or_semver).to_string(),
            unix_secs: (*unix_secs).to_string(),
        }
    }

    pub fn unknown() -> Self {
        Self {
            host: ERROR_FIELD.into(),
            os_or_app: ERROR_FIELD.into(),
            kernel_or_semver: ERROR_FIELD.into(),
            unix_secs: ERROR_FIELD.into(),
        }
    }

    pub fn read_file(path: impl AsRef<Path>) -> Result<Self> {
        let raw = fs::read_to_string(path)?;
        Ok(Self::parse(&raw))
    }

    pub fn is_unknown(&self) -> bool {
        self.host == ERROR_FIELD
            && self.os_or_app == ERROR_FIELD
            && self.kernel_or_semver == ERROR_FIELD
            && self.unix_secs == ERROR_FIELD
    }

    /// Leftover lock from AuthorAssist on this machine. Safe to adopt while we
    /// hold `.authorassist/universe.lock` (a second instance cannot be open).
    pub fn is_authorassist_on_host(&self, host: &str) -> bool {
        !self.is_unknown() && self.os_or_app == "AuthorAssist" && self.host == host
    }

    pub fn current() -> Self {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Self {
            host: hostname(),
            os_or_app: "AuthorAssist".into(),
            kernel_or_semver: env!("CARGO_PKG_VERSION").into(),
            unix_secs: secs.to_string(),
        }
    }

    pub fn line(&self) -> String {
        format!(
            "{};{};{};{}\n",
            self.host, self.os_or_app, self.kernel_or_semver, self.unix_secs
        )
    }

    pub fn path(book_root: impl AsRef<Path>) -> PathBuf {
        book_root.as_ref().join("nwProject.lock")
    }

    pub fn write_file(&self, path: impl AsRef<Path>) -> Result<()> {
        atomic_write_str(path, &self.line())?;
        Ok(())
    }
}

fn hostname() -> String {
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

    #[test]
    fn four_fields() {
        let lock = ProjectLock::parse("ember-laptop;Linux;6.8.0-40-generic;1756800000\n");
        assert_eq!(lock.host, "ember-laptop");
        assert_eq!(lock.os_or_app, "Linux");
        assert_eq!(lock.kernel_or_semver, "6.8.0-40-generic");
        assert_eq!(lock.unix_secs, "1756800000");
        assert!(!lock.is_unknown());
    }

    #[test]
    fn corrupt_is_four_errors() {
        let lock = ProjectLock::parse("only-two;fields");
        assert!(lock.is_unknown());
        let lock = ProjectLock::parse("");
        assert!(lock.is_unknown());
    }

    #[test]
    fn authorassist_tuple() {
        let lock = ProjectLock::parse("ember-laptop;AuthorAssist;0.1.0;1756800000");
        assert_eq!(lock.os_or_app, "AuthorAssist");
        assert_eq!(lock.kernel_or_semver, "0.1.0");
    }

    #[test]
    fn current_writes_authorassist_field() {
        let lock = ProjectLock::current();
        assert_eq!(lock.os_or_app, "AuthorAssist");
        let line = lock.line();
        assert_eq!(line.trim().split(';').count(), 4);
        assert!(line.ends_with('\n'));
        assert!(lock.is_authorassist_on_host(&lock.host));
        assert!(!lock.is_authorassist_on_host("other-host"));
        let nw = ProjectLock::parse("ember-laptop;Linux;6.8.0;1\n");
        assert!(!nw.is_authorassist_on_host("ember-laptop"));
    }
}
