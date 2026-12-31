use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not signed in to GitHub")]
    NotSignedIn,
    #[error("GitHub OAuth client id is not configured (set AUTHORASSIST_GITHUB_CLIENT_ID)")]
    NoClientId,
    #[error("no device-flow session — start sign-in first")]
    NoDeviceSession,
    #[error("GitHub sign-in expired; start again")]
    DeviceExpired,
    #[error("GitHub sign-in denied")]
    DeviceDenied,
    #[error("invalid GitHub token")]
    InvalidToken,
    #[error("GitHub refused to create a public repo from the easy button")]
    PublicForbidden,
    #[error("GitHub: {0}")]
    Api(String),
    #[error("io: {0}")]
    Io(#[from] io::Error),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotSignedIn => "github-not-signed-in",
            Self::NoClientId => "github-no-client-id",
            Self::NoDeviceSession => "github-no-device-session",
            Self::DeviceExpired => "github-device-expired",
            Self::DeviceDenied => "github-device-denied",
            Self::InvalidToken => "github-invalid-token",
            Self::PublicForbidden => "github-public-forbidden",
            Self::Api(_) => "github-api",
            Self::Io(_) => "io",
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<aa_secrets::Error> for Error {
    fn from(err: aa_secrets::Error) -> Self {
        Self::Io(io::Error::other(err.to_string()))
    }
}
