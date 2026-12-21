//! Feature panel contract.

use crate::config::Control;
use crate::error::VesperError;

/// A feature panel that exposes its schema, preview visibility, and event handling.
pub trait FeaturePanel {
    /// Whether this panel shows a preview frame.
    fn show_preview(&self) -> bool;

    /// Returns the panel's identity.
    fn id(&self) -> &str;

    /// Returns the panel's title.
    fn title(&self) -> &str;

    /// Returns the panel's ordering in the tab row.
    fn order(&self) -> usize;

    /// Returns the schema/model controls for this panel.
    fn build_model(&self) -> Vec<Control>;

    /// Handles a user action (button click, etc.).
    fn handle_action(&mut self, action: &str) -> Result<(), VesperError>;
}
