//! Runtime skin loader with embedded fallbacks and nine-slice support.
//!
//! - Parses `skin.toml` with schema_version 1.
//! - Custom skin via `VESPER_SKIN_DIR` env var; missing/broken slots fall back to embedded defaults with warnings.
//! - Embedded default (Vesper Gothic) is baked via `include_str!`/`include_bytes!` — a broken embedded default is a hard startup error.
//! - `[fonts]` is parsed/validated but NOT used to load custom font files in v0.1 (bundled Cinzel/Roboto only).
//! - Schema version: custom != 1 → warn + fallback; embedded != 1 → hard error.
//! - Nine-slice edges applied via `Image::set_nine_slice_edges` for `frame-9slice.png`.

use std::collections::HashMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};

use slint::Image;
/// Errors that can occur during skin loading/parsing.
#[derive(Debug)]
pub enum SkinError {
    Io(std::io::Error),
    TomlParse(toml::de::Error),
    InvalidSchemaVersion(u64),
    MissingEmbeddedAsset(&'static str),
    ColorParse(String),
    Validation(String),
}

impl fmt::Display for SkinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SkinError::Io(e) => write!(f, "I/O error: {e}"),
            SkinError::TomlParse(e) => write!(f, "TOML parse error: {e}"),
            SkinError::InvalidSchemaVersion(v) => {
                write!(f, "Unsupported schema_version: {v} (expected 1)")
            }
            SkinError::MissingEmbeddedAsset(name) => write!(f, "Missing embedded asset: {name}"),
            SkinError::ColorParse(hex) => write!(f, "Invalid color hex: {hex}"),
            SkinError::Validation(msg) => write!(f, "Validation error: {msg}"),
        }
    }
}

impl Error for SkinError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            SkinError::Io(e) => Some(e),
            SkinError::TomlParse(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for SkinError {
    fn from(e: std::io::Error) -> Self {
        SkinError::Io(e)
    }
}

impl From<toml::de::Error> for SkinError {
    fn from(e: toml::de::Error) -> Self {
        SkinError::TomlParse(e)
    }
}

/// Parsed `[colors]` section.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Colors {
    pub canvas: String,
    pub surface: String,
    #[serde(rename = "surface-raised")]
    pub surface_raised: String,
    #[serde(rename = "border-subtle")]
    pub border_subtle: String,
    #[serde(rename = "frame-steel")]
    pub frame_steel: String,
    #[serde(rename = "text-primary")]
    pub text_primary: String,
    #[serde(rename = "text-secondary")]
    pub text_secondary: String,
    #[serde(rename = "text-disabled")]
    pub text_disabled: String,
    #[serde(rename = "accent-crimson")]
    pub accent_crimson: String,
    #[serde(rename = "accent-crimson-strong")]
    pub accent_crimson_strong: String,
}

impl Default for Colors {
    fn default() -> Self {
        // Embedded Vesper Gothic defaults
        Self {
            canvas: "#0B0B0D".into(),
            surface: "#151518".into(),
            surface_raised: "#202024".into(),
            border_subtle: "#39393E".into(),
            frame_steel: "#77777D".into(),
            text_primary: "#D4D1CC".into(),
            text_secondary: "#97969A".into(),
            text_disabled: "#68686D".into(),
            accent_crimson: "#B32635".into(),
            accent_crimson_strong: "#E0444C".into(),
        }
    }
}

/// Parsed `[fonts]` section — validated but NOT used for custom font loading in v0.1.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Fonts {
    pub heading: String,
    pub body: String,
}

impl Default for Fonts {
    fn default() -> Self {
        Self {
            heading: "Cinzel".into(),
            body: "Roboto".into(),
        }
    }
}

/// Parsed `[metrics]` section (all i32, required).
///
/// Fields are part of the skin contract: all are parsed and validated at load
/// time; a subset is bound to the shell UI now, the rest is consumed by later
/// milestones (#16 schema panels).
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[allow(dead_code)]
pub struct Metrics {
    #[serde(rename = "base_spacing_px")]
    pub base_spacing_px: i32,
    #[serde(rename = "space_1_px")]
    pub space_1_px: i32,
    #[serde(rename = "space_2_px")]
    pub space_2_px: i32,
    #[serde(rename = "space_3_px")]
    pub space_3_px: i32,
    #[serde(rename = "space_4_px")]
    pub space_4_px: i32,
    #[serde(rename = "space_6_px")]
    pub space_6_px: i32,
    #[serde(rename = "space_8_px")]
    pub space_8_px: i32,
    #[serde(rename = "title_font_size_px")]
    pub title_font_size_px: i32,
    #[serde(rename = "section_font_size_px")]
    pub section_font_size_px: i32,
    #[serde(rename = "body_font_size_px")]
    pub body_font_size_px: i32,
    #[serde(rename = "supporting_font_size_px")]
    pub supporting_font_size_px: i32,
    #[serde(rename = "control_radius_px")]
    pub control_radius_px: i32,
    #[serde(rename = "row_radius_px")]
    pub row_radius_px: i32,
    #[serde(rename = "preview_radius_px")]
    pub preview_radius_px: i32,
    #[serde(rename = "separator_width_px")]
    pub separator_width_px: i32,
    #[serde(rename = "interactive_outline_width_px")]
    pub interactive_outline_width_px: i32,
    #[serde(rename = "icon_render_width_px")]
    pub icon_render_width_px: i32,
    #[serde(rename = "icon_render_height_px")]
    pub icon_render_height_px: i32,
    #[serde(rename = "tab_button_width_px")]
    pub tab_button_width_px: i32,
    #[serde(rename = "tab_button_height_px")]
    pub tab_button_height_px: i32,
    #[serde(rename = "toggle_width_px")]
    pub toggle_width_px: i32,
    #[serde(rename = "toggle_height_px")]
    pub toggle_height_px: i32,
    #[serde(rename = "dropdown_width_px")]
    pub dropdown_width_px: i32,
    #[serde(rename = "dropdown_height_px")]
    pub dropdown_height_px: i32,
    #[serde(rename = "divider_ornament_width_px")]
    pub divider_ornament_width_px: i32,
    #[serde(rename = "divider_ornament_height_px")]
    pub divider_ornament_height_px: i32,
    #[serde(rename = "corner_gem_width_px")]
    pub corner_gem_width_px: i32,
    #[serde(rename = "corner_gem_height_px")]
    pub corner_gem_height_px: i32,
    #[serde(rename = "frame_width_px")]
    pub frame_width_px: i32,
    #[serde(rename = "frame_height_px")]
    pub frame_height_px: i32,
    #[serde(rename = "frame_slice_left_px")]
    pub frame_slice_left_px: i32,
    #[serde(rename = "frame_slice_top_px")]
    pub frame_slice_top_px: i32,
    #[serde(rename = "frame_slice_right_px")]
    pub frame_slice_right_px: i32,
    #[serde(rename = "frame_slice_bottom_px")]
    pub frame_slice_bottom_px: i32,
    #[serde(rename = "canvas_inset_top_px")]
    pub canvas_inset_top_px: i32,
    #[serde(rename = "canvas_inset_left_px")]
    pub canvas_inset_left_px: i32,
    #[serde(rename = "canvas_inset_right_px")]
    pub canvas_inset_right_px: i32,
    #[serde(rename = "canvas_inset_bottom_px")]
    pub canvas_inset_bottom_px: i32,
    #[serde(rename = "preview_frame_width_px")]
    pub preview_frame_width_px: i32,
    #[serde(rename = "preview_frame_height_px")]
    pub preview_frame_height_px: i32,
    #[serde(rename = "preview_frame_slice_left_px")]
    pub preview_frame_slice_left_px: i32,
    #[serde(rename = "preview_frame_slice_top_px")]
    pub preview_frame_slice_top_px: i32,
    #[serde(rename = "preview_frame_slice_right_px")]
    pub preview_frame_slice_right_px: i32,
    #[serde(rename = "preview_frame_slice_bottom_px")]
    pub preview_frame_slice_bottom_px: i32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            base_spacing_px: 4,
            space_1_px: 4,
            space_2_px: 8,
            space_3_px: 12,
            space_4_px: 16,
            space_6_px: 24,
            space_8_px: 32,
            title_font_size_px: 24,
            section_font_size_px: 16,
            body_font_size_px: 14,
            supporting_font_size_px: 12,
            control_radius_px: 4,
            row_radius_px: 8,
            preview_radius_px: 12,
            separator_width_px: 1,
            interactive_outline_width_px: 2,
            icon_render_width_px: 24,
            icon_render_height_px: 24,
            tab_button_width_px: 112,
            tab_button_height_px: 64,
            toggle_width_px: 44,
            toggle_height_px: 24,
            dropdown_width_px: 240,
            dropdown_height_px: 40,
            divider_ornament_width_px: 96,
            divider_ornament_height_px: 12,
            corner_gem_width_px: 32,
            corner_gem_height_px: 32,
            frame_width_px: 256,
            frame_height_px: 256,
            frame_slice_left_px: 32,
            frame_slice_top_px: 32,
            frame_slice_right_px: 32,
            frame_slice_bottom_px: 32,
            canvas_inset_top_px: 8,
            canvas_inset_left_px: 8,
            canvas_inset_right_px: 5,
            canvas_inset_bottom_px: 5,
            preview_frame_width_px: 320,
            preview_frame_height_px: 180,
            preview_frame_slice_left_px: 50,
            preview_frame_slice_top_px: 50,
            preview_frame_slice_right_px: 50,
            preview_frame_slice_bottom_px: 50,
        }
    }
}

/// Parsed `[assets]` section — paths relative to skin directory.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Assets {
    #[serde(rename = "capture_icon")]
    pub capture_icon: String,
    #[serde(rename = "audio_icon")]
    pub audio_icon: String,
    #[serde(rename = "encoder_icon")]
    pub encoder_icon: String,
    #[serde(rename = "replay_buffer_icon")]
    pub replay_buffer_icon: String,
    #[serde(rename = "gallery_icon")]
    pub gallery_icon: String,
    #[serde(rename = "frame_9slice")]
    pub frame_9slice: String,
    #[serde(rename = "corner_gem")]
    pub corner_gem: String,
    #[serde(rename = "preview_frame")]
    pub preview_frame: String,
    #[serde(rename = "tab_active")]
    pub tab_active: String,
    #[serde(rename = "tab_unselected")]
    pub tab_unselected: String,
    #[serde(rename = "tab_disabled")]
    pub tab_disabled: String,
    #[serde(rename = "toggle_on")]
    pub toggle_on: String,
    #[serde(rename = "toggle_off")]
    pub toggle_off: String,
    #[serde(rename = "dropdown")]
    pub dropdown: String,
    #[serde(rename = "divider_ornament")]
    pub divider_ornament: String,
}

impl Default for Assets {
    fn default() -> Self {
        Self {
            capture_icon: "icons/capture.svg".into(),
            audio_icon: "icons/audio.svg".into(),
            encoder_icon: "icons/encoder.svg".into(),
            replay_buffer_icon: "icons/replay-buffer.svg".into(),
            gallery_icon: "icons/gallery.svg".into(),
            frame_9slice: "frame-9slice.png".into(),
            corner_gem: "corner-gem.png".into(),
            preview_frame: "preview-frame.png".into(),
            tab_active: "tab-active.png".into(),
            tab_unselected: "tab-unselected.png".into(),
            tab_disabled: "tab-disabled.png".into(),
            toggle_on: "toggle-on.png".into(),
            toggle_off: "toggle-off.png".into(),
            dropdown: "dropdown.png".into(),
            divider_ornament: "divider-ornament.png".into(),
        }
    }
}

/// Full parsed `skin.toml`.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize, Default)]
pub struct SkinToml {
    pub name: String,
    pub author: String,
    pub license: String,
    pub schema_version: u64,
    #[serde(default)]
    pub colors: Colors,
    #[serde(default)]
    pub fonts: Fonts,
    #[serde(default)]
    pub metrics: Metrics,
    #[serde(default)]
    pub assets: Assets,
}

/// Resolved skin after loading (custom or embedded) with assets loaded as `Image`.
#[derive(Debug)]
pub struct ResolvedSkin {
    pub toml: SkinToml,
    /// Assets loaded as Slint Images (key = asset name from `[assets]`).
    pub images: HashMap<String, Image>,
    /// Source of this skin.
    pub source: SkinSource,
}

/// Where the resolved skin came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkinSource {
    EmbeddedDefault,
    Custom { dir: PathBuf },
}

/// Embedded default skin.toml content.
const EMBEDDED_SKIN_TOML: &str = include_str!("../../../assets/skins/vesper-gothic/skin.toml");

/// Embedded asset bytes (name -> bytes). All paths from the default skin's `[assets]` section.
const EMBEDDED_ASSETS: &[(&str, &[u8])] = &[
    (
        "capture_icon",
        include_bytes!("../../../assets/skins/vesper-gothic/icons/capture.svg"),
    ),
    (
        "audio_icon",
        include_bytes!("../../../assets/skins/vesper-gothic/icons/audio.svg"),
    ),
    (
        "encoder_icon",
        include_bytes!("../../../assets/skins/vesper-gothic/icons/encoder.svg"),
    ),
    (
        "replay_buffer_icon",
        include_bytes!("../../../assets/skins/vesper-gothic/icons/replay-buffer.svg"),
    ),
    (
        "gallery_icon",
        include_bytes!("../../../assets/skins/vesper-gothic/icons/gallery.svg"),
    ),
    (
        "frame_9slice",
        include_bytes!("../../../assets/skins/vesper-gothic/frame-9slice.png"),
    ),
    (
        "corner_gem",
        include_bytes!("../../../assets/skins/vesper-gothic/corner-gem.png"),
    ),
    (
        "preview_frame",
        include_bytes!("../../../assets/skins/vesper-gothic/preview-frame.png"),
    ),
    (
        "tab_active",
        include_bytes!("../../../assets/skins/vesper-gothic/tab-active.png"),
    ),
    (
        "tab_unselected",
        include_bytes!("../../../assets/skins/vesper-gothic/tab-unselected.png"),
    ),
    (
        "tab_disabled",
        include_bytes!("../../../assets/skins/vesper-gothic/tab-disabled.png"),
    ),
    (
        "toggle_on",
        include_bytes!("../../../assets/skins/vesper-gothic/toggle-on.png"),
    ),
    (
        "toggle_off",
        include_bytes!("../../../assets/skins/vesper-gothic/toggle-off.png"),
    ),
    (
        "dropdown",
        include_bytes!("../../../assets/skins/vesper-gothic/dropdown.png"),
    ),
    (
        "divider_ornament",
        include_bytes!("../../../assets/skins/vesper-gothic/divider-ornament.png"),
    ),
];

/// Parse a skin TOML string into `SkinToml`.
fn parse_skin_toml(toml_str: &str) -> Result<SkinToml, SkinError> {
    let skin: SkinToml = toml::from_str(toml_str)?;
    Ok(skin)
}

/// Load an image from bytes (PNG or SVG) with format hint.
fn load_image_from_bytes(bytes: &[u8], format_hint: Option<&str>) -> Result<Image, SkinError> {
    // Determine format from hint or fallback to "png"
    let fmt = format_hint.unwrap_or("png");
    Image::load_from_data(bytes, Some(fmt))
        .map_err(|e| SkinError::Validation(format!("Failed to load image ({fmt}): {e}")))
}

/// Load image from file path.
fn load_image_from_path(path: &Path) -> Result<Image, SkinError> {
    Image::load_from_path(path)
        .map_err(|e| SkinError::Validation(format!("Failed to load image from {:?}: {e}", path)))
}

/// Load all assets from embedded defaults.
fn load_embedded_assets() -> Result<HashMap<String, Image>, SkinError> {
    let mut images = HashMap::new();
    for (name, bytes) in EMBEDDED_ASSETS {
        let fmt = if name.ends_with("_icon") {
            Some("svg")
        } else {
            Some("png")
        };
        let img = load_image_from_bytes(bytes, fmt)?;
        images.insert((*name).to_string(), img);
    }
    Ok(images)
}

/// Load assets from a custom skin directory, falling back to embedded per-slot.
fn load_custom_assets(
    skin_dir: &Path,
    assets: &Assets,
    embedded_images: &HashMap<String, Image>,
) -> Result<HashMap<String, Image>, SkinError> {
    let mut images = HashMap::new();
    let asset_fields = [
        ("capture_icon", &assets.capture_icon, Some("svg")),
        ("audio_icon", &assets.audio_icon, Some("svg")),
        ("encoder_icon", &assets.encoder_icon, Some("svg")),
        (
            "replay_buffer_icon",
            &assets.replay_buffer_icon,
            Some("svg"),
        ),
        ("gallery_icon", &assets.gallery_icon, Some("svg")),
        ("frame_9slice", &assets.frame_9slice, Some("png")),
        ("corner_gem", &assets.corner_gem, Some("png")),
        ("preview_frame", &assets.preview_frame, Some("png")),
        ("tab_active", &assets.tab_active, Some("png")),
        ("tab_unselected", &assets.tab_unselected, Some("png")),
        ("tab_disabled", &assets.tab_disabled, Some("png")),
        ("toggle_on", &assets.toggle_on, Some("png")),
        ("toggle_off", &assets.toggle_off, Some("png")),
        ("dropdown", &assets.dropdown, Some("png")),
        ("divider_ornament", &assets.divider_ornament, Some("png")),
    ];

    for (name, rel_path, _fmt) in asset_fields {
        let full_path = skin_dir.join(rel_path);
        match load_image_from_path(&full_path) {
            Ok(img) => {
                images.insert(name.to_string(), img);
            }
            Err(e) => {
                tracing::warn!(asset = name, path = %full_path.display(), "custom asset missing/broken, falling back to embedded: {}", e);
                let embedded = embedded_images
                    .get(name)
                    .ok_or(SkinError::MissingEmbeddedAsset(name))?
                    .clone();
                images.insert(name.to_string(), embedded);
            }
        }
    }
    Ok(images)
}

/// Apply nine-slice edges to the frame and preview-frame images using metrics from skin.
fn apply_frame_nine_slice(
    images: &mut HashMap<String, Image>,
    metrics: &Metrics,
) -> Result<(), SkinError> {
    if let Some(frame_img) = images.get_mut("frame_9slice") {
        frame_img.set_nine_slice_edges(
            metrics.frame_slice_top_px as u16,
            metrics.frame_slice_right_px as u16,
            metrics.frame_slice_bottom_px as u16,
            metrics.frame_slice_left_px as u16,
        );
    } else {
        return Err(SkinError::MissingEmbeddedAsset("frame_9slice"));
    }

    if let Some(preview_img) = images.get_mut("preview_frame") {
        preview_img.set_nine_slice_edges(
            metrics.preview_frame_slice_top_px as u16,
            metrics.preview_frame_slice_right_px as u16,
            metrics.preview_frame_slice_bottom_px as u16,
            metrics.preview_frame_slice_left_px as u16,
        );
    }
    Ok(())
}

/// Parse hex color string (#RRGGBB or #RRGGBBAA) to Slint color string (pass-through validated).
fn validate_color(hex: &str) -> Result<String, SkinError> {
    let h = hex.trim_start_matches('#');
    if !(h.len() == 6 || h.len() == 8) {
        return Err(SkinError::ColorParse(hex.to_string()));
    }
    // Validate hex digits
    for c in h.chars() {
        if !c.is_ascii_hexdigit() {
            return Err(SkinError::ColorParse(hex.to_string()));
        }
    }
    // Valid; return as-is for Slint (it accepts #RRGGBB or #RRGGBBAA)
    Ok(hex.to_string())
}

/// Parse hex color string (#RRGGBB or #RRGGBBAA) to (alpha, red, green, blue) bytes.
pub fn parse_hex_color(hex: &str) -> Result<(u8, u8, u8, u8), SkinError> {
    validate_color(hex)?;
    let h = hex.trim_start_matches('#');
    if h.len() == 6 {
        let r =
            u8::from_str_radix(&h[0..2], 16).map_err(|_| SkinError::ColorParse(hex.to_string()))?;
        let g =
            u8::from_str_radix(&h[2..4], 16).map_err(|_| SkinError::ColorParse(hex.to_string()))?;
        let b =
            u8::from_str_radix(&h[4..6], 16).map_err(|_| SkinError::ColorParse(hex.to_string()))?;
        Ok((255, r, g, b))
    } else {
        let a =
            u8::from_str_radix(&h[0..2], 16).map_err(|_| SkinError::ColorParse(hex.to_string()))?;
        let r =
            u8::from_str_radix(&h[2..4], 16).map_err(|_| SkinError::ColorParse(hex.to_string()))?;
        let g =
            u8::from_str_radix(&h[4..6], 16).map_err(|_| SkinError::ColorParse(hex.to_string()))?;
        let b =
            u8::from_str_radix(&h[6..8], 16).map_err(|_| SkinError::ColorParse(hex.to_string()))?;
        Ok((a, r, g, b))
    }
}

/// Validate the embedded skin's schema version (hard requirement).
fn validate_embedded_schema(skin: &SkinToml) -> Result<(), SkinError> {
    if skin.schema_version != 1 {
        return Err(SkinError::InvalidSchemaVersion(skin.schema_version));
    }
    Ok(())
}

/// Load and resolve the skin:
/// - If `VESPER_SKIN_DIR` is set, attempt to load custom skin from that directory.
///   Any parse/load error or schema_version != 1 → warn and fall back to embedded default.
/// - Embedded default is baked in; parse/load failure or schema_version != 1 → hard error.
pub fn load_skin() -> Result<ResolvedSkin, SkinError> {
    // 1. Load embedded default first (hard requirement).
    let embedded_toml = parse_skin_toml(EMBEDDED_SKIN_TOML)?;
    validate_embedded_schema(&embedded_toml)?;
    let mut embedded_images = load_embedded_assets()?;
    apply_frame_nine_slice(&mut embedded_images, &embedded_toml.metrics)?;

    // 2. Check for custom skin override.
    if let Ok(custom_dir) = std::env::var("VESPER_SKIN_DIR") {
        let custom_path = PathBuf::from(custom_dir);
        let skin_toml_path = custom_path.join("skin.toml");

        // Try to read and parse custom skin.toml
        let custom_toml_str = match std::fs::read_to_string(&skin_toml_path) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(dir = %custom_path.display(), "Failed to read custom skin.toml, falling back to embedded: {}", e);
                return Ok(ResolvedSkin {
                    toml: embedded_toml,
                    images: embedded_images,
                    source: SkinSource::EmbeddedDefault,
                });
            }
        };

        // Parse custom
        let mut custom_toml = match parse_skin_toml(&custom_toml_str) {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!(dir = %custom_path.display(), "Failed to parse custom skin.toml, falling back to embedded: {}", e);
                return Ok(ResolvedSkin {
                    toml: embedded_toml,
                    images: embedded_images,
                    source: SkinSource::EmbeddedDefault,
                });
            }
        };

        // Schema version check for custom (non-fatal)
        if custom_toml.schema_version != 1 {
            tracing::warn!(dir = %custom_path.display(), version = custom_toml.schema_version, "Custom skin has unsupported schema_version, falling back to embedded");
            return Ok(ResolvedSkin {
                toml: embedded_toml,
                images: embedded_images,
                source: SkinSource::EmbeddedDefault,
            });
        }

        // Validate custom colors (per-field fallback via validate_color)
        let mut validated_colors = Colors::default();
        let custom_colors = &custom_toml.colors;
        let embedded_colors = &embedded_toml.colors;
        macro_rules! validate_or_fallback {
            ($field:ident) => {
                match validate_color(&custom_colors.$field) {
                    Ok(v) => validated_colors.$field = v,
                    Err(e) => {
                        tracing::warn!(
                            field = stringify!($field),
                            "Invalid color in custom skin, using embedded default: {}",
                            e
                        );
                        validated_colors.$field = embedded_colors.$field.clone();
                    }
                }
            };
        }
        validate_or_fallback!(canvas);
        validate_or_fallback!(surface);
        validate_or_fallback!(surface_raised);
        validate_or_fallback!(border_subtle);
        validate_or_fallback!(frame_steel);
        validate_or_fallback!(text_primary);
        validate_or_fallback!(text_secondary);
        validate_or_fallback!(text_disabled);
        validate_or_fallback!(accent_crimson);
        validate_or_fallback!(accent_crimson_strong);
        custom_toml.colors = validated_colors;

        // Validate fonts (non-empty strings)
        if custom_toml.fonts.heading.trim().is_empty() || custom_toml.fonts.body.trim().is_empty() {
            tracing::warn!("Custom skin has empty font name(s), using embedded defaults");
            custom_toml.fonts = embedded_toml.fonts.clone();
        }

        // Load custom assets with per-slot fallback
        let mut custom_images =
            load_custom_assets(&custom_path, &custom_toml.assets, &embedded_images)?;

        // Apply nine-slice to custom frame
        apply_frame_nine_slice(&mut custom_images, &custom_toml.metrics)?;

        tracing::info!(dir = %custom_path.display(), name = %custom_toml.name, "Loaded custom skin");
        return Ok(ResolvedSkin {
            toml: custom_toml,
            images: custom_images,
            source: SkinSource::Custom { dir: custom_path },
        });
    }

    // 3. No custom dir → use embedded.
    tracing::info!("Using embedded default skin (Vesper Gothic)");
    Ok(ResolvedSkin {
        toml: embedded_toml,
        images: embedded_images,
        source: SkinSource::EmbeddedDefault,
    })
}

/// Map an embedded asset slot name to its relative path in the default skin dir.
#[cfg(test)]
fn embedded_rel_path(name: &str) -> Option<&'static str> {
    Some(match name {
        "capture_icon" => "icons/capture.svg",
        "audio_icon" => "icons/audio.svg",
        "encoder_icon" => "icons/encoder.svg",
        "replay_buffer_icon" => "icons/replay-buffer.svg",
        "gallery_icon" => "icons/gallery.svg",
        "frame_9slice" => "frame-9slice.png",
        "corner_gem" => "corner-gem.png",
        "preview_frame" => "preview-frame.png",
        "tab_active" => "tab-active.png",
        "tab_unselected" => "tab-unselected.png",
        "tab_disabled" => "tab-disabled.png",
        "toggle_on" => "toggle-on.png",
        "toggle_off" => "toggle-off.png",
        "dropdown" => "dropdown.png",
        "divider_ornament" => "divider-ornament.png",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::sync::Mutex;
    use tempfile::TempDir;

    /// Serialize env-var-based tests: cargo test runs tests in parallel and
    /// `VESPER_SKIN_DIR` is process-global.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// Copy embedded asset files into `dir` (creating subdirs), skipping `skip` if set.
    fn copy_embedded_assets(dir: &Path, skip: Option<&str>) {
        for &(name, bytes) in EMBEDDED_ASSETS.iter() {
            if Some(name) == skip {
                continue;
            }
            let rel = embedded_rel_path(name).expect("known embedded asset name");
            let target = dir.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&target, bytes).unwrap();
        }
    }

    fn write_custom_toml(dir: &Path, toml_str: &str) {
        fs::write(dir.join("skin.toml"), toml_str).unwrap();
    }

    fn custom_toml_string(skin: SkinToml) -> String {
        toml::to_string(&skin).unwrap()
    }

    #[test]
    fn test_parse_embedded_default_ok() {
        let skin = parse_skin_toml(EMBEDDED_SKIN_TOML).expect("embedded skin.toml must parse");
        assert_eq!(skin.schema_version, 1);
        assert_eq!(skin.name, "Vesper Gothic");
        assert_eq!(skin.colors.canvas, "#0B0B0D");
        assert_eq!(skin.metrics.frame_slice_left_px, 32);
        assert!(skin.assets.frame_9slice.ends_with(".png"));
    }

    #[test]
    fn test_embedded_assets_load() {
        let images = load_embedded_assets().expect("embedded assets must load");
        assert_eq!(images.len(), 15);
        assert!(images.contains_key("frame_9slice"));
        assert!(images.contains_key("preview_frame"));
        assert!(images.contains_key("capture_icon"));
    }

    #[test]
    fn test_embedded_default_integrity() {
        // The embedded skin must parse, validate its schema, and load every asset.
        let skin = parse_skin_toml(EMBEDDED_SKIN_TOML).unwrap();
        assert!(validate_embedded_schema(&skin).is_ok());
        let _images = load_embedded_assets().unwrap();
    }

    #[test]
    fn test_embedded_schema_mismatch_is_hard_error() {
        let mut skin = parse_skin_toml(EMBEDDED_SKIN_TOML).unwrap();
        skin.schema_version = 2;
        let err = validate_embedded_schema(&skin).unwrap_err();
        assert!(matches!(err, SkinError::InvalidSchemaVersion(2)));
    }

    #[test]
    fn test_malformed_toml_returns_error() {
        let bad = "name = \"X\"\nschema_version = 1\n[colors\n";
        let err = parse_skin_toml(bad).unwrap_err();
        assert!(matches!(err, SkinError::TomlParse(_)));
    }

    #[test]
    fn test_invalid_color_hex() {
        assert!(matches!(
            validate_color("#GGGGGG"),
            Err(SkinError::ColorParse(_))
        ));
        assert!(validate_color("#0B0B0D").is_ok());
        assert!(validate_color("#0B0B0D40").is_ok());
    }

    #[test]
    fn test_parse_hex_color_values() {
        assert_eq!(parse_hex_color("#0B0B0D").unwrap(), (255, 11, 11, 13));
        assert_eq!(parse_hex_color("#FF804020").unwrap(), (255, 128, 64, 32));
        assert!(parse_hex_color("#12").is_err());
    }

    #[test]
    fn test_nonexistent_skin_dir_falls_back_to_embedded() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("VESPER_SKIN_DIR", "/tmp/vesper-nonexistent-skin-dir-test");
        let resolved = load_skin().expect("nonexistent skin dir must fall back, not fail");
        std::env::remove_var("VESPER_SKIN_DIR");

        assert!(matches!(resolved.source, SkinSource::EmbeddedDefault));
        assert_eq!(resolved.toml.schema_version, 1);
    }

    #[test]
    fn test_invalid_schema_version_custom_falls_back() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = TempDir::new().unwrap();
        let mut skin = parse_skin_toml(EMBEDDED_SKIN_TOML).unwrap();
        skin.schema_version = 2;
        write_custom_toml(tmp.path(), &custom_toml_string(skin));
        copy_embedded_assets(tmp.path(), None);

        std::env::set_var("VESPER_SKIN_DIR", tmp.path());
        let resolved = load_skin().unwrap();
        std::env::remove_var("VESPER_SKIN_DIR");

        assert!(matches!(resolved.source, SkinSource::EmbeddedDefault));
        assert_eq!(resolved.toml.schema_version, 1);
    }

    #[test]
    fn test_malformed_custom_toml_falls_back() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = TempDir::new().unwrap();
        write_custom_toml(tmp.path(), "not = \"valid toml = =");
        copy_embedded_assets(tmp.path(), None);

        std::env::set_var("VESPER_SKIN_DIR", tmp.path());
        let resolved = load_skin().unwrap();
        std::env::remove_var("VESPER_SKIN_DIR");

        assert!(matches!(resolved.source, SkinSource::EmbeddedDefault));
    }

    #[test]
    fn test_missing_asset_slot_falls_back() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = TempDir::new().unwrap();
        write_custom_toml(tmp.path(), EMBEDDED_SKIN_TOML);
        copy_embedded_assets(tmp.path(), Some("frame_9slice")); // omit the 9-slice frame

        std::env::set_var("VESPER_SKIN_DIR", tmp.path());
        let resolved = load_skin().expect("missing slot must fall back, never fail");
        std::env::remove_var("VESPER_SKIN_DIR");

        assert!(matches!(resolved.source, SkinSource::Custom { .. }));
        // frame_9slice is still present (from embedded fallback)
        assert!(resolved.images.contains_key("frame_9slice"));
        assert!(resolved.images.contains_key("tab_active"));
    }

    #[test]
    fn test_vesper_skin_dir_override_picks_custom_colors() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = TempDir::new().unwrap();
        let mut skin = parse_skin_toml(EMBEDDED_SKIN_TOML).unwrap();
        skin.colors.canvas = "#FF0000".to_string();
        skin.name = "Custom Red".to_string();
        write_custom_toml(tmp.path(), &custom_toml_string(skin));
        copy_embedded_assets(tmp.path(), None);

        std::env::set_var("VESPER_SKIN_DIR", tmp.path());
        let resolved = load_skin().unwrap();
        std::env::remove_var("VESPER_SKIN_DIR");

        assert!(matches!(resolved.source, SkinSource::Custom { .. }));
        assert_eq!(resolved.toml.colors.canvas, "#FF0000");
        assert_eq!(resolved.toml.name, "Custom Red");
    }

    #[test]
    fn test_broken_color_hex_falls_back_per_field() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = TempDir::new().unwrap();
        let mut skin = parse_skin_toml(EMBEDDED_SKIN_TOML).unwrap();
        skin.colors.canvas = "#GGGGGG".to_string(); // invalid hex
        write_custom_toml(tmp.path(), &custom_toml_string(skin));
        copy_embedded_assets(tmp.path(), None);

        std::env::set_var("VESPER_SKIN_DIR", tmp.path());
        let resolved = load_skin().unwrap();
        std::env::remove_var("VESPER_SKIN_DIR");

        // Broken color fell back to the embedded canvas color
        assert_eq!(resolved.toml.colors.canvas, "#0B0B0D");
        assert!(matches!(resolved.source, SkinSource::Custom { .. }));
    }

    #[test]
    fn test_no_env_var_uses_embedded() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::remove_var("VESPER_SKIN_DIR");
        let resolved = load_skin().unwrap();

        assert!(matches!(resolved.source, SkinSource::EmbeddedDefault));
        assert_eq!(resolved.toml.name, "Vesper Gothic");
    }
}
