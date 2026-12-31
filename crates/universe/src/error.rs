use std::io;
use std::path::PathBuf;

use crate::lock::UniverseLock;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not an AuthorAssist universe (missing universe.json) at {0}")]
    NotAUniverse(PathBuf),
    #[error("already exists at {0}")]
    AlreadyExists(PathBuf),
    #[error("{0} already exists and was left unchanged.")]
    ExportDestExists(PathBuf),
    /// An earlier export of the same universe. The writer may replace it.
    #[error("{0} already holds an earlier export of this universe.")]
    ExportExists(PathBuf),
    #[error("no universe is open")]
    NoUniverseOpen,
    #[error("project has no .nwd documents")]
    NoNwdDocuments,
    #[error("{0}")]
    Format(#[from] nw_format::Error),
    #[error("unsupported universe schemaVersion {0}")]
    UnsupportedSchema(u32),
    #[error("invalid universe name or slug")]
    InvalidName,
    #[error("not a dictionary word")]
    InvalidSpellWord,
    #[error("nothing selected to export")]
    EmptySelection,
    #[error("language must be a tag such as en or en-US")]
    InvalidLanguage,
    #[error("page width and height must each be between 2 and 24 inches")]
    InvalidPageSize,
    #[error("pick one work: Pandoc Markdown writes one file per work")]
    OneWork,
    #[error("invalid replica id")]
    InvalidReplicaId,
    #[error("write lease held by {name} until {until}")]
    LeaseHeld { name: String, until: String },
    #[error("path escapes the universe: {0}")]
    PathEscape(String),
    #[error(
        "universe locked by {host};{app};{semver};{unix_secs} — another AuthorAssist instance, or clear .authorassist/universe.lock"
    )]
    Locked {
        host: String,
        app: String,
        semver: String,
        unix_secs: String,
    },
    #[error("file changed on disk (stale hash): {0}")]
    Stale(String),
    #[error("not a manuscript .nwd path: {0}")]
    NotNwd(String),
    #[error("book not in universe: {0}")]
    UnknownBook(String),
    #[error("compendium entry not found: {0}")]
    UnknownCompendium(String),
    #[error("not a Compendium path: {0}")]
    NotCompendium(String),
    #[error("not an image file: {0}")]
    NotImage(String),
    #[error("{0} contains macros or embedded objects and was not imported")]
    OfficeMacros(String),
    #[error("agents cannot patch nwProject.nwx")]
    NwxForbidden,
    #[error("patch not found: {0}")]
    UnknownPatch(String),
    #[error("invalid patch: {0}")]
    InvalidPatch(String),
    #[error("invalid work.json: {0}")]
    InvalidWork(String),
    /// Something Undo would overwrite changed since.
    #[error("{0}")]
    UndoConflict(String),
    #[error("type the universe's name exactly to delete it")]
    ConfirmName,
    #[error("series not in universe: {0}")]
    UnknownSeries(String),
    #[error(
        "book locked by {host};{app};{semver};{unix_secs} — clear nwProject.lock if this is stale"
    )]
    BookLocked {
        host: String,
        app: String,
        semver: String,
        unix_secs: String,
    },
    #[error("{cause}; rollback also failed: {rollback}")]
    RollbackFailed { cause: String, rollback: String },
    /// `apply_remaining` accepted one or more patches, then a later one failed
    /// for a reason other than staleness. The accepted patches stay applied;
    /// callers must still refresh editors and attribute them, then surface
    /// `cause`.
    #[error("{}", .0.cause)]
    PartialApply(Box<PartialApply>),
    #[error("json: {0}")]
    Json(String),
    #[error("rng: {0}")]
    Rng(String),
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Git(#[from] git_sync::Error),
}

impl Error {
    pub fn locked(lock: &UniverseLock) -> Self {
        Self::Locked {
            host: lock.host.clone(),
            app: lock.app.clone(),
            semver: lock.semver.clone(),
            unix_secs: lock.unix_secs.clone(),
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::NotAUniverse(_) => "not-a-universe",
            Self::AlreadyExists(_) => "already-exists",
            Self::ExportDestExists(_) => "export-dest-exists",
            Self::ExportExists(_) => "export-exists",
            Self::NoUniverseOpen => "no-universe-open",
            Self::UnsupportedSchema(_) => "unsupported-schema",
            Self::InvalidName => "invalid-name",
            Self::InvalidSpellWord => "invalid-spell-word",
            Self::EmptySelection => "empty-selection",
            Self::InvalidLanguage => "invalid-language",
            Self::InvalidPageSize => "invalid-page-size",
            Self::OneWork => "one-work",
            Self::InvalidReplicaId => "invalid-replica-id",
            Self::LeaseHeld { .. } => "lease-held",
            Self::PathEscape(_) => "path-escape",
            Self::Locked { .. } => "locked",
            Self::Format(nw_format::Error::MdNotSupported) => "md-not-supported",
            Self::Format(nw_format::Error::UnsupportedFileVersion(_)) => "unsupported-file-version",
            Self::NoNwdDocuments => "no-nwd-documents",
            Self::Format(nw_format::Error::MissingNwx(_)) => "not-a-book",
            Self::Format(nw_format::Error::PathEscape(_)) => "path-escape",
            Self::Format(_) => "invalid-book",
            Self::Stale(_) => "stale",
            Self::NotNwd(_) => "not-nwd",
            Self::UnknownBook(_) => "unknown-book",
            Self::UnknownCompendium(_) => "unknown-compendium",
            Self::NotCompendium(_) => "not-compendium",
            Self::NotImage(_) => "not-image",
            Self::OfficeMacros(_) => "office-macros",
            Self::NwxForbidden => "nwx-forbidden",
            Self::UnknownPatch(_) => "unknown-patch",
            Self::InvalidPatch(_) => "invalid-patch",
            Self::InvalidWork(_) => "invalid-work",
            Self::UndoConflict(_) => "undo-conflict",
            Self::ConfirmName => "confirm-name",
            Self::UnknownSeries(_) => "unknown-series",
            Self::BookLocked { .. } => "book-locked",
            Self::RollbackFailed { .. } => "rollback-failed",
            Self::PartialApply(p) => p.cause.code(),
            Self::Json(_) => "json",
            Self::Rng(_) => "rng",
            Self::Io(_) => "io",
            Self::Git(e) => e.code(),
        }
    }
}

/// What `apply_remaining` had already applied when a later patch failed.
#[derive(Debug)]
pub struct PartialApply {
    pub report: aa_ipc::ApplyRemainingReport,
    pub outcomes: Vec<crate::patch::ApplyOutcome>,
    pub cause: Error,
}

pub type Result<T> = std::result::Result<T, Error>;
