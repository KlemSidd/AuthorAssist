use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("S3 endpoint, bucket, and credentials are required")]
    NeedConfig,
    #[error("S3 precondition failed (lease changed)")]
    Precondition,
    #[error("write lease held by {name} until {until}")]
    LeaseHeld { name: String, until: String },
    #[error("snapshot not found")]
    NotFound,
    #[error("invalid S3 prefix")]
    InvalidPrefix,
    #[error("invalid snapshot archive")]
    InvalidArchive,
    #[error(
        "This universe is too large to back up as one snapshot (over 4 GB or 100,000 files). \
         Remove large pictures, or use Sync."
    )]
    SnapshotTooLarge,
    #[error(
        "The file \"{0}\" cannot be backed up because of a character in its name. \
         Rename it, then back up again."
    )]
    SnapshotFileName(String),
    #[error("s3: {0}")]
    S3(String),
    #[error("json: {0}")]
    Json(String),
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("zip: {0}")]
    Zip(String),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NeedConfig => "need-config",
            Self::Precondition => "precondition",
            Self::LeaseHeld { .. } => "lease-held",
            Self::NotFound => "not-found",
            Self::InvalidPrefix => "invalid-prefix",
            Self::InvalidArchive => "invalid-archive",
            Self::SnapshotTooLarge => "snapshot-too-large",
            Self::SnapshotFileName(_) => "snapshot-file-name",
            Self::S3(_) => "s3",
            Self::Json(_) => "json",
            Self::Io(_) => "io",
            Self::Zip(_) => "zip",
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
