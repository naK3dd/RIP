use thiserror::Error;

/// Structured error type for all `rip-core` operations.
#[derive(Debug, Error)]
pub enum RipError {
    #[error("Windows API call `{api}` failed: {message}")]
    Win32 { api: &'static str, message: String },

    #[error("Device `{0}` was not found")]
    DeviceNotFound(String),

    #[error("Invalid affinity specification `{0}`")]
    InvalidAffinity(String),

    #[error("Validation failed: {0}")]
    Validation(String),

    #[error("Administrator privileges are required to modify device registry keys")]
    ElevationRequired,

    #[error("Registry path could not be resolved for device `{0}`")]
    RegistryPathUnavailable(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Unsupported platform: live hardware access requires Windows")]
    UnsupportedPlatform,
}

pub type Result<T> = std::result::Result<T, RipError>;
