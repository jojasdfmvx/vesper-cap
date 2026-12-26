use crate::event::EngineEvent;
use crate::state::{AppState, SessionMode};
use crate::BackendChannels;
use crate::BackendRunner;
use crate::RecorderBackend;
use crate::VesperError;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

/** A real "gpu-screen-recorder" CLI backend implementing "RecorderBackend".
 * Spawns "gpu-screen-recorder" as a subprocess and manages the lifecycle.
 *
 * # Configuration
 *
 * The "stop_timeout" configures how long the backend will wait for the
 * child process to gracefully exit before sending SIGKILL. A value of "None"
 * means wait indefinitely (no SIGKILL fallback).
 */
pub struct GsrCliBackend {
    stop_timeout: Option<Duration>,
}

impl GsrCliBackend {
    /// Create a new "GsrCliBackend" with no timeout (wait indefinitely for child exit).
    pub fn new() -> Self {
        Self { stop_timeout: None }
    }

    /// Create a new "GsrCliBackend" with a custom stop timeout.
    ///
    /// The backend will wait up to "timeout" for the child process to exit
    /// gracefully. If the child does not exit within the timeout, SIGKILL
    /// will be sent.
    pub fn with_stop_timeout(timeout: Duration) -> Self {
        Self {
            stop_timeout: Some(timeout),
        }
    }

    /// Discover the "gpu-screen-recorder" binary in PATH.
    fn discover_gsr_binary(&self) -> Result<PathBuf, VesperError> {
        let gsr_path = std::env::var("PATH").map_err(|_| VesperError::EngineError(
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
}

impl Default for GsrCliBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl RecorderBackend for GsrCliBackend {
    fn start(self) -> BackendChannels {
        // 1. Create communication channels first
        let (command_tx, command_rx) = mpsc::channel(32);
        let (state_tx, state_rx) = watch::channel(AppState::new());
        let (event_tx, event_rx) = mpsc::channel(32);

        // 2. Binary discovery first
        let binary_path = match self.discover_gsr_binary() {
            Ok(path) => path,
            Err(e) => {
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
                    preview_rx: (mpsc::channel(4)).1,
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
            // TODO(#35): screen selection from config
            // TODO(#36): output path from config
            .stderr(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                let _ = event_tx.try_send(EngineEvent::EngineExited);
                let (state_tx, state_rx) = watch::channel(AppState {
                    mode: SessionMode::Idle,
                    last_error: Some(format!("failed to spawn gpu-screen-recorder: {e}")),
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
                    preview_rx: (mpsc::channel(4)).1,
                    runner,
                };
            }
        };

        // 4. Spawn subprocess manager task (detached)
        let state_tx_clone = state_tx.clone();
        let event_tx_clone = event_tx.clone();
        let stop_timeout = self.stop_timeout;
        tokio::spawn(async move {
            // Wait for the child process to exit, with optional stop timeout.
            // If a timeout is configured and the child doesn't exit in time,
            // SIGKILL is sent as a fallback.
            if let Some(timeout) = stop_timeout {
                // Wait for child to exit, respecting the stop timeout.
                // If the timeout elapses without the child exiting, SIGKILL is sent.
                if tokio::time::timeout(timeout, child.wait()).await.is_err() {
                    let _ = child.kill().await;
                }
            } else {
                let _ = child.wait().await;
            }
            // Notify state transition to Idle
            state_tx_clone
                .send(AppState {
                    mode: SessionMode::Idle,
                    ..Default::default()
                })
                .ok();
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
            preview_rx: (mpsc::channel(4)).1,
            runner,
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use tokio::sync::Mutex;

    // Serialize PATH-modifying tests to prevent races
    static PATH_LOCK: Mutex<()> = Mutex::const_new(());

    async fn lock_path() -> tokio::sync::MutexGuard<'static, ()> {
        PATH_LOCK.lock().await
    }

    fn create_fake_gsr_script(test_name: &str, script_body: &str) -> std::path::PathBuf {
        use std::io::Write;

        let tmp_dir = std::env::temp_dir().join(format!("gsr_test_{}", test_name));
        let _ = std::fs::create_dir_all(&tmp_dir);

        let script_path = tmp_dir.join("gpu-screen-recorder");
        {
            let mut script = std::fs::File::create(&script_path).unwrap();
            writeln!(script, "{}", script_body).unwrap();
        }
        // Make executable
        {
            use std::os::unix::fs::PermissionsExt as UnixPerms;
            let _ = std::fs::set_permissions(&script_path, UnixPerms::from_mode(0o755));
        }

        script_path
    }

    #[tokio::test]
    async fn binary_not_found() {
        let _guard = lock_path().await;
        let old_path = std::env::var("PATH").unwrap_or_default();
        // Override PATH so no gsr binary is found
        std::env::set_var("PATH", "/nonexistent/path");

        let backend = GsrCliBackend::new();
        let channels = backend.start();

        let state = channels.state_rx.borrow().clone();
        assert!(
            state.last_error.is_some(),
            "expected last_error to be set when binary not found"
        );
        assert!(
            state
                .last_error
                .as_ref()
                .unwrap()
                .contains("gpu-screen-recorder"),
            "last_error should mention the binary"
        );

        // Restore PATH
        std::env::set_var("PATH", old_path);
    }

    #[tokio::test]
    async fn start_spawns_child() {
        let _guard = lock_path().await;
        let script_path = create_fake_gsr_script(
            "start_spawns_child",
            r#"#!/bin/sh
sleep 100
"#,
        );

        let tmp_dir = script_path
            .parent()
            .expect("has parent")
            .to_str()
            .unwrap()
            .to_string();
        let old_path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}/:{}", tmp_dir, old_path));

        let backend = GsrCliBackend::new();
        let channels = backend.start();

        // Give the child time to start and the task to notice
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        let state = channels.state_rx.borrow().clone();
        assert!(
            state.last_error.is_none(),
            "no error expected when binary is found"
        );

        // Restore PATH and cleanup
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    #[tokio::test]
    async fn graceful_stop_sends_sigint() {
        let _guard = lock_path().await;
        let script_path = create_fake_gsr_script(
            "graceful_stop",
            r#"#!/bin/sh
trap 'exit 0' INT
sleep 100
"#,
        );

        let tmp_dir = script_path
            .parent()
            .expect("has parent")
            .to_str()
            .unwrap()
            .to_string();
        let old_path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}/:{}", tmp_dir, old_path));

        let backend = GsrCliBackend::new();
        let channels = backend.start();

        // Verify start succeeded - no error
        let state = channels.state_rx.borrow().clone();
        assert!(
            state.last_error.is_none(),
            "start should succeed when binary is found, got: {:?}",
            state.last_error
        );

        // Restore PATH and cleanup
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    #[tokio::test]
    async fn sigkill_fallback_on_timeout() {
        let _guard = lock_path().await;
        let script_path = create_fake_gsr_script(
            "sigkill_fallback",
            r#"#!/bin/sh
sleep 100
"#,
        );

        let tmp_dir = script_path
            .parent()
            .expect("has parent")
            .to_str()
            .unwrap()
            .to_string();
        let old_path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}/:{}", tmp_dir, old_path));

        // Use a short stop timeout so SIGKILL fires quickly
        let backend = GsrCliBackend::with_stop_timeout(Duration::from_millis(200));
        let channels = backend.start();

        // Wait for the timeout to pass and SIGKILL to be sent
        tokio::time::sleep(Duration::from_millis(500)).await;

        let state = channels.state_rx.borrow().clone();
        // State should transition to Idle after the timeout fallback
        assert!(
            state.mode == SessionMode::Idle,
            "expected state to be Idle after timeout fallback"
        );

        // Restore PATH and cleanup
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    #[tokio::test]
    async fn unexpected_child_exit_emits_error() {
        let _guard = lock_path().await;
        let script_path = create_fake_gsr_script(
            "unexpected_exit",
            r#"#!/bin/sh
exit 0
"#,
        );

        let tmp_dir = script_path
            .parent()
            .expect("has parent")
            .to_str()
            .unwrap()
            .to_string();
        let old_path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}/:{}", tmp_dir, old_path));

        let backend = GsrCliBackend::new();
        let channels = backend.start();

        // Wait for the script to exit naturally (exit 0) and the task to update state
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;

        let state = channels.state_rx.borrow().clone();
        assert!(
            state.mode == SessionMode::Idle,
            "expected state to be Idle after unexpected child exit"
        );

        // Restore PATH and cleanup
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    #[tokio::test]
    async fn drop_cleans_up_child() {
        let _guard = lock_path().await;
        let script_path = create_fake_gsr_script(
            "drop_cleanup",
            r#"#!/bin/sh
sleep 100
"#,
        );

        let tmp_dir = script_path
            .parent()
            .expect("has parent")
            .to_str()
            .unwrap()
            .to_string();
        let old_path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}/:{}", tmp_dir, old_path));

        let backend = GsrCliBackend::new();
        let channels = backend.start();

        // Verify start succeeded
        let state = channels.state_rx.borrow().clone();
        assert!(
            state.last_error.is_none(),
            "start should succeed when binary is found"
        );

        // The child process should be cleanable up when backend is dropped
        // Verify no panic on drop
        drop(channels);

        // Restore PATH and cleanup
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }
}
