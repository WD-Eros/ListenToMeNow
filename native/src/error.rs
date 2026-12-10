//! Engine errors (ADR-0001, D8). `message` is English diagnostics only:
//! the UI shows localized text keyed by `kind`.

use std::io;

use symphonia::core::errors::Error as SymphoniaError;

#[flutter_rust_bridge::frb(ignore)]
/// Category of an engine failure, stable across the FFI boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EngineErrorKind {
    InvalidArgument,
    FileNotFound,
    /// The file exists but cannot be read (permissions, revoked media access).
    AccessDenied,
    UnsupportedFormat,
    DecodeFailed,
    UnsupportedChannelLayout,
    DeviceUnavailable,
    DeviceBusy,
    EngineUnavailable,
    Internal,
}

#[flutter_rust_bridge::frb(ignore)]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{kind:?}: {message}")]
pub struct EngineError {
    pub kind: EngineErrorKind,
    pub message: String,
}

impl EngineError {
    pub fn new(kind: EngineErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl From<io::Error> for EngineError {
    fn from(err: io::Error) -> Self {
        let kind = match err.kind() {
            io::ErrorKind::NotFound => EngineErrorKind::FileNotFound,
            io::ErrorKind::PermissionDenied => EngineErrorKind::AccessDenied,
            _ => EngineErrorKind::DecodeFailed,
        };
        Self::new(kind, err.to_string())
    }
}

impl From<SymphoniaError> for EngineError {
    fn from(err: SymphoniaError) -> Self {
        let kind = match &err {
            SymphoniaError::IoError(io) if io.kind() == io::ErrorKind::NotFound => {
                EngineErrorKind::FileNotFound
            }
            SymphoniaError::Unsupported(_) => EngineErrorKind::UnsupportedFormat,
            _ => EngineErrorKind::DecodeFailed,
        };
        Self::new(kind, err.to_string())
    }
}

pub type EngineResult<T> = Result<T, EngineError>;
