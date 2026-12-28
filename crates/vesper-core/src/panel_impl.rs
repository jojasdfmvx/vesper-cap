//! Concrete panel implementations for Capture, Audio, and Replay Buffer.
//!
//! These are pure-schema panels registered explicitly in main.rs.
//! Each panel implements FeaturePanel and exposes its controls via build_model().

use crate::config::{
    Control, ControlKind, DropdownOption, DropdownSource, ValidationResult, DEFAULT_REPLAY_SECS,
    MAX_REPLAY_SECS, MIN_REPLAY_SECS,
};
use crate::error::VesperError;
use crate::panel::FeaturePanel;

/// Capture panel — monitor selection, FPS, preview enabled.
pub struct CapturePanel;

impl FeaturePanel for CapturePanel {
    fn show_preview(&self) -> bool {
        true
    }

    fn id(&self) -> &str {
        "capture"
    }

    fn title(&self) -> &str {
        "Capture"
    }

    fn order(&self) -> usize {
        0
    }

    fn build_model(&self) -> Vec<Control> {
        vec![
            Control {
                kind: ControlKind::Dropdown(DropdownSource::Dynamic {
                    source: "monitors".into(),
                }),
                config_key: "monitor".into(),
                default_value: "0".into(),
                validation: None,
            },
            Control {
                kind: ControlKind::Spinner,
                config_key: "fps".into(),
                default_value: "60".into(),
                validation: Some(Box::new(|value| match value.parse::<u32>() {
                    Ok(v) if (1..=240).contains(&v) => ValidationResult::Valid,
                    Ok(_) => ValidationResult::Invalid("FPS must be between 1 and 240".into()),
                    Err(_) => ValidationResult::Invalid("FPS must be a number".into()),
                })),
            },
            Control {
                kind: ControlKind::Toggle,
                config_key: "preview_enabled".into(),
                default_value: "true".into(),
                validation: None,
            },
        ]
    }

    fn handle_action(&mut self, _action: &str) -> Result<(), VesperError> {
        Ok(())
    }
}

/// Audio panel — PC audio toggle, microphone device selection, microphone enabled toggle.
pub struct AudioPanel;

impl FeaturePanel for AudioPanel {
    fn show_preview(&self) -> bool {
        true
    }

    fn id(&self) -> &str {
        "audio"
    }

    fn title(&self) -> &str {
        "Audio"
    }

    fn order(&self) -> usize {
        1
    }

    fn build_model(&self) -> Vec<Control> {
        vec![
            Control {
                kind: ControlKind::Toggle,
                config_key: "pc_audio".into(),
                default_value: "true".into(),
                validation: None,
            },
            Control {
                kind: ControlKind::Toggle,
                config_key: "microphone_enabled".into(),
                default_value: "false".into(),
                validation: None,
            },
            Control {
                kind: ControlKind::Dropdown(DropdownSource::Dynamic {
                    source: "audio_devices".into(),
                }),
                config_key: "microphone".into(),
                default_value: "default".into(),
                validation: None,
            },
        ]
    }

    fn handle_action(&mut self, _action: &str) -> Result<(), VesperError> {
        Ok(())
    }
}

/// Durations offered by the Replay Buffer panel, in seconds.
pub const REPLAY_PRESET_SECS: [u32; 5] = [15, 30, 60, 120, 300];

/// Replay Buffer panel: enable toggle and buffer length.
pub struct ReplayPanel;

impl FeaturePanel for ReplayPanel {
    fn show_preview(&self) -> bool {
        false
    }

    fn id(&self) -> &str {
        "replay"
    }

    fn title(&self) -> &str {
        "Replay Buffer"
    }

    fn order(&self) -> usize {
        3 // 2 is reserved for Encoder
    }

    fn build_model(&self) -> Vec<Control> {
        let presets = REPLAY_PRESET_SECS
            .iter()
            .map(|secs| DropdownOption {
                label: format!("{secs} s"),
                value: secs.to_string(),
            })
            .collect();
        vec![
            Control {
                kind: ControlKind::Toggle,
                config_key: "replay_enabled".into(),
                default_value: "false".into(),
                validation: None,
            },
            Control {
                kind: ControlKind::Dropdown(DropdownSource::Static(presets)),
                config_key: "replay_seconds".into(),
                default_value: DEFAULT_REPLAY_SECS.to_string(),
                // Any supported length is valid, not only the presets, so a
                // value from the config file is kept.
                validation: Some(Box::new(|value| match value.parse::<u32>() {
                    Ok(v) if (MIN_REPLAY_SECS..=MAX_REPLAY_SECS).contains(&v) => {
                        ValidationResult::Valid
                    }
                    _ => ValidationResult::Invalid(format!(
                        "replay seconds must be {MIN_REPLAY_SECS}..={MAX_REPLAY_SECS}"
                    )),
                })),
            },
        ]
    }

    fn handle_action(&mut self, _action: &str) -> Result<(), VesperError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ControlKind, DropdownSource};

    #[test]
    fn capture_panel_schema() {
        let panel = CapturePanel;
        assert!(panel.show_preview());
        assert_eq!(panel.id(), "capture");
        assert_eq!(panel.title(), "Capture");
        assert_eq!(panel.order(), 0);

        let model = panel.build_model();
        assert_eq!(model.len(), 3);

        // Monitor dropdown (dynamic)
        assert!(matches!(
            &model[0].kind,
            ControlKind::Dropdown(DropdownSource::Dynamic { source }) if source == "monitors"
        ));
        assert_eq!(model[0].config_key, "monitor");
        assert_eq!(model[0].default_value, "0");

        // FPS spinner with validation
        assert!(matches!(&model[1].kind, ControlKind::Spinner));
        assert_eq!(model[1].config_key, "fps");
        assert_eq!(model[1].default_value, "60");
        assert!(model[1].validation.is_some());

        // Preview toggle
        assert!(matches!(&model[2].kind, ControlKind::Toggle));
        assert_eq!(model[2].config_key, "preview_enabled");
        assert_eq!(model[2].default_value, "true");
    }

    #[test]
    fn capture_panel_fps_validation() {
        let panel = CapturePanel;
        let model = panel.build_model();
        let validation = model[1].validation.as_ref().unwrap();

        assert!(matches!(validation("60"), ValidationResult::Valid));
        assert!(matches!(validation("144"), ValidationResult::Valid));
        assert!(matches!(validation("1"), ValidationResult::Valid));
        assert!(matches!(validation("240"), ValidationResult::Valid));

        assert!(matches!(validation("0"), ValidationResult::Invalid(_)));
        assert!(matches!(validation("241"), ValidationResult::Invalid(_)));
        assert!(matches!(validation("abc"), ValidationResult::Invalid(_)));
    }

    #[test]
    fn audio_panel_schema() {
        let panel = AudioPanel;
        assert!(panel.show_preview());
        assert_eq!(panel.id(), "audio");
        assert_eq!(panel.title(), "Audio");
        assert_eq!(panel.order(), 1);

        let model = panel.build_model();
        assert_eq!(model.len(), 3);

        // PC audio toggle
        assert!(matches!(&model[0].kind, ControlKind::Toggle));
        assert_eq!(model[0].config_key, "pc_audio");
        assert_eq!(model[0].default_value, "true");

        // Microphone enabled toggle
        assert!(matches!(&model[1].kind, ControlKind::Toggle));
        assert_eq!(model[1].config_key, "microphone_enabled");
        assert_eq!(model[1].default_value, "false");

        // Microphone dropdown (dynamic)
        assert!(matches!(
            &model[2].kind,
            ControlKind::Dropdown(DropdownSource::Dynamic { source }) if source == "audio_devices"
        ));
        assert_eq!(model[2].config_key, "microphone");
        assert_eq!(model[2].default_value, "default");
    }

    #[test]
    fn capture_panel_handle_action_is_noop() {
        let mut panel = CapturePanel;
        // handle_action should succeed without error for any action string
        assert!(panel.handle_action("increment").is_ok());
        assert!(panel.handle_action("decrement").is_ok());
        assert!(panel.handle_action("prev").is_ok());
        assert!(panel.handle_action("next").is_ok());
        assert!(panel.handle_action("clicked").is_ok());
        assert!(panel.handle_action("toggle").is_ok());
        assert!(panel.handle_action("any_string").is_ok());
    }

    #[test]
    fn audio_panel_handle_action_is_noop() {
        let mut panel = AudioPanel;
        assert!(panel.handle_action("increment").is_ok());
        assert!(panel.handle_action("decrement").is_ok());
        assert!(panel.handle_action("prev").is_ok());
        assert!(panel.handle_action("next").is_ok());
        assert!(panel.handle_action("clicked").is_ok());
        assert!(panel.handle_action("toggle").is_ok());
        assert!(panel.handle_action("any_string").is_ok());
    }

    #[test]
    fn panel_registration_order() {
        let capture = CapturePanel;
        let audio = AudioPanel;
        // Panels should be registered in order: Capture (0), Audio (1)
        assert_eq!(capture.order(), 0);
        assert_eq!(audio.order(), 1);
        assert_eq!(capture.id(), "capture");
        assert_eq!(audio.id(), "audio");
    }

    #[test]
    fn show_preview_semantics() {
        let capture = CapturePanel;
        let audio = AudioPanel;
        // Both panels should show preview in the current implementation
        assert!(capture.show_preview());
        assert!(audio.show_preview());
    }

    #[test]
    fn replay_panel_schema() {
        let panel = ReplayPanel;
        assert!(!panel.show_preview());
        assert_eq!((panel.id(), panel.order()), ("replay", 3));

        let model = panel.build_model();
        assert_eq!(model.len(), 2);
        assert!(matches!(model[0].kind, ControlKind::Toggle));
        assert_eq!(model[0].config_key, "replay_enabled");
        assert_eq!(model[1].config_key, "replay_seconds");
        assert_eq!(model[1].default_value, "30");
        let ControlKind::Dropdown(DropdownSource::Static(options)) = &model[1].kind else {
            panic!("replay_seconds must be a static dropdown");
        };
        let values: Vec<_> = options.iter().map(|o| o.value.as_str()).collect();
        assert_eq!(values, ["15", "30", "60", "120", "300"]);

        let validate = model[1].validation.as_ref().unwrap();
        assert_eq!(validate("45"), ValidationResult::Valid);
        assert!(matches!(validate("1"), ValidationResult::Invalid(_)));
        assert!(matches!(validate("86401"), ValidationResult::Invalid(_)));
    }

    #[test]
    fn recording_config_default() {
        use crate::RecordingConfig;
        let cfg = RecordingConfig::default();
        assert_eq!(cfg.monitor_id, 0);
        assert_eq!(cfg.fps, 60);
        assert!(cfg.preview_enabled);
    }
}
