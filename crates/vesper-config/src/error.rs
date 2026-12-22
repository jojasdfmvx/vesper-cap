//! The actionable configuration error type.
//!
//! `ConfigError` covers read, parse, version, validation, write, and backup
//! failures. It is defined here (not re-exported from `vesper-core`), and
//! `vesper-core`'s `VesperError` is deliberately **not** re-exported by this
//! crate.

use std::path::PathBuf;
use thiserror::Error;

/// An actionable error from loading or saving the configuration file.
#[derive(Error, Debug)]
pub enum ConfigError {
    /// An I/O operation (read, write, create, rename) failed.
    #[error("I/O failure ({operation}) for {path}: {source}")]
    Io {
        /// A short description of the failed operation.
        operation: &'static str,
        /// The path the operation targeted.
        path: PathBuf,
        /// The underlying I/O error.
        #[source]
        source: std::io::Error,
    },

    /// The file exists but is not parseable TOML (corrupt).
    #[error("corrupt TOML at {path}: {message}")]
    Parse {
        /// The offending path.
        path: PathBuf,
        /// The parser's diagnostic (line/column info).
        message: String,
    },

    /// The file's `version` field is present but not supported by this build.
    #[error("unsupported config version {found} at {path} (this build supports version 1)")]
    UnsupportedVersion {
        /// The version value found in the file.
        found: i32,
        /// The offending path.
        path: PathBuf,
    },

    /// A value failed schema validation (e.g. `fps` out of range).
    #[error("invalid value for config key '{key}': {message}")]
    Validation {
        /// The `config_key` (or dotted TOML path) that failed.
        key: String,
        /// An actionable reason.
        message: String,
    },

    /// A corrupt file could not be renamed aside for backup.
    ///
    /// This is nonfatal at the call site: load still returns validated
    /// defaults and a diagnostic; this variant is used in the diagnostic
    /// string.
    #[error("could not back up corrupt file {path}: {source}")]
    Backup {
        /// The corrupt file that could not be renamed aside.
        path: PathBuf,
        /// The rename failure.
        #[source]
        source: std::io::Error,
    },
}
