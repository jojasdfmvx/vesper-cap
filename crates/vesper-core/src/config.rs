//! Schema-driven configuration controls.

/// Configuration for a recording session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingConfig {
    /// The monitor to capture (index into the engine's device list).
    pub monitor_id: u32,
    /// Target frames per second.
    pub fps: u32,
    /// Whether the preview pane is shown for capture.
    pub preview_enabled: bool,
}

impl Default for RecordingConfig {
    fn default() -> Self {
        Self {
            monitor_id: 0,
            fps: 60,
            preview_enabled: true,
        }
    }
}

/// Minimum replay buffer length accepted by `gpu-screen-recorder`.
pub const MIN_REPLAY_SECS: u32 = 2;
/// Maximum replay buffer length accepted by `gpu-screen-recorder`.
pub const MAX_REPLAY_SECS: u32 = 86_400;
/// Default replay buffer length.
pub const DEFAULT_REPLAY_SECS: u32 = 30;

/// Where a dropdown's options come from.
///
/// `Static` options are fixed at schema-build time; `Dynamic` options are
/// resolved at runtime by querying the backend (e.g. device enumeration).
#[derive(Debug, Clone)]
pub enum DropdownSource {
    /// A fixed list of options.
    Static(Vec<DropdownOption>),
    /// Options resolved at runtime from the named backend source.
    ///
    /// The string identifies the query, e.g. `"monitors"` or `"audio_devices"`.
    Dynamic { source: String },
}

/// Kinds of UI controls supported by the panel schema.
#[derive(Debug, Clone)]
pub enum ControlKind {
    /// A toggle switch.
    Toggle,
    /// A dropdown with static or dynamic options.
    Dropdown(DropdownSource),
    /// A spinner (numeric increment/decrement).
    Spinner,
    /// A display-only label.
    Label,
    /// A button that issues an action.
    Button,
}

/// An option in a dropdown control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropdownOption {
    /// The display label.
    pub label: String,
    /// The underlying value.
    pub value: String,
}

/// Validation result for a control value.
#[derive(Debug, Clone, PartialEq)]
pub enum ValidationResult {
    /// The value is valid.
    Valid,
    /// The value is invalid with a reason.
    Invalid(String),
}

/// A control value validator.
pub type Validator = Box<dyn Fn(&str) -> ValidationResult + Send + Sync>;

/// A schema-driven UI control.
///
/// Persisted controls carry a stable `config_key`, a default value, and an
/// optional validation function.
pub struct Control {
    /// The kind of control.
    pub kind: ControlKind,
    /// Stable config key for persisted controls.
    pub config_key: String,
    /// The default value as a string.
    pub default_value: String,
    /// Optional validation function.
    pub validation: Option<Validator>,
}
