//! Error type and the documented process exit codes.

use std::process::ExitCode;

use thiserror::Error;

/// Exit codes returned by `wayreaper`. Usage errors use 2 (clap's default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    Success = 0,
    /// Communication, I/O or unexpected target errors.
    Failure = 1,
    Usage = 2,
    BackendUnavailable = 3,
    Unsupported = 4,
    SecurityBlocked = 5,
    Cancelled = 6,
    /// The action was sent but the process was still running when the wait ended.
    StillRunning = 7,
}

impl From<Exit> for ExitCode {
    fn from(code: Exit) -> Self {
        ExitCode::from(code as u8)
    }
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("no usable compositor backend: {0}")]
    BackendUnavailable(String),
    #[error("backend `{0}` is not implemented yet")]
    BackendNotImplemented(String),
    #[error("{0}")]
    Unsupported(String),
    #[error("blocked by safety check: {0}")]
    Blocked(String),
    #[error("selection cancelled")]
    Cancelled,
    #[error("communication with {backend} failed: {message}")]
    Communication {
        backend: &'static str,
        message: String,
    },
    #[error("{0}")]
    Target(String),
}

impl Error {
    pub fn exit(&self) -> Exit {
        match self {
            Error::BackendUnavailable(_) | Error::BackendNotImplemented(_) => {
                Exit::BackendUnavailable
            }
            Error::Unsupported(_) => Exit::Unsupported,
            Error::Blocked(_) => Exit::SecurityBlocked,
            Error::Cancelled => Exit::Cancelled,
            Error::Communication { .. } | Error::Target(_) => Exit::Failure,
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
