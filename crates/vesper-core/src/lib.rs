//! Vesper — a cross-platform screen recording and streaming application.
//!
//! # Features
//!
//! * Native `gpu-screen-recorder` backend (when available in `PATH`)
//! * Isolated in-memory mock backend for testing and CI
//! * KMS server capability error detection with actionable hints
//! * Slint-based UI with status/banner strips and backend-specific preview placeholders

pub mod backend;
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
pub use panel_impl::{AudioPanel, CapturePanel, ReplayPanel, REPLAY_PRESET_SECS};
pub use state::{AppState, SessionMode};

// Re-exports for the app crate
pub use backend::{
    detect_kms_server_error, gsr_in_path, resolve_backend, BackendError, BackendResolution,
    BackendSelection, GSR_FALLBACK_WARNING,
};
