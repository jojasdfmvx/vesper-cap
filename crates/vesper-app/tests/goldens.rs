//! Per-panel visual golden tests (M6 — headless renderer-software CI check).
//!
//! Requires the `testing` cargo feature (`cargo test --features testing`);
//! the test target is skipped otherwise via `required-features` in
//! `Cargo.toml`, reinforced by this `cfg` attribute.
//!
//! Three goldens: CAPTURE (tab 0), AUDIO (tab 1) and REPLAY (tab 3), all idle.
//!
//! UPDATE: `UPDATE_GOLDENS=1 cargo test --test goldens`
//! COMPARE: `cargo test --test goldens`
//!
//! Goldens live in `tests/goldens/` as plain PNG (no LFS).
//! See `tests/goldens/README.md` for the workflow.
//!
//! Headless render API used:
//! - `i_slint_backend_testing::TestingBackend` + `TestingBackendOptions`
//!   with `renderer_name: Some("software")` to embed the software rasterizer.
//! - `Component::window().take_snapshot()` → `SharedPixelBuffer<Rgba8Pixel>`.
//! - `vesper_app::fonts::register_bundled_fonts()` so text renders with the
//!   bundled Cinzel/Roboto fonts deterministically on every platform
//!   (no system-font fallback).
//! - Tab selection via `AppWindow::set_selected_tab` (in-out property) — no
//!   synthetic pointer events, no hardcoded coordinates.
#![cfg(feature = "testing")]

slint::include_modules!();

use slint::{Image, SharedString};
use std::path::{Path, PathBuf};
use std::sync::Once;

/// The directory where golden files are stored (relative to the crate root).
const GOLDENS_DIR: &str = "tests/goldens";
/// Mismatch threshold: < 0.5% pixel mismatch passes; >= 0.5% fails.
const THRESHOLD: f64 = 0.5;

/// Minimum expected pixel difference between the two idle goldens.
///
/// The capture and audio idle screens differ at least in the tab-bar
/// highlight (two ~100×56 px buttons plus their labels), which is well over
/// 1% of the 800×600 frame. If the rendered pair ever collapses to ≤ 1%,
/// tab selection has stopped affecting the UI (stale click coordinates,
/// property no longer wired, …) and the "audio" golden is just a copy of
/// the "capture" one.
const MIN_CROSS_PANEL_DIFF: f64 = 0.01;

/// One-time platform initializer — the Slint platform is process-global.
static INIT: Once = Once::new();

/// Initialize the headless TestingBackend with the software rasterizer.
///
/// Uses `TestingBackendOptions { mock_time: true, threading: true,
/// renderer_name: Some("software") }` so the embedded software rasterizer
/// renders deterministically without X11/Wayland.
///
/// Also registers the bundled fonts *before* any window is created, so text
/// rendering does not depend on the host machine's system font collection.
fn ensure_init() {
    INIT.call_once(|| {
        vesper_app::fonts::register_bundled_fonts()
            .expect("failed to register bundled fonts for golden tests");

        slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
            i_slint_backend_testing::TestingBackendOptions {
                mock_time: true,
                threading: true,
                renderer_name: Some("software".into()),
            },
        )))
        .expect("failed to set Slint platform — already initialized?");
    });
}

/// Path to the golden PNG for the given panel name.
fn golden_path(panel: &str) -> PathBuf {
    Path::new(GOLDENS_DIR).join(format!("{panel}-idle.png"))
}

/// Diff image path (written on failure only).
fn diff_path(panel: &str) -> PathBuf {
    Path::new(GOLDENS_DIR).join(format!("{panel}-idle-diff.png"))
}

/// Actual-render image path (written on failure only).
fn actual_path(panel: &str) -> PathBuf {
    Path::new(GOLDENS_DIR).join(format!("{panel}-idle-actual.png"))
}

/// Whether we are in UPDATE_GOLDENS mode.
fn update_mode() -> bool {
    std::env::var("UPDATE_GOLDENS").is_ok_and(|v| v == "1" || v.to_lowercase() == "true")
}

/// Explicitly set the deterministic idle-state properties on `AppWindow`.
///
/// The state watcher (in `main.rs`) does not run in a headless test, so
/// every property must be set here to match the running app's idle state.
///
/// `tab_index` is handled separately via `select_tab`.
fn set_idle_state(ui: &AppWindow) {
    ui.set_recording(false);
    ui.set_status(SharedString::from("STATUS: mock idle"));
    ui.set_recording_time(SharedString::from("00:00:00"));
    ui.set_preview_enabled(false);
    ui.set_preview_image_ready(false);
    ui.set_preview_image(Image::default());
    // Both panels have `show_preview() = true` in the running app's initial state.
    // The preview pane is visible but shows the "preview disabled (mock)" placeholder
    // because `preview_enabled` is `false`.
    ui.set_show_preview(true);
}

/// Deterministically select the tab.
///
/// `selected-tab` is an `in-out` property on `AppWindow`, so Rust code can
/// set it directly — no synthetic pointer events and no hardcoded button
/// coordinates. The running app additionally fires the `tab-selected`
/// callback on click; in the golden test the panel content is empty, so
/// only the tab-bar highlight is relevant to the snapshot.
fn select_tab(ui: &AppWindow, tab_index: i32) {
    ui.set_selected_tab(tab_index);
}

/// Extract raw RGBA8 bytes from a Slint `SharedPixelBuffer`.
fn snapshot_to_rgba8(buf: &slint::SharedPixelBuffer<slint::Rgba8Pixel>) -> (u32, u32, Vec<u8>) {
    let width = buf.width();
    let height = buf.height();
    // `as_bytes` returns a flat R,G,B,A,R,G,B,A,... slice in native endianness.
    let bytes: Vec<u8> = buf.as_bytes().to_vec();
    (width, height, bytes)
}

/// Write RGBA8 bytes to a PNG file.
fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> std::io::Result<()> {
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    Ok(())
}

/// Read a PNG file, returning (width, height, rgba_bytes).
fn read_png(path: &Path) -> Result<(u32, u32, Vec<u8>), Box<dyn std::error::Error + Send + Sync>> {
    let file = std::fs::File::open(path)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    let width = info.width;
    let height = info.height;
    let buf_size = reader.output_buffer_size().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "cannot determine PNG buffer size",
        )
    })?;
    let mut rgba = vec![0u8; buf_size];
    reader.next_frame(&mut rgba)?;
    Ok((width, height, rgba))
}

/// Compare two RGBA8 buffers pixel-by-pixel.
///
/// Returns `(mismatch_fraction, diff_image)`.
/// `diff_image` is the same size as `a`; matching pixels are copied from `a`,
/// mismatched pixels are solid red (255,0,0,255).
fn pixel_mismatch(a: &[u8], b: &[u8]) -> (f64, Vec<u8>) {
    let n = a.len().min(b.len());
    let num_pixels = n / 4;
    let mut mismatch_count = 0usize;
    let mut diff_image = a.to_vec();

    for p in 0..num_pixels {
        let off = p * 4;
        let matches = a[off] == b[off]
            && a[off + 1] == b[off + 1]
            && a[off + 2] == b[off + 2]
            && a[off + 3] == b[off + 3];
        if !matches {
            mismatch_count += 1;
            diff_image[off] = 255;
            diff_image[off + 1] = 0;
            diff_image[off + 2] = 0;
            diff_image[off + 3] = 255;
        }
    }
    (mismatch_count as f64 / num_pixels.max(1) as f64, diff_image)
}

/// Run one golden test: render the panel, compare or write the golden, and
/// return the rendered pixels (so callers can run cross-panel checks).
fn run_golden_panel(
    panel: &str,
    tab_index: i32,
) -> Result<(u32, u32, Vec<u8>), Box<dyn std::error::Error + Send + Sync>> {
    ensure_init();

    let ui = AppWindow::new()?;
    ui.show()?;

    set_idle_state(&ui);
    select_tab(&ui, tab_index);
    // The Replay Buffer panel has no preview pane.
    if panel == "replay" {
        ui.set_show_preview(false);
    }

    // Flush: let the renderer complete a frame before snapshotting.
    ui.window().request_redraw();

    let snapshot = ui.window().take_snapshot()?;
    let (width, height, rgba) = snapshot_to_rgba8(&snapshot);

    let golden = golden_path(panel);
    let update = update_mode();

    if update {
        // Ensure the goldens directory exists.
        if let Some(parent) = golden.parent() {
            std::fs::create_dir_all(parent)?;
        }
        write_png(&golden, width, height, &rgba)?;
        eprintln!(
            "[UPDATE_GOLDENS] wrote {panel} golden: {width} x {height} px, {} bytes",
            rgba.len()
        );
        return Ok((width, height, rgba));
    }

    // Compare mode:
    let (gw, gh, g_rgba) = match read_png(&golden) {
        Ok(data) => data,
        Err(e) => {
            return Err(Box::new(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!(
                    "golden not found at {golden:?} ({e}). \
                     Run `UPDATE_GOLDENS=1 cargo test --test goldens` to generate it."
                ),
            )));
        }
    };

    if width != gw || height != gh {
        let actual = actual_path(panel);
        let diff = diff_path(panel);
        write_png(&actual, width, height, &rgba)?;
        write_png(&diff, width, height, &rgba)?;
        return Err(Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "{panel} size mismatch: rendered {width}x{height} vs golden {gw}x{gh}. \
                 actual saved to {actual:?}, diff to {diff:?}"
            ),
        )));
    }

    let (frac, diff_image) = pixel_mismatch(&rgba, &g_rgba);
    let pct = frac * 100.0;

    if frac >= THRESHOLD / 100.0 {
        let actual = actual_path(panel);
        let diff = diff_path(panel);
        write_png(&actual, width, height, &rgba)?;
        write_png(&diff, width, height, &diff_image)?;
        let msg = format!(
            "{panel} golden mismatch: {pct:.4}% (threshold {THRESHOLD}%), {width}x{height} px. \
             actual at {actual:?}, diff (red pixels = mismatched) at {diff:?}"
        );
        eprintln!("[{panel} FAIL] {msg}");
        return Err(Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            msg,
        )));
    }

    eprintln!("[{panel} PASS] mismatch: {pct:.4}% (threshold {THRESHOLD}%), {width}x{height} px");
    Ok((width, height, rgba))
}

/// Run all golden tests in a single `#[test]` so they share the same thread
/// (the Slint testing platform is process-global and thread-locked).
#[test]
fn all_goldens() {
    ensure_init();

    let mut failures: Vec<String> = Vec::new();

    let capture = match run_golden_panel("capture", 0) {
        Ok(data) => Some(data),
        Err(e) => {
            failures.push(format!("capture: {e}"));
            None
        }
    };
    let audio = match run_golden_panel("audio", 1) {
        Ok(data) => Some(data),
        Err(e) => {
            failures.push(format!("audio: {e}"));
            None
        }
    };

    if let Err(e) = run_golden_panel("replay", 3) {
        failures.push(format!("replay: {e}"));
    }

    // Cross-panel sanity check: the two idle screens must differ by more than
    // MIN_CROSS_PANEL_DIFF (1%) of pixels, driven by the tab-bar highlight.
    // A nearly-identical pair means tab selection stopped changing the UI —
    // the "audio" golden would just be a copy of the "capture" one.
    if let (Some((_, _, cap_px)), Some((_, _, aud_px))) = (&capture, &audio) {
        let (frac, _) = pixel_mismatch(cap_px, aud_px);
        if frac <= MIN_CROSS_PANEL_DIFF {
            failures.push(format!(
                "cross-panel: capture and audio renders differ by only {frac:.2}% of pixels; \
                 expected > {MIN_CROSS_PANEL_DIFF:.0}% — tab selection (set_selected_tab) \
                 likely had no effect"
            ));
        }
    }

    if !failures.is_empty() {
        panic!("golden test(s) failed:\n{}", failures.join("\n"));
    }
}
