use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("name this computer’s git identity (local user.name and user.email)")]
    IdentityRequired,
    #[error("paste a remote URL to Save to remote (HTTPS is the easy path)")]
    NeedRemote,
    #[error("sign in to GitHub or save HTTPS credentials in Sync settings")]
    NeedAuth,
    #[error("the SSH server refused every key: load your key into ssh-agent or import a key file in Sync settings")]
    NeedSshKey,
    #[error("{host} is not a known SSH host (key {key_type} {fingerprint}). Check the fingerprint with whoever runs the server, then trust it in Sync settings")]
    HostKeyUnknown {
        host: String,
        key_type: String,
        fingerprint: String,
    },
    #[error("the SSH host key for {host} has changed (now {key_type} {fingerprint}). Sync stopped. If the server really changed its key, remove the old entry from known_hosts or forget it in Sync settings")]
    HostKeyChanged {
        host: String,
        key_type: String,
        fingerprint: String,
    },
    #[error("save a snapshot first")]
    DirtyWorktree,
    #[error("secret file staged: {0} — refused")]
    SecretStaged(String),
    #[error("conflicts remain — resolve each path, then finish")]
    ConflictsRemain,
    #[error("sync is running")]
    SyncRunning,
    #[error("This remote holds a different universe. Nothing was changed. Check the remote address in Sync.")]
    WrongUniverse,
    #[error("git: {0}")]
    Git(String),
    #[error("io: {0}")]
    Io(#[from] io::Error),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::IdentityRequired => "identity-required",
            Self::NeedRemote => "need-remote",
            Self::NeedAuth => "need-auth",
            Self::NeedSshKey => "need-ssh-key",
            Self::HostKeyUnknown { .. } => "ssh-host-unknown",
            Self::HostKeyChanged { .. } => "ssh-host-changed",
            Self::DirtyWorktree => "dirty-worktree",
            Self::SecretStaged(_) => "secret-staged",
            Self::ConflictsRemain => "conflicts-remain",
            Self::SyncRunning => "sync-running",
            Self::WrongUniverse => "wrong-universe",
            Self::Git(_) => "git",
            Self::Io(_) => "io",
        }
    }
}

impl From<git2::Error> for Error {
    fn from(err: git2::Error) -> Self {
        Self::Git(err.message().to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
