slint::include_modules!();

mod skin;

use skin::{load_skin, parse_hex_color};
use slint::fontique_012::fontique;
use slint::{Model, ModelRc, VecModel};
use std::error::Error;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use vesper_config::{default_config_path, load as load_config, save as save_config, VesperConfig};
use vesper_core::{AudioPanel, CapturePanel, DropdownSource, FeaturePanel, MockBackend};

/// A fully resolved, renderable panel specification.
///
/// Built once at startup from a [`FeaturePanel`] + [`MockBackend`], replacing
/// every `Dynamic` dropdown source with the resolved `Static` option list so
/// the Slint UI can render without knowing about source resolution.
#[derive(Clone, Debug)]
struct PanelSpec {
    title: String,
    show_preview: bool,
    controls: Vec<PanelControl>,
}

impl PanelSpec {
    /// Build a spec from a trait object, resolving dynamic dropdowns.
    fn build(panel: &dyn FeaturePanel, backend: &MockBackend) -> Self {
        let mut model = panel.build_model();
        for control in &mut model {
            if let vesper_core::ControlKind::Dropdown(DropdownSource::Dynamic { source }) =
                &control.kind
            {
                let options = match source.as_str() {
                    "monitors" => backend.monitors.clone(),
                    "audio_devices" => backend.audio_devices.clone(),
                    _ => Vec::new(),
                };
                control.kind = vesper_core::ControlKind::Dropdown(DropdownSource::Static(options));
            }
        }
        Self {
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

/// Human-readable label derived from a config key.
fn prettify_key(key: &str) -> String {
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

fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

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

    // Register custom fonts via fontique shared collection (bundled Cinzel/Roboto from assets/fonts/)
    let mut collection = fontique::Collection::new(fontique::CollectionOptions {
        system_fonts: false,
        ..Default::default()
    });

    let cinzel_data = std::fs::read("assets/fonts/Cinzel[wght].ttf")?;
    collection.register_fonts(fontique::Blob::new(Arc::new(cinzel_data)), None);

    let roboto_regular_data = std::fs::read("assets/fonts/Roboto-Regular.ttf")?;
    collection.register_fonts(
        fontique::Blob::new(Arc::new(roboto_regular_data.clone())),
        None,
    );

    let roboto_bold_data = std::fs::read("assets/fonts/Roboto-Bold.ttf")?;
    collection.register_fonts(fontique::Blob::new(Arc::new(roboto_bold_data)), None);

    let roboto_families: Vec<_> = collection
        .register_fonts(fontique::Blob::new(Arc::new(roboto_regular_data)), None)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    collection.set_generic_families(
        fontique::GenericFamily::SansSerif,
        roboto_families.clone().into_iter(),
    );
    collection.set_generic_families(fontique::GenericFamily::Serif, roboto_families.into_iter());

    slint::fontique_012::set_shared_collection(collection)?;

    // Build panel registry — sorted by order, resolved against MockBackend
    let mock = MockBackend::new();
    let panels: Vec<Box<dyn FeaturePanel>> = vec![Box::new(CapturePanel), Box::new(AudioPanel)];
    let panel_specs: Vec<PanelSpec> = {
        let mut sorted: Vec<_> = panels.iter().collect();
        sorted.sort_by_key(|p| p.order());
        sorted
            .iter()
            .map(|p| PanelSpec::build(p.as_ref(), &mock))
            .collect()
    };

    let panels_arc = Rc::new(panel_specs);
    let config_arc = Arc::new(Mutex::new(config));
    let config_path_arc = Arc::new(config_path);

    // Tracing span for window creation
    let _window_span = tracing::span!(tracing::Level::INFO, "window_creation", app = "vesper-cap");
    let _enter = _window_span.enter();

    let ui = AppWindow::new()?;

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

    // Handle tab selection
    {
        let panels_arc = panels_arc.clone();
        let config_arc = config_arc.clone();
        let controls_model = controls_model.clone();
        let ui_handle = ui_handle_tab.clone();
        ui.on_tab_selected(move |tab_index| {
            let _span =
                tracing::span!(tracing::Level::INFO, "tab_selection", tab_index = tab_index);
            let _enter = _span.enter();
            tracing::info!("tab selected: {}", tab_index);

            let idx = tab_index as usize;
            if idx >= panels_arc.len() {
                return;
            }
            let spec = &panels_arc[idx];

            if let Some(ui) = ui_handle.upgrade() {
                controls_model.set_vec(spec.controls.clone());
                ui.set_panel_title(spec.title.clone().into());
                ui.set_show_preview(spec.show_preview);

                // Sync control values from config
                let cfg = config_arc.lock().unwrap();
                sync_control_values(&controls_model, &cfg);
            }
        });
    }

    // Handle control value changes
    {
        let config_arc = config_arc.clone();
        let config_path = config_path_arc.clone();
        let panels_arc = panels_arc.clone();
        let controls_model = controls_model.clone();
        ui.on_control_changed(move |config_key, value| {
            let key = config_key.as_str();
            let action = value.as_str();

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
                    if options.is_empty() {
                        current_value
                    } else if let Some(idx) = options.iter().position(|v| v == &current_value) {
                        let next_idx = if action == "next" {
                            (idx + 1) % options.len()
                        } else {
                            (idx + options.len() - 1) % options.len()
                        };
                        options[next_idx].clone()
                    } else {
                        options[0].clone()
                    }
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

            tracing::info!(key, action, new_value, "config changed and saved");
        });
    }

    ui.on_quit(move || {
        if let Some(ui) = ui_handle.upgrade() {
            if let Err(e) = ui.hide() {
                tracing::warn!("failed to hide window: {}", e);
            }
        }
        std::process::exit(0);
    });

    ui.run()?;
    Ok(())
}
