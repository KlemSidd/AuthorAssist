use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("missing nwProject.nwx at {0}")]
    MissingNwx(PathBuf),
    #[error("not a novelWriterXML document")]
    NotNwx,
    #[error("unsupported fileVersion {0:?}; AuthorAssist v1 reads 1.5 only")]
    UnsupportedFileVersion(String),
    #[error(".md documents are not supported in v1")]
    MdNotSupported,
    #[error("invalid handle {0:?}")]
    InvalidHandle(String),
    #[error("invalid XML: {0}")]
    Xml(String),
    #[error("item not found: {0}")]
    ItemNotFound(String),
    #[error("not a FILE item: {0}")]
    NotAFile(String),
    #[error("project already exists at {0}")]
    AlreadyExists(PathBuf),
    #[error("path escapes the project: {0}")]
    PathEscape(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
