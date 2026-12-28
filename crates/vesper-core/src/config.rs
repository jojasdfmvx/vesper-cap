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
pub const MAX_REPLAY_SECS: u32 = 3_600;
/// Default replay buffer length.
pub const DEFAULT_REPLAY_SECS: u32 = 30;

/// Parse a user-typed integer and clamp it to `min..=max`.
///
/// - Trims surrounding ASCII/Unicode whitespace.
/// - Negative integers (including arbitrarily long digit strings) clamp to `min`.
/// - Positive integers exceeding `max` (including values that overflow `u32`) clamp to `max`.
/// - Returns `None` for empty strings, decimals, signs without digits, or non-digit characters.
pub fn parse_and_clamp_u32(input: &str, min: u32, max: u32) -> Option<u32> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (negative, digits) = if let Some(rest) = trimmed.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        (false, rest)
    } else {
        (false, trimmed)
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if negative {
        return Some(min);
    }
    let parsed = digits.parse::<u32>().unwrap_or(max);
    Some(parsed.clamp(min, max))
}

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

#[cfg(test)]
mod numeric_tests {
    use super::*;

    #[test]
    fn parse_and_clamp_in_range_and_bounds() {
        assert_eq!(parse_and_clamp_u32("60", 1, 240), Some(60));
        assert_eq!(parse_and_clamp_u32("  120  ", 1, 240), Some(120));
        assert_eq!(parse_and_clamp_u32("1", 1, 240), Some(1));
        assert_eq!(parse_and_clamp_u32("240", 1, 240), Some(240));
        assert_eq!(parse_and_clamp_u32("+45", 2, 3_600), Some(45));
    }

    #[test]
    fn parse_and_clamp_handles_zero_negative_and_overflow() {
        assert_eq!(parse_and_clamp_u32("0", 1, 240), Some(1));
        assert_eq!(parse_and_clamp_u32("0", 2, 3_600), Some(2));
        assert_eq!(parse_and_clamp_u32("-5", 1, 240), Some(1));
        assert_eq!(
            parse_and_clamp_u32("-999999999999999999999999", 2, 3_600),
            Some(2)
        );
        assert_eq!(parse_and_clamp_u32("999999999", 1, 240), Some(240));
        assert_eq!(parse_and_clamp_u32("999999999", 2, 3_600), Some(3_600));
        assert_eq!(
            parse_and_clamp_u32("999999999999999999999999999", 2, 3_600),
            Some(3_600)
        );
    }

    #[test]
    fn parse_and_clamp_rejects_invalid_inputs() {
        for bad in ["", "   ", "-", "+", "12.5", "abc", "60fps", "1,000"] {
            assert_eq!(parse_and_clamp_u32(bad, 1, 240), None, "{bad:?}");
        }
    }
}
