# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [0.4.0] - 2026-12-28

### Added
- `[replay]` config section: `enabled` (default `false`) and `seconds` (default `30`, valid `2..=86400`) (#59).
- `--replay-buffer=<secs>` startup override that wins over the config file and is not written back; `0` turns replay off (#59).
- Invalid `--replay-buffer` values (out of range or non-numeric) log a warning and fall back to the config file (#59).
- `ReplayPanel` in `vesper-core`: enable toggle and duration presets 15/30/60/120/300 s; non-preset values from the config are kept, not overwritten (#60).
- Replay Buffer tab enabled in the UI, wired to the config and `GsrRecordingOptions`, locked while recording; new `replay-idle.png` golden (#61).

### Notes
- A `config.toml` written by 0.4.0 contains a `[replay]` section that v0.3.0 treats as corrupt (unknown field) and falls back to defaults. Going back to v0.3.0 after running 0.4.0 requires deleting the `[replay]` section from `config.toml`.

## [0.3.0] - 2026-12-27

### Added
- Live audio capture (`-a`) and `VesperConfig` option wiring into `GsrCliBackend` (#50).
- Replay buffer mode (`--replay-buffer=<secs>`, `-r <secs> -o <output_dir>`, `SIGUSR1` save) with `EngineEvent::ReplaySaved` and `CommandRejected` status banner updates (#52).
- `README.md` Replay Buffer usage section (#52).
- Integration tests in `fake_gsr.rs` covering `-a` audio flags, `-r` replay buffer, `SIGUSR1` save path emission, and `ReplaySave` rejection in regular mode (#53).

### Fixed
- Vertically center the `REC` badge in the header layout (#51).
- Disable the `SAVE` button in regular (non-replay) recording mode via `replay-buffer-enabled` (#52).

### Security
- Documented `deny.toml` ignore for upstream transitive advisory `RUSTSEC-2026-0724` (`zbus 5.19.0` via `slint 1.19.1`; no compatible `5.x` patch available yet) (#50).

## [0.2.0] - 2026-12-27

### Added

- Native `GsrCliBackend` adapter around `gpu-screen-recorder` CLI in `crates/vesper-core/src/gsr.rs` (PRs #41, #42, #48)
- Backend selection & fallback (`crates/vesper-core/src/backend.rs`): `--backend=gsr|mock` / `--backend gsr|mock` > `VESPER_BACKEND` > native `PATH` auto-detect; explicit `gsr` missing in `PATH` or invalid `--backend` exits non-zero (PR #46)
- `detect_kms_server_error()` surfacing a `cap_sys_admin` hint for `gsr-kms-server` in the UI banner (PR #46)
- `[output]` config section (`dir`, `container` default `"mkv"`) and timestamped `resolve_output_path()` with `_1`/`_2` collision avoidance (PRs #43, #48)
- Dynamic device enumeration (`crates/vesper-core/src/devices.rs`): `gpu-screen-recorder --list-monitors` / `--list-audio-devices` → `pactl list short sources` → `default`, filtering `.monitor` loopbacks, accepting PipeWire `*_source` names, 5s timeout (PRs #44, #45)
- Integration test harness `crates/vesper-core/tests/fake_gsr.rs` with 7 tests covering lazy spawn, real CLI flags, `SIGINT` graceful stop, `SIGKILL` timeout fallback, drop cleanup, unexpected exit, and missing binary (PRs #47, #48)
- `BackendRunner::with_loop()` so custom backends drive their own async lifecycle loop (PR #48)
- `no live preview (gsr backend)` placeholder and dynamic `STATUS: gsr ...` / `STATUS: mock ...` labels in Slint UI (PR #46)

### Changed

- Canonical `Command::StartRegularRecording` unit variant (no payload); `SAVE` button disabled in UI pending replay support (PR #40)
- `vesper-core` depends on `chrono = "0.4"` and `tracing = "0.1"` (PRs #43, #48)

### Fixed

- `GsrCliBackend::start()` now enters `SessionMode::Idle` and lazy-spawns `gpu-screen-recorder` only on `StartRegularRecording` with real `-w <monitor> -f <fps> -c <container> -o <file>` flags (PR #48)
- `resolve_output_path()` no longer returns the `VesperCap/` directory when `xdg-user-dir VIDEOS` succeeds (PR #48)
- Real `SIGINT` → `stop_timeout` → `SIGKILL` shutdown flow and drop cleanup (PR #48)
- Removed no-op `padding: space-2-px;` from banner `Rectangle` in `crates/vesper-app/ui/main.slint`

## [0.1.0] - 2026-12-25

### Added

- Three-crate workspace, UI Foundation (vesper-app, vesper-core, vesper-config)
- Vesper Gothic default skin + runtime skin loading via `VESPER_SKIN_DIR`
- Schema-driven Capture and Audio panels (5 control kinds: Toggle, Dropdown,
  Spinner, Label, Button)
- MockBackend with Tokio channels + state machine (Idle → Recording → Paused)
- ~15 FPS in-memory mock preview (FRAME_INTERVAL_MS = 33ms)
- REC badge + HH:MM:SS timer + status transitions (mock recording / idle)
- Config persistence (atomic save, corrupt-file recovery, XDG paths)
- Headless software-rendered visual goldens (2 PNGs: capture-idle, audio-idle)
- 76 tests total

### Changed

- CI: gated `system-testing` / `renderer-software` behind `vesper-app/testing`
  feature; goldens target has `required-features = ["testing"]` (PR #29)
- Depinned some `slint = "=1.19.1"` features; `i-slint-backend-testing` dev-dep
  left ungated (never enters production binary)

### Fixed

- No v0.1 regressions (initial release)

### Removed

- No items removed in v0.1

---

## [Unreleased]

- v0.2 transition: `Command::Start` / `Command::StartRegularRecording` mapping to
  gpu-screen-recorder control surface (per research doc §6.2; open question 2)
- Native gpu-screen-recorder adapter (deferred to v0.3+)
- Encoder / Replay Buffer / Gallery panels (deferred)

---

## Link

- [Keep a Changelog](https://keepachangelog.com/)
- [SemVer](https://semver.org/)
- [License](LICENSE) (GPL-3.0-or-later)