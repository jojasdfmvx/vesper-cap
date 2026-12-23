slint::include_modules!();

mod skin;

use skin::{load_skin, parse_hex_color};
use slint::fontique_012::fontique;
use std::error::Error;
use std::sync::Arc;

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

    // Register custom fonts via fontique shared collection (bundled Cinzel/Roboto from assets/fonts/)
    // [fonts] from skin is parsed and validated but NOT used for custom font loading in v0.1.
    // Custom font loading from skin directory is deferred to v0.2.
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

    // Set generic sans-serif/serif to Roboto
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
    // Canvas inset = inner edge of visible outer border stroke (NOT the 9-slice corner protection zones).
    // 32px frame_slice_* is for nine-slice corner gems; border sits closer to outer edge.
    // Top/left: 7px border at 1px inset → inner edge at 8px
    // Right/bottom: double border; outer cluster at 2-4px from edge → inner edge at 5px
    ui.set_frame_inset_left(skin.metrics.canvas_inset_left_px as f32);
    ui.set_frame_inset_top(skin.metrics.canvas_inset_top_px as f32);
    ui.set_frame_inset_right(skin.metrics.canvas_inset_right_px as f32);
    ui.set_frame_inset_bottom(skin.metrics.canvas_inset_bottom_px as f32);

    ui.set_frame_image(images.get("frame_9slice").cloned().unwrap_or_default());
    ui.set_preview_frame_image(images.get("preview_frame").cloned().unwrap_or_default());
    ui.set_divider_ornament_image(images.get("divider_ornament").cloned().unwrap_or_default());

    let ui_handle = ui.as_weak();

    // Tracing span for tab selection
    ui.on_tab_selected(move |tab_index| {
        let _span = tracing::span!(tracing::Level::INFO, "tab_selection", tab_index = tab_index);
        let _enter = _span.enter();
        tracing::info!("tab selected: {}", tab_index);
    });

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
