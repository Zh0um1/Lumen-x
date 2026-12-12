use std::fmt;
use std::io;

#[derive(Debug)]
pub enum PlatformError {
    Unsupported(&'static str),
    Unavailable(String),
    Denied(String),
    Conflict(String),
    Io(io::Error),
}

impl PlatformError {
    pub fn message(message: impl Into<String>) -> Self {
        Self::Unavailable(message.into())
    }
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(feature) => write!(f, "{feature} is not supported on this platform"),
            Self::Unavailable(message) => f.write_str(message),
            Self::Denied(message) => write!(f, "permission denied: {message}"),
            Self::Conflict(message) => write!(f, "conflict: {message}"),
            Self::Io(error) => write!(f, "platform I/O error: {error}"),
        }
    }
}

impl std::error::Error for PlatformError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for PlatformError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub type PlatformResult<T> = Result<T, PlatformError>;
