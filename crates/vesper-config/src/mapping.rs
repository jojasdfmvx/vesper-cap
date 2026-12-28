//! Stable `config_key` <-> TOML path mapping for the v0.1 schema.
//!
//! Each persisted control in the panel schema carries a stable
//! `config_key`; this module maps those keys to their dotted TOML paths and
//! back, and exposes get/set on [`VesperConfig`] by key so the UI can read
//! and write persisted values without knowing the TOML layout.
//!
//! v0.1 keys:
//!
//! | config_key           | TOML path                  |
//! |----------------------|----------------------------|
//! | `monitor`            | `capture.monitor_id`       |
//! | `fps`                | `capture.fps`              |
//! | `preview_enabled`    | `capture.preview_enabled`  |
//! | `pc_audio`           | `audio.pc_audio`           |
//! | `microphone_enabled` | `audio.microphone_enabled` |
//! | `microphone`         | `audio.microphone`         |
//! | `replay_enabled`     | `replay.enabled`           |
//! | `replay_seconds`     | `replay.seconds`           |

use crate::error::ConfigError;
use crate::model::{VesperConfig, MAX_FPS, MAX_REPLAY_SECS, MIN_FPS, MIN_REPLAY_SECS};

/// Map a control's stable `config_key` to its dotted TOML path.
///
/// Returns `None` for keys that are not persisted in the v0.1 schema (e.g.
/// display-only `Label` keys or action `Button` keys).
pub fn config_key_to_path(key: &str) -> Option<&'static str> {
    match key {
        "monitor" => Some("capture.monitor_id"),
        "fps" => Some("capture.fps"),
        "preview_enabled" => Some("capture.preview_enabled"),
        "pc_audio" => Some("audio.pc_audio"),
        "microphone_enabled" => Some("audio.microphone_enabled"),
        "microphone" => Some("audio.microphone"),
        "replay_enabled" => Some("replay.enabled"),
        "replay_seconds" => Some("replay.seconds"),
        _ => None,
    }
}

/// Map a dotted TOML path back to its stable `config_key`.
///
/// The inverse of [`config_key_to_path`].
pub fn path_to_config_key(path: &str) -> Option<&'static str> {
    match path {
        "capture.monitor_id" => Some("monitor"),
        "capture.fps" => Some("fps"),
        "capture.preview_enabled" => Some("preview_enabled"),
        "audio.pc_audio" => Some("pc_audio"),
        "audio.microphone_enabled" => Some("microphone_enabled"),
        "audio.microphone" => Some("microphone"),
        "replay.enabled" => Some("replay_enabled"),
        "replay.seconds" => Some("replay_seconds"),
        _ => None,
    }
}

impl VesperConfig {
    /// Read the current value of a persisted control as a string, using the
    /// control's stable `config_key`.
    ///
    /// Returns `None` for unknown keys (including non-persisted Label/Button
    /// keys).
    pub fn get_value(&self, key: &str) -> Option<String> {
        match key {
            "monitor" => Some(self.recording.monitor_id.to_string()),
            "fps" => Some(self.recording.fps.to_string()),
            "preview_enabled" => Some(self.recording.preview_enabled.to_string()),
            "pc_audio" => Some(self.audio.pc_audio.to_string()),
            "microphone_enabled" => Some(self.audio.microphone_enabled.to_string()),
            "microphone" => Some(self.audio.microphone.clone()),
            "replay_enabled" => Some(self.replay.enabled.to_string()),
            "replay_seconds" => Some(self.replay.seconds.to_string()),
            _ => None,
        }
    }

    /// Set a persisted control's value from its string form, applying the
    /// same validation the file load path applies.
    ///
    /// Returns [`ConfigError::Validation`] (actionable) when the parsed value
    /// is out of range, and an error for unknown keys.
    pub fn set_value(&mut self, key: &str, value: &str) -> Result<(), ConfigError> {
        match key {
            "monitor" => {
                let monitor_id = parse_nonnegative(key, value)?;
                self.recording.monitor_id = monitor_id;
            }
            "fps" => {
                let fps = parse_nonnegative(key, value)?;
                if !(MIN_FPS..=MAX_FPS).contains(&fps) {
                    return Err(ConfigError::Validation {
                        key: key.to_string(),
                        message: format!("fps must be in {MIN_FPS}..={MAX_FPS}, found {fps}"),
                    });
                }
                self.recording.fps = fps;
            }
            "preview_enabled" => {
                let flag = parse_bool(key, value)?;
                self.recording.preview_enabled = flag;
            }
            "pc_audio" | "microphone_enabled" => {
                let flag = parse_bool(key, value)?;
                match key {
                    "pc_audio" => self.audio.pc_audio = flag,
                    _ => self.audio.microphone_enabled = flag,
                }
            }
            "microphone" => {
                if value.is_empty() {
                    return Err(ConfigError::Validation {
                        key: key.to_string(),
                        message: "microphone must be a non-empty device identifier".to_string(),
                    });
                }
                self.audio.microphone = value.to_string();
            }
            "replay_enabled" => {
                self.replay.enabled = parse_bool(key, value)?;
            }
            "replay_seconds" => {
                let seconds = parse_nonnegative(key, value)?;
                if !(MIN_REPLAY_SECS..=MAX_REPLAY_SECS).contains(&seconds) {
                    return Err(ConfigError::Validation {
                        key: key.to_string(),
                        message: format!(
                            "replay seconds must be in {MIN_REPLAY_SECS}..={MAX_REPLAY_SECS}, found {seconds}"
                        ),
                    });
                }
                self.replay.seconds = seconds;
            }
            _ => {
                return Err(ConfigError::Validation {
                    key: key.to_string(),
                    message: "not a persisted config key in v0.1".to_string(),
                })
            }
        }
        Ok(())
    }
}

/// Parse a non-negative integer control value (e.g. `monitor`, `fps`).
fn parse_nonnegative(key: &str, value: &str) -> Result<u32, ConfigError> {
    value.parse::<u32>().map_err(|_| ConfigError::Validation {
        key: key.to_string(),
        message: format!("'{value}' is not a non-negative integer"),
    })
}

/// Parse a boolean control value (`true`/`false`).
fn parse_bool(key: &str, value: &str) -> Result<bool, ConfigError> {
    value.parse::<bool>().map_err(|_| ConfigError::Validation {
        key: key.to_string(),
        message: format!("'{value}' is not a boolean ('true' or 'false')"),
    })
}
