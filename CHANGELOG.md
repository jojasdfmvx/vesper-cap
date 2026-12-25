# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/),
and this project adheres to [Semantic Versioning](https://semver.org/).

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