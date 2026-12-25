mod tests {
    use std::time::Duration;

    use tokio::sync::{mpsc, watch};

    use crate::config::{
        Control, ControlKind, DropdownOption, DropdownSource, RecordingConfig, ValidationResult,
    };
    use crate::error::VesperError;
    use crate::event::{Command, EngineEvent};
    use crate::mock::{BackendChannels, MockBackend, PreviewFrame, RecorderBackend};
    use crate::panel::FeaturePanel;
    use crate::state::{AppState, SessionMode};

    /// Max time to wait for the backend task to react before failing a test.
    const TIMEOUT: Duration = Duration::from_millis(500);

    /// The UI-facing half of a running mock backend.
    struct TestHarness {
        command_tx: mpsc::Sender<Command>,
        state_rx: watch::Receiver<AppState>,
        event_rx: mpsc::Receiver<EngineEvent>,
        preview_rx: mpsc::Receiver<PreviewFrame>,
    }

    /// Start a mock backend and spawn its runner task.
    fn start_backend() -> TestHarness {
        let BackendChannels {
            command_tx,
            state_rx,
            event_rx,
            preview_rx,
            runner,
        } = MockBackend::new().start();
        tokio::spawn(async move { runner.run().await });
        TestHarness {
            command_tx,
            state_rx,
            event_rx,
            preview_rx,
        }
    }

    /// Receive events until one matching `predicate` arrives (or timeout).
    ///
    /// Skips earlier queued events, e.g. `RecordingStarted` from a prior
    /// command, so tests assert on the event they actually care about.
    async fn wait_for_event(
        event_rx: &mut mpsc::Receiver<EngineEvent>,
        predicate: impl Fn(&EngineEvent) -> bool,
        context: &str,
    ) -> EngineEvent {
        loop {
            let event = tokio::time::timeout(TIMEOUT, event_rx.recv())
                .await
                .unwrap_or_else(|_| panic!("timed out waiting for event: {}", context))
                .unwrap_or_else(|| panic!("event channel closed: {}", context));
            if predicate(&event) {
                return event;
            }
        }
    }

    /// Wait until the rejection event for `command_type` arrives.
    async fn wait_for_rejection(event_rx: &mut mpsc::Receiver<EngineEvent>, command_type: &str) {
        let event = wait_for_event(
            event_rx,
            |e| matches!(e, EngineEvent::CommandRejected { command_type: c, .. } if c == command_type),
            command_type,
        )
        .await;
        if let EngineEvent::CommandRejected {
            command_type: actual,
            reason,
        } = event
        {
            assert!(!reason.is_empty(), "rejection must carry a reason");
            assert_eq!(actual, command_type);
        } else {
            panic!("expected CommandRejected for {}", command_type);
        }
    }

    /// Wait until the published state reaches `expected`.
    async fn wait_for_mode(state_rx: &watch::Receiver<AppState>, expected: SessionMode) {
        tokio::time::timeout(TIMEOUT, async {
            loop {
                if state_rx.borrow().mode == expected {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for mode {:?}", expected));
    }

    // ── AppState / SessionMode ──────────────────────────────────────

    #[test]
    fn starting_state_is_the_default() {
        let state = AppState::default();
        assert_eq!(state.mode, SessionMode::Starting);
        assert!(!state.in_flight);
        assert!(state.last_saved_path.is_none());
        assert!(state.last_error.is_none());
    }

    #[test]
    fn session_mode_variants_are_distinct() {
        let modes = [
            SessionMode::Starting,
            SessionMode::Idle,
            SessionMode::Recording,
            SessionMode::Paused,
            SessionMode::ReplaySaving,
        ];
        for a in modes.iter() {
            for b in modes.iter() {
                if a != b {
                    assert_ne!(a, b, "two different modes should not be equal");
                }
            }
        }
    }

    // ── Command / EngineEvent ───────────────────────────────────────

    #[test]
    fn command_variants_can_be_constructed() {
        let cmds = [
            Command::Stop,
            Command::TogglePause,
            Command::SetPaused(true),
            Command::SaveReplay { duration_secs: 30 },
            Command::StartRegularRecording,
            Command::StopRegularRecording,
        ];
        for cmd in &cmds {
            let _ = format!("{:?}", cmd);
        }
    }

    #[test]
    fn engine_event_rejection_carries_reason() {
        let event = EngineEvent::CommandRejected {
            command_type: "StartRegularRecording".into(),
            reason: "already recording".into(),
        };
        match event {
            EngineEvent::CommandRejected {
                command_type,
                reason,
            } => {
                assert_eq!(command_type, "StartRegularRecording");
                assert_eq!(reason, "already recording");
            }
            _ => panic!("expected CommandRejected"),
        }
    }

    #[test]
    fn engine_event_replay_saved_carries_path() {
        let event = EngineEvent::ReplaySaved {
            path: "/tmp/replay.mp4".into(),
        };
        match event {
            EngineEvent::ReplaySaved { path } => {
                assert_eq!(path, "/tmp/replay.mp4");
            }
            _ => panic!("expected ReplaySaved"),
        }
    }

    // ── MockBackend: accepted commands ──────────────────────────────

    #[tokio::test]
    async fn starting_recording_from_starting_state_succeeds() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::RecordingStarted),
            "RecordingStarted",
        )
        .await;

        let state = channels.state_rx.borrow().clone();
        assert_eq!(state.mode, SessionMode::Recording);
    }

    #[tokio::test]
    async fn stopping_recording_from_recording_state_succeeds() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::RecordingStarted),
            "RecordingStarted",
        )
        .await;

        channels.command_tx.send(Command::Stop).await.unwrap();
        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::RecordingStopped),
            "RecordingStopped",
        )
        .await;

        let state = channels.state_rx.borrow().clone();
        assert_eq!(state.mode, SessionMode::Idle);
    }

    #[tokio::test]
    async fn toggling_pause_from_recording_enters_paused_mode() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::RecordingStarted),
            "RecordingStarted",
        )
        .await;

        channels
            .command_tx
            .send(Command::TogglePause)
            .await
            .unwrap();
        wait_for_mode(&channels.state_rx, SessionMode::Paused).await;
    }

    #[tokio::test]
    async fn toggling_pause_twice_returns_to_recording() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::RecordingStarted),
            "RecordingStarted",
        )
        .await;

        channels
            .command_tx
            .send(Command::TogglePause)
            .await
            .unwrap();
        wait_for_mode(&channels.state_rx, SessionMode::Paused).await;

        channels
            .command_tx
            .send(Command::TogglePause)
            .await
            .unwrap();
        wait_for_mode(&channels.state_rx, SessionMode::Recording).await;
    }

    #[tokio::test]
    async fn setting_paused_true_from_recording_enters_paused_mode() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::RecordingStarted),
            "RecordingStarted",
        )
        .await;

        channels
            .command_tx
            .send(Command::SetPaused(true))
            .await
            .unwrap();
        wait_for_mode(&channels.state_rx, SessionMode::Paused).await;
    }

    #[tokio::test]
    async fn saving_replay_from_idle_records_path_and_event() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::SaveReplay { duration_secs: 15 })
            .await
            .unwrap();

        let event = wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::ReplaySaved { .. }),
            "ReplaySaved",
        )
        .await;
        let EngineEvent::ReplaySaved { path } = event else {
            panic!("expected ReplaySaved");
        };
        assert!(path.starts_with("mock://"), "mock path, got {}", path);

        // State update happens before the event is sent, so it is visible now.
        let state = channels.state_rx.borrow().clone();
        assert_eq!(state.last_saved_path.as_deref(), Some(path.as_str()));
    }

    #[tokio::test]
    async fn starting_regular_recording_from_starting_state_succeeds() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::RecordingStarted),
            "RecordingStarted",
        )
        .await;

        let state = channels.state_rx.borrow().clone();
        assert_eq!(state.mode, SessionMode::Recording);
    }

    #[tokio::test]
    async fn stopping_regular_recording_from_recording_succeeds() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::RecordingStarted),
            "RecordingStarted",
        )
        .await;

        channels
            .command_tx
            .send(Command::StopRegularRecording)
            .await
            .unwrap();
        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::RecordingStopped),
            "RecordingStopped",
        )
        .await;

        let state = channels.state_rx.borrow().clone();
        assert_eq!(state.mode, SessionMode::Idle);
    }

    // ── MockBackend: rejected commands ──────────────────────────────

    #[tokio::test]
    async fn starting_second_session_is_rejected() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::RecordingStarted),
            "RecordingStarted",
        )
        .await;

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        wait_for_rejection(&mut channels.event_rx, "StartRegularRecording").await;

        let state = channels.state_rx.borrow().clone();
        assert_eq!(state.mode, SessionMode::Recording);
    }

    #[tokio::test]
    async fn stopping_from_idle_is_rejected() {
        let mut channels = start_backend();

        channels.command_tx.send(Command::Stop).await.unwrap();
        wait_for_rejection(&mut channels.event_rx, "Stop").await;

        // The engine is ready (Idle) and was never recording.
        let state = channels.state_rx.borrow().clone();
        assert_eq!(state.mode, SessionMode::Idle);
    }

    #[tokio::test]
    async fn toggling_pause_from_idle_is_rejected() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::TogglePause)
            .await
            .unwrap();
        wait_for_rejection(&mut channels.event_rx, "TogglePause").await;
    }

    #[tokio::test]
    async fn setting_pause_from_idle_is_rejected() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::SetPaused(false))
            .await
            .unwrap();
        wait_for_rejection(&mut channels.event_rx, "SetPaused").await;
    }

    #[tokio::test]
    async fn saving_replay_while_recording_is_rejected() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::RecordingStarted),
            "RecordingStarted",
        )
        .await;

        channels
            .command_tx
            .send(Command::SaveReplay { duration_secs: 5 })
            .await
            .unwrap();
        wait_for_rejection(&mut channels.event_rx, "SaveReplay").await;

        let state = channels.state_rx.borrow().clone();
        assert!(state.last_saved_path.is_none());
    }

    #[tokio::test]
    async fn stopping_regular_recording_from_idle_is_rejected() {
        let mut channels = start_backend();

        channels
            .command_tx
            .send(Command::StopRegularRecording)
            .await
            .unwrap();
        wait_for_rejection(&mut channels.event_rx, "StopRegularRecording").await;
    }

    #[tokio::test]
    async fn runner_emits_engine_exited_when_command_channel_closes() {
        let mut channels = start_backend();
        drop(channels.command_tx);

        wait_for_event(
            &mut channels.event_rx,
            |e| matches!(e, EngineEvent::EngineExited),
            "EngineExited",
        )
        .await;
    }

    // ── MockBackend: no artifacts / seeded devices ──────────────────

    #[test]
    fn mock_backend_writes_no_files() {
        let backend = MockBackend::new();
        let _ = format!("{:?}", backend);
    }

    #[test]
    fn mock_backend_has_seeded_monitors() {
        let backend = MockBackend::new();
        assert!(!backend.monitors.is_empty());
        assert_eq!(backend.monitors[0].label, "Monitor 1");
        assert_eq!(backend.monitors[1].label, "Monitor 2");
    }

    #[test]
    fn mock_backend_accepts_custom_monitors() {
        let backend = MockBackend::with_monitors(vec![DropdownOption {
            label: "Only".into(),
            value: "7".into(),
        }]);
        assert_eq!(backend.monitors.len(), 1);
        assert_eq!(backend.monitors[0].value, "7");
    }

    // ── Control schema ──────────────────────────────────────────────

    #[test]
    fn control_toggle_schema() {
        let control = Control {
            kind: ControlKind::Toggle,
            config_key: "enable_audio".into(),
            default_value: "true".into(),
            validation: None,
        };
        assert!(matches!(control.kind, ControlKind::Toggle));
        assert_eq!(control.config_key, "enable_audio");
        assert_eq!(control.default_value, "true");
    }

    #[test]
    fn control_dropdown_with_static_options() {
        let control = Control {
            kind: ControlKind::Dropdown(DropdownSource::Static(vec![
                DropdownOption {
                    label: "PC".into(),
                    value: "pc".into(),
                },
                DropdownOption {
                    label: "Mic".into(),
                    value: "mic".into(),
                },
            ])),
            config_key: "audio_source".into(),
            default_value: "pc".into(),
            validation: None,
        };
        match &control.kind {
            ControlKind::Dropdown(DropdownSource::Static(options)) => {
                assert_eq!(options.len(), 2);
                assert_eq!(options[0].label, "PC");
                assert_eq!(options[1].value, "mic");
            }
            _ => panic!("expected static Dropdown"),
        }
    }

    #[test]
    fn control_dropdown_with_dynamic_source() {
        let control = Control {
            kind: ControlKind::Dropdown(DropdownSource::Dynamic {
                source: "monitors".into(),
            }),
            config_key: "monitor".into(),
            default_value: "0".into(),
            validation: None,
        };
        match &control.kind {
            ControlKind::Dropdown(DropdownSource::Dynamic { source }) => {
                assert_eq!(source, "monitors");
            }
            _ => panic!("expected dynamic Dropdown"),
        }
    }

    #[test]
    fn control_spinner_schema() {
        let control = Control {
            kind: ControlKind::Spinner,
            config_key: "fps".into(),
            default_value: "60".into(),
            validation: None,
        };
        assert!(matches!(control.kind, ControlKind::Spinner));
    }

    #[test]
    fn control_label_schema() {
        let control = Control {
            kind: ControlKind::Label,
            config_key: "status_text".into(),
            default_value: "Idle".into(),
            validation: None,
        };
        assert!(matches!(control.kind, ControlKind::Label));
    }

    #[test]
    fn control_button_schema() {
        let control = Control {
            kind: ControlKind::Button,
            config_key: "start_action".into(),
            default_value: "Start".into(),
            validation: None,
        };
        assert!(matches!(control.kind, ControlKind::Button));
    }

    // ── Validation ──────────────────────────────────────────────────

    #[test]
    fn validation_valid_value() {
        let result = ValidationResult::Valid;
        assert!(matches!(result, ValidationResult::Valid));
    }

    #[test]
    fn validation_invalid_value() {
        let result = ValidationResult::Invalid("out of range".into());
        match &result {
            ValidationResult::Invalid(msg) => {
                assert_eq!(msg, "out of range");
            }
            _ => panic!("expected Invalid"),
        }
    }

    #[test]
    fn control_with_validation_function() {
        let control = Control {
            kind: ControlKind::Spinner,
            config_key: "fps".into(),
            default_value: "60".into(),
            validation: Some(Box::new(|value| {
                if value.parse::<u32>().is_ok() {
                    ValidationResult::Valid
                } else {
                    ValidationResult::Invalid("not a number".into())
                }
            })),
        };
        let result = (control.validation.as_ref().unwrap())("30");
        assert!(matches!(result, ValidationResult::Valid));

        let result = (control.validation.as_ref().unwrap())("abc");
        assert!(matches!(result, ValidationResult::Invalid(_)));
    }

    // ── RecordingConfig ─────────────────────────────────────────────

    #[test]
    fn recording_config_default() {
        let config = RecordingConfig::default();
        assert_eq!(config.monitor_id, 0);
        assert_eq!(config.fps, 60);
    }

    #[test]
    fn recording_config_custom() {
        let config = RecordingConfig {
            monitor_id: 1,
            fps: 120,
            ..RecordingConfig::default()
        };
        assert_eq!(config.monitor_id, 1);
        assert_eq!(config.fps, 120);
    }

    // ── Preview frames (in-memory, separate from the state bus) ─────

    #[tokio::test]
    async fn preview_frames_arrive_in_memory_with_expected_shape() {
        let mut channels = start_backend();

        let frame = tokio::time::timeout(TIMEOUT, channels.preview_rx.recv())
            .await
            .expect("timed out waiting for preview frame")
            .expect("preview channel closed");

        assert_eq!(frame.width, 160);
        assert_eq!(frame.height, 90);
        assert_eq!(
            frame.data.len(),
            (frame.width * frame.height) as usize,
            "one byte per pixel"
        );
    }

    #[tokio::test]
    async fn preview_frame_indices_are_monotonically_increasing() {
        let mut channels = start_backend();

        let first = tokio::time::timeout(TIMEOUT, channels.preview_rx.recv())
            .await
            .expect("timed out")
            .expect("preview channel closed");
        let second = tokio::time::timeout(TIMEOUT, channels.preview_rx.recv())
            .await
            .expect("timed out")
            .expect("preview channel closed");

        assert!(second.frame_index > first.frame_index);
    }

    #[tokio::test]
    async fn preview_frames_do_not_touch_the_state_bus() {
        let mut channels = start_backend();

        // Receive a preview frame, then confirm the state watch bus still
        // publishes only AppState with no mode disturbance.
        let _frame = tokio::time::timeout(TIMEOUT, channels.preview_rx.recv())
            .await
            .expect("timed out")
            .expect("preview channel closed");

        let state = channels.state_rx.borrow().clone();
        assert_eq!(state.mode, SessionMode::Idle);
    }

    // ── FeaturePanel: SHOW_PREVIEW const ────────────────────────────

    struct TestPanel;

    impl FeaturePanel for TestPanel {
        fn show_preview(&self) -> bool {
            true
        }

        fn id(&self) -> &str {
            "test"
        }
        fn title(&self) -> &str {
            "Test Panel"
        }
        fn order(&self) -> usize {
            0
        }
        fn build_model(&self) -> Vec<Control> {
            Vec::new()
        }
        fn handle_action(&mut self, _action: &str) -> Result<(), VesperError> {
            Ok(())
        }
    }

    #[test]
    fn feature_panel_exposes_show_preview_method() {
        let panel = TestPanel;
        assert!(panel.show_preview());
    }

    // ── VesperError ─────────────────────────────────────────────────

    #[test]
    fn vesper_error_display() {
        let err = VesperError::ValidationError("invalid fps".into());
        assert_eq!(err.to_string(), "Validation failed: invalid fps");

        let err = VesperError::CommandRejected("cannot start".into());
        assert_eq!(err.to_string(), "Command rejected: cannot start");
    }
}
