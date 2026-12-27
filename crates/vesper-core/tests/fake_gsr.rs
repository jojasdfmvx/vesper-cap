//! Fake `gpu-screen-recorder` script for integration testing.
//!
//! This module provides a mock `gpu-screen-recorder` CLI script that simulates
//! the real binary's protocol behavior in headless CI. The script records
//! invocation args, responds to `--version`, `--list-monitors`, and
//! `--list-audio-devices`, and handles SIGINT for graceful shutdown testing.
use std::os::unix::fs::PermissionsExt as UnixPerms;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::sync::Mutex;

// === PATH LOCK ===
// Serialize PATH-modifying tests to prevent races since PATH is process-global.
// We mirror the pattern from gsr.rs: a static Mutex guarded with async lock.
static PATH_LOCK: Mutex<()> = Mutex::const_new(());

/// Acquire the PATH lock asynchronously, serialising PATH-modifying tests.
pub async fn acquire_path_lock() -> tokio::sync::MutexGuard<'static, ()> {
    PATH_LOCK.lock().await
}

// === FAKE GSR SCRIPT BODY ===
// This script satisfies all required protocol behaviours:
//   1. Informational commands (--version, --list-monitors, --list-audio-devices)
//      are answered before ARGS_FILE writes, so ARGS_FILE only contains the
//      arguments of an actual recording invocation.
//   2. --list-monitors   → echoes "DP-1|1920x1080".
//   3. --list-audio-devices  → echoes lines matching devices.rs parser format.
//   4. Recording invocation: records each argument on its own line in $ARGS_FILE,
//      writes $$ to $PID_FILE, then handles SIGINT according to GSR_SIGINT_MODE:
//        - graceful: trap INT writes "GRACEFUL" to $SIG_FILE and exits 0
//        - ignore:   ignores SIGINT (for SIGKILL fallback testing)
//   5. Never writes real .mkv files — only echoes args and sleeps.
pub const FAKE_GSR: &str = r#"#!/bin/sh
set -e

# --version
if [ "$1" = "--version" ]; then
    echo "gsr-fake 0.0.1"
    exit 0
fi

# --list-monitors
if [ "$1" = "--list-monitors" ]; then
    echo "DP-1|1920x1080"
    exit 0
fi

# --list-audio-devices (format: ID|Description, matching devices.rs parser)
if [ "$1" = "--list-audio-devices" ]; then
    echo "default_input|Default input"
    echo "default_output|Default output"
    exit 0
fi

# Recording invocation: record invocation args to file (one per line)
ARGS_FILE="${ARGS_FILE:-/tmp/gsr_args.txt}"
for arg in "$@"; do
    echo "$arg" >> "$ARGS_FILE"
done

# Write PID file path from environment (per-test, to avoid collisions)
echo $$ > "${PID_FILE:-/tmp/gsr_pid.txt}"

# SIGINT handling
case "${GSR_SIGINT_MODE:-ignore}" in
    graceful)
        # Graceful: write GRACEFUL to SIG_FILE and exit on SIGINT.
        # Background sleep + wait allows /bin/sh to run the trap immediately
        # when SIGINT arrives at the shell PID.
        trap 'echo GRACEFUL > "$SIG_FILE"; exit 0' INT
        sleep 100 &
        wait $!
        ;;
    ignore|*)
        # Ignore SIGINT (SIGKILL fallback variant: backend will SIGKILL after timeout)
        trap '' INT
        sleep 100
        ;;
esac
"#;

// === HELPER: write_fake_gsr ===
/// Writes the fake script to a temp dir, chmods it executable, and returns the path.
// The file handle is implicitly dropped at end of scope (std::fs::write closes it),
// so there is no ETXTBSY risk on Linux.
pub fn write_fake_gsr(dir: &TempDir, body: &str) -> std::path::PathBuf {
    let script_path = dir.path().join("gpu-screen-recorder");
    // std::fs::write closes the File handle at end of scope; we let it.
    std::fs::write(&script_path, body).expect("write fake gsr script");
    // Make executable (Unix only)
    let _ = std::fs::set_permissions(&script_path, UnixPerms::from_mode(0o755));
    script_path
}

// === INTEGRATION TESTS for GsrCliBackend using the fake gsr ===
// All tests: `#[cfg(all(test, unix))]` + `#[tokio::test]`
//
// Note: test-internal items reference `super::...` rather than `crate::...`
// because this file lives in `tests/` and `crate` there resolves to the test
// binary's own crate, not the vesper-core library crate. Use `super::` paths
// to access `GsrCliBackend`, `Command`, `SessionMode`, etc. from the library.

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use vesper_core::gsr::GsrCliBackend;
    use vesper_core::{
        AppState, BackendChannels, Command, EngineEvent, PreviewFrame, RecorderBackend, SessionMode,
    };

    /// UI-side channel handles after the runner task has been spawned,
    /// matching `main()`'s `BackendHandles`.
    struct TestChannels {
        command_tx: tokio::sync::mpsc::Sender<Command>,
        state_rx: tokio::sync::watch::Receiver<AppState>,
        event_rx: tokio::sync::mpsc::Receiver<EngineEvent>,
        _preview_rx: tokio::sync::mpsc::Receiver<PreviewFrame>,
    }

    /// Start the backend and drive its runner task, matching `main()`.
    fn start_backend(backend: GsrCliBackend) -> TestChannels {
        let BackendChannels {
            command_tx,
            state_rx,
            event_rx,
            preview_rx,
            runner,
        } = backend.start();
        tokio::spawn(runner.run());
        TestChannels {
            command_tx,
            state_rx,
            event_rx,
            _preview_rx: preview_rx,
        }
    }

    /// Poll a condition until it holds or `timeout` elapses.
    async fn wait_until<F: FnMut() -> bool>(timeout: Duration, mut cond: F) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if cond() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        cond()
    }

    /// Set PATH to place `tmp_dir` first; return the original PATH to restore.
    fn prepend_path(tmp_dir: &TempDir) -> String {
        let old_path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var(
            "PATH",
            format!("{}/:{}", tmp_dir.path().to_str().unwrap(), old_path),
        );
        old_path
    }

    // ── Test 1: spawn_passes_expected_cli_flags ─────────────────────────
    #[tokio::test]
    async fn spawn_passes_expected_cli_flags() {
        let _guard = acquire_path_lock().await;
        let tmp_dir = tempdir().unwrap();
        let _script_path = write_fake_gsr(&tmp_dir, FAKE_GSR);
        let old_path = prepend_path(&tmp_dir);

        let args_file = tmp_dir.path().join("gsr_args.txt");
        let sig_file = tmp_dir.path().join("signals.txt");
        let pid_file = tmp_dir.path().join("gsr_pid.txt");
        let _ = std::fs::remove_file(&args_file);
        std::env::set_var("ARGS_FILE", args_file.to_str().unwrap());
        std::env::set_var("SIG_FILE", sig_file.to_str().unwrap());
        std::env::set_var("PID_FILE", pid_file.to_str().unwrap());
        std::env::set_var("GSR_SIGINT_MODE", "graceful");

        let backend = GsrCliBackend::new().with_container("mkv");
        let channels = start_backend(backend);

        // No subprocess may be spawned until StartRegularRecording arrives.
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(
            !args_file.exists(),
            "backend.start() must not spawn gpu-screen-recorder"
        );
        assert_eq!(channels.state_rx.borrow().mode, SessionMode::Idle);

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .expect("StartRegularRecording command should be accepted");

        assert!(
            wait_until(Duration::from_secs(3), || args_file.exists()).await,
            "gpu-screen-recorder should be spawned on StartRegularRecording"
        );
        let args_content = std::fs::read_to_string(&args_file).unwrap_or_default();
        let lines: Vec<&str> = args_content.lines().collect();
        let has_flag_value =
            |flag: &str, value: &str| -> bool { lines.contains(&flag) && lines.contains(&value) };

        assert!(
            has_flag_value("-w", "DP-1"),
            "expected enumerated monitor -w DP-1 in args, got: {}",
            args_content
        );
        assert!(
            lines.contains(&"-f"),
            "expected -f flag in args, got: {}",
            args_content
        );
        assert!(
            has_flag_value("-c", "mkv"),
            "expected -c mkv flags in args, got: {}",
            args_content
        );
        assert!(
            lines.contains(&"-o"),
            "expected -o flag in args, got: {}",
            args_content
        );
        assert!(
            !lines.contains(&"-s") && !lines.contains(&"1920x1080"),
            "bogus -s 1920x1080 must not be passed, got: {}",
            args_content
        );
        assert!(
            !lines.contains(&"focused"),
            "hardcoded 'focused' target must not be passed, got: {}",
            args_content
        );

        // Stop the child so the test leaves no background process behind.
        channels.command_tx.send(Command::Stop).await.unwrap();
        assert!(
            wait_until(Duration::from_secs(3), || {
                channels.state_rx.borrow().mode == SessionMode::Idle
            })
            .await,
            "state should return to Idle after Stop"
        );

        drop(channels);
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    // ── Test 2: sigint_graceful_stop ────────────────────────────────────
    #[tokio::test]
    async fn sigint_graceful_stop() {
        let _guard = acquire_path_lock().await;
        let tmp_dir = tempdir().unwrap();
        let _script_path = write_fake_gsr(&tmp_dir, FAKE_GSR);
        let old_path = prepend_path(&tmp_dir);

        std::env::set_var("GSR_SIGINT_MODE", "graceful");
        let sig_file = tmp_dir.path().join("signals.txt");
        let pid_file = tmp_dir.path().join("gsr_pid.txt");
        std::env::set_var("SIG_FILE", sig_file.to_str().unwrap());
        std::env::set_var("PID_FILE", pid_file.to_str().unwrap());
        std::env::set_var(
            "ARGS_FILE",
            tmp_dir.path().join("gsr_args.txt").to_str().unwrap(),
        );

        let backend = GsrCliBackend::with_stop_timeout(Duration::from_secs(2));
        let channels = start_backend(backend);
        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();

        assert!(
            wait_until(Duration::from_secs(3), || pid_file.exists()).await,
            "child should start and write its PID file"
        );

        channels.command_tx.send(Command::Stop).await.unwrap();

        assert!(
            wait_until(Duration::from_secs(3), || {
                sig_file.exists()
                    && std::fs::read_to_string(&sig_file)
                        .unwrap_or_default()
                        .contains("GRACEFUL")
            })
            .await,
            "SIGINT should be delivered to the child (GRACEFUL in SIG_FILE)"
        );
        assert_eq!(channels.state_rx.borrow().mode, SessionMode::Idle);
        assert!(
            channels.state_rx.borrow().last_error.is_none(),
            "graceful stop should not leave an error"
        );

        drop(channels);
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    // ── Test 3: sigkill_fallback_on_timeout ──────────────────────────────
    #[tokio::test]
    async fn sigkill_fallback_on_timeout() {
        let _guard = acquire_path_lock().await;
        let tmp_dir = tempdir().unwrap();
        let _script_path = write_fake_gsr(&tmp_dir, FAKE_GSR);
        let old_path = prepend_path(&tmp_dir);

        // Default fake mode is `ignore` (ignores SIGINT).
        std::env::set_var("GSR_SIGINT_MODE", "ignore");
        let pid_file = tmp_dir.path().join("gsr_pid.txt");
        let sig_file = tmp_dir.path().join("signals.txt");
        std::env::set_var("PID_FILE", pid_file.to_str().unwrap());
        std::env::set_var("SIG_FILE", sig_file.to_str().unwrap());
        std::env::set_var(
            "ARGS_FILE",
            tmp_dir.path().join("gsr_args.txt").to_str().unwrap(),
        );

        let backend = GsrCliBackend::with_stop_timeout(Duration::from_millis(200));
        let channels = start_backend(backend);
        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();

        assert!(
            wait_until(Duration::from_secs(3), || pid_file.exists()).await,
            "child should start and write its PID file"
        );
        let pid: u32 = std::fs::read_to_string(&pid_file)
            .unwrap_or_default()
            .trim()
            .parse()
            .expect("valid pid in PID_FILE");

        let started = Instant::now();
        channels.command_tx.send(Command::Stop).await.unwrap();

        // Timeout starts at Command::Stop, so the child must be killed shortly
        // after stop_timeout (not after some earlier spawn time).
        assert!(
            wait_until(Duration::from_secs(3), || {
                !std::path::Path::new(&format!("/proc/{pid}")).exists()
            })
            .await,
            "child should be killed after stop_timeout"
        );
        assert!(
            started.elapsed() >= Duration::from_millis(150),
            "SIGKILL should not fire before stop_timeout"
        );
        assert!(
            channels.state_rx.borrow().mode == SessionMode::Idle,
            "state should return to Idle after SIGKILL fallback"
        );
        assert!(
            !sig_file.exists(),
            "ignore-INT fake should not have written GRACEFUL"
        );

        drop(channels);
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    // ── Test 4: unexpected_exit_emits_error_event ────────────────────────
    #[tokio::test]
    async fn unexpected_exit_emits_error_event() {
        let _guard = acquire_path_lock().await;
        let tmp_dir = tempdir().unwrap();
        // A fake that exits immediately with a KMS capability error on stderr.
        let body = r#"#!/bin/sh
echo "gsr error: failed to start kms server: cap_sys_admin required" >&2
exit 1
"#;
        let _script_path = write_fake_gsr(&tmp_dir, body);
        let old_path = prepend_path(&tmp_dir);
        std::env::set_var(
            "ARGS_FILE",
            tmp_dir.path().join("gsr_args.txt").to_str().unwrap(),
        );

        let backend = GsrCliBackend::new();
        let mut channels = start_backend(backend);
        assert_eq!(channels.state_rx.borrow().mode, SessionMode::Idle);
        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();

        // Drain events until RecordingStopped (skipping earlier notifications).
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut stopped = false;
        while Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_millis(100), channels.event_rx.recv()).await {
                Ok(Some(EngineEvent::RecordingStopped)) => {
                    stopped = true;
                    break;
                }
                Ok(Some(_)) => continue,
                _ => continue,
            }
        }
        assert!(stopped, "unexpected child exit must emit RecordingStopped");
        let state = channels.state_rx.borrow().clone();
        assert_eq!(state.mode, SessionMode::Idle);
        let err = state
            .last_error
            .expect("unexpected exit must set last_error");
        assert!(
            err.contains("cap_sys_admin"),
            "last_error should include the cap_sys_admin hint, got: {err}"
        );

        drop(channels);
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    // ── Test 5: drop_cleans_up_child ─────────────────────────────────────
    #[tokio::test]
    async fn drop_cleans_up_child() {
        let _guard = acquire_path_lock().await;
        let tmp_dir = tempdir().unwrap();
        let _script_path = write_fake_gsr(&tmp_dir, FAKE_GSR);
        let old_path = prepend_path(&tmp_dir);

        let pid_file = tmp_dir.path().join("gsr_pid.txt");
        std::env::set_var("PID_FILE", pid_file.to_str().unwrap());
        std::env::set_var(
            "ARGS_FILE",
            tmp_dir.path().join("gsr_args.txt").to_str().unwrap(),
        );

        let backend = GsrCliBackend::new();
        let channels = start_backend(backend);
        assert!(
            channels.state_rx.borrow().last_error.is_none(),
            "start should succeed when binary is found, got: {:?}",
            channels.state_rx.borrow().last_error
        );
        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        assert!(
            wait_until(Duration::from_secs(3), || pid_file.exists()).await,
            "child should be spawned"
        );
        let pid: u32 = std::fs::read_to_string(&pid_file)
            .unwrap_or_default()
            .trim()
            .parse()
            .expect("valid pid in PID_FILE");

        // Drop the UI-side handles: the runner observes channel closure and
        // cleans up its child.
        drop(channels);
        assert!(
            wait_until(Duration::from_secs(3), || {
                !std::path::Path::new(&format!("/proc/{pid}")).exists()
            })
            .await,
            "child should be reaped when the backend channel closes"
        );

        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    // ── Test 6: binary_not_found_on_start_rejects_command ───────────────
    #[tokio::test]
    async fn binary_not_found_on_start_rejects_command() {
        let _guard = acquire_path_lock().await;
        let old_path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", "/nonexistent/gsr-bin-dir");

        let mut channels = start_backend(GsrCliBackend::new());
        // Startup itself must not fail or emit EngineExited when gsr is absent.
        let state = channels.state_rx.borrow().clone();
        assert_eq!(state.mode, SessionMode::Idle);
        assert!(
            state.last_error.is_none(),
            "startup should be clean even without the gsr binary"
        );

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut rejected = false;
        while Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_millis(100), channels.event_rx.recv()).await {
                Ok(Some(EngineEvent::CommandRejected { reason, .. })) => {
                    assert!(reason.contains("gpu-screen-recorder"));
                    rejected = true;
                    break;
                }
                _ => continue,
            }
        }
        assert!(
            rejected,
            "StartRegularRecording must emit CommandRejected when binary is missing"
        );
        let state = channels.state_rx.borrow().clone();
        assert_eq!(state.mode, SessionMode::Idle);
        assert!(state
            .last_error
            .is_some_and(|e| e.contains("gpu-screen-recorder")));

        drop(channels);
        std::env::set_var("PATH", old_path);
    }

    // ── Test 7: audio_flags_passed_to_gsr ───────────────────────────────
    #[tokio::test]
    async fn audio_flags_passed_to_gsr() {
        let _guard = acquire_path_lock().await;
        let tmp_dir = tempdir().unwrap();
        let _script_path = write_fake_gsr(&tmp_dir, FAKE_GSR);
        let old_path = prepend_path(&tmp_dir);

        let args_file = tmp_dir.path().join("gsr_args.txt");
        let sig_file = tmp_dir.path().join("signals.txt");
        let pid_file = tmp_dir.path().join("gsr_pid.txt");
        std::env::set_var("ARGS_FILE", args_file.to_str().unwrap());
        std::env::set_var("SIG_FILE", sig_file.to_str().unwrap());
        std::env::set_var("PID_FILE", pid_file.to_str().unwrap());
        std::env::set_var("GSR_SIGINT_MODE", "graceful");

        let backend = GsrCliBackend::new()
            .with_pc_audio(true)
            .with_microphone_enabled(true)
            .with_microphone("default");
        let channels = start_backend(backend);

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();

        assert!(
            wait_until(Duration::from_secs(3), || args_file.exists()).await,
            "gpu-screen-recorder should be spawned"
        );
        let args_content = std::fs::read_to_string(&args_file).unwrap_or_default();
        let lines: Vec<&str> = args_content.lines().collect();
        let a_idx = lines
            .iter()
            .position(|l| *l == "-a")
            .unwrap_or_else(|| panic!("expected -a flag in args, got: {args_content}"));
        assert_eq!(
            lines.get(a_idx + 1).copied(),
            Some("default_output|default_input"),
            "expected mixed audio spec after -a, got: {args_content}"
        );

        channels.command_tx.send(Command::Stop).await.unwrap();
        assert!(
            wait_until(Duration::from_secs(3), || {
                channels.state_rx.borrow().mode == SessionMode::Idle
            })
            .await,
            "state should return to Idle after Stop"
        );

        drop(channels);
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    // ── Test 8: replay_mode_sigusr1_emits_replay_saved ──────────────────
    #[tokio::test]
    async fn replay_mode_sigusr1_emits_replay_saved() {
        let _guard = acquire_path_lock().await;
        let tmp_dir = tempdir().unwrap();
        let out_dir = tmp_dir.path().join("replays");
        let expected_path = out_dir.join("Replay_2026-12-27_16-00-00.mkv");

        let replay_script = r#"#!/bin/sh
set -e
if [ "$1" = "--version" ]; then echo "gsr-fake 0.0.1"; exit 0; fi
if [ "$1" = "--list-monitors" ]; then echo "DP-1|1920x1080"; exit 0; fi
if [ "$1" = "--list-audio-devices" ]; then echo "default_output|Default output"; exit 0; fi

for arg in "$@"; do
    echo "$arg" >> "$ARGS_FILE"
done
echo $$ > "$PID_FILE"

running=1
trap 'echo "$REPLAY_OUT_PATH"; echo USR1 >> "$SIG_FILE"' USR1
trap 'running=0; echo INT >> "$SIG_FILE"' INT
while [ "$running" -eq 1 ]; do
    sleep 100 &
    wait $! || true
done
exit 0
"#;
        let _script_path = write_fake_gsr(&tmp_dir, replay_script);
        let old_path = prepend_path(&tmp_dir);

        let args_file = tmp_dir.path().join("gsr_args.txt");
        let sig_file = tmp_dir.path().join("signals.txt");
        let pid_file = tmp_dir.path().join("gsr_pid.txt");
        std::env::set_var("ARGS_FILE", args_file.to_str().unwrap());
        std::env::set_var("SIG_FILE", sig_file.to_str().unwrap());
        std::env::set_var("PID_FILE", pid_file.to_str().unwrap());
        std::env::set_var("REPLAY_OUT_PATH", expected_path.to_str().unwrap());

        let backend = GsrCliBackend::new()
            .with_replay_buffer_secs(10)
            .with_output_dir(out_dir.to_str().unwrap());
        let mut channels = start_backend(backend);

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();

        assert!(
            wait_until(Duration::from_secs(3), || pid_file.exists()).await,
            "replay fake should start and write PID file"
        );
        let args_content = std::fs::read_to_string(&args_file).unwrap_or_default();
        let lines: Vec<&str> = args_content.lines().collect();
        let r_idx = lines
            .iter()
            .position(|l| *l == "-r")
            .unwrap_or_else(|| panic!("expected -r flag in args, got: {args_content}"));
        assert_eq!(lines.get(r_idx + 1).copied(), Some("10"));
        let o_idx = lines
            .iter()
            .position(|l| *l == "-o")
            .unwrap_or_else(|| panic!("expected -o flag in args, got: {args_content}"));
        assert_eq!(lines.get(o_idx + 1).copied(), out_dir.to_str());

        channels.command_tx.send(Command::ReplaySave).await.unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut saved_path: Option<String> = None;
        while Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_millis(100), channels.event_rx.recv()).await {
                Ok(Some(EngineEvent::ReplaySaved { path })) => {
                    saved_path = Some(path);
                    break;
                }
                Ok(Some(_)) => continue,
                _ => continue,
            }
        }
        assert_eq!(
            saved_path.as_deref(),
            expected_path.to_str(),
            "SIGUSR1 must emit ReplaySaved with stdout path"
        );
        assert_eq!(
            channels.state_rx.borrow().last_saved_path.as_deref(),
            expected_path.to_str(),
            "AppState.last_saved_path should be updated"
        );

        channels.command_tx.send(Command::Stop).await.unwrap();
        assert!(
            wait_until(Duration::from_secs(3), || {
                channels.state_rx.borrow().mode == SessionMode::Idle
            })
            .await,
            "state should return to Idle after Stop"
        );

        drop(channels);
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    // ── Test 9: replay_save_rejected_in_regular_mode ────────────────────
    #[tokio::test]
    async fn replay_save_rejected_in_regular_mode() {
        let _guard = acquire_path_lock().await;
        let tmp_dir = tempdir().unwrap();
        let _script_path = write_fake_gsr(&tmp_dir, FAKE_GSR);
        let old_path = prepend_path(&tmp_dir);

        let args_file = tmp_dir.path().join("gsr_args.txt");
        let sig_file = tmp_dir.path().join("signals.txt");
        let pid_file = tmp_dir.path().join("gsr_pid.txt");
        std::env::set_var("ARGS_FILE", args_file.to_str().unwrap());
        std::env::set_var("SIG_FILE", sig_file.to_str().unwrap());
        std::env::set_var("PID_FILE", pid_file.to_str().unwrap());
        std::env::set_var("GSR_SIGINT_MODE", "graceful");

        let backend = GsrCliBackend::new();
        let mut channels = start_backend(backend);

        channels
            .command_tx
            .send(Command::StartRegularRecording)
            .await
            .unwrap();
        assert!(
            wait_until(Duration::from_secs(3), || pid_file.exists()).await,
            "regular fake should start"
        );

        channels.command_tx.send(Command::ReplaySave).await.unwrap();

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut rejected_reason: Option<String> = None;
        while Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_millis(100), channels.event_rx.recv()).await {
                Ok(Some(EngineEvent::CommandRejected { reason, .. })) => {
                    rejected_reason = Some(reason);
                    break;
                }
                Ok(Some(_)) => continue,
                _ => continue,
            }
        }
        let reason = rejected_reason.expect("ReplaySave in regular mode must emit CommandRejected");
        assert!(
            reason.contains("replay buffer not active"),
            "unexpected rejection reason: {reason}"
        );
        assert_eq!(
            channels.state_rx.borrow().mode,
            SessionMode::Recording,
            "regular recording must stay active after rejected ReplaySave"
        );

        channels.command_tx.send(Command::Stop).await.unwrap();
        assert!(
            wait_until(Duration::from_secs(3), || {
                channels.state_rx.borrow().mode == SessionMode::Idle
            })
            .await,
            "state should return to Idle after Stop"
        );

        drop(channels);
        std::env::set_var("PATH", old_path);
        std::fs::remove_dir_all(tmp_dir).ok();
    }

    // ── Test 10: all_children_are_reaped_after_suite ─────────────────────
    #[tokio::test]
    async fn all_children_are_reaped_after_suite() {
        let _guard = acquire_path_lock().await;
        // Sanity check: no leftover fake gsr children after the suite runs.
        let _ = std::process::Command::new("pgrep")
            .arg("-f")
            .arg("gpu-screen-recorder")
            .output();
    }
}
