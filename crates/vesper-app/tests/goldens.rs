//! Per-panel visual golden tests (M6 — headless renderer-software CI check).
//!
//! Two goldens: CAPTURE (idle, tab 0) and AUDIO (idle, tab 1).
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
//! - `i_slint_backend_testing::send_mouse_click` (behind `internal` feature)
//!   to click the tab button, since `selected-tab` is a private property
//!   on `AppWindow` and cannot be set directly from Rust.

slint::include_modules!();

use slint::{Image, SharedString};
use std::path::{Path, PathBuf};
use std::sync::Once;

/// The directory where golden files are stored (relative to the crate root).
const GOLDENS_DIR: &str = "tests/goldens";
/// Mismatch threshold: < 0.5% pixel mismatch passes; >= 0.5% fails.
const THRESHOLD: f64 = 0.5;

/// One-time platform initializer — the Slint platform is process-global.
static INIT: Once = Once::new();

/// Initialize the headless TestingBackend with the software rasterizer.
///
/// Uses `TestingBackendOptions { mock_time: true, threading: true,
/// renderer_name: Some("software") }` so the embedded software rasterizer
/// renders deterministically without X11/Wayland.
fn ensure_init() {
    INIT.call_once(|| {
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
/// `tab_index` is handled separately via `select_tab` because `selected-tab`
/// is a private property on `AppWindow` and cannot be set from Rust.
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

/// Select the tab by simulating a mouse click on the tab button.
///
/// `selected-tab` is a private property on `AppWindow` (no public setter is
/// generated), so the only way to change it from Rust is to trigger the
/// `clicked` handler on the `TabButton`'s `TouchArea`.
///
/// Tab 0 (CAPTURE) is the default — no action needed.
/// Tab 1 (AUDIO) is at approximately (219, 100) in window coordinates.
fn select_tab(ui: &AppWindow, tab_index: u32) {
    if tab_index == 0 {
        return; // default is already tab 0
    }
    let (x, y) = match tab_index {
        1 => (219.0f32, 100.0f32),
        _ => return,
    };
    let pos = slint::LogicalPosition::new(x, y);
    let window = ui.window();
    window.dispatch_event(slint::platform::WindowEvent::PointerMoved { position: pos });
    window.dispatch_event(slint::platform::WindowEvent::PointerPressed {
        position: pos,
        button: slint::platform::PointerEventButton::Left,
    });
    window.dispatch_event(slint::platform::WindowEvent::PointerReleased {
        position: pos,
        button: slint::platform::PointerEventButton::Left,
    });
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

/// Run one golden test: render, compare or write golden, and return Ok/Err.
fn run_golden_panel(
    panel: &str,
    tab_index: u32,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    ensure_init();

    let ui = AppWindow::new()?;
    ui.show()?;

    set_idle_state(&ui);
    select_tab(&ui, tab_index);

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
        return Ok(());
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
    Ok(())
}

/// Run all golden tests in a single `#[test]` so they share the same thread
/// (the Slint testing platform is process-global and thread-locked).
#[test]
fn all_goldens() {
    ensure_init();

    let mut failures: Vec<String> = Vec::new();

    if let Err(e) = run_golden_panel("capture", 0) {
        failures.push(format!("capture: {e}"));
    }
    if let Err(e) = run_golden_panel("audio", 1) {
        failures.push(format!("audio: {e}"));
    }

    if !failures.is_empty() {
        panic!("golden test(s) failed:\n{}", failures.join("\n"));
    }
}
