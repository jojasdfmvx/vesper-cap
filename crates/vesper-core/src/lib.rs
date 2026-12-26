//! Vesper Core Domain Types
//!
//! This crate provides the core domain types and contracts for the Vesper Cap
//! application. It defines `AppState`, `Command`, `EngineEvent`,
//! `RecorderBackend`, `FeaturePanel`, and the Control schema model.
//!
//! # Architecture
//!
//! The engine boundary uses:
//! - Tokio `mpsc` for UI-to-engine commands
//! - Tokio `watch` for latest application state
//! - Separate `mpsc` for one-shot notifications/events
//! - Preview frames are never on the state bus (in-memory mock only)

pub mod config;
pub mod devices;
pub mod error;
pub mod event;
pub mod gsr;
pub mod mock;
pub mod panel;
pub mod panel_impl;
pub mod state;

// Re-exports for convenience
pub use config::{
    Control, ControlKind, DropdownOption, DropdownSource, RecordingConfig, ValidationResult,
};
pub use devices::DeviceOptions;
pub use error::VesperError;
pub use event::{Command, EngineEvent};
pub use mock::{BackendChannels, BackendRunner, MockBackend, PreviewFrame, RecorderBackend};
pub use panel::FeaturePanel;
pub use panel_impl::{AudioPanel, CapturePanel};
pub use state::{AppState, SessionMode};

#[cfg(test)]
#[path = "tests.rs"]
mod unit_tests;
