//! Error types for Vesper Core domain.

use thiserror::Error;

/// Root error type for Vesper domain operations.
#[derive(Error, Debug)]
pub enum VesperError {
    /// A command was rejected by the backend.
    #[error("Command rejected: {0}")]
    CommandRejected(String),

    /// Validation failed for a control value.
    #[error("Validation failed: {0}")]
    ValidationError(String),

    /// An engine operation failed.
    #[error("Engine error: {0}")]
    EngineError(String),

    /// Configuration error.
    #[error("Configuration error: {0}")]
    ConfigError(String),
}
