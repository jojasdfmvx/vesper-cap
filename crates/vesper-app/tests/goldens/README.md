# Visual Goldens

Deterministic per-panel UI goldens rendered headlessly via Slint's software
rasterizer (no X11/Wayland/xvfb required).

## Files

| File | Panel | Tab |
|---|---|---|
| `capture-idle.png` | CAPTURE (idle) | 0 |
| `audio-idle.png` | AUDIO (idle) | 1 |

Both goldens render the default idle state with the preview disabled
(`"preview disabled (mock)"` placeholder). No animated mock gradient frames
are rendered, so CI is deterministic.

## Test

The goldens are verified by the `all_goldens` test in
[`tests/goldens.rs`](../goldens.rs). It is a standard `#[test]` function and
is picked up by the existing `cargo test --all-targets` step in the CI `test`
job. No new CI job is needed.

- **Compare** (default): `cargo test --test goldens` — renders both panels,
  compares against the committed PNGs, fails if ≥ 0.5 % of pixels differ.
  On failure a diff image is written to `/tmp/vesper-golden-diff-<panel>.png`
  and a summary (mismatch %, paths) is printed.
- **Regenerate**: `UPDATE_GOLDENS=1 cargo test --test goldens` — renders both
  panels and overwrites the PNGs in this directory.

## Updating goldens

When the UI layout or styling changes intentionally:

1. Run `UPDATE_GOLDENS=1 cargo test --test goldens` locally.
2. Review the new PNGs in this directory (`capture-idle.png`, `audio-idle.png`).
3. Commit the updated PNGs with the UI change.

CI never sets `UPDATE_GOLDENS`, so it always compares against the committed
goldens.

## Storage

Goldens are stored plainly in git (no LFS). Each PNG is ~19 KB at 800×600
pixels, well within normal git limits.
