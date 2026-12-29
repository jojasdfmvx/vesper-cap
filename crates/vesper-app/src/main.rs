slint::include_modules!();

mod skin;

use skin::{load_skin, parse_hex_color};
use slint::{Model, ModelRc, VecModel};
use std::cell::Cell;
use std::error::Error;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vesper_config::{default_config_path, load as load_config, save as save_config, VesperConfig};
use vesper_core::{
    resolve_backend, AudioPanel, BackendSelection, CapturePanel, Command, DeviceOptions,
    DropdownSource, EngineEvent, FeaturePanel, MockBackend, RecorderBackend, ReplayPanel,
};

/// A fully resolved, renderable panel specification.
///
/// Built once at startup from a [`FeaturePanel`] + [`DeviceOptions`],
/// replacing every `Dynamic` dropdown source with the resolved `Static`
/// option list so the Slint UI can render without knowing about source
/// resolution.
#[derive(Clone, Debug)]
struct PanelSpec {
    /// Tab index in the UI (`FeaturePanel::order`).
    tab: usize,
    title: String,
    show_preview: bool,
    controls: Vec<PanelControl>,
}

impl PanelSpec {
    /// Build a spec from a trait object, resolving dynamic dropdowns.
    fn build(panel: &dyn FeaturePanel, options: &DeviceOptions) -> Self {
        let mut model = panel.build_model();
        for control in &mut model {
            if let vesper_core::ControlKind::Dropdown(DropdownSource::Dynamic { source }) =
                &control.kind
            {
                let resolved = options.options_for(source);
                control.kind = vesper_core::ControlKind::Dropdown(DropdownSource::Static(resolved));
            }
        }
        Self {
            tab: panel.order(),
            title: panel.title().into(),
            show_preview: panel.show_preview(),
            controls: model
                .iter()
                .map(|c| {
                    let kind = match &c.kind {
                        vesper_core::ControlKind::Toggle => "toggle",
                        vesper_core::ControlKind::Dropdown(_) => "dropdown",
                        vesper_core::ControlKind::Spinner => "spinner",
                        vesper_core::ControlKind::Label => "label",
                        vesper_core::ControlKind::Button => "button",
                    };
                    let options =
                        if let vesper_core::ControlKind::Dropdown(DropdownSource::Static(opts)) =
                            &c.kind
                        {
                            opts.iter()
                                .map(|o| DropdownOptionSlint {
                                    label: o.label.clone().into(),
                                    value: o.value.clone().into(),
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                    PanelControl {
                        kind: kind.into(),
                        config_key: c.config_key.clone().into(),
                        label: prettify_key(&c.config_key).into(),
                        default_value: c.default_value.clone().into(),
                        value: c.default_value.clone().into(),
                        options: options.as_slice().into(),
                    }
                })
                .collect(),
        }
    }
}

/// Whether a control belongs to the Replay Buffer panel.
fn is_replay_key(key: &str) -> bool {
    matches!(key, "replay_enabled" | "replay_seconds")
}

/// Sync values as they apply to this session (`--replay-buffer` included).
fn sync_session_values(
    model: &VecModel<PanelControl>,
    cfg: &vesper_config::VesperConfig,
    replay_override: Option<u32>,
) {
    let mut view = cfg.clone();
    view.replay = cfg.replay.with_override(replay_override);
    sync_control_values(model, &view);
}

/// Move one step through dropdown options, wrapping at the ends.
///
/// A numeric value that is not listed (e.g. `45` seconds) moves to the
/// nearest option in the requested direction.
fn step_option(options: &[String], current: &str, forward: bool) -> String {
    let len = options.len();
    if len == 0 {
        return current.to_string();
    }
    if let Some(i) = options.iter().position(|v| v == current) {
        let next = if forward { i + 1 } else { i + len - 1 };
        return options[next % len].clone();
    }
    let number = |v: &String| v.parse::<u32>().ok();
    let nearest = current.parse::<u32>().ok().and_then(|cur| {
        if forward {
            options.iter().find(|v| number(v).is_some_and(|n| n > cur))
        } else {
            options.iter().rfind(|v| number(v).is_some_and(|n| n < cur))
        }
    });
    let wrap = if forward { 0 } else { len - 1 };
    nearest.unwrap_or(&options[wrap]).clone()
}

/// Human-readable label derived from a config key.
fn prettify_key(key: &str) -> String {
    match key {
        "replay_enabled" => return "Enabled".to_string(),
        "replay_seconds" => return "Duration (s)".to_string(),
        _ => {}
    }
    let parts: Vec<&str> = key.split('.').collect();
    let last = parts.last().copied().unwrap_or(key);

    // Special handling for "fps" and "pc_audio"
    if last == "fps" {
        return "FPS".to_string();
    }
    if last == "pc_audio" {
        return "PC Audio".to_string();
    }

    last.split('_')
        .map(|w| {
            let mut chars = w.chars();
            let first = chars
                .next()
                .map(|c| c.to_ascii_uppercase())
                .unwrap_or_default();
            let rest = chars.as_str();
            format!("{first}{rest}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Push config values into the shared control model (and thus the UI).
fn sync_control_values(model: &VecModel<PanelControl>, cfg: &vesper_config::VesperConfig) {
    for i in 0..model.row_count() {
        if let Some(mut row) = model.row_data(i) {
            if let Some(v) = cfg.get_value(&row.config_key) {
                row.value = v.into();
                model.set_row_data(i, row);
            }
        }
    }
}

/// Update every model row whose config key matches, pushing `value` to the UI.
fn set_control_value(model: &VecModel<PanelControl>, key: &str, value: &str) {
    for i in 0..model.row_count() {
        if let Some(mut row) = model.row_data(i) {
            if row.config_key.as_str() == key {
                row.value = value.into();
                model.set_row_data(i, row);
            }
        }
    }
}

/// Communication handles the UI side keeps after the backend tasks are
/// spawned.
struct BackendHandles {
    /// Send commands to the backend runner.
    command_tx: tokio::sync::mpsc::Sender<Command>,
    /// Watch the latest application state.
    state_rx: tokio::sync::watch::Receiver<vesper_core::state::AppState>,
    /// Receive one-shot engine events.
    event_rx: tokio::sync::mpsc::Receiver<EngineEvent>,
    /// Receive in-memory preview frames (~15 FPS).
    preview_rx: tokio::sync::mpsc::Receiver<vesper_core::PreviewFrame>,
}

/// Start the mock backend and spawn its tokio tasks.
///
/// This creates the command/state/event/preview channels, spawns the
/// [`vesper_core::BackendRunner`] command-processing task, and returns the
/// UI-side handles. Preview frames are produced by a plain OS thread inside
/// [`RecorderBackend::start`], so they survive without tokio features.
///
/// Must be called while a tokio runtime context is entered
/// (`Runtime::enter`); `tokio::spawn` panics otherwise.
fn spawn_backend_tasks(backend: MockBackend) -> BackendHandles {
    let channels = backend.start();
    // Detached intentionally: the runner exits on its own when every
    // command sender is dropped (it then emits EngineExited).
    tokio::spawn(channels.runner.run());
    BackendHandles {
        command_tx: channels.command_tx,
        state_rx: channels.state_rx,
        event_rx: channels.event_rx,
        preview_rx: channels.preview_rx,
    }
}

/// Spawn the native `GsrCliBackend` and return its channel handles.
/// Read `--replay-buffer=<secs>`; an invalid value is ignored with a warning.
fn parse_replay_buffer_override() -> Option<u32> {
    let value = std::env::args()
        .skip(1)
        .find_map(|arg| arg.strip_prefix("--replay-buffer=").map(str::to_string))?;
    let parsed = vesper_config::parse_replay_flag(&value);
    match parsed {
        None => tracing::warn!(
            %value,
            "invalid --replay-buffer (use 0 or 2..=3600); using the config file"
        ),
        Some(secs) if secs == vesper_core::config::MAX_REPLAY_SECS => {
            if value.trim().parse::<u32>().unwrap_or(u32::MAX) > secs {
                tracing::warn!(
                    %value,
                    clamped = secs,
                    "--replay-buffer exceeds maximum; clamping to 3600"
                );
            }
        }
        Some(_) => {}
    }
    parsed
}

fn gsr_options_from_config(
    cfg: &vesper_config::VesperConfig,
    replay_override: Option<u32>,
) -> vesper_core::gsr::GsrRecordingOptions {
    vesper_core::gsr::GsrRecordingOptions {
        output_dir: cfg.output.dir.clone(),
        container: cfg.output.container.clone(),
        fps: cfg.recording.fps,
        pc_audio: cfg.audio.pc_audio,
        microphone_enabled: cfg.audio.microphone_enabled,
        microphone: cfg.audio.microphone.clone(),
        replay_buffer_secs: cfg.replay.effective_secs(replay_override),
    }
}

fn spawn_gsr_backend_tasks(backend: vesper_core::gsr::GsrCliBackend) -> BackendHandles {
    let channels = backend.start();
    tokio::spawn(channels.runner.run());
    BackendHandles {
        command_tx: channels.command_tx,
        state_rx: channels.state_rx,
        event_rx: channels.event_rx,
        preview_rx: channels.preview_rx,
    }
}

/// Parse the `--backend` CLI argument from the raw args list.
///
/// Handles both `--backend=gsr` and `--backend gsr` forms. Returns the
/// value string, or `None` if not present.
fn parse_backend_arg(args: &[String]) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--backend" {
            // Space-separated form: next arg is the value.
            return iter.next().cloned();
        } else if let Some(stripped) = arg.strip_prefix("--backend=") {
            // Equals-sign form.
            return Some(stripped.to_string());
        }
    }
    None
}

/// Format elapsed seconds as `HH:MM:SS` with leading zeros (idle: `00:00:00`).
const BANNER_TTL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BannerKind {
    Info,
    Error,
}

#[derive(Debug, Default)]
struct BannerState {
    message: String,
    kind: Option<BannerKind>,
    expires_at: Option<Instant>,
}

impl BannerState {
    /// Set a transient banner message visible for `BANNER_TTL`.
    /// An active (non-expired) `Error` is never overwritten by an `Info` message.
    fn show(&mut self, msg: String, kind: BannerKind, now: Instant) -> String {
        if let Some(exp) = self.expires_at {
            if now >= exp {
                self.clear();
            }
        }
        if kind == BannerKind::Info
            && self.kind == Some(BannerKind::Error)
            && self.expires_at.is_some()
        {
            return self.message.clone();
        }
        self.message = msg;
        self.kind = Some(kind);
        self.expires_at = Some(now + BANNER_TTL);
        self.message.clone()
    }

    /// Return the active banner message, clearing it once expired.
    fn current(&mut self, now: Instant) -> String {
        if let Some(exp) = self.expires_at {
            if now >= exp {
                self.clear();
            }
        }
        self.message.clone()
    }

    fn clear(&mut self) {
        self.message.clear();
        self.kind = None;
        self.expires_at = None;
    }
}

fn format_elapsed_hms(secs: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    // Own a multi-thread tokio runtime for the backend/preview/state tasks.
    // Slint's `ui.run()` drives its own event loop, so we only ENTER the
    // runtime context here (never `block_on` around it) and keep `rt` alive
    // until after `ui.run()` returns.
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let _guard = rt.enter();

    // Load skin (custom via VESPER_SKIN_DIR or embedded default)
    let resolved_skin = load_skin()?;
    let skin = &resolved_skin.toml;
    let images = resolved_skin.images;
    tracing::info!(
        name = %skin.name,
        author = %skin.author,
        license = %skin.license,
        ?resolved_skin.source,
        "skin loaded"
    );

    // Load config
    let config_path = default_config_path();
    let loaded = load_config(&config_path)?;
    let config: VesperConfig = loaded.config;
    if let Some(diagnostic) = loaded.diagnostic {
        tracing::warn!("{}", diagnostic);
    }

    // Register bundled fonts via the fontique shared collection (assets/fonts/)
    vesper_app::fonts::register_bundled_fonts()?;

    // Build panel registry — sorted by order, dropdown sources resolved
    // against live device enumeration. When gsr/pactl discover nothing at
    // all the mock backend's seeded lists are used; any single empty list
    // is filled with a safe default entry (see `DeviceOptions::assemble`).
    let mock = MockBackend::new();
    // `enumerate_on_system` bounds every subprocess by its internal
    // timeout, so a hung gsr/pactl cannot block startup. `rt` is a
    // multi-thread runtime entered above; `block_on` on the main thread
    // (outside any async context) is legal here.
    let device_options = rt
        .block_on(DeviceOptions::enumerate_on_system())
        .unwrap_or_else(|| DeviceOptions::from(&mock));
    tracing::info!(
        monitors = device_options.monitors.len(),
        audio_devices = device_options.audio_devices.len(),
        "device options resolved"
    );
    let panels: Vec<Box<dyn FeaturePanel>> = vec![
        Box::new(CapturePanel),
        Box::new(AudioPanel),
        Box::new(ReplayPanel),
    ];
    let panel_specs: Vec<PanelSpec> = {
        let mut sorted: Vec<_> = panels.iter().collect();
        sorted.sort_by_key(|p| p.order());
        sorted
            .iter()
            .map(|p| PanelSpec::build(p.as_ref(), &device_options))
            .collect()
    };

    // --- Backend selection: CLI arg > VESPER_BACKEND env > default ----------
    // Parse --backend=gsr|mock (and the space form --backend gsr|mock).
    let cli_arg = parse_backend_arg(&std::env::args().collect::<Vec<_>>());
    // Read VESPER_BACKEND environment variable, if set.
    let env_var = std::env::var("VESPER_BACKEND").ok();
    // Check whether the native gpu-screen-recorder binary is in PATH.
    let gsr_available = vesper_core::gsr_in_path();

    // Resolve the backend: CLI > env > default (gsr when found in PATH,
    // otherwise mock + warning). Explicit gsr when unavailable or an
    // invalid value => error + non-zero exit (no silent fallback).
    let resolution = match resolve_backend(cli_arg.as_deref(), env_var.as_deref(), gsr_available) {
        Ok(res) => res,
        Err(e) => {
            eprintln!("vesper-cap: backend selection error: {e}");
            std::process::exit(1);
        }
    };
    tracing::info!(
        selection = ?resolution.selection,
        warning = ?resolution.warning,
        "backend resolved"
    );

    let replay_override = parse_replay_buffer_override();
    let replay_enabled = config.replay.effective_secs(replay_override) > 0;
    let gsr_options_arc = Arc::new(Mutex::new(gsr_options_from_config(
        &config,
        replay_override,
    )));

    // Backend handles depend on the selection. The default fallback to mock
    // (no explicit selection, native gsr absent) logs the warning so the
    // user sees it in the terminal before the window opens.
    let BackendHandles {
        command_tx,
        state_rx,
        event_rx,
        preview_rx,
    } = match resolution.selection {
        BackendSelection::Mock => {
            if let Some(warning) = resolution.warning {
                tracing::warn!("{warning}");
            }
            spawn_backend_tasks(mock)
        }
        BackendSelection::Gsr => spawn_gsr_backend_tasks(
            vesper_core::gsr::GsrCliBackend::new()
                .with_shared_options(Arc::clone(&gsr_options_arc)),
        ),
    };
    // Re-bind mock (if unused above) so it can be dropped cleanly.
    let _ = mock;

    let panels_arc = Rc::new(panel_specs);
    let config_arc = Arc::new(Mutex::new(config));
    let config_path_arc = Arc::new(config_path);

    // Tracing span for window creation
    let _window_span = tracing::span!(tracing::Level::INFO, "window_creation", app = "vesper-cap");
    let _enter = _window_span.enter();

    let ui = AppWindow::new()?;
    // Set the gsr preview placeholder gate based on the resolved backend.
    ui.set_use_gsr_backend(resolution.selection == BackendSelection::Gsr);

    // Apply skin colors/metrics/images to the Slint UI
    let canvas_hex = parse_hex_color(&skin.colors.canvas)?;
    ui.set_canvas_color(slint::Color::from_argb_u8(
        canvas_hex.0,
        canvas_hex.1,
        canvas_hex.2,
        canvas_hex.3,
    ));
    let surface_hex = parse_hex_color(&skin.colors.surface)?;
    ui.set_surface_color(slint::Color::from_argb_u8(
        surface_hex.0,
        surface_hex.1,
        surface_hex.2,
        surface_hex.3,
    ));
    let surface_raised_hex = parse_hex_color(&skin.colors.surface_raised)?;
    ui.set_surface_raised_color(slint::Color::from_argb_u8(
        surface_raised_hex.0,
        surface_raised_hex.1,
        surface_raised_hex.2,
        surface_raised_hex.3,
    ));
    let border_subtle_hex = parse_hex_color(&skin.colors.border_subtle)?;
    ui.set_border_subtle_color(slint::Color::from_argb_u8(
        border_subtle_hex.0,
        border_subtle_hex.1,
        border_subtle_hex.2,
        border_subtle_hex.3,
    ));
    let frame_steel_hex = parse_hex_color(&skin.colors.frame_steel)?;
    ui.set_frame_steel_color(slint::Color::from_argb_u8(
        frame_steel_hex.0,
        frame_steel_hex.1,
        frame_steel_hex.2,
        frame_steel_hex.3,
    ));
    let text_primary_hex = parse_hex_color(&skin.colors.text_primary)?;
    ui.set_text_primary_color(slint::Color::from_argb_u8(
        text_primary_hex.0,
        text_primary_hex.1,
        text_primary_hex.2,
        text_primary_hex.3,
    ));
    let text_secondary_hex = parse_hex_color(&skin.colors.text_secondary)?;
    ui.set_text_secondary_color(slint::Color::from_argb_u8(
        text_secondary_hex.0,
        text_secondary_hex.1,
        text_secondary_hex.2,
        text_secondary_hex.3,
    ));
    let text_disabled_hex = parse_hex_color(&skin.colors.text_disabled)?;
    ui.set_text_disabled_color(slint::Color::from_argb_u8(
        text_disabled_hex.0,
        text_disabled_hex.1,
        text_disabled_hex.2,
        text_disabled_hex.3,
    ));
    let accent_crimson_hex = parse_hex_color(&skin.colors.accent_crimson)?;
    ui.set_accent_crimson_color(slint::Color::from_argb_u8(
        accent_crimson_hex.0,
        accent_crimson_hex.1,
        accent_crimson_hex.2,
        accent_crimson_hex.3,
    ));
    let accent_crimson_strong_hex = parse_hex_color(&skin.colors.accent_crimson_strong)?;
    ui.set_accent_crimson_strong_color(slint::Color::from_argb_u8(
        accent_crimson_strong_hex.0,
        accent_crimson_strong_hex.1,
        accent_crimson_strong_hex.2,
        accent_crimson_strong_hex.3,
    ));

    ui.set_space_4_px(skin.metrics.space_4_px as f32);
    ui.set_space_2_px(skin.metrics.space_2_px as f32);
    ui.set_row_radius_px(skin.metrics.row_radius_px as f32);
    ui.set_separator_width_px(skin.metrics.separator_width_px as f32);
    ui.set_divider_ornament_width_px(skin.metrics.divider_ornament_width_px as f32);
    ui.set_divider_ornament_height_px(skin.metrics.divider_ornament_height_px as f32);
    ui.set_frame_inset_left(skin.metrics.canvas_inset_left_px as f32);
    ui.set_frame_inset_top(skin.metrics.canvas_inset_top_px as f32);
    ui.set_frame_inset_right(skin.metrics.canvas_inset_right_px as f32);
    ui.set_frame_inset_bottom(skin.metrics.canvas_inset_bottom_px as f32);

    ui.set_frame_image(images.get("frame_9slice").cloned().unwrap_or_default());
    ui.set_preview_frame_image(images.get("preview_frame").cloned().unwrap_or_default());
    ui.set_divider_ornament_image(images.get("divider_ornament").cloned().unwrap_or_default());

    // Preview frame metrics (per-side 9-slice insets from skin)
    ui.set_preview_inset_left(skin.metrics.preview_frame_slice_left_px as f32);
    ui.set_preview_inset_top(skin.metrics.preview_frame_slice_top_px as f32);
    ui.set_preview_inset_right(skin.metrics.preview_frame_slice_right_px as f32);
    ui.set_preview_inset_bottom(skin.metrics.preview_frame_slice_bottom_px as f32);
    ui.set_preview_radius_px(skin.metrics.preview_radius_px as f32);

    let ui_handle = ui.as_weak();
    let ui_handle_tab = ui_handle.clone();

    // Initialize with the first panel's spec, backed by a shared editable model
    let init_spec = &panels_arc[0];
    let controls_model = Rc::new(VecModel::from(init_spec.controls.clone()));
    ui.set_panel_controls(ModelRc::from(controls_model.clone()));
    ui.set_panel_title(init_spec.title.clone().into());
    ui.set_show_preview(init_spec.show_preview);

    // Sync all control values from config
    {
        let cfg = config_arc.lock().unwrap();
        sync_control_values(&controls_model, &cfg);
    }

    // Determine initial preview_enabled (config value, falling back to panel spec)
    // and create a shared AtomicBool to gate the preview consumer task.
    let initial_preview_enabled = {
        let cfg = config_arc.lock().unwrap();
        cfg.get_value("preview_enabled")
            .map(|val| val == "true" || val == "1" || val == "on")
            .unwrap_or(init_spec.show_preview)
    };
    ui.set_preview_enabled(initial_preview_enabled);
    let preview_enabled_flag = Arc::new(AtomicBool::new(initial_preview_enabled));

    // `--replay-buffer` applies until the user edits a replay control.
    let replay_override_cell = Rc::new(Cell::new(replay_override));

    // Handle tab selection
    {
        let replay_override = replay_override_cell.clone();
        let panels_arc = panels_arc.clone();
        let config_arc = config_arc.clone();
        let controls_model = controls_model.clone();
        let ui_handle = ui_handle_tab.clone();
        ui.on_tab_selected(move |tab_index| {
            let _span =
                tracing::span!(tracing::Level::INFO, "tab_selection", tab_index = tab_index);
            let _enter = _span.enter();
            tracing::info!("tab selected: {}", tab_index);

            let Some(spec) = panels_arc.iter().find(|p| p.tab == tab_index as usize) else {
                return;
            };

            if let Some(ui) = ui_handle.upgrade() {
                controls_model.set_vec(spec.controls.clone());
                ui.set_panel_title(spec.title.clone().into());
                ui.set_show_preview(spec.show_preview);

                // Sync control values from config
                let cfg = config_arc.lock().unwrap();
                sync_session_values(&controls_model, &cfg, replay_override.get());
            }
        });
    }

    // Handle control value changes
    {
        let config_arc = config_arc.clone();
        let gsr_options_arc = gsr_options_arc.clone();
        let config_path = config_path_arc.clone();
        let panels_arc = panels_arc.clone();
        let controls_model = controls_model.clone();
        let ui_handle_control = ui_handle.clone();
        let preview_enabled_flag = preview_enabled_flag.clone();
        let replay_override = replay_override_cell.clone();
        let state_rx = state_rx.clone();
        ui.on_control_changed(move |config_key, value| {
            let key = config_key.as_str();
            let action = value.as_str();

            if is_replay_key(key) {
                // Locked while a session is running: gsr cannot change it live.
                if !matches!(
                    state_rx.borrow().mode,
                    vesper_core::state::SessionMode::Idle
                        | vesper_core::state::SessionMode::Starting
                ) {
                    return;
                }
                // The user takes over from `--replay-buffer`.
                if let Some(secs) = replay_override.take() {
                    let mut cfg = config_arc.lock().unwrap();
                    cfg.replay = cfg.replay.with_override(Some(secs));
                }
            }

            // Read current value from config first
            let current_value = {
                let cfg = config_arc.lock().unwrap();
                cfg.get_value(key).unwrap_or_default()
            };

            // Compute new value based on action
            let new_value = match action {
                "increment" => current_value
                    .parse::<u32>()
                    .unwrap_or(0)
                    .saturating_add(1)
                    .to_string(),
                "decrement" => current_value
                    .parse::<u32>()
                    .unwrap_or(1)
                    .saturating_sub(1)
                    .to_string(),
                "prev" | "next" => {
                    // Dropdown navigation: find current index, move prev/next
                    let options: Vec<String> = {
                        let mut opts = Vec::new();
                        for control in panels_arc.iter().flat_map(|p| &p.controls) {
                            if control.config_key == key {
                                for opt in control.options.iter() {
                                    opts.push(opt.value.to_string());
                                }
                            }
                        }
                        opts
                    };
                    step_option(&options, &current_value, action == "next")
                }
                "clicked" => {
                    // Button: just signal clicked, no value change
                    current_value
                }
                _ => {
                    // Direct value (toggle, text input, etc.)
                    action.to_string()
                }
            };

            // Update config in memory
            {
                let mut cfg = config_arc.lock().unwrap();
                if let Err(e) = cfg.set_value(key, &new_value) {
                    tracing::warn!(key, value = %new_value, "failed to set config value: {}", e);
                    // Revert to current config value
                    if let Some(current) = cfg.get_value(key) {
                        set_control_value(&controls_model, key, &current);
                    }
                    return;
                }
                if let Ok(mut opts) = gsr_options_arc.lock() {
                    *opts = gsr_options_from_config(&cfg, replay_override.get());
                }
            }

            // Atomic save to disk
            {
                let cfg = config_arc.lock().unwrap();
                if let Err(e) = save_config(&config_path, &cfg) {
                    tracing::error!("failed to save config: {}", e);
                }
            }

            // Push updated value back to UI (via shared model)
            set_control_value(&controls_model, key, &new_value);

            // SAVE follows the replay setting without a restart
            if is_replay_key(key) {
                if let Some(ui) = ui_handle_control.upgrade() {
                    let cfg = config_arc.lock().unwrap();
                    ui.set_replay_buffer_enabled(cfg.replay.enabled);
                }
            }

            // Update Slint preview_enabled property when the toggle changes
            if key == "preview_enabled" {
                let bool_val = new_value == "true" || new_value == "1" || new_value == "on";
                preview_enabled_flag.store(bool_val, Ordering::Relaxed);
                if let Some(ui) = ui_handle_control.upgrade() {
                    ui.set_preview_enabled(bool_val);
                    if !bool_val {
                        ui.set_preview_image_ready(false);
                    }
                }
            }

            tracing::info!(key, action, new_value, "config changed and saved");
        });
    }

    // State watcher task — polls state_rx for mode changes and ticks the
    // timer every 500ms while recording so it updates live. Always formats
    // as HH:MM:SS with leading zeros (idle: 00:00:00).
    let banner_state = Arc::new(Mutex::new(BannerState::default()));
    let mut state_rx_clone = state_rx.clone();
    let ui_handle_state = ui_handle.clone();
    let banner_state_watcher = banner_state.clone();
    tokio::spawn(async move {
        let status_prefix = resolution.selection.status_prefix().to_string();
        let mut last_recording = false;
        let mut recording_start: Option<Instant> = None;
        let mut last_seen_error: Option<String> = None;
        let mut ticker = tokio::time::interval(Duration::from_millis(500));
        loop {
            tokio::select! {
                    _ = ticker.tick() => {}
                    changed = state_rx_clone.changed() => {
                        if changed.is_err() {
                            break; // state sender dropped
                        }
            let mode = state_rx_clone.borrow().mode;
                        tracing::debug!(?mode, "state transition");
                    }
                }
            let is_recording = matches!(
                state_rx_clone.borrow().mode,
                vesper_core::state::SessionMode::Recording
            );
            if is_recording && !last_recording {
                recording_start = Some(Instant::now());
            }
            if !is_recording && last_recording {
                recording_start = None;
            }
            last_recording = is_recording;
            // Slint setters can only be called from the UI event-loop thread,
            // so dispatch them via upgrade_in_event_loop (same pattern as the
            // preview-frame consumer below). A None result here means the
            // window was dropped, or the event loop exited: stop watching.
            let elapsed = if is_recording {
                recording_start.map(|s| s.elapsed().as_secs()).unwrap_or(0)
            } else {
                0
            };
            let last_error_snapshot = state_rx_clone.borrow().last_error.clone();
            if let Some(err) = last_error_snapshot.as_ref() {
                if last_error_snapshot != last_seen_error {
                    let display = vesper_core::detect_kms_server_error(err)
                        .map(|h| h.to_string())
                        .unwrap_or_else(|| err.clone());
                    banner_state_watcher.lock().unwrap().show(
                        display,
                        BannerKind::Error,
                        Instant::now(),
                    );
                }
            }
            last_seen_error = last_error_snapshot;
            let banner_state_ui = banner_state_watcher.clone();
            let status_prefix_iter = status_prefix.clone();
            if ui_handle_state
                .upgrade_in_event_loop(move |ui| {
                    ui.set_recording(is_recording);
                    let status_msg = format!(
                        "STATUS: {} {}",
                        status_prefix_iter,
                        if is_recording { "recording" } else { "idle" }
                    );
                    ui.set_status(status_msg.into());
                    ui.set_recording_time(format_elapsed_hms(elapsed).into());
                    let msg = banner_state_ui.lock().unwrap().current(Instant::now());
                    ui.set_banner_message(msg.into());
                })
                .is_err()
            {
                break; // event loop exited; nothing more to dispatch
            }
        }
    });
    // Event consumer task
    let mut event_rx_task = event_rx;
    let ui_handle_events = ui_handle.clone();
    let banner_state_events = banner_state.clone();
    tokio::spawn(async move {
        while let Some(event) = event_rx_task.recv().await {
            tracing::debug!(?event, "engine event");
            match event {
                EngineEvent::ReplaySaved { path } => {
                    let display = std::path::Path::new(&path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&path)
                        .to_string();
                    let msg = banner_state_events.lock().unwrap().show(
                        format!("Replay saved: {display}"),
                        BannerKind::Info,
                        Instant::now(),
                    );
                    let _ = ui_handle_events.upgrade_in_event_loop(move |ui| {
                        ui.set_banner_message(msg.into());
                    });
                }
                EngineEvent::CommandRejected { reason, .. } => {
                    let msg = banner_state_events.lock().unwrap().show(
                        reason,
                        BannerKind::Error,
                        Instant::now(),
                    );
                    let _ = ui_handle_events.upgrade_in_event_loop(move |ui| {
                        ui.set_banner_message(msg.into());
                    });
                }
                _ => {}
            }
        }
    });

    // Preview frame consumer task — gated by the shared AtomicBool so no frames
    // are pushed while preview is disabled (prevents stale frame on re-enable).
    let mut preview_rx_task = preview_rx;
    let preview_enabled_consumer = preview_enabled_flag.clone();
    let ui_handle_clone = ui_handle.clone();
    tokio::spawn(async move {
        while let Some(frame) = preview_rx_task.recv().await {
            if !preview_enabled_consumer.load(Ordering::Relaxed) {
                continue;
            }
            // Convert PreviewFrame to slint Image via the event loop
            // CRITICAL: Must use upgrade_in_event_loop to safely call UI methods from tokio task
            // The PreviewFrame data is grayscale (1 byte/pixel); replicate to R,G,B channels
            let _ = ui_handle_clone.upgrade_in_event_loop(move |ui| {
                // Inside the event loop, convert the frame and set the image
                // Build RGB data as interleaved R,G,B triplets from the frame data
                let mut rgb_triplets: Vec<slint::Rgb8Pixel> = Vec::with_capacity(frame.data.len());
                for &b in &frame.data {
                    rgb_triplets.push(slint::Rgb8Pixel::new(b, b, b));
                }
                // Create SharedPixelBuffer with the frame dimensions and fill it with the pixel data
                let mut buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(
                    frame.width as _,
                    frame.height as _,
                );
                buffer.make_mut_slice().copy_from_slice(&rgb_triplets);
                let image = slint::Image::from_rgb8(buffer);
                // Set the preview image on the UI
                ui.set_preview_image(image);
                ui.set_preview_image_ready(true);
            });
        }
    });

    // Start/Stop recording callbacks — use try_send (non-blocking, safe
    // from sync Slint callbacks while the runtime is entered).
    let command_tx_start = command_tx.clone();
    let command_tx_stop = command_tx.clone();
    ui.on_start_recording(move || {
        if let Err(e) = command_tx_start.try_send(Command::StartRegularRecording) {
            tracing::warn!("failed to queue Start command: {e}");
        }
    });

    ui.on_stop_recording(move || {
        if let Err(e) = command_tx_stop.try_send(Command::Stop) {
            tracing::warn!("failed to queue Stop command: {e}");
        }
    });

    ui.set_replay_buffer_enabled(replay_enabled);
    let command_tx_replay = command_tx.clone();
    ui.on_replay_save(move || {
        if let Err(e) = command_tx_replay.try_send(Command::ReplaySave) {
            tracing::warn!("failed to queue ReplaySave command: {e}");
        }
    });
    ui.on_quit(move || {
        // Hiding the last window makes `ui.run()` return; the tokio
        // tasks then shut down via channel closure (see after `ui.run()`).
        if let Some(ui) = ui_handle.upgrade() {
            if let Err(e) = ui.hide() {
                tracing::warn!("failed to hide window: {}", e);
            }
        }
    });

    ui.run()?;
    // Drop the UI (and its command senders) and remaining backend handles so
    // the runner sees a closed command channel and its loop exits.
    drop(ui);
    drop(command_tx);
    drop(state_rx);
    drop(_guard);
    rt.shutdown_timeout(Duration::from_secs(1));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_option_handles_unlisted_numbers() {
        let presets: Vec<String> = ["15", "30", "60"].map(String::from).to_vec();
        assert_eq!(step_option(&presets, "30", true), "60");
        assert_eq!(step_option(&presets, "15", false), "60");
        assert_eq!(step_option(&presets, "45", true), "60");
        assert_eq!(step_option(&presets, "45", false), "30");
        assert_eq!(step_option(&presets, "600", true), "15");
        assert_eq!(step_option(&presets, "5", false), "60");
        assert_eq!(step_option(&[], "45", true), "45");
    }

    /// Plain `#[test]` (NOT `#[tokio::test]`) that exercises the same
    /// runtime/channel setup helper `main()` uses. Fails if runtime
    /// creation is ever removed or `spawn_backend_tasks` stops working.
    #[test]
    fn backend_runtime_setup_and_lifecycle() {
        // Same construction as `main()`.
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime should build");
        let _guard = rt.enter();

        // Same helper `main()` uses to wire the backend.
        let mut backend = spawn_backend_tasks(MockBackend::new());

        rt.block_on(async move {
            // The runner publishes Idle on startup.
            wait_for_mode(&backend.state_rx, vesper_core::state::SessionMode::Idle)
                .await
                .expect("backend should reach Idle");
            // Send StartRegularRecording and observe Recording.
            backend
                .command_tx
                .send(Command::StartRegularRecording)
                .await
                .expect("StartRegularRecording command should be accepted");
            wait_for_mode(
                &backend.state_rx,
                vesper_core::state::SessionMode::Recording,
            )
            .await
            .expect("backend should reach Recording");

            // Send Stop and observe Idle again.
            backend
                .command_tx
                .send(Command::Stop)
                .await
                .expect("Stop command should be accepted");
            wait_for_mode(&backend.state_rx, vesper_core::state::SessionMode::Idle)
                .await
                .expect("backend should return to Idle");

            // A preview frame should arrive from the OS-thread generator.
            let mut frame = None;
            let deadline = Instant::now() + Duration::from_secs(3);
            while frame.is_none() {
                if Instant::now() >= deadline {
                    panic!("timed out waiting for preview frame");
                }
                if let Ok(f) = backend.preview_rx.try_recv() {
                    frame = Some(f);
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let frame = frame.expect("preview frame should arrive");
            assert_eq!(frame.width, 160);
            assert_eq!(frame.height, 90);
        });

        // Shutdown like `main()`.
        drop(_guard);
        rt.shutdown_timeout(Duration::from_secs(1));
    }

    #[test]
    fn banner_fresh_state_is_empty() {
        let mut s = BannerState::default();
        assert_eq!(s.current(Instant::now()), "");
    }

    #[test]
    fn banner_persists_for_ttl_then_clears() {
        let mut state = BannerState::default();
        let t0 = Instant::now();
        assert_eq!(
            state.show("Replay saved: a.mkv".into(), BannerKind::Info, t0),
            "Replay saved: a.mkv"
        );
        assert_eq!(
            state.current(t0 + Duration::from_millis(500)),
            "Replay saved: a.mkv"
        );
        assert_eq!(
            state.current(t0 + Duration::from_secs(4)),
            "Replay saved: a.mkv"
        );
        assert_eq!(state.current(t0 + BANNER_TTL), "");
    }

    #[test]
    fn banner_error_not_overwritten_by_info_while_active() {
        let mut state = BannerState::default();
        let t0 = Instant::now();
        state.show("save failed".into(), BannerKind::Error, t0);
        let shown = state.show(
            "Replay saved: old.mkv".into(),
            BannerKind::Info,
            t0 + Duration::from_secs(1),
        );
        assert_eq!(shown, "save failed");
        assert_eq!(state.current(t0 + Duration::from_secs(2)), "save failed");
        // After error expires, Info can display again.
        let after = state.show(
            "Replay saved: new.mkv".into(),
            BannerKind::Info,
            t0 + BANNER_TTL,
        );
        assert_eq!(after, "Replay saved: new.mkv");
    }

    #[test]
    fn banner_error_overwrites_info_immediately() {
        let mut s = BannerState::default();
        let t0 = Instant::now();
        s.show("info".into(), BannerKind::Info, t0);
        let result = s.show(
            "error".into(),
            BannerKind::Error,
            t0 + Duration::from_secs(1),
        );
        assert_eq!(result, "error");
    }

    #[test]
    fn banner_error_replaces_error() {
        let mut s = BannerState::default();
        let t0 = Instant::now();
        s.show("error1".into(), BannerKind::Error, t0);
        let result = s.show(
            "error2".into(),
            BannerKind::Error,
            t0 + Duration::from_secs(1),
        );
        assert_eq!(result, "error2");
    }

    #[test]
    fn banner_info_replaces_info_and_restarts_ttl() {
        let mut s = BannerState::default();
        let t0 = Instant::now();
        s.show("info1".into(), BannerKind::Info, t0);
        s.show(
            "info2".into(),
            BannerKind::Info,
            t0 + Duration::from_secs(3),
        );
        assert_eq!(s.current(t0 + Duration::from_secs(7)), "info2");
        assert_eq!(s.current(t0 + Duration::from_secs(8)), "");
    }

    #[test]
    fn banner_error_ttl_expires_like_info() {
        let mut s = BannerState::default();
        let t0 = Instant::now();
        s.show("err".into(), BannerKind::Error, t0);
        assert_eq!(s.current(t0 + Duration::from_secs(4)), "err");
        assert_eq!(s.current(t0 + BANNER_TTL), "");
    }

    #[test]
    fn format_elapsed_hms_always_hhmmss() {
        assert_eq!(format_elapsed_hms(0), "00:00:00");
        assert_eq!(format_elapsed_hms(5), "00:00:05");
        assert_eq!(format_elapsed_hms(65), "00:01:05");
        assert_eq!(format_elapsed_hms(3723), "01:02:03");
    }

    async fn wait_for_mode(
        rx: &tokio::sync::watch::Receiver<vesper_core::state::AppState>,
        expected: vesper_core::state::SessionMode,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if rx.borrow().mode == expected {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(format!("mode never reached {:?}", expected).into());
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }
}
