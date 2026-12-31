use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct InvokeError {
    pub code: String,
    pub message: String,
}

impl From<universe::Error> for InvokeError {
    fn from(err: universe::Error) -> Self {
        Self {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}

impl From<git_sync::Error> for InvokeError {
    fn from(err: git_sync::Error) -> Self {
        Self {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}

impl From<github::Error> for InvokeError {
    fn from(err: github::Error) -> Self {
        Self {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}

impl From<aa_secrets::Error> for InvokeError {
    fn from(err: aa_secrets::Error) -> Self {
        let code = match err {
            aa_secrets::Error::Empty | aa_secrets::Error::Placeholder => "settings",
            _ => "io",
        };
        Self {
            code: code.into(),
            message: err.to_string(),
        }
    }
}

impl From<attribution::Error> for InvokeError {
    fn from(err: attribution::Error) -> Self {
        let code = match &err {
            attribution::Error::NotNwd(_) => "not-nwd",
            attribution::Error::InvalidUniverseId => "invalid",
            attribution::Error::PathEscape(_) => "path",
            _ => "attribution",
        };
        Self {
            code: code.into(),
            message: err.to_string(),
        }
    }
}

impl From<drive_backup::Error> for InvokeError {
    fn from(err: drive_backup::Error) -> Self {
        Self {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}

impl From<s3_backup::Error> for InvokeError {
    fn from(err: s3_backup::Error) -> Self {
        Self {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}
