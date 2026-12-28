# Vesper Cap

[![Build](https://github.com/jojasdfmvx/vesper-cap/workflows/CI/badge.svg)](https://github.com/jojasdfmvx/vesper-cap/actions)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/License-GPL-3.0-or-later-blue.svg)](https://opensource.org/licenses/GPL-3.0-or-later)

A headless screen-recording orchestrator UI built with Slint, designed for Wayland compositors.

---

## Overview

**Vesper Cap** is a desktop application UI for screen recording control around native
[`gpu-screen-recorder`](https://git.dec05eba.com/gpu-screen-recorder/about/) on Wayland
(with a built-in `MockBackend` for headless development and CI).

### Backend Selection (v0.2)

Priority order:
1. CLI flag: `--backend=gsr|mock` or `--backend gsr|mock`
2. Environment variable: `VESPER_BACKEND=gsr|mock`
3. Auto-detect: uses native `gpu-screen-recorder` if found in `PATH`, otherwise falls back to `mock`.

Explicitly requesting `--backend=gsr` when `gpu-screen-recorder` is missing from `PATH`,
or passing an invalid value, exits with status `1`.

Output files default to `<XDG_VIDEOS_DIR>/VesperCap/vesper_recording_YYYY-MM-DD_HH-MM-SS.mkv`
and can be customized via `[output]` (`dir`, `container`) in `config.toml`.
If `gsr-kms-server` lacks `cap_sys_admin`, Vesper Cap surfaces this setup command in the banner:

```bash
sudo setcap cap_sys_admin+ep '/usr/bin/gsr-kms-server'
```

Verified live on PikaOS 4 / KDE Wayland (`VGA-1 1280x1024`, native `gpu-screen-recorder 5.13.8`,
H.264 `.mkv` validated via `ffprobe`).

The repository is a **three-crate workspace**:

| Crate | Purpose |
|---|---|
| `vesper-app` | Slint UI + binary entry point |
| `vesper-core` | Domain contracts, MockBackend, event pipelines |
| `vesper-config` | TOML persistence, XDG paths, atomic file ops |

---

## Scope v0.1

| Feature | Description |
|---|---|
| **MockBackend** | Tokio mpsc channels + state machine (Idle → Recording → Paused); `SaveReplay` from Idle emits a placeholder URI (`mock://replay/{n}s`) — **no file is written to disk**. |
| **Control kinds** | 5 `ControlKind` variants: `Toggle`, `Dropdown`, `Spinner`, `Label`, `Button` (config-driven in Capture/Audio panels). |
| **REC badge + timer** | `"STATUS: mock recording"` / `"STATUS: mock idle"` string, `HH:MM:SS` elapsed timer (`format_elapsed_hms`). |
| **Default skin** | Vesper Gothic vector assets + `skin.toml`, with runtime override via `VESPER_SKIN_DIR`. |
| **In-memory mock preview** | ~15 FPS grayscale frames; consumer gated by `preview_enabled` config key; frames never persisted to disk. |
| **Config persistence** | Atomic save (temp file + `sync` + rename), corrupt-file recovery (rename backup + defaults + non-fatal diagnostic), `$XDG_CONFIG_HOME/vesper-cap/config.toml` → `~/.config/vesper-cap/config.toml`. |
| **Headless goldens** | Two software-rendered PNGs (`capture-idle.png`, `audio-idle.png`) generated via Slint's software backend; intended for CI visual regression. |
| **Tests** | 76 tests total (see Testing section below). |
| **Known limitations** (detailed below). |

> **Note:** v0.2 adds the real native `gpu-screen-recorder` CLI backend (`GsrCliBackend`)
> alongside `MockBackend`. Live preview on the `gsr` backend is not yet implemented.

---

## Prerequisites

- **Rust toolchain:** `rustup default stable` (the workspace requires stable; CI uses
  `dtolnay/rust-toolchain@stable`).
- **System packages** (from `.github/workflows/ci.yml`):

  ```bash
  sudo apt-get update
  sudo apt-get install -y \
    libfontconfig1-dev \
    libxkbcommon-dev \
    libwayland-dev \
    libudev-dev \
    libgbm-dev \
    libgl1-mesa-dev \
    pkg-config
  ```

---

## Build / Run

```bash
cargo run -p vesper-app --release
```

This compiles the Slint UI with the pinned `slint = "=1.19.1"` and runs the mock
backend. On first run, the Vesper Gothic default skin loads automatically; set
`VESPER_SKIN_DIR` to point at a custom skin directory for runtime override.

---

## Tests

| Command | What it does |
|---|---|
| `cargo test --workspace --all-targets --features vesper-app/testing` | Runs **all** suites including the headless goldens (`all_goldens`). 76 tests pass. |
| `cargo test --workspace --all-targets` (no feature) | Runs all suites **except** the goldens target, which is excluded via `[[test]] required-features = ["testing"]`. |
| `UPDATE_GOLDENS=1 cargo test --features vesper-app/testing --test goldens` | Re-renders goldens and exits; see `crates/vesper-app/tests/goldens/README.md` for details. |

- The goldens test target is **only compiled** when the `testing` feature is active,
  and it requires `required-features = ["testing"]` in `Cargo.toml`. Without the
  feature, the production binary (`cargo build -p vesper-app --release`) contains
  **zero** golden-related code — the `system-testing` and `renderer-software`
  backends are likewise excluded.

### Screenshots (software-rendered)

![capture-idle](crates/vesper-app/tests/goldens/capture-idle.png)
![audio-idle](crates/vesper-app/tests/goldens/audio-idle.png)

> **Note:** These are software-rendered outputs from Slint's femtovg backend. On
> real Wayland compositions with femtovg, minor font hinting / anti-aliasing
> differences are expected.

---

## Configuration

### XDG paths

Config location follows the XDG Base Directory Specification:

- `$XDG_CONFIG_HOME/vesper-cap/config.toml` (default: `~/.config/vesper-cap/config.toml`)

If `XDG_CONFIG_HOME` is unset, the fallback is `$HOME/.config/vesper-cap/config.toml`.

### VESPER_SKIN_DIR runtime override

Set `VESPER_SKIN_DIR` to a directory containing `skin.toml` and asset PNG/SVG files.

- If the directory or `skin.toml` is missing/broken → warning + fall back to embedded
  Vesper Gothic default (hard error only for embedded schema_version != 1).
- Per-asset-slot fallback: if a custom asset file cannot be loaded, the embedded
  default is used (with a warning).
- Per-color-field fallback: if a custom color hex is invalid, the embedded default
  is used (with a warning).
- `[fonts]` in custom skin is **metadata-only** in v0.1; bundled Cinzel/Roboto are
  always used regardless of custom font names.

---

## Known Limitations (v0.1)

| Limitation | Detail |
|---|---|
| **Slint version** | Pinned to `=1.19.1`. Unstable features: `unstable-winit-030`,
  `unstable-fontique-012`. Patch updates require manual review. |
| **Fonts** | The `[fonts]` section in `skin.toml` is **metadata-only** in v0.1; bundled
  Cinzel and Roboto fonts are always used for rendering. |
| **preview_enabled vs show_preview()** | The global `preview_enabled` config key gates the in-memory frame
  consumer; each panel's spec supplies `show_preview()` which controls whether the
  preview section is *displayed* on that tab. Interaction limitation: toggling
  `preview_enabled` does not change which tabs display their preview section, and
  a tab with `show_preview` true will show no frame if the global toggle is off. |
| **KWin Wayland caveats** | Per spike #3: `Window::set_minimized(true)` and
  `WindowHandle::drag_resize_window(SouthEast)` are omitted in v0.1. Header drag
  via `WindowMoveArea` and close via `hide()` + `quit_event_loop()` work
  correctly. No minimize button or CSD resize handle are present. |
| **Slint unstable features** | `unstable-winit-030` and `unstable-fontique-012` are required for
  the winit/Wayland backend and fontique font loading respectively; these are
  considered stable enough for v0.1 but may require review for patch bumps. |

---

## v0.2 Outlook

| Item | Status |
|---|---|
| **GPU-screen-recorder adapter** | Integration of the `gpu-screen-recorder` CLI surface (per
  `docs/research/gpu-screen-recorder-control-protocol.md`); mock backend → real
  recording pipeline. |
| **Command::Start vs Command::StartRegularRecording** | The mock `Command` enum has both `Start` (v0.1 UI record button) and
  `StartRegularRecording` (grounded in the gsr control-surface mapping, §6.2).
  In v0.2, `StartRegularRecording` will likely map to the gsr `StartRegularRecording`
  command for starting a recording session; the mapping of the v0.1 `Start` to the
  real surface remains an open question (see research doc open question 2). |
| **Native capture** | Real video/audio pipeline using gpu-screen-recorder; deferred to v0.3+ |
| **Encoder / Replay Buffer / Gallery panels** | Panels for managing recorded files; v0.2+ |
| **Minimize / CSD resize buttons** | Per #9 spec decision and KWin/Wayland spike #3 findings; may be revisited |

---

## Links

- [LICENSE](LICENSE) (GPL-3.0-or-later)
- [docs/DESIGN.md](docs/DESIGN.md)
- [docs/design/ui-description.md](docs/design/ui-description.md)
- [docs/research/gpu-screen-recorder-control-protocol.md](docs/research/gpu-screen-recorder-control-protocol.md)
- [crates/vesper-app/tests/goldens/README.md](crates/vesper-app/tests/goldens/README.md) (goldens guide)
- [Changelog](CHANGELOG.md)

---

*Generated from the v0.1 release-notes branch. See the git log for full commit history.*

## Replay Buffer

Launch in replay-buffer mode using `--replay-buffer=<secs>` (native `gpu-screen-recorder` backend; single mode per session):

```bash
cargo run -p vesper-app --release -- --backend=gsr --replay-buffer=10
```

- While active, `gpu-screen-recorder` maintains a rolling buffer (`-r <secs>`) and uses the configured output directory (`-o <output_dir>`).
- Click **REC** to start the buffer, wait for at least a few seconds so a keyframe is available, then click **SAVE** to send `SIGUSR1` and save a clip (`Replay_YYYY-MM-DD_HH-MM-SS.<ext>` named by `gpu-screen-recorder`).
- The saved path is reported via `EngineEvent::ReplaySaved` and displayed in the status banner.
- In regular recording mode, the **SAVE** button stays disabled.

The mode can also be set in `config.toml`:

```toml
[replay]
enabled = true
seconds = 30   # 2..=86400
```

`--replay-buffer` overrides the file for that run and is not saved; `0` turns replay off.

The **Replay Buffer** tab sets the same options. They are locked while recording. Changing one replaces the flag for the rest of the run and saves the setting.
