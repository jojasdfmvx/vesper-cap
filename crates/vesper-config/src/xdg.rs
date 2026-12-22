//! Manual XDG config path resolution for v0.1.
//!
//! The resolution order (no `directories` crate in v0.1):
//!
//! 1. `$XDG_CONFIG_HOME` (if set and non-empty)
//! 2. `$HOME/.config`
//! 3. `./.config` (relative to the working directory)
//!
//! `vesper-cap/config.toml` is appended to the resolved base.

use std::env;
use std::path::PathBuf;

/// The subdirectory (relative to the XDG config base) and file name used by
/// Vesper Cap.
pub const CONFIG_SUBDIR: &str = "vesper-cap";
pub const CONFIG_FILE_NAME: &str = "config.toml";

/// Resolve the default config file path.
///
/// Never fails: the `./.config` fallback is always available.
pub fn default_config_path() -> PathBuf {
    config_base_dir().join(CONFIG_SUBDIR).join(CONFIG_FILE_NAME)
}

/// Resolve the XDG config *base* directory (without the `vesper-cap`
/// suffix), following the fallback chain.
pub fn config_base_dir() -> PathBuf {
    if let Some(xdg) = non_empty_env("XDG_CONFIG_HOME") {
        return xdg;
    }
    if let Some(home) = non_empty_env("HOME") {
        return home.join(".config");
    }
    PathBuf::from(".config")
}

/// Read an environment variable, returning `None` if unset or empty.
fn non_empty_env(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}
