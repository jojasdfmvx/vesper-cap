use crate::io::{load, save};
use crate::mapping::{config_key_to_path, path_to_config_key};
use crate::model::{VesperConfig, SUPPORTED_VERSION};
use crate::xdg::config_base_dir;
use std::fs;
use tempfile::tempdir;

#[test]
fn test_round_trip() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("config.toml");
    let mut config = VesperConfig::default();
    config.recording.fps = 60;
    config.audio.pc_audio = false;
    config.audio.microphone = "blue_yeti".to_string();

    save(&file_path, &config).unwrap();
    let loaded = load(&file_path).unwrap().config;
    assert_eq!(loaded, config);
}

#[test]
fn test_missing_file_returns_defaults() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("nonexistent.toml");
    let loaded = load(&file_path).unwrap().config;
    assert_eq!(loaded, VesperConfig::default());
}

#[test]
fn test_invalid_value_rejected() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("config.toml");
    fs::write(&file_path, "capture.fps = 0").unwrap(); // Invalid, min is 1
    let res = load(&file_path);
    assert!(res.is_err());
}

#[test]
fn test_atomic_save_preserves_on_failure() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("config.toml");
    let initial_config = VesperConfig::default();
    save(&file_path, &initial_config).unwrap();

    // Try saving invalid config
    let mut invalid = initial_config.clone();
    invalid.recording.fps = 0;
    let res = save(&file_path, &invalid);
    assert!(res.is_err());

    // File should still be the initial valid one
    let loaded = load(&file_path).unwrap().config;
    assert_eq!(loaded, initial_config);
}

#[test]
fn test_corrupt_file_recovery() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("config.toml");
    fs::write(&file_path, "!!!corrupt!!!").unwrap();

    let loaded = load(&file_path).unwrap();
    assert!(loaded.diagnostic.is_some());
    assert_eq!(loaded.config, VesperConfig::default());

    // Check backup exists
    let entries = fs::read_dir(dir.path()).unwrap();
    let backups: Vec<_> = entries
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".corrupt-")
        })
        .collect();
    assert!(!backups.is_empty());
}

#[test]
fn test_unsupported_version() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("config.toml");
    fs::write(&file_path, format!("version = {}", SUPPORTED_VERSION + 1)).unwrap();

    let res = load(&file_path);
    assert!(matches!(
        res,
        Err(crate::error::ConfigError::UnsupportedVersion { .. })
    ));
}

#[test]
fn test_key_mapping_roundtrip() {
    let keys = vec![
        "monitor",
        "fps",
        "pc_audio",
        "microphone_enabled",
        "microphone",
    ];
    for key in keys {
        let path = config_key_to_path(key).unwrap();
        let mapped_key = path_to_config_key(path).unwrap();
        assert_eq!(key, mapped_key);
    }
    assert!(config_key_to_path("unknown_control").is_none());
    assert!(path_to_config_key("unknown.path").is_none());
}

#[test]
fn test_config_get_and_set_values() {
    let mut config = VesperConfig::default();

    // Get initial values
    assert_eq!(config.get_value("monitor"), Some("0".to_string()));
    assert_eq!(config.get_value("fps"), Some("60".to_string()));
    assert_eq!(config.get_value("pc_audio"), Some("true".to_string()));
    assert_eq!(
        config.get_value("microphone_enabled"),
        Some("false".to_string())
    );
    assert_eq!(config.get_value("microphone"), Some("default".to_string()));
    assert_eq!(config.get_value("nonexistent"), None);

    // Set valid values
    config.set_value("monitor", "2").unwrap();
    assert_eq!(config.recording.monitor_id, 2);

    config.set_value("fps", "144").unwrap();
    assert_eq!(config.recording.fps, 144);

    config.set_value("pc_audio", "false").unwrap();
    assert!(!config.audio.pc_audio);

    config.set_value("microphone_enabled", "true").unwrap();
    assert!(config.audio.microphone_enabled);

    config.set_value("microphone", "built_in_mic").unwrap();
    assert_eq!(config.audio.microphone, "built_in_mic");

    // Set invalid values
    assert!(config.set_value("fps", "0").is_err());
    assert!(config.set_value("fps", "not_a_number").is_err());
    assert!(config.set_value("pc_audio", "not_a_bool").is_err());
    assert!(config.set_value("microphone", "").is_err());
    assert!(config.set_value("unknown", "value").is_err());
}

#[test]
fn test_partial_toml_uses_defaults() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("config.toml");
    // Only provide capture.fps, rest should take defaults
    fs::write(&file_path, "version = 1\n[capture]\nfps = 30\n").unwrap();

    let loaded = load(&file_path).unwrap().config;
    assert_eq!(loaded.recording.fps, 30);
    assert_eq!(loaded.recording.monitor_id, 0); // default
    assert!(loaded.audio.pc_audio); // default
}

#[test]
fn test_unknown_fields_in_toml_rejected() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("config.toml");
    fs::write(&file_path, "version = 1\n[capture]\nunknown_field = 42\n").unwrap();

    // Unknown keys are schema-level corruption: rejected (never silently
    // ignored) via the recovery path — defaults + a nonfatal diagnostic.
    let loaded = load(&file_path).unwrap();
    assert!(loaded.diagnostic.is_some());
    assert_eq!(loaded.config, VesperConfig::default());
}

#[test]
fn test_preview_enabled_roundtrip() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("config.toml");

    // Default: preview_enabled is true
    let config = VesperConfig::default();
    assert!(config.recording.preview_enabled);
    assert_eq!(
        config.get_value("preview_enabled"),
        Some("true".to_string())
    );

    // Set to false and save
    let mut config = VesperConfig::default();
    config.set_value("preview_enabled", "false").unwrap();
    assert!(!config.recording.preview_enabled);
    save(&file_path, &config).unwrap();

    // Load and verify
    let loaded = load(&file_path).unwrap().config;
    assert!(!loaded.recording.preview_enabled);
    assert_eq!(
        loaded.get_value("preview_enabled"),
        Some("false".to_string())
    );

    // Invalid values rejected
    let mut config = VesperConfig::default();
    assert!(config.set_value("preview_enabled", "not_a_bool").is_err());
}

#[test]
fn test_xdg_base_dir_resolution() {
    // Just verify base dir function executes without panic and returns a path
    let base = config_base_dir();
    assert!(!base.as_os_str().is_empty());
}

#[test]
fn config_output_section_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let file_path = dir.path().join("test.toml");

    // Create a config with output settings
    let mut config = VesperConfig::default();
    config.output.dir = "/tmp/recordings".to_string();
    config.output.container = "mp4".to_string();

    // Serialize and save
    save(&file_path, &config).unwrap();

    // Load and verify
    let loaded = load(&file_path).unwrap().config;
    assert_eq!(loaded.output.dir, "/tmp/recordings");
    assert_eq!(loaded.output.container, "mp4");

    // Verify the TOML file has the [output] section
    let toml_content = fs::read_to_string(&file_path).unwrap();
    assert!(
        toml_content.contains("[output]"),
        "TOML should contain [output] section"
    );
}

#[test]
fn config_output_section_invalid_container_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let file_path = dir.path().join("test.toml");

    // Create a config with invalid container
    let mut config = VesperConfig::default();
    config.output.container = "avi".to_string();

    // Save should fail on validation
    let result = save(&file_path, &config);
    assert!(result.is_err(), "Invalid container should be rejected");
}

#[test]
fn replay_defaults_and_missing_section() {
    let file: crate::ConfigFile = toml::from_str("version = 1").unwrap();
    let replay = file.into_config().replay;
    assert!(!replay.enabled);
    assert_eq!(replay.seconds, 30);
}

#[test]
fn replay_round_trips_through_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut config = crate::VesperConfig::default();
    config.replay.enabled = true;
    config.replay.seconds = 120;
    crate::save(&path, &config).unwrap();
    assert_eq!(crate::load(&path).unwrap().config.replay, config.replay);
}

#[test]
fn replay_seconds_out_of_range_is_rejected() {
    for seconds in [0, 1, 3_601] {
        let mut config = crate::VesperConfig::default();
        config.replay.seconds = seconds;
        assert!(config.validate().is_err(), "{seconds} must be rejected");
    }
}

#[test]
fn load_clamps_legacy_replay_seconds_above_max() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(
        &path,
        "version = 1\n[replay]\nenabled = true\nseconds = 86400\n",
    )
    .unwrap();
    let loaded = crate::load(&path).unwrap();
    assert!(loaded.diagnostic.is_none());
    assert!(loaded.config.replay.enabled);
    assert_eq!(loaded.config.replay.seconds, 3_600);
}

#[test]
fn replay_flag_parsing() {
    for (value, expected) in [
        ("0", Some(0)),
        ("2", Some(2)),
        ("3600", Some(3_600)),
        ("3601", Some(3_600)),
        ("86400", Some(3_600)),
        ("999999999999999", Some(3_600)),
    ] {
        assert_eq!(crate::parse_replay_flag(value), expected, "{value:?}");
    }
    for value in ["1", "-5", "abc", ""] {
        assert_eq!(crate::parse_replay_flag(value), None, "{value:?}");
    }
}

#[test]
fn replay_flag_overrides_config() {
    let mut replay = crate::ReplayConfig::default();
    assert_eq!(replay.effective_secs(None), 0);
    assert_eq!(replay.effective_secs(Some(10)), 10);
    replay.enabled = true;
    assert_eq!(replay.effective_secs(None), 30);
    assert_eq!(replay.effective_secs(Some(0)), 0);
}

#[test]
fn replay_keys_map_get_and_set() {
    let mut config = crate::VesperConfig::default();
    for (key, path) in [
        ("replay_enabled", "replay.enabled"),
        ("replay_seconds", "replay.seconds"),
    ] {
        assert_eq!(crate::config_key_to_path(key), Some(path));
        assert_eq!(crate::path_to_config_key(path), Some(key));
    }
    config.set_value("replay_enabled", "true").unwrap();
    // A non-preset length is kept as is.
    config.set_value("replay_seconds", "45").unwrap();
    assert_eq!(config.get_value("replay_enabled").as_deref(), Some("true"));
    assert_eq!(config.get_value("replay_seconds").as_deref(), Some("45"));
    for bad in ["1", "86401", "abc"] {
        assert!(config.set_value("replay_seconds", bad).is_err(), "{bad}");
    }
    assert_eq!(config.replay.seconds, 45);
}

#[test]
fn replay_override_view() {
    let stored = crate::ReplayConfig::default();
    assert_eq!(stored.with_override(None), stored);
    let on = stored.with_override(Some(45));
    assert!(on.enabled);
    assert_eq!(on.seconds, 45);
    let off = on.with_override(Some(0));
    assert!(!off.enabled);
    assert_eq!(off.seconds, 45);
}
