//! # vesper-config
//!
//! TOML persistence, defaults, validation, and recovery for Vesper Cap v0.1.
//!
//! This crate is the configuration boundary: it owns loading and saving the
//! user's TOML file under the XDG config location, mapping stable control
//! `config_key`s to TOML paths, and recovering from corrupt files.
//!
//! `vesper-core` stays serde-free: this crate defines its own serializable
//! [`ConfigFile`] and converts it to/from the core domain types via
//! [`ConfigFile::into_config`] / [`ConfigFile::from_config`].
//!
//! ## Guarantees
//!
//! - **Atomic saves:** writes go to a temp file in the same directory, are
//!   synced, and renamed into place, so a failed write never corrupts the
//!   last valid config file.
//! - **Corrupt-file recovery:** an unparseable file is renamed aside with a
//!   timestamped backup suffix where possible, validated defaults are
//!   returned, and a nonfatal diagnostic is surfaced.
//! - **Missing file:** validated defaults are produced.
//!
//! See [`ConfigError`] for the actionable error type returned by load/save.

pub mod error;
pub mod io;
pub mod mapping;
pub mod model;
pub mod xdg;

#[cfg(test)]
mod tests;

pub use error::ConfigError;
pub use io::{default_config_path, load, save, LoadedConfig};
pub use mapping::{config_key_to_path, path_to_config_key};
pub use model::{
    parse_replay_flag, AudioConfig, ConfigFile, ReplayConfig, VesperConfig, SUPPORTED_VERSION,
};
