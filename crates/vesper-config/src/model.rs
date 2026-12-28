//! Domain-side (non-serializable) configuration model and the serializable
//! `ConfigFile` TOML shape, with conversions between the two.
//!
//! `vesper-core` owns `RecordingConfig` (serde-free); this crate owns
//! `AudioConfig` and the composed `VesperConfig`, plus the serde-deriving
//! `ConfigFile` used for TOML load/save.

use std::fmt;

use serde::{Deserialize, Serialize};
pub use vesper_core::config::{DEFAULT_REPLAY_SECS, MAX_REPLAY_SECS, MIN_REPLAY_SECS};
use vesper_core::RecordingConfig;

use crate::error::ConfigError;

/// The supported config file `version`.
///
/// v0.1 has exactly one version; no migration framework is introduced.
pub const SUPPORTED_VERSION: i32 = 1;

/// Minimum supported frames-per-second value.
pub const MIN_FPS: u32 = 1;
/// Maximum supported frames-per-second value.
pub const MAX_FPS: u32 = 240;

/// Replay buffer settings (`[replay]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayConfig {
    /// Whether recording runs in replay buffer mode.
    pub enabled: bool,
    /// Buffer length in seconds.
    pub seconds: u32,
}

impl Default for ReplayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            seconds: DEFAULT_REPLAY_SECS,
        }
    }
}

impl ReplayConfig {
    /// Buffer length to launch with (`0` = regular recording).
    ///
    /// `cli_override` comes from `--replay-buffer` and wins over the file.
    /// It is never stored in this struct, so it is not saved.
    pub fn effective_secs(&self, cli_override: Option<u32>) -> u32 {
        cli_override.unwrap_or(if self.enabled { self.seconds } else { 0 })
    }

    /// The settings in effect for this session, with `--replay-buffer` applied.
    ///
    /// `0` turns replay off and keeps the stored length.
    pub fn with_override(&self, cli_override: Option<u32>) -> Self {
        match cli_override {
            None => self.clone(),
            Some(0) => Self {
                enabled: false,
                seconds: self.seconds,
            },
            Some(seconds) => Self {
                enabled: true,
                seconds,
            },
        }
    }
}

/// Parse a `--replay-buffer` value: `0` (off), `2..=MAX_REPLAY_SECS`, or clamp values above `MAX_REPLAY_SECS`.
///
/// Returns `None` for invalid inputs (e.g. `1`, negative numbers, non-numeric strings).
pub fn parse_replay_flag(value: &str) -> Option<u32> {
    let trimmed = value.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let secs = trimmed.parse::<u32>().unwrap_or(MAX_REPLAY_SECS);
    if secs == 0 {
        return Some(0);
    }
    if secs < MIN_REPLAY_SECS {
        return None;
    }
    Some(secs.min(MAX_REPLAY_SECS))
}

/// Audio capture settings.
///
/// v0.1: PC audio loopback, microphone enablement, and microphone device
/// selection. Values are visible UI settings under MockBackend; no audio is
/// actually recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioConfig {
    /// Whether the PC audio loopback source is captured.
    pub pc_audio: bool,
    /// Whether the microphone is enabled.
    pub microphone_enabled: bool,
    /// The selected microphone device identifier.
    pub microphone: String,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            pc_audio: true,
            microphone_enabled: false,
            microphone: "default".to_string(),
        }
    }
}

/// Output recording settings.
///
/// v0.1: output directory and container format.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputConfig {
    /// Output directory (empty = default Videos dir).
    pub dir: String,
    /// Container format, "mkv" or "mp4".
    pub container: String,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            dir: String::new(),
            container: "mkv".to_string(),
        }
    }
}

/// The full user-facing configuration for v0.1.
///
/// This is the domain side of the config boundary: validated, non-serializable
/// (no `serde` derives here so `vesper-core`-style types stay plain).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VesperConfig {
    /// Recording session settings (core domain type).
    pub recording: RecordingConfig,
    /// Audio capture settings.
    pub audio: AudioConfig,
    pub output: OutputConfig,
    /// Replay buffer settings.
    pub replay: ReplayConfig,
}

// Removing the manual Default impl.

impl VesperConfig {
    /// Validate this configuration against the v0.1 schema.
    ///
    /// Returns an actionable [`ConfigError::Validation`] describing the first
    /// invalid field, or `Ok(())` if every value is within its supported range.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(MIN_FPS..=MAX_FPS).contains(&self.recording.fps) {
            return Err(ConfigError::Validation {
                key: "fps".to_string(),
                message: format!(
                    "fps must be in {MIN_FPS}..={MAX_FPS}, found {}",
                    self.recording.fps
                ),
            });
        }
        if self.audio.microphone.is_empty() {
            return Err(ConfigError::Validation {
                key: "microphone".to_string(),
                message: "microphone must be a non-empty device identifier".to_string(),
            });
        }
        if self.output.container != "mkv" && self.output.container != "mp4" {
            return Err(ConfigError::Validation {
                key: "output.container".to_string(),
                message: format!(
                    "container must be 'mkv' or 'mp4', found '{}'",
                    self.output.container
                ),
            });
        }
        if !self.output.dir.is_empty() && !std::path::Path::new(&self.output.dir).is_absolute() {
            return Err(ConfigError::Validation {
                key: "output.dir".to_string(),
                message: format!(
                    "output dir must be an absolute path, found '{}'",
                    self.output.dir
                ),
            });
        }
        if !(MIN_REPLAY_SECS..=MAX_REPLAY_SECS).contains(&self.replay.seconds) {
            return Err(ConfigError::Validation {
                key: "replay.seconds".to_string(),
                message: format!(
                    "replay seconds must be in {MIN_REPLAY_SECS}..={MAX_REPLAY_SECS}, found {}",
                    self.replay.seconds
                ),
            });
        }
        Ok(())
    }
}

/// The serializable TOML file shape.
///
/// Missing sections and fields fall back to documented defaults; unknown keys
/// are rejected so typos in hand-edited files surface as an actionable parse
/// error instead of being silently ignored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigFile {
    /// Config schema version (exactly 1 in v0.1).
    #[serde(default = "default_version")]
    pub version: i32,
    /// Capture (monitor + FPS) settings.
    #[serde(default)]
    pub capture: CaptureFile,
    /// Audio settings.
    #[serde(default)]
    pub audio: AudioFile,
    /// Output recording settings.
    #[serde(default)]
    pub output: OutputFile,
    /// Replay buffer settings.
    #[serde(default)]
    pub replay: ReplayFile,
}

/// Capture settings as stored in the TOML file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureFile {
    /// The monitor to capture (index into the engine's device list).
    #[serde(default = "default_monitor_id")]
    pub monitor_id: u32,
    /// Target frames per second.
    #[serde(default = "default_fps")]
    pub fps: u32,
    /// Whether the capture preview pane is shown.
    #[serde(default = "default_preview_enabled")]
    pub preview_enabled: bool,
}

/// Audio settings as stored in the TOML file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioFile {
    /// Whether PC audio is captured.
    #[serde(default = "default_pc_audio")]
    pub pc_audio: bool,
    /// Whether the microphone is enabled.
    #[serde(default = "default_microphone_enabled")]
    pub microphone_enabled: bool,
    /// The selected microphone device identifier.
    #[serde(default = "default_microphone")]
    pub microphone: String,
}

/// `ConfigFile` conversions and serde defaults.
impl ConfigFile {
    /// The default TOML file content (what is written on first launch and what
    /// is returned when the file is missing or corrupt).
    pub fn default_file() -> Self {
        Self {
            version: SUPPORTED_VERSION,
            capture: CaptureFile {
                monitor_id: default_monitor_id(),
                fps: default_fps(),
                preview_enabled: default_preview_enabled(),
            },
            audio: AudioFile {
                pc_audio: default_pc_audio(),
                microphone_enabled: default_microphone_enabled(),
                microphone: default_microphone(),
            },
            output: OutputFile::default(),
            replay: ReplayFile::default(),
        }
    }

    /// Convert a domain [`VesperConfig`] into the serializable file shape.
    ///
    /// This is the `from_config()` direction: domain -> file.
    pub fn from_config(config: &VesperConfig) -> Self {
        Self {
            version: SUPPORTED_VERSION,
            capture: CaptureFile {
                monitor_id: config.recording.monitor_id,
                fps: config.recording.fps,
                preview_enabled: config.recording.preview_enabled,
            },
            audio: AudioFile {
                pc_audio: config.audio.pc_audio,
                microphone_enabled: config.audio.microphone_enabled,
                microphone: config.audio.microphone.clone(),
            },
            output: OutputFile {
                dir: config.output.dir.clone(),
                container: config.output.container.clone(),
            },
            replay: ReplayFile {
                enabled: config.replay.enabled,
                seconds: config.replay.seconds,
            },
        }
    }

    /// Convert this file shape into a validated domain [`VesperConfig`].
    ///
    /// This is the `into_config()` direction: file -> domain. The returned
    /// config is always valid (missing fields are filled with defaults, so the
    /// only way this is called with an invalid value is a caller that mutated
    /// the struct after deserialization; such values are validated by
    /// `VesperConfig::validate`).
    pub fn into_config(self) -> VesperConfig {
        VesperConfig {
            recording: RecordingConfig {
                monitor_id: self.capture.monitor_id,
                fps: self.capture.fps,
                preview_enabled: self.capture.preview_enabled,
            },
            audio: AudioConfig {
                pc_audio: self.audio.pc_audio,
                microphone_enabled: self.audio.microphone_enabled,
                microphone: self.audio.microphone,
            },
            output: OutputConfig {
                dir: self.output.dir,
                container: self.output.container,
            },
            replay: ReplayConfig {
                enabled: self.replay.enabled,
                seconds: self.replay.seconds,
            },
        }
    }

    /// Check that this file's `version` is supported by this build.
    pub fn check_version(&self) -> Result<(), ConfigError> {
        if self.version != SUPPORTED_VERSION {
            return Err(ConfigError::UnsupportedVersion {
                found: self.version,
                path: std::path::PathBuf::new(),
            });
        }
        Ok(())
    }
}

impl Default for ConfigFile {
    fn default() -> Self {
        Self::default_file()
    }
}

impl Default for CaptureFile {
    fn default() -> Self {
        Self {
            monitor_id: default_monitor_id(),
            fps: default_fps(),
            preview_enabled: default_preview_enabled(),
        }
    }
}

impl Default for AudioFile {
    fn default() -> Self {
        Self {
            pc_audio: default_pc_audio(),
            microphone_enabled: default_microphone_enabled(),
            microphone: default_microphone(),
        }
    }
}

/// Audio settings as stored in the TOML file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputFile {
    /// Output directory (empty = default Videos dir).
    #[serde(default)]
    pub dir: String,
    /// Container format, "mkv" or "mp4".
    #[serde(default = "default_output_container")]
    pub container: String,
}

impl Default for OutputFile {
    fn default() -> Self {
        Self {
            dir: String::new(),
            container: default_output_container(),
        }
    }
}

/// Replay buffer settings as stored in the TOML file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplayFile {
    /// Whether replay buffer mode is on.
    #[serde(default)]
    pub enabled: bool,
    /// Buffer length in seconds.
    #[serde(default = "default_replay_seconds")]
    pub seconds: u32,
}

impl Default for ReplayFile {
    fn default() -> Self {
        Self {
            enabled: false,
            seconds: default_replay_seconds(),
        }
    }
}

fn default_replay_seconds() -> u32 {
    DEFAULT_REPLAY_SECS
}

// ── Serde default values ──────── string for a [`VesperConfig`] (used in tests/logs).
impl fmt::Display for VesperConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "monitor_id={}, fps={}, preview_enabled={}, pc_audio={}, microphone_enabled={}, microphone={}",
            self.recording.monitor_id,
            self.recording.fps,
            self.recording.preview_enabled,
            self.audio.pc_audio,
            self.audio.microphone_enabled,
            self.audio.microphone
        )
    }
}

// ── Serde default values ──────────────────────────────────────────────────

fn default_version() -> i32 {
    SUPPORTED_VERSION
}

fn default_monitor_id() -> u32 {
    RecordingConfig::default().monitor_id
}

fn default_fps() -> u32 {
    RecordingConfig::default().fps
}

fn default_preview_enabled() -> bool {
    true
}

fn default_pc_audio() -> bool {
    true
}

fn default_output_container() -> String {
    "mkv".to_string()
}

fn default_microphone_enabled() -> bool {
    false
}

fn default_microphone() -> String {
    "default".to_string()
}
