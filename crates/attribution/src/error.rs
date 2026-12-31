use std::io;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("json: {0}")]
    Json(String),
    #[error("invalid universe id")]
    InvalidUniverseId,
    #[error("not a book nwd path: {0}")]
    NotNwd(String),
    #[error("path escape: {0}")]
    PathEscape(PathBuf),
    #[error("attribution map length {map_len} does not match text length {text_len}")]
    MapLength { map_len: u64, text_len: u64 },
}

pub type Result<T> = std::result::Result<T, Error>;
