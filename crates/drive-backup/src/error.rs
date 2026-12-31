use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("set AUTHORASSIST_GOOGLE_CLIENT_ID to connect Google Drive")]
    NeedClientId,
    #[error("sign in to Google Drive in Backup settings")]
    NeedAuth,
    #[error("Google sign-in timed out or was cancelled")]
    AuthTimeout,
    #[error("Google sign-in was denied")]
    Denied,
    #[error("drive: {0}")]
    Drive(String),
    #[error("json: {0}")]
    Json(String),
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Archive(#[from] s3_backup::Error),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NeedClientId => "need-client-id",
            Self::NeedAuth => "need-auth",
            Self::AuthTimeout => "auth-timeout",
            Self::Denied => "denied",
            Self::Drive(_) => "drive",
            Self::Json(_) => "json",
            Self::Io(_) => "io",
            Self::Archive(e) => e.code(),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
