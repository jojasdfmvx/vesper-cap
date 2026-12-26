//! Dynamic device enumeration for the monitor and microphone dropdowns.
//!
//! Parses the output of `gpu-screen-recorder` (gsr) and `pactl` into
//! [`DropdownOption`] lists that populate the UI dropdowns.
//!
//! gsr's `--list-monitors` prints one `NAME|WIDTHxHEIGHT` line per monitor;
//! the persisted monitor dropdown value is the zero-based *index* of the
//! monitor in that list (see `RecordingConfig::monitor_id`).
//!
//! gsr's `--list-audio-devices` prints `ID|Description` lines for the
//! default output, the default input, and one line per available input
//! source. For the microphone dropdown only input devices are kept: an
//! ID qualifies when it carries an `input` or `source` token
//! (`default_input`, `alsa_input.*`, PipeWire-style `*_source.*`) and
//! is not a PulseAudio/PipeWire `.monitor` loopback source, so
//! loopbacks never appear as selectable microphones.
//!
//! When gsr is unavailable, audio inputs fall back to
//! `pactl list short sources`.

use crate::config::DropdownOption;

/// Parse monitor names from `gpu-screen-recorder --list-monitors` output.
///
/// Each non-empty `NAME|WIDTHxHEIGHT` line contributes one name; lines
/// without a non-empty name are skipped.
pub fn parse_monitor_names(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            let name = line.trim().split('|').next()?.trim();
            (!name.is_empty()).then(|| name.to_string())
        })
        .collect()
}

/// Build monitor [`DropdownOption`]s from an enumerated list of names.
///
/// Each option's `value` is the zero-based index of the monitor in the
/// enumerated list, matching the persisted `monitor_id` config value.
pub fn monitor_options(names: &[String]) -> Vec<DropdownOption> {
    names
        .iter()
        .enumerate()
        .map(|(index, name)| DropdownOption {
            label: name.clone(),
            value: index.to_string(),
        })
        .collect()
}

/// Parse audio *input* devices from `gpu-screen-recorder
/// --list-audio-devices` output.
///
/// Each non-empty `ID|Description` line is considered. Inputs are
/// identified by an `input` or `source` token in the ID
/// (`default_input`, `alsa_input.*`, PipeWire-style `*_source.*`);
/// `.monitor` loopback sources and output-only devices are excluded.
fn is_input_device_id(id: &str) -> bool {
    !id.is_empty() && !id.ends_with(".monitor") && (id.contains("input") || id.contains("source"))
}

pub fn parse_audio_inputs(output: &str) -> Vec<DropdownOption> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let mut parts = line.splitn(2, '|');
            let id = parts.next()?.trim();
            let description = parts.next().unwrap_or("").trim();
            if !is_input_device_id(id) {
                return None;
            }
            Some(DropdownOption {
                label: if description.is_empty() {
                    id.to_string()
                } else {
                    description.to_string()
                },
                value: id.to_string(),
            })
        })
        .collect()
}

/// Parse audio input devices from `pactl list short sources` output.
///
/// Lines are tab-separated: `INDEX\tSOURCE_ID\tCLASS\tFORMAT\tSTATE`.
/// Loopback `.monitor` sources are filtered out.
pub fn parse_pactl_sources(output: &str) -> Vec<DropdownOption> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let mut fields = line.split('\t');
            let _index = fields.next()?;
            let id = fields.next()?.trim();
            if id.is_empty() || id.ends_with(".monitor") {
                return None;
            }
            Some(DropdownOption {
                label: id.to_string(),
                value: id.to_string(),
            })
        })
        .collect()
}

/// Dropdown options resolved for the app at startup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceOptions {
    /// Capture sources for the monitor dropdown.
    pub monitors: Vec<DropdownOption>,
    /// Input devices for the microphone dropdown.
    pub audio_devices: Vec<DropdownOption>,
}

impl DeviceOptions {
    /// Build device options from raw tool output.
    ///
    /// `monitors_output` — stdout of `gpu-screen-recorder --list-monitors`.
    /// `gsr_audio_output` — stdout of `gpu-screen-recorder
    /// --list-audio-devices`. `pactl_sources_output` — stdout of
    /// `pactl list short sources`, used only when gsr yields no usable
    /// audio inputs.
    ///
    /// Any list that ends up empty is filled with a safe default so the
    /// UI is always populated: a single monitor option (index `0`) and a
    /// single `default` audio option.
    pub fn from_outputs(
        monitors_output: Option<&str>,
        gsr_audio_output: Option<&str>,
        pactl_sources_output: Option<&str>,
    ) -> Self {
        let monitors = monitors_output
            .map(parse_monitor_names)
            .filter(|names| !names.is_empty())
            .map(|names| monitor_options(&names));
        let gsr_audio = gsr_audio_output
            .map(parse_audio_inputs)
            .filter(|devices| !devices.is_empty());
        let pactl_audio = pactl_sources_output
            .map(parse_pactl_sources)
            .filter(|devices| !devices.is_empty());
        Self::assemble(monitors, gsr_audio.or(pactl_audio))
    }

    /// Enumerate devices on the local system, best effort.
    ///
    /// Queries `gpu-screen-recorder --list-monitors` and
    /// `--list-audio-devices`; when gsr yields no audio inputs, falls
    /// back to `pactl list short sources`. Each command is bounded by
    /// [`ENUMERATION_TIMEOUT`] so a hung gsr/pactl (broken audio
    /// server, blocked prompt) cannot stall app startup.
    ///
    /// Returns `None` when no real devices could be discovered at all
    /// (e.g. gsr and pactl are both missing), in which case the caller
    /// should use fallback options (such as the mock backend's seeded
    /// lists). Otherwise returns `Some` with each empty list filled by
    /// a safe default.
    pub async fn enumerate_on_system() -> Option<Self> {
        let monitors_output = run_capture_stdout("gpu-screen-recorder", &["--list-monitors"]).await;
        let gsr_audio_output =
            run_capture_stdout("gpu-screen-recorder", &["--list-audio-devices"]).await;

        let monitors = monitors_output
            .as_deref()
            .map(parse_monitor_names)
            .filter(|names| !names.is_empty())
            .map(|names| monitor_options(&names));
        let gsr_audio = gsr_audio_output
            .as_deref()
            .map(parse_audio_inputs)
            .filter(|devices| !devices.is_empty());
        let pactl_audio: Option<Vec<DropdownOption>> = if gsr_audio.is_none() {
            run_capture_stdout("pactl", &["list", "short", "sources"])
                .await
                .map(|output| parse_pactl_sources(&output))
                .filter(|devices| !devices.is_empty())
        } else {
            None
        };

        if monitors.is_none() && gsr_audio.is_none() && pactl_audio.is_none() {
            return None;
        }

        Some(Self::assemble(monitors, gsr_audio.or(pactl_audio)))
    }

    /// Options for a `DropdownSource::Dynamic` source name
    /// (`"monitors"` / `"audio_devices"`); unknown names yield no options.
    pub fn options_for(&self, source: &str) -> Vec<DropdownOption> {
        match source {
            "monitors" => self.monitors.clone(),
            "audio_devices" => self.audio_devices.clone(),
            _ => Vec::new(),
        }
    }

    /// Assemble final option lists, filling any empty list with a safe
    /// default so the UI is always populated.
    fn assemble(monitors: Option<Vec<DropdownOption>>, audio: Option<Vec<DropdownOption>>) -> Self {
        Self {
            monitors: monitors
                .filter(|list| !list.is_empty())
                .unwrap_or_else(Self::default_monitors),
            audio_devices: audio
                .filter(|list| !list.is_empty())
                .unwrap_or_else(Self::default_audio_devices),
        }
    }

    fn default_monitors() -> Vec<DropdownOption> {
        vec![DropdownOption {
            label: "Monitor".to_string(),
            value: "0".to_string(),
        }]
    }

    fn default_audio_devices() -> Vec<DropdownOption> {
        vec![DropdownOption {
            label: "Default".to_string(),
            value: "default".to_string(),
        }]
    }
}

/// Per-command timeout for device enumeration, so a hung
/// `gpu-screen-recorder` or `pactl` can never block app startup.
const ENUMERATION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Run a command and capture its stdout within [`ENUMERATION_TIMEOUT`];
/// `None` when the command cannot be spawned, times out, or exits
/// unsuccessfully.
async fn run_capture_stdout(program: &str, args: &[&str]) -> Option<String> {
    let child = tokio::process::Command::new(program)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let output = tokio::time::timeout(ENUMERATION_TIMEOUT, child.wait_with_output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

impl From<&crate::mock::MockBackend> for DeviceOptions {
    /// Use the mock backend's seeded option lists as fallback options.
    fn from(backend: &crate::mock::MockBackend) -> Self {
        Self {
            monitors: backend.monitors.clone(),
            audio_devices: backend.audio_devices.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GSR_MONITOR_OUTPUT: &str = "VGA-1|1280x1024\n";

    const GSR_MONITOR_OUTPUT_TWO: &str = "VGA-1|1280x1024\nDP-1|2560x1440\n";

    const GSR_AUDIO_OUTPUT: &str = concat!(
        "default_output|Default output\n",
        "default_input|Default input\n",
        "alsa_output.pci-0000_08_00.4.analog-stereo.monitor|Monitor of Starship/Matisse HD Audio Controller Analog Stereo\n",
        "alsa_input.pci-0000_08_00.4.analog-stereo|Starship/Matisse HD Audio Controller Analog Stereo\n"
    );

    const PACTL_SOURCES_OUTPUT: &str = concat!(
        "57\talsa_output.pci-0000_08_00.4.analog-stereo.monitor\tPipeWire\ts32le 2ch 48000Hz\tRUNNING\n",
        "58\talsa_input.pci-0000_08_00.4.analog-stereo\tPipeWire\ts32le 2ch 48000Hz\tSUSPENDED\n"
    );

    #[test]
    fn parses_gsr_monitor_names() {
        let names = parse_monitor_names(GSR_MONITOR_OUTPUT_TWO);
        assert_eq!(names, vec!["VGA-1".to_string(), "DP-1".to_string()]);
    }

    #[test]
    fn gsr_monitor_parser_handles_malformed_lines() {
        let output = "|\n   \nvalid|1920x1080\n";
        assert_eq!(parse_monitor_names(output), vec!["valid".to_string()]);
    }

    #[test]
    fn monitor_options_carry_index_values() {
        let names = parse_monitor_names(GSR_MONITOR_OUTPUT_TWO);
        let options = monitor_options(&names);
        assert_eq!(
            options,
            vec![
                DropdownOption {
                    label: "VGA-1".to_string(),
                    value: "0".to_string(),
                },
                DropdownOption {
                    label: "DP-1".to_string(),
                    value: "1".to_string(),
                },
            ]
        );
    }

    #[test]
    fn gsr_audio_parser_keeps_only_inputs_and_filters_loopback() {
        let audio = parse_audio_inputs(GSR_AUDIO_OUTPUT);
        let ids: Vec<&str> = audio.iter().map(|o| o.value.as_str()).collect();
        assert_eq!(
            ids,
            vec!["default_input", "alsa_input.pci-0000_08_00.4.analog-stereo"]
        );
        assert!(!ids.iter().any(|id| id.ends_with(".monitor")));
        assert!(!ids.iter().any(|id| id.ends_with("_output")));
    }

    #[test]
    fn gsr_audio_parser_keeps_pipewire_source_names() {
        // PipeWire can expose inputs with `*_source.*` names (no "input"
        // token); they must be kept, while outputs and `.monitor`
        // loopbacks stay excluded.
        let output = concat!(
            "default_output|Default output\n",
            "default_input|Default input\n",
            "alsa_source.usb-Device0001_0001.analog-stereo|Webcam Audio\n",
            "alsa_output.pci-0000_08_00.4.analog-stereo.monitor|Monitor of Starship/Matisse HD Audio Controller Analog Stereo\n"
        );
        let audio = parse_audio_inputs(output);
        let ids: Vec<&str> = audio.iter().map(|o| o.value.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "default_input",
                "alsa_source.usb-Device0001_0001.analog-stereo"
            ]
        );
        assert!(!ids.iter().any(|id| id.ends_with(".monitor")));
        assert!(!ids.iter().any(|id| id.contains("output")));
    }

    #[test]
    fn options_for_resolves_dynamic_sources() {
        let options =
            DeviceOptions::from_outputs(Some(GSR_MONITOR_OUTPUT), Some(GSR_AUDIO_OUTPUT), None);
        assert_eq!(
            options.options_for("monitors"),
            vec![DropdownOption {
                label: "VGA-1".to_string(),
                value: "0".to_string(),
            }]
        );
        assert_eq!(
            options.options_for("audio_devices").len(),
            options.audio_devices.len()
        );
        assert!(options.options_for("unknown_source").is_empty());
    }

    #[test]
    fn pactl_parser_filters_loopback_sources() {
        let audio = parse_pactl_sources(PACTL_SOURCES_OUTPUT);
        assert_eq!(audio.len(), 1);
        assert_eq!(audio[0].value, "alsa_input.pci-0000_08_00.4.analog-stereo");
    }

    #[test]
    fn from_outputs_prefers_gsr_audio_over_pactl() {
        let options =
            DeviceOptions::from_outputs(Some(GSR_MONITOR_OUTPUT), Some(GSR_AUDIO_OUTPUT), None);
        let ids: Vec<&str> = options
            .audio_devices
            .iter()
            .map(|o| o.value.as_str())
            .collect();
        assert_eq!(
            ids,
            vec!["default_input", "alsa_input.pci-0000_08_00.4.analog-stereo"]
        );
        assert_eq!(options.monitors[0].label, "VGA-1");
        assert_eq!(options.monitors[0].value, "0");
    }

    #[test]
    fn from_outputs_falls_back_to_pactl_when_gsr_audio_is_missing() {
        let options =
            DeviceOptions::from_outputs(Some(GSR_MONITOR_OUTPUT), None, Some(PACTL_SOURCES_OUTPUT));
        assert_eq!(options.audio_devices.len(), 1);
        assert_eq!(
            options.audio_devices[0].value,
            "alsa_input.pci-0000_08_00.4.analog-stereo"
        );
    }

    #[test]
    fn from_outputs_provides_safe_defaults_when_nothing_is_available() {
        let options = DeviceOptions::from_outputs(None, None, None);
        assert_eq!(options.monitors.len(), 1);
        assert_eq!(options.monitors[0].value, "0");
        assert_eq!(options.audio_devices.len(), 1);
        assert_eq!(options.audio_devices[0].value, "default");
    }

    #[test]
    fn mock_backend_options_match_its_seeded_lists() {
        let backend = crate::mock::MockBackend::new();
        let options = DeviceOptions::from(&backend);
        assert_eq!(options.monitors, backend.monitors);
        assert_eq!(options.audio_devices, backend.audio_devices);
    }
}
