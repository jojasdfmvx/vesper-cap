slint::include_modules!();

use slint::fontique_012::fontique;
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    // Register custom fonts via fontique shared collection
    let mut collection = fontique::Collection::new(fontique::CollectionOptions {
        system_fonts: false,
        ..Default::default()
    });

    let cinzel_data = std::fs::read("assets/fonts/Cinzel[wght].ttf")?;
    collection.register_fonts(fontique::Blob::new(std::sync::Arc::new(cinzel_data)), None);

    let roboto_regular_data = std::fs::read("assets/fonts/Roboto-Regular.ttf")?;
    collection.register_fonts(
        fontique::Blob::new(std::sync::Arc::new(roboto_regular_data.clone())),
        None,
    );

    let roboto_bold_data = std::fs::read("assets/fonts/Roboto-Bold.ttf")?;
    collection.register_fonts(
        fontique::Blob::new(std::sync::Arc::new(roboto_bold_data)),
        None,
    );

    // Set generic sans-serif to Roboto
    let roboto_families: Vec<_> = collection
        .register_fonts(
            fontique::Blob::new(std::sync::Arc::new(roboto_regular_data)),
            None,
        )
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
    let ui_handle = ui.as_weak();

    // Tracing span for tab selection
    let _ui_weak2 = ui.as_weak();
    ui.on_tab_selected(move |tab_index| {
        let _span = tracing::span!(tracing::Level::INFO, "tab_selection", tab_index = tab_index);
        let _enter = _span.enter();
        tracing::info!("tab selected: {}", tab_index);
    });

    ui.on_quit(move || {
        if let Some(ui) = ui_handle.upgrade() {
            ui.hide().unwrap();
        }
        std::process::exit(0);
    });

    ui.run()?;
    Ok(())
}
