use crate::backend::detect_kms_server_error;
use crate::devices::DeviceOptions;
use crate::event::{Command as EngineCommand, EngineEvent};
use crate::state::{AppState, SessionMode};
use crate::{BackendChannels, BackendRunner, RecorderBackend, VesperError};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::{mpsc, watch};

/// Real `gpu-screen-recorder` CLI backend implementing [`RecorderBackend`].
///
/// Enters [`SessionMode::Idle`] on [`RecorderBackend::start`] without spawning
/// any subprocess. Spawns `gpu-screen-recorder` only when
/// [`EngineCommand::StartRegularRecording`] is received.
/// Live recording options read by [`GsrCliBackend`] when each recording starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GsrRecordingOptions {
    /// Output directory (empty = default Videos dir + `VesperCap/`).
    pub output_dir: String,
    /// Container format (`"mkv"` or `"mp4"`).
    pub container: String,
    /// Target frames per second.
    pub fps: u32,
    /// Capture desktop / PC audio loopback (`default_output`).
    pub pc_audio: bool,
    /// Capture microphone audio input.
    pub microphone_enabled: bool,
    /// Selected microphone device ID (`"default"` maps to `"default_input"`).
    pub microphone: String,
    /// Replay buffer duration in seconds (`0` = regular recording mode).
    pub replay_buffer_secs: u32,
}

impl Default for GsrRecordingOptions {
    fn default() -> Self {
        Self {
            output_dir: String::new(),
            container: "mkv".to_string(),
            fps: 30,
            pc_audio: true,
            microphone_enabled: false,
            microphone: "default_input".to_string(),
            replay_buffer_secs: 0,
        }
    }
}

/// Build the `-a` audio input specification for `gpu-screen-recorder`.
///
/// Multiple sources are joined with `|` so `gpu-screen-recorder` mixes them
/// into a single audio track. Returns `None` when both desktop audio and
/// microphone capture are disabled.
pub fn resolve_audio_spec(
    pc_audio: bool,
    microphone_enabled: bool,
    microphone: &str,
) -> Option<String> {
    let mut sources: Vec<&str> = Vec::new();
    if pc_audio {
        sources.push("default_output");
    }
    if microphone_enabled {
        let trimmed = microphone.trim();
        let mic_id = if trimmed.is_empty() || trimmed == "default" {
            "default_input"
        } else {
            trimmed
        };
        sources.push(mic_id);
    }
    if sources.is_empty() {
        None
    } else {
        Some(sources.join("|"))
    }
}

pub struct GsrCliBackend {
    stop_timeout: Option<Duration>,
    options: Arc<Mutex<GsrRecordingOptions>>,
}

impl GsrCliBackend {
    /// Create a new [`GsrCliBackend`] with no stop timeout (wait indefinitely).
    pub fn new() -> Self {
        Self {
            stop_timeout: None,
            options: Arc::new(Mutex::new(GsrRecordingOptions::default())),
        }
    }

    /// Create a new [`GsrCliBackend`] with a custom stop timeout.
    ///
    /// The timer starts when `Command::Stop` / `StopRegularRecording` sends
    /// `SIGINT`; if the child does not exit in time, `SIGKILL` is sent.
    pub fn with_stop_timeout(timeout: Duration) -> Self {
        Self {
            stop_timeout: Some(timeout),
            options: Arc::new(Mutex::new(GsrRecordingOptions::default())),
        }
    }

    /// Share a live [`GsrRecordingOptions`] handle updated by the UI/config layer.
    pub fn with_shared_options(mut self, options: Arc<Mutex<GsrRecordingOptions>>) -> Self {
        self.options = options;
        self
    }

    /// Set the output directory for recordings (empty = default Videos dir).
    pub fn with_output_dir(self, dir: impl Into<String>) -> Self {
        if let Ok(mut opts) = self.options.lock() {
            opts.output_dir = dir.into();
        }
        self
    }

    /// Set the container format (`"mkv"` or `"mp4"`).
    pub fn with_container(self, container: impl Into<String>) -> Self {
        if let Ok(mut opts) = self.options.lock() {
            opts.container = container.into();
        }
        self
    }

    /// Set the target capture FPS.
    pub fn with_fps(self, fps: u32) -> Self {
        if let Ok(mut opts) = self.options.lock() {
            opts.fps = fps;
        }
        self
    }

    /// Enable or disable desktop / PC audio capture (`default_output`).
    pub fn with_pc_audio(self, enabled: bool) -> Self {
        if let Ok(mut opts) = self.options.lock() {
            opts.pc_audio = enabled;
        }
        self
    }

    /// Enable or disable microphone capture.
    pub fn with_microphone_enabled(self, enabled: bool) -> Self {
        if let Ok(mut opts) = self.options.lock() {
            opts.microphone_enabled = enabled;
        }
        self
    }

    /// Set the microphone device identifier (`"default"` maps to `"default_input"`).
    pub fn with_microphone(self, microphone: impl Into<String>) -> Self {
        if let Ok(mut opts) = self.options.lock() {
            opts.microphone = microphone.into();
        }
        self
    }

    /// Set the replay buffer duration in seconds (`0` = regular recording mode).
    pub fn with_replay_buffer_secs(self, secs: u32) -> Self {
        if let Ok(mut opts) = self.options.lock() {
            opts.replay_buffer_secs = secs;
        }
        self
    }
}

impl Default for GsrCliBackend {
    fn default() -> Self {
        Self::new()
    }
}

/// Discover the native `gpu-screen-recorder` binary in `PATH`.
fn discover_gsr_binary() -> Result<PathBuf, VesperError> {
    let gsr_path = std::env::var("PATH").map_err(|_| {
        VesperError::EngineError(
            "gpu-screen-recorder binary not found in PATH. Install gpu-screen-recorder or use --backend=mock"
                .into(),
        )
    })?;

    for dir in gsr_path.split(':') {
        if dir.is_empty() {
            continue;
        }
        let full_path = std::path::Path::new(dir).join("gpu-screen-recorder");
        if full_path.exists() && full_path.is_file() {
            return Ok(full_path.canonicalize().unwrap_or(full_path));
        }
    }
    Err(VesperError::EngineError(
        "gpu-screen-recorder binary not found in PATH. Install gpu-screen-recorder or use --backend=mock"
            .into(),
    ))
}

/// Resolve the output file path for a recording.
///
/// - If `dir` is empty, resolves the default Videos directory:
///   1. `xdg-user-dir VIDEOS`
///   2. `$XDG_VIDEOS_DIR`
///   3. `$HOME/Videos`
///      (appends `VesperCap/`).
/// - Filename: `vesper_recording_{YYYY-MM-DD_HH-MM-SS}.{container}`
/// - Collision avoidance: appends `_1`, `_2`, ... before the extension.
pub fn resolve_output_path(
    dir: &str,
    container: &str,
    timestamp: SystemTime,
) -> Result<PathBuf, VesperError> {
    let ext = match container.trim().trim_start_matches('.') {
        "" => "mkv",
        other => other,
    };

    let base_dir = if dir.is_empty() {
        let videos_root = Command::new("xdg-user-dir")
            .arg("VIDEOS")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::var("XDG_VIDEOS_DIR")
                    .ok()
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| {
                std::env::var("HOME")
                    .ok()
                    .filter(|s| !s.is_empty())
                    .map(|h| format!("{h}/Videos"))
            })
            .ok_or_else(|| {
                VesperError::EngineError("could not resolve default Videos directory".into())
            })?;
        PathBuf::from(videos_root).join("VesperCap")
    } else {
        PathBuf::from(dir)
    };

    std::fs::create_dir_all(&base_dir).map_err(|e| {
        VesperError::EngineError(format!(
            "failed to create output directory '{}': {e}",
            base_dir.display()
        ))
    })?;

    let dt: chrono::DateTime<chrono::Utc> = timestamp.into();
    let stem = format!("vesper_recording_{}", dt.format("%Y-%m-%d_%H-%M-%S"));
    let first = base_dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return Ok(first);
    }

    for i in 1u32..10_000 {
        let candidate = base_dir.join(format!("{stem}_{i}.{ext}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }

    Err(VesperError::EngineError(
        "could not find a unique output filename after 10000 attempts".into(),
    ))
}

async fn resolve_monitor_target() -> String {
    if let Some(options) = DeviceOptions::enumerate_on_system().await {
        if let Some(first) = options.monitors.into_iter().next() {
            let trimmed = first.label.trim().to_string();
            if !trimmed.is_empty() {
                // `label` may be "VGA-1 (1280x1024)" or "VGA-1" — take the token before whitespace.
                if let Some(name) = trimmed.split_whitespace().next() {
                    return name.to_string();
                }
            }
        }
    }
    "screen".to_string()
}

fn send_sigint(pid: u32) {
    let _ = Command::new("kill")
        .args(["-INT", &pid.to_string()])
        .status();
}

fn send_sigusr1(pid: u32) {
    let _ = Command::new("kill")
        .args(["-USR1", &pid.to_string()])
        .status();
}

/// Build CLI arguments for `gpu-screen-recorder`.
///
/// When `opts.replay_buffer_secs > 0`, launches in replay-buffer mode
/// (`-r <secs> -o <output_dir>`); otherwise launches regular recording
/// (`-o <output_file>`).
pub fn build_gsr_args(target: &str, opts: &GsrRecordingOptions, output_path: &str) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "-w".to_string(),
        target.to_string(),
        "-f".to_string(),
        opts.fps.to_string(),
        "-c".to_string(),
        opts.container.clone(),
    ];
    if let Some(audio_spec) =
        resolve_audio_spec(opts.pc_audio, opts.microphone_enabled, &opts.microphone)
    {
        args.push("-a".to_string());
        args.push(audio_spec);
    }
    if opts.replay_buffer_secs > 0 {
        args.push("-r".to_string());
        args.push(opts.replay_buffer_secs.to_string());
    }
    args.push("-o".to_string());
    args.push(output_path.to_string());
    args
}

fn format_error_with_hint(stderr_tail: &str, fallback: String) -> String {
    if let Some(hint) = detect_kms_server_error(stderr_tail) {
        return hint.to_string();
    }
    let trimmed = stderr_tail.trim();
    if trimmed.is_empty() {
        fallback
    } else {
        trimmed.to_string()
    }
}

async fn stop_child(child: &mut tokio::process::Child, stop_timeout: Option<Duration>) {
    if let Some(pid) = child.id() {
        send_sigint(pid);
    }
    match stop_timeout {
        Some(timeout) => {
            if tokio::time::timeout(timeout, child.wait()).await.is_err() {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
        }
        None => {
            let _ = child.wait().await;
        }
    }
}

async fn run_gsr_lifecycle(
    mut command_rx: mpsc::Receiver<EngineCommand>,
    state_tx: watch::Sender<AppState>,
    event_tx: mpsc::Sender<EngineEvent>,
    stop_timeout: Option<Duration>,
    options: Arc<Mutex<GsrRecordingOptions>>,
) {
    let mut active_child: Option<tokio::process::Child> = None;
    let mut active_replay_mode = false;
    let mut stderr_buf: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));

    loop {
        if let Some(child) = active_child.as_mut() {
            tokio::select! {
                status = child.wait() => {
                    active_child = None;
                    active_replay_mode = false;
                    let tail = stderr_buf.lock().map(|s| s.clone()).unwrap_or_default();
                    let exit_msg = match status {
                        Ok(s) if s.success() => None,
                        Ok(s) => Some(format_error_with_hint(
                            &tail,
                            format!("gpu-screen-recorder exited with status {s}"),
                        )),
                        Err(e) => Some(format_error_with_hint(
                            &tail,
                            format!("gpu-screen-recorder wait error: {e}"),
                        )),
                    };
                    let mut st = state_tx.borrow().clone();
                    st.mode = SessionMode::Idle;
                    st.last_error = exit_msg;
                    let _ = state_tx.send(st);
                    let _ = event_tx.try_send(EngineEvent::RecordingStopped);
                }
                maybe_cmd = command_rx.recv() => {
                    let Some(cmd) = maybe_cmd else {
                        if let Some(mut c) = active_child.take() {
                            stop_child(
                                &mut c,
                                Some(stop_timeout.unwrap_or(Duration::from_millis(200))),
                            )
                            .await;
                        }
                        break;
                    };
                    match cmd {
                        EngineCommand::Stop | EngineCommand::StopRegularRecording => {
                            if let Some(mut c) = active_child.take() {
                                stop_child(&mut c, stop_timeout).await;
                            }
                            active_replay_mode = false;
                            let tail = stderr_buf.lock().map(|s| s.clone()).unwrap_or_default();
                            let mut st = state_tx.borrow().clone();
                            st.mode = SessionMode::Idle;
                            if let Some(hint) = detect_kms_server_error(&tail) {
                                st.last_error = Some(hint.to_string());
                            }
                            let _ = state_tx.send(st);
                            let _ = event_tx.try_send(EngineEvent::RecordingStopped);
                        }
                        EngineCommand::StartRegularRecording => {
                            let _ = event_tx.try_send(EngineEvent::CommandRejected {
                                command_type: "StartRegularRecording".into(),
                                reason: "already recording".into(),
                            });
                        }
                        EngineCommand::TogglePause | EngineCommand::SetPaused(_) => {
                            let _ = event_tx.try_send(EngineEvent::CommandRejected {
                                command_type: "Pause".into(),
                                reason: "pause is not supported by the gsr CLI backend".into(),
                            });
                        }
                        EngineCommand::SaveReplay { .. } | EngineCommand::ReplaySave => {
                            if !active_replay_mode {
                                let _ = event_tx.try_send(EngineEvent::CommandRejected {
                                    command_type: "SaveReplay".into(),
                                    reason: "replay buffer not active (start with --replay-buffer=<secs>)".into(),
                                });
                            } else if let Some(pid) = active_child.as_ref().and_then(|c| c.id()) {
                                tracing::info!(pid, "sending SIGUSR1 to save replay buffer");
                                send_sigusr1(pid);
                            } else {
                                let _ = event_tx.try_send(EngineEvent::CommandRejected {
                                    command_type: "SaveReplay".into(),
                                    reason: "active replay process has no PID".into(),
                                });
                            }
                        }
                    }
                }
            }
        } else {
            let Some(cmd) = command_rx.recv().await else {
                break;
            };
            match cmd {
                EngineCommand::StartRegularRecording => {
                    let binary_path = match discover_gsr_binary() {
                        Ok(p) => p,
                        Err(e) => {
                            let msg = e.to_string();
                            tracing::warn!("{msg}");
                            let mut st = state_tx.borrow().clone();
                            st.mode = SessionMode::Idle;
                            st.last_error = Some(msg.clone());
                            let _ = state_tx.send(st);
                            let _ = event_tx.try_send(EngineEvent::CommandRejected {
                                command_type: "StartRegularRecording".into(),
                                reason: msg,
                            });
                            continue;
                        }
                    };

                    let opts = options.lock().map(|g| g.clone()).unwrap_or_default();

                    let resolved_path = match resolve_output_path(
                        &opts.output_dir,
                        &opts.container,
                        SystemTime::now(),
                    ) {
                        Ok(p) => p,
                        Err(e) => {
                            let msg = e.to_string();
                            tracing::warn!("{msg}");
                            let mut st = state_tx.borrow().clone();
                            st.mode = SessionMode::Idle;
                            st.last_error = Some(msg.clone());
                            let _ = state_tx.send(st);
                            let _ = event_tx.try_send(EngineEvent::CommandRejected {
                                command_type: "StartRegularRecording".into(),
                                reason: msg,
                            });
                            continue;
                        }
                    };

                    let target = resolve_monitor_target().await;
                    let is_replay = opts.replay_buffer_secs > 0;
                    let out_str = if is_replay {
                        resolved_path
                            .parent()
                            .unwrap_or(resolved_path.as_path())
                            .to_string_lossy()
                            .to_string()
                    } else {
                        resolved_path.to_string_lossy().to_string()
                    };
                    let args = build_gsr_args(&target, &opts, &out_str);
                    tracing::info!(binary = %binary_path.display(), args = ?args, replay = is_replay, "spawning gpu-screen-recorder");

                    let mut spawn_cmd = tokio::process::Command::new(&binary_path);
                    spawn_cmd
                        .args(args)
                        .stdout(if is_replay {
                            Stdio::piped()
                        } else {
                            Stdio::null()
                        })
                        .stderr(Stdio::piped())
                        .kill_on_drop(true);

                    match spawn_cmd.spawn() {
                        Ok(mut child) => {
                            active_replay_mode = is_replay;
                            if is_replay {
                                if let Some(stdout) = child.stdout.take() {
                                    let state_tx_out = state_tx.clone();
                                    let event_tx_out = event_tx.clone();
                                    tokio::spawn(async move {
                                        let mut lines = BufReader::new(stdout).lines();
                                        while let Ok(Some(line)) = lines.next_line().await {
                                            let saved = line.trim().to_string();
                                            if saved.is_empty() {
                                                continue;
                                            }
                                            tracing::info!(target: "gsr", path = %saved, "replay buffer saved");
                                            let mut st = state_tx_out.borrow().clone();
                                            st.last_saved_path = Some(saved.clone());
                                            let _ = state_tx_out.send(st);
                                            let _ = event_tx_out
                                                .try_send(EngineEvent::ReplaySaved { path: saved });
                                        }
                                    });
                                }
                            }
                            stderr_buf = Arc::new(Mutex::new(String::new()));
                            if let Some(stderr) = child.stderr.take() {
                                let buf_clone = Arc::clone(&stderr_buf);
                                let state_tx_clone = state_tx.clone();
                                tokio::spawn(async move {
                                    let mut lines = BufReader::new(stderr).lines();
                                    while let Ok(Some(line)) = lines.next_line().await {
                                        tracing::warn!(target: "gsr", "{line}");
                                        if let Ok(mut b) = buf_clone.lock() {
                                            b.push_str(&line);
                                            b.push('\n');
                                        }
                                        if let Some(hint) = detect_kms_server_error(&line) {
                                            let mut st = state_tx_clone.borrow().clone();
                                            st.last_error = Some(hint.to_string());
                                            let _ = state_tx_clone.send(st);
                                        }
                                    }
                                });
                            }
                            active_child = Some(child);
                            let mut st = state_tx.borrow().clone();
                            st.mode = SessionMode::Recording;
                            st.last_error = None;
                            let _ = state_tx.send(st);
                            let _ = event_tx.try_send(EngineEvent::RecordingStarted);
                        }
                        Err(e) => {
                            let msg = format!("failed to spawn gpu-screen-recorder: {e}");
                            tracing::warn!("{msg}");
                            let mut st = state_tx.borrow().clone();
                            st.mode = SessionMode::Idle;
                            st.last_error = Some(msg.clone());
                            let _ = state_tx.send(st);
                            let _ = event_tx.try_send(EngineEvent::CommandRejected {
                                command_type: "StartRegularRecording".into(),
                                reason: msg,
                            });
                        }
                    }
                }
                EngineCommand::Stop | EngineCommand::StopRegularRecording => {
                    // Already idle — no-op.
                }
                EngineCommand::TogglePause | EngineCommand::SetPaused(_) => {
                    let _ = event_tx.try_send(EngineEvent::CommandRejected {
                        command_type: "Pause".into(),
                        reason: "pause is not supported by the gsr CLI backend".into(),
                    });
                }
                EngineCommand::SaveReplay { .. } | EngineCommand::ReplaySave => {
                    let _ = event_tx.try_send(EngineEvent::CommandRejected {
                        command_type: "SaveReplay".into(),
                        reason: "no active replay buffer session".into(),
                    });
                }
            }
        }
    }

    let _ = event_tx.try_send(EngineEvent::EngineExited);
}

impl RecorderBackend for GsrCliBackend {
    fn start(self) -> BackendChannels {
        let (command_tx, command_rx) = mpsc::channel(32);
        let mut initial_state = AppState::new();
        initial_state.mode = SessionMode::Idle;
        let (state_tx, state_rx) = watch::channel(initial_state);
        let (event_tx, event_rx) = mpsc::channel(32);
        let (_preview_tx, preview_rx) = mpsc::channel(4);

        let runner = BackendRunner::with_loop(run_gsr_lifecycle(
            command_rx,
            state_tx,
            event_tx,
            self.stop_timeout,
            self.options,
        ));

        BackendChannels {
            command_tx,
            state_rx,
            event_rx,
            preview_rx,
            runner,
        }
    }
}

#[cfg(test)]
mod audio_tests {
    use super::*;

    #[test]
    fn resolve_audio_spec_variants() {
        assert_eq!(
            resolve_audio_spec(true, false, "default"),
            Some("default_output".to_string())
        );
        assert_eq!(
            resolve_audio_spec(false, true, "default"),
            Some("default_input".to_string())
        );
        assert_eq!(
            resolve_audio_spec(false, true, ""),
            Some("default_input".to_string())
        );
        assert_eq!(
            resolve_audio_spec(false, true, "alsa_input.pci-0000_08_00.4.analog-stereo"),
            Some("alsa_input.pci-0000_08_00.4.analog-stereo".to_string())
        );
        assert_eq!(
            resolve_audio_spec(true, true, "default"),
            Some("default_output|default_input".to_string())
        );
        assert_eq!(
            resolve_audio_spec(true, true, "alsa_input.test"),
            Some("default_output|alsa_input.test".to_string())
        );
        assert_eq!(resolve_audio_spec(false, false, "default"), None);
    }
}

#[cfg(test)]
mod replay_tests {
    use super::*;

    #[test]
    fn build_gsr_args_regular_vs_replay() {
        let mut opts = GsrRecordingOptions::default();
        let regular = build_gsr_args("VGA-1", &opts, "/tmp/out.mkv");
        assert!(regular.contains(&"-o".to_string()));
        assert!(regular.contains(&"/tmp/out.mkv".to_string()));
        assert!(!regular.contains(&"-r".to_string()));

        opts.replay_buffer_secs = 30;
        let replay = build_gsr_args("VGA-1", &opts, "/tmp/replays");
        let r_idx = replay.iter().position(|a| a == "-r").expect("-r missing");
        assert_eq!(replay[r_idx + 1], "30");
        let o_idx = replay.iter().position(|a| a == "-o").expect("-o missing");
        assert_eq!(replay[o_idx + 1], "/tmp/replays");
    }
}
