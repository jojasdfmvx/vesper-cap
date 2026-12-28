# Visual Goldens

Deterministic per-panel UI goldens rendered headlessly via Slint's software
rasterizer (no X11/Wayland/xvfb required).

## Files

| File | Panel | Tab |
|---|---|---|
| `capture-idle.png` | CAPTURE (idle) | 0 |
| `audio-idle.png` | AUDIO (idle) | 1 |
| `replay-idle.png` | REPLAY BUFFER (idle, no preview) | 3 |

Capture and Audio render the default idle state with the preview disabled
(`"preview disabled (mock)"` placeholder). No animated mock gradient frames
are rendered, so CI is deterministic.

## Test

The goldens are verified by the `all_goldens` test in
[`tests/goldens.rs`](../goldens.rs). It is a standard `#[test]` function and
is picked up by the existing `cargo test --all-targets` step in the CI `test`
job. No new CI job is needed.

- **Compare** (default): `cargo test --test goldens` — renders all panels,
  compares against the committed PNGs, fails if ≥ 0.5 % of pixels differ.
  On failure an actual-render and a diff image are written to this directory
  as `<panel>-idle-actual.png` and `<panel>-idle-diff.png`, and a summary
  (mismatch %, paths) is printed. The CI `test` job uploads these files as
  the `golden-diffs` artifact when the job fails.
- **Regenerate**: `UPDATE_GOLDENS=1 cargo test --test goldens` — renders all
  panels and overwrites the PNGs in this directory.

## Determinism

The test registers the bundled Cinzel/Roboto fonts via
`vesper_app::fonts::register_bundled_fonts()` with system-font fallback
disabled, so text rendering is identical on any host (dev machine or
CI) and does not depend on installed system fonts. Tab selection uses the
`selected-tab` property directly, not synthetic pointer events.

## Updating goldens

When the UI layout or styling changes intentionally:

1. Run `UPDATE_GOLDENS=1 cargo test --test goldens` locally.
2. Review the new PNGs in this directory (`capture-idle.png`, `audio-idle.png`, `replay-idle.png`).
3. Commit the updated PNGs with the UI change.

CI never sets `UPDATE_GOLDENS`, so it always compares against the committed
goldens.

## Storage

Goldens are stored plainly in git (no LFS). Each PNG is ~19 KB at 800×600
pixels, well within normal git limits.
