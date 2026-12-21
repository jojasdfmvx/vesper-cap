//! Application state types.

/// The session mode of the recording engine.
///
/// `Starting` is a distinct state representing the initial state before the
/// engine is ready.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SessionMode {
    /// Initial state, engine not yet started.
    #[default]
    Starting,
    /// Engine is idle, no active recording.
    Idle,
    /// Engine is actively recording.
    Recording,
    /// Recording is paused.
    Paused,
    /// Engine is in the process of saving a replay.
    ReplaySaving,
}

/// The latest application state published to the UI.
#[derive(Debug, Clone, Default)]
pub struct AppState {
    /// The current session mode.
    pub mode: SessionMode,
    /// Whether an operation is in flight.
    pub in_flight: bool,
    /// The path of the last saved replay, if any.
    pub last_saved_path: Option<String>,
    /// The last error message, if any.
    pub last_error: Option<String>,
}

impl AppState {
    /// Create a new AppState in the initial `Starting` state.
    pub fn new() -> Self {
        Self {
            mode: SessionMode::Starting,
            in_flight: false,
            last_saved_path: None,
            last_error: None,
        }
    }
}
