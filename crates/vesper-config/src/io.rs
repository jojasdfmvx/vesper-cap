//! File I/O: load (with corrupt-file recovery), atomic save, and the default
//! config path.
//!
//! Load semantics:
//!
//! - **Missing file** (or missing parent directory): validated defaults, no
//!   diagnostic.
//! - **Unparseable / corrupt file:** the file is renamed aside with a
//!   timestamped `.corrupt-*` backup suffix where possible; validated
//!   defaults are returned together with a nonfatal diagnostic naming the
//!   backup (or explaining why the rename failed).
//! - **Unsupported `version`:** a hard, actionable
//!   [`ConfigError::UnsupportedVersion`] error (no backup: the file is
//!   intact, just from another build).
//! - **Invalid value** (e.g. `fps = 0`): a hard, actionable
//!   [`ConfigError::Validation`] error (no backup: the file parses fine and
//!   the user is expected to fix the value).
//!
//! Save semantics (atomic):
//!
//! 1. Validate the config first (an invalid config is never written).
//! 2. Serialize to TOML.
//! 3. Create a temp file in the *same directory* as the target, write the
//!    bytes, `sync_all()`, then `rename` into place.
//! 4. On any failure after the temp file is created, remove it and leave the
//!    previous file (if any) untouched.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::ConfigError;
use crate::model::{ConfigFile, VesperConfig, SUPPORTED_VERSION};

/// The result of a load: the config plus an optional nonfatal diagnostic
/// (set when a corrupt file was recovered).
#[derive(Debug, Clone)]
pub struct LoadedConfig {
    /// The validated configuration (defaults if the file was missing/corrupt).
    pub config: VesperConfig,
    /// A nonfatal diagnostic, e.g. "corrupt config.toml backed up to
    /// config.toml.corrupt-1234; using defaults".
    pub diagnostic: Option<String>,
}

/// Re-export the default path resolver so callers only import `vesper_config`.
pub use crate::xdg::default_config_path;

/// Per-process counter for unique temp file names within one save call.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Load the config file at `path`, recovering from corruption as described
/// in the module docs.
pub fn load(path: &Path) -> Result<LoadedConfig, ConfigError> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // No file yet: validated defaults, nothing to report.
            return Ok(LoadedConfig {
                config: VesperConfig::default(),
                diagnostic: None,
            });
        }
        Err(error) => {
            return Err(ConfigError::Io {
                operation: "read",
                path: path.to_path_buf(),
                source: error,
            })
        }
    };

    let value: toml::Value = match toml::from_str(&contents) {
        Ok(value) => value,
        Err(error) => {
            let diagnostic = recover_corrupt_file(path, &error.to_string());
            return Ok(LoadedConfig {
                config: VesperConfig::default(),
                diagnostic: Some(diagnostic),
            });
        }
    };

    let file: ConfigFile = match value.try_into() {
        Ok(file) => file,
        Err(error) => {
            // Unknown keys or wrong field types: schema-level corruption.
            // Recover like any other unparseable file.
            let diagnostic = recover_corrupt_file(path, &error.to_string());
            return Ok(LoadedConfig {
                config: VesperConfig::default(),
                diagnostic: Some(diagnostic),
            });
        }
    };

    // Version check: an unknown version is a hard, actionable error.
    check_version(&file, path)?;

    // Fill any missing fields with defaults, clamp legacy replay limits, then validate.
    let mut config = file.into_config();
    if config.replay.seconds > crate::model::MAX_REPLAY_SECS {
        config.replay.seconds = crate::model::MAX_REPLAY_SECS;
    }
    config.validate()?;

    Ok(LoadedConfig {
        config,
        diagnostic: None,
    })
}

/// Save `config` to `path` atomically (see module docs).
pub fn save(path: &Path, config: &VesperConfig) -> Result<(), ConfigError> {
    config.validate()?;

    let file = ConfigFile::from_config(config);
    let contents = toml::to_string(&file).map_err(|error| ConfigError::Io {
        operation: "serialize TOML",
        path: path.to_path_buf(),
        source: std::io::Error::other(error),
    })?;

    atomic_write(path, &contents)
}

/// Convert a [`ConfigFile`] version check failure into a hard error carrying
/// the path.
fn check_version(file: &ConfigFile, path: &Path) -> Result<(), ConfigError> {
    if file.version != SUPPORTED_VERSION {
        return Err(ConfigError::UnsupportedVersion {
            found: file.version,
            path: path.to_path_buf(),
        });
    }
    Ok(())
}

/// Rename a corrupt file aside with a timestamped backup suffix.
///
/// Returns a nonfatal diagnostic string either way: the backup location on
/// success, or an explanation of why the rename failed.
fn recover_corrupt_file(path: &Path, reason: &str) -> String {
    let base = format!("{}.corrupt-{}", path.display(), unix_timestamp_secs());
    let backup_path = unique_path(&base);

    match fs::rename(path, &backup_path) {
        Ok(()) => format!(
            "corrupt config at {} ({}); backed up to {} and using validated defaults",
            path.display(),
            reason,
            backup_path.display()
        ),
        Err(error) => format!(
            "corrupt config at {} ({}); could not back it up to {} ({}); using validated defaults",
            path.display(),
            reason,
            backup_path.display(),
            error
        ),
    }
}

/// Make `base` unique by appending `-1`, `-2`, ... if it already exists.
fn unique_path(base: &str) -> PathBuf {
    let candidate = PathBuf::from(base);
    if !candidate.exists() {
        return candidate;
    }
    for n in 1.. {
        let numbered = PathBuf::from(format!("{base}-{n}"));
        if !numbered.exists() {
            return numbered;
        }
    }
    unreachable!()
}

/// Seconds since the Unix epoch (0 if the clock predates 1970).
fn unix_timestamp_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Write `contents` to `path` atomically: temp file in the same directory,
/// `sync_all()`, then rename. On failure the temp file is removed and any
/// previous file at `path` is untouched.
fn atomic_write(path: &Path, contents: &str) -> Result<(), ConfigError> {
    // Ensure the parent directory exists (first launch).
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| ConfigError::Io {
                operation: "create parent directory",
                path: path.to_path_buf(),
                source: error,
            })?;
        }
    }

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| io_failure("resolve file name", path, "path has no file name"))?;

    let dir = path
        .parent()
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));

    let temp_path = dir.join(format!(
        ".{file_name}.tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));

    // Create + write + sync the temp file.
    let mut temp = File::create(&temp_path).map_err(|error| ConfigError::Io {
        operation: "create temp file",
        path: temp_path.clone(),
        source: error,
    })?;
    if let Err(error) = temp.write_all(contents.as_bytes()) {
        let _ = fs::remove_file(&temp_path);
        return Err(ConfigError::Io {
            operation: "write temp file",
            path: temp_path,
            source: error,
        });
    }
    if let Err(error) = temp.sync_all() {
        let _ = fs::remove_file(&temp_path);
        return Err(ConfigError::Io {
            operation: "sync temp file",
            path: temp_path,
            source: error,
        });
    }
    drop(temp);

    // Rename into place.
    if let Err(error) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(ConfigError::Io {
            operation: "rename temp file into place",
            path: path.to_path_buf(),
            source: error,
        });
    }

    Ok(())
}

/// Build an I/O error with a plain-message source (for non-IO causes like a
/// path without a file name).
fn io_failure(operation: &'static str, path: &Path, message: &str) -> ConfigError {
    ConfigError::Io {
        operation,
        path: path.to_path_buf(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidInput, message),
    }
}
