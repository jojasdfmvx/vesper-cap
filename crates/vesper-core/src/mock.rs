//! Isolated mock recording backend.
//!
//! `MockBackend` simulates state transitions and seeded device options.
//! It writes **no** recording or replay artifacts. Preview frames are
//! in-memory placeholders only and do not travel on the state bus.

use std::thread;
use std::time::Duration;

use crate::VesperError;
use tokio::sync::{mpsc, watch};

use crate::config::DropdownOption;
use crate::event::{Command, EngineEvent};
use crate::state::{AppState, SessionMode};

/// An in-memory mock preview frame.
///
/// Purely synthetic pixel data; nothing is written to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewFrame {
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Monotonically increasing frame counter.
    pub frame_index: u64,
    /// Synthetic pixel bytes (one grayscale byte per pixel).
    pub data: Vec<u8>,
}

/// Communication channels between the UI and the recording backend.
///
/// The UI holds `command_tx`, `state_rx`, `event_rx`, and `preview_rx`.
/// The `runner` contains the internal handles needed to drive the
/// backend's command processing loop.
pub struct BackendChannels {
    /// Send commands to the backend.
    pub command_tx: mpsc::Sender<Command>,
    /// Receive the latest application state.
    pub state_rx: watch::Receiver<AppState>,
    /// Receive one-shot engine events.
    pub event_rx: mpsc::Receiver<EngineEvent>,
    /// Receive in-memory preview frames (about 15 FPS).
    ///
    /// Deliberately separate from the `state_rx` watch bus: preview data
    /// never travels on the state channel.
    pub preview_rx: mpsc::Receiver<PreviewFrame>,
    /// The internal handles for the backend's processing loop.
    pub runner: BackendRunner,
}

/// Internal handles that drive the backend's command processing.
///
/// Call `runner.run()` inside a tokio task to start processing.
pub struct BackendRunner {
    command_rx: mpsc::Receiver<Command>,
    state_tx: watch::Sender<AppState>,
    event_tx: mpsc::Sender<EngineEvent>,
}

impl BackendRunner {
    /// Run the command processing loop.
    pub async fn run(mut self) {
        // The engine is ready: publish Idle before processing commands.
        let mut ready = self.state_tx.borrow().clone();
        ready.mode = SessionMode::Idle;
        let _ = self.state_tx.send(ready);

        loop {
            match self.command_rx.recv().await {
                Some(command) => {
                    handle_command(&command, &self.state_tx, &self.event_tx).await;
                }
                None => {
                    let _ = self.event_tx.send(EngineEvent::EngineExited).await;
                    break;
                }
            }
        }
    }
}

/// Contract for recording backends.
pub trait RecorderBackend: Send {
    /// Start the backend and return communication channels.
    fn start(self) -> BackendChannels;
}

/// A mock recording backend for testing and development.
#[derive(Debug, Clone)]
pub struct MockBackend {
    /// Seeded monitor options.
    pub monitors: Vec<DropdownOption>,
    /// Seeded audio device options.
    pub audio_devices: Vec<DropdownOption>,
}

impl MockBackend {
    /// Create a new MockBackend with default seeded devices.
    pub fn new() -> Self {
        Self {
            monitors: vec![
                DropdownOption {
                    label: "Monitor 1".into(),
                    value: "0".into(),
                },
                DropdownOption {
                    label: "Monitor 2".into(),
                    value: "1".into(),
                },
            ],
            audio_devices: vec![
                DropdownOption {
                    label: "Default Device".into(),
                    value: "default".into(),
                },
                DropdownOption {
                    label: "Microphone Array".into(),
                    value: "mic-array".into(),
                },
            ],
        }
    }

    /// Create a MockBackend with custom seeded monitors.
    pub fn with_monitors(monitors: Vec<DropdownOption>) -> Self {
        Self {
            monitors,
            audio_devices: Self::new().audio_devices,
        }
    }
}

impl Default for MockBackend {
    fn default() -> Self {
        Self::new()
    }
}

/// Frames per second of the mock preview stream.
const PREVIEW_FPS: u64 = 15;
/// Synthetic preview resolution (small by design).
const PREVIEW_WIDTH: u32 = 160;
const PREVIEW_HEIGHT: u32 = 90;

impl RecorderBackend for MockBackend {
    fn start(self) -> BackendChannels {
        let (command_tx, command_rx) = mpsc::channel(32);
        let (state_tx, state_rx) = watch::channel(AppState::new());
        let (event_tx, event_rx) = mpsc::channel(32);
        let (preview_tx, preview_rx) = mpsc::channel(4);

        // Generate preview frames on a plain OS thread at ~15 FPS. The
        // thread exits on its next tick once every receiver is dropped.
        // No tokio runtime features are required for this.
        thread::spawn(move || {
            let interval = Duration::from_millis(1000 / PREVIEW_FPS);
            let mut frame_index: u64 = 0;
            loop {
                thread::sleep(interval);
                let frame = PreviewFrame {
                    width: PREVIEW_WIDTH,
                    height: PREVIEW_HEIGHT,
                    frame_index,
                    data: (0..(PREVIEW_WIDTH * PREVIEW_HEIGHT))
                        .map(|i| {
                            let x = i % PREVIEW_WIDTH;
                            let y = i / PREVIEW_WIDTH;
                            // Shifting gradient: position-dependent + time-dependent
                            let val = (frame_index as u32 + x * 3 + y * 7) % 256;
                            val as u8
                        })
                        .collect(),
                };
                frame_index += 1;
                if preview_tx.blocking_send(frame).is_err() {
                    break;
                }
            }
        });

        let runner = BackendRunner {
            command_rx,
            state_tx,
            event_tx,
        };

        BackendChannels {
            command_tx,
            state_rx,
            event_rx,
            preview_rx,
            runner,
        }
    }
}

/// Process a single command, updating state and emitting events.
async fn handle_command(
    cmd: &Command,
    state_tx: &watch::Sender<AppState>,
    event_tx: &mpsc::Sender<EngineEvent>,
) {
    let current = state_tx.borrow().clone();
    let current_mode = current.mode;

    let (new_state, maybe_event) = match cmd {
        Command::StartRegularRecording => {
            if current_mode == SessionMode::Idle || current_mode == SessionMode::Starting {
                let mut s = current;
                s.mode = SessionMode::Recording;
                (s, Some(EngineEvent::RecordingStarted))
            } else {
                (
                    current,
                    Some(EngineEvent::CommandRejected {
                        command_type: "StartRegularRecording".into(),
                        reason: format!(
                            "cannot start regular recording from mode {:?}",
                            current_mode
                        ),
                    }),
                )
            }
        }
        Command::Stop => {
            if current_mode == SessionMode::Recording || current_mode == SessionMode::Paused {
                let mut s = current;
                s.mode = SessionMode::Idle;
                (s, Some(EngineEvent::RecordingStopped))
            } else {
                (
                    current,
                    Some(EngineEvent::CommandRejected {
                        command_type: "Stop".into(),
                        reason: format!("cannot stop from mode {:?}", current_mode),
                    }),
                )
            }
        }
        Command::TogglePause => {
            if current_mode == SessionMode::Recording {
                let mut s = current;
                s.mode = SessionMode::Paused;
                (s, None)
            } else if current_mode == SessionMode::Paused {
                let mut s = current;
                s.mode = SessionMode::Recording;
                (s, None)
            } else {
                (
                    current,
                    Some(EngineEvent::CommandRejected {
                        command_type: "TogglePause".into(),
                        reason: format!("cannot toggle pause from mode {:?}", current_mode),
                    }),
                )
            }
        }
        Command::SetPaused(paused) => {
            if current_mode == SessionMode::Recording || current_mode == SessionMode::Paused {
                let mut s = current;
                s.mode = if *paused {
                    SessionMode::Paused
                } else {
                    SessionMode::Recording
                };
                (s, None)
            } else {
                (
                    current,
                    Some(EngineEvent::CommandRejected {
                        command_type: "SetPaused".into(),
                        reason: format!("cannot set pause from mode {:?}", current_mode),
                    }),
                )
            }
        }
        Command::SaveReplay { duration_secs } => {
            if current_mode == SessionMode::Idle {
                let path = format!("mock://replay/{}s", duration_secs);
                let mut s = current;
                s.last_saved_path = Some(path.clone());
                (s, Some(EngineEvent::ReplaySaved { path }))
            } else {
                (
                    current,
                    Some(EngineEvent::CommandRejected {
                        command_type: "SaveReplay".into(),
                        reason: format!("cannot save replay from mode {:?}", current_mode),
                    }),
                )
            }
        }
        Command::StopRegularRecording => {
            if current_mode == SessionMode::Recording || current_mode == SessionMode::Paused {
                let mut s = current;
                s.mode = SessionMode::Idle;
                (s, Some(EngineEvent::RecordingStopped))
            } else {
                (
                    current,
                    Some(EngineEvent::CommandRejected {
                        command_type: "StopRegularRecording".into(),
                        reason: format!(
                            "cannot stop regular recording from mode {:?}",
                            current_mode
                        ),
                    }),
                )
            }
        }
        Command::ReplaySave => {
            // Mock replay save: emit ReplaySaved event with a dummy path
            let dummy_path = format!(
                "/tmp/vesper_mock_replay_{}.json",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs()
            );
            (current, Some(EngineEvent::ReplaySaved { path: dummy_path }))
        }
    };

    let _ = state_tx.send(new_state);

    if let Some(event) = maybe_event {
        let _ = event_tx.send(event).await;
    }
}

/// Binary discovery: search PATH for `gpu-screen-recorder`.
fn discover_gsr_binary() -> Result<std::path::PathBuf, VesperError> {
    let gsr_path = std::env::var("PATH")
        .map_err(|_| VesperError::EngineError(
            "gpu-screen-recorder binary not found in PATH. Install gpu-screen-recorder or use --backend=mock".into(),
        ))?;

    for dir in gsr_path.split(":") {
        let full_path = std::path::Path::new(dir).join("gpu-screen-recorder");
        if full_path.exists() && full_path.is_file() {
            return Ok(full_path.canonicalize().unwrap_or(full_path));
        }
    }
    Err(VesperError::EngineError(
        "gpu-screen-recorder binary not found in PATH. Install gpu-screen-recorder or use --backend=mock".into(),
    ))
}

/// A real `gpu-screen-recorder` CLI backend implementing `RecorderBackend`.
pub struct GsrCliBackend;

impl RecorderBackend for GsrCliBackend {
    fn start(self) -> BackendChannels {
        // 1. Create communication channels first
        let (command_tx, command_rx) = mpsc::channel(32);
        let (state_tx, state_rx) = watch::channel(AppState::new());
        let (event_tx, event_rx) = mpsc::channel(32);

        // 2. Binary discovery first
        let binary_path = match discover_gsr_binary() {
            Ok(path) => path,
            Err(e) => {
                // Signal engine exit on binary not found
                let _ = event_tx.try_send(EngineEvent::EngineExited);
                let (state_tx, state_rx) = watch::channel(AppState {
                    mode: SessionMode::Idle,
                    last_error: Some(e.to_string()),
                    ..Default::default()
                });
                let runner = BackendRunner {
                    command_rx,
                    state_tx,
                    event_tx,
                };
                return BackendChannels {
                    command_tx,
                    state_rx,
                    event_rx,
                    preview_rx: mpsc::channel(4).1,
                    runner,
                };
            }
        };

        // 3. Spawn the subprocess
        let mut child = match tokio::process::Command::new(&binary_path)
            .args([
                "-w",
                "focused",
                "-s",
                "1920x1080",
                "-f",
                "30",
                "-o",
                "/tmp/vesper.mkv",
            ])
            .stderr(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(_e) => {
                let runner = BackendRunner {
                    command_rx,
                    state_tx,
                    event_tx,
                };
                return BackendChannels {
                    command_tx,
                    state_rx,
                    event_rx,
                    preview_rx: mpsc::channel(4).1,
                    runner,
                };
            }
        };

        // 4. Spawn subprocess manager task (detached)
        let state_tx_clone = state_tx.clone();
        let event_tx_clone = event_tx.clone();
        tokio::spawn(async move {
            // Wait for the child process to exit
            let _ = child.wait().await;
            // Notify state transition to Idle
            let _ = state_tx_clone.send(AppState {
                mode: SessionMode::Idle,
                ..Default::default()
            });
            // Signal engine exit
            let _ = event_tx_clone.send(EngineEvent::EngineExited).await;
        });

        // 5. Create the command processing runner
        let runner = BackendRunner {
            command_rx,
            state_tx,
            event_tx,
        };

        BackendChannels {
            command_tx,
            state_rx,
            event_rx,
            preview_rx: mpsc::channel(4).1,
            runner,
        }
    }
}
