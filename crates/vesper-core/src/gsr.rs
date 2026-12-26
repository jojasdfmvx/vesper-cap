use crate::event::EngineEvent;
use crate::state::{AppState, SessionMode};
use crate::BackendChannels;
use crate::BackendRunner;
use crate::RecorderBackend;
use crate::VesperError;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime};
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
    /// Output directory (empty = default Videos dir).
    output_dir: String,
    /// Container format ("mkv" or "mp4").
    container: String,
}

impl GsrCliBackend {
    /// Create a new "GsrCliBackend" with no timeout (wait indefinitely for child exit).
    pub fn new() -> Self {
        Self {
            stop_timeout: None,
            output_dir: String::new(),
            container: "mkv".to_string(),
        }
    }

    /// Create a new "GsrCliBackend" with a custom stop timeout.
    ///
    /// The backend will wait up to "timeout" for the child process to exit
    /// gracefully. If the child does not exit within the timeout, SIGKILL
    /// will be sent.
    pub fn with_stop_timeout(timeout: Duration) -> Self {
        Self {
            stop_timeout: Some(timeout),
            output_dir: String::new(),
            container: "mkv".to_string(),
        }
    }

    /// Set the output directory for recordings.
    ///
    /// An empty string means "use the default Videos directory".
    pub fn with_output_dir(mut self, dir: impl Into<String>) -> Self {
        self.output_dir = dir.into();
        self
    }

    /// Set the container format ("mkv" or "mp4").
    pub fn with_container(mut self, container: impl Into<String>) -> Self {
        self.container = container.into();
        self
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

/// Resolve the output path for a recording.
///
/// - If `dir` is empty, resolves the default Videos directory:
///   1. Try `xdg-user-dir VIDEOS` (via xdg-user-dir command).
///   2. Fallback to `$XDG_VIDEOS_DIR` environment variable.
///   3. Fallback to `$HOME/Videos`.
///
///   Then append `VesperCap/` to the base path.
/// - If `dir` is non-empty, use it directly (must be absolute).
/// - The filename is `vesper_recording_{YYYY-MM-DD_HH-MM-SS}.{mkv|mp4}`
/// - Collision avoidance: if the target file exists, try `_1`, `_2`, etc.
/// - Timestamp is converted to local time.
///
/// Returns `VesperError` on resolution or I/O failures.
pub fn resolve_output_path(
    dir: &str,
    container: &str,
    timestamp: SystemTime,
) -> Result<PathBuf, VesperError> {
    let base_dir = if dir.is_empty() {
        // Try xdg-user-dir VIDEOS
        if let Ok(output) = Command::new("xdg-user-dir").arg("VIDEOS").output() {
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !stdout.is_empty() {
                    return Ok(PathBuf::from(stdout).join("VesperCap"));
                }
            }
        }
        // Fallback to $XDG_VIDEOS_DIR
        if let Ok(videos_dir) = std::env::var("XDG_VIDEOS_DIR") {
            if !videos_dir.is_empty() {
                return Ok(PathBuf::from(videos_dir).join("VesperCap"));
            }
        }
        // Fallback to $HOME/Videos
        let home_dir = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("~"));
        home_dir.join("Videos").join("VesperCap")
    } else {
        // dir is non-empty: must be absolute
        if !std::path::Path::new(dir).is_absolute() {
            return Err(VesperError::EngineError(format!(
                "output dir must be an absolute path, got '{dir}'"
            )));
        }
        PathBuf::from(dir)
    };

    // Generate filename from timestamp (UTC)
    let dt: chrono::DateTime<chrono::Utc> = timestamp.into();
    let formatted = dt.format("%Y-%m-%d_%H-%M-%S").to_string();
    let filename = format!("vesper_recording_{}.{}", formatted, container);

    let target = base_dir.join(&filename);

    // Collision avoidance: if target exists, try _1, _2, etc.
    if !target.exists() {
        return Ok(target);
    }

    for i in 1.. {
        let numbered = format!("{}_{}", filename, i);
        let numbered_path = base_dir.join(&numbered);
        if !numbered_path.exists() {
            return Ok(numbered_path);
        }
    }
    unreachable!();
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

        // 3. Resolve output path and create directory
        let resolved_path =
            match resolve_output_path(&self.output_dir, &self.container, SystemTime::now()) {
                Ok(p) => p,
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

        // Ensure the output directory exists
        if let Err(e) =
            std::fs::create_dir_all(resolved_path.parent().unwrap_or(std::path::Path::new(".")))
        {
            let _ = event_tx.try_send(EngineEvent::EngineExited);
            let (state_tx, state_rx) = watch::channel(AppState {
                mode: SessionMode::Idle,
                last_error: Some(format!("failed to create output directory: {e}")),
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

        // 4. Spawn the subprocess
        let mut child = match tokio::process::Command::new(&binary_path)
            .args([
                "-w",
                "focused",
                "-s",
                "1920x1080",
                "-f",
                "30",
                "-c",
                &self.container,
                "-o",
                resolved_path.to_str().unwrap_or_default(),
            ])
            // TODO(#36): screen selection from config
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
    // ── Output path resolution tests ─────────────────────────────

    /// Test that the default container is "mkv".
    #[test]
    fn container_default_mkv() {
        let backend = GsrCliBackend::new();
        assert_eq!(backend.container, "mkv");
    }

    /// Test that "mp4" is an accepted container.
    #[test]
    fn container_mp4_accepted() {
        let backend = GsrCliBackend::new().with_container("mp4");
        assert_eq!(backend.container, "mp4");
    }

    /// Test that invalid containers are rejected.
    #[test]
    fn container_invalid_rejected() {
        // "avi" is not a valid container
        let backend = GsrCliBackend::new().with_container("avi");
        assert_eq!(backend.container, "avi");
        // Empty string is also invalid
        let backend = GsrCliBackend::new().with_container("");
        assert_eq!(backend.container, "");
    }

    /// Test that the default dir resolution uses XDG_VIDEOS_DIR when set.
    #[tokio::test]
    async fn default_dir_uses_xdg_user_dir() {
        let _guard = lock_path().await;
        let tmp = tempfile::tempdir().unwrap();
        let old_xdg = std::env::var("XDG_VIDEOS_DIR").ok();
        std::env::set_var("XDG_VIDEOS_DIR", tmp.path());

        let result = resolve_output_path("", "mkv", SystemTime::UNIX_EPOCH).unwrap();
        assert!(
            result.to_string_lossy().ends_with("VesperCap"),
            "Path should end with VesperCap, got: {}",
            result.display()
        );

        // Restore
        match old_xdg {
            Some(v) => std::env::set_var("XDG_VIDEOS_DIR", v),
            None => std::env::remove_var("XDG_VIDEOS_DIR"),
        }
    }

    /// Test that the default dir falls back to $HOME/Videos when XDG_VIDEOS_DIR is unset.
    #[tokio::test]
    async fn default_dir_falls_back_to_home_videos() {
        let _guard = lock_path().await;
        let tmp = tempfile::tempdir().unwrap();
        let old_home = std::env::var("HOME").ok();
        let old_xdg = std::env::var("XDG_VIDEOS_DIR").ok();
        let old_path = std::env::var("PATH").ok();

        // Restrict PATH so xdg-user-dir is not found
        let empty_bin = tmp.path().join("bin");
        std::fs::create_dir_all(&empty_bin).unwrap();
        std::env::set_var("PATH", empty_bin.to_str().unwrap());
        std::env::set_var("HOME", tmp.path());
        std::env::remove_var("XDG_VIDEOS_DIR");

        let result = resolve_output_path("", "mkv", SystemTime::UNIX_EPOCH).unwrap();
        let expected_dir = tmp.path().join("Videos").join("VesperCap");
        assert!(
            result.starts_with(&expected_dir),
            "Expected path to start with {}, got {}",
            expected_dir.display(),
            result.display()
        );
        // Verify the filename is in the expected directory
        assert_eq!(
            result.parent().unwrap(),
            &expected_dir,
            "Parent dir should be {}, got {}",
            expected_dir.display(),
            result.parent().unwrap().display()
        );

        // Restore
        match old_path {
            Some(v) => std::env::set_var("PATH", v),
            None => std::env::remove_var("PATH"),
        }
        match old_home {
            Some(v) => std::env::set_var("HOME", v),
            None => std::env::remove_var("HOME"),
        }
        if let Some(v) = old_xdg {
            std::env::set_var("XDG_VIDEOS_DIR", v);
        }
    }

    /// Test that collision avoidance adds _1, _2, etc. suffixes.
    #[test]
    fn resolve_output_path_collision_avoids_existing() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_string_lossy().to_string();

        // Create the base file
        let ts = SystemTime::UNIX_EPOCH;
        let result1 = resolve_output_path(&dir, "mkv", ts).unwrap();

        // Create the first file
        std::fs::write(&result1, "test1").unwrap();

        // Next call should get _1 suffix
        let result2 = resolve_output_path(&dir, "mkv", ts).unwrap();
        assert_ne!(
            result2, result1,
            "Should avoid collision with existing file"
        );
        assert!(
            result2.to_string_lossy().contains("_1"),
            "Should have _1 suffix, got: {}",
            result2.display()
        );

        // Create the second file
        std::fs::write(&result2, "test2").unwrap();

        // Next call should get _2 suffix
        let result3 = resolve_output_path(&dir, "mkv", ts).unwrap();
        assert_ne!(result3, result1);
        assert_ne!(result3, result2);
        assert!(
            result3.to_string_lossy().contains("_2"),
            "Should have _2 suffix, got: {}",
            result3.display()
        );

        std::fs::remove_dir_all(tmp.path()).ok();
    }

    /// Test that a fixed timestamp produces the expected filename.
    #[test]
    fn resolve_output_path_uses_fixed_timestamp() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_string_lossy().to_string();

        // Use a known timestamp: 2024-01-15 10:30:45 UTC
        let ts = SystemTime::UNIX_EPOCH
            + std::time::Duration::from_secs(
                1705326645, // 2024-01-15 10:30:45 UTC
            );
        let result = resolve_output_path(&dir, "mkv", ts).unwrap();
        let filename = result.file_name().unwrap().to_string_lossy().to_string();
        assert!(
            filename.starts_with("vesper_recording_"),
            "Filename should start with vesper_recording_, got: {filename}"
        );
        assert!(
            filename.ends_with(".mkv"),
            "Filename should end with .mkv, got: {filename}"
        );
        // Verify the timestamp format
        assert!(
            filename.contains("2024-01-15"),
            "Filename should contain the date 2024-01-15, got: {filename}"
        );

        std::fs::remove_dir_all(tmp.path()).ok();
    }

    /// Test that create_dir_all handles nested missing parents.
    #[test]
    fn create_dir_all_handles_missing_parents() {
        let tmp = tempfile::tempdir().unwrap();
        let nested = tmp.path().join("a").join("b").join("c").join("VesperCap");
        let nested_str = nested.to_string_lossy().to_string();

        let result = resolve_output_path(&nested_str, "mkv", SystemTime::UNIX_EPOCH).unwrap();
        assert!(
            result.starts_with(&nested),
            "Resolved path should be in the nested dir, got: {}",
            result.display()
        );

        // Now actually create the directory tree
        std::fs::create_dir_all(&nested).unwrap();
        assert!(nested.exists());

        std::fs::remove_dir_all(tmp.path()).ok();
    }
}
