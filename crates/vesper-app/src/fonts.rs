use std::error::Error;
use std::sync::{Arc, Once};

use slint::fontique_012::fontique;

/// Register the bundled Cinzel and Roboto fonts from the workspace root's
/// `assets/fonts/` directory, disabling system font fallback.
///
/// Must be called before any `AppWindow` is created (e.g. inside the global
/// `ensure_init` initializer), so the Slint software rasterizer renders text
/// with the same fonts deterministically on every platform.
pub fn register_bundled_fonts() -> Result<(), Box<dyn Error>> {
    fn font_dir() -> std::path::PathBuf {
        // 1) CWD-relative (works when running the app from the repo root).
        let rel = std::path::Path::new("assets/fonts");
        if rel.is_dir() {
            return rel.to_path_buf();
        }
        // 2) Manifest-relative (works for `cargo test` from any CWD).
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/fonts")
            .to_path_buf()
    }

    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let mut collection = fontique::Collection::new(fontique::CollectionOptions {
            system_fonts: false,
            ..Default::default()
        });

        let cinzel_data = std::fs::read(font_dir().join("Cinzel[wght].ttf"))
            .expect("bundled font Cinzel[wght].ttf not found");
        collection.register_fonts(fontique::Blob::new(Arc::new(cinzel_data)), None);

        let roboto_regular_data = std::fs::read(font_dir().join("Roboto-Regular.ttf"))
            .expect("bundled font Roboto-Regular.ttf not found");
        collection.register_fonts(
            fontique::Blob::new(Arc::new(roboto_regular_data.clone())),
            None,
        );

        let roboto_bold_data = std::fs::read(font_dir().join("Roboto-Bold.ttf"))
            .expect("bundled font Roboto-Bold.ttf not found");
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
        collection
            .set_generic_families(fontique::GenericFamily::Serif, roboto_families.into_iter());

        slint::fontique_012::set_shared_collection(collection)
            .expect("failed to set shared font collection");
    });

    Ok(())
}
