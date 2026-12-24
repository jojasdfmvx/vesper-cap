//! Engine commands and events.

/// UI-to-engine commands.
///
/// These are sent over a Tokio mpsc channel to the backend.
#[derive(Debug, Clone)]
pub enum Command {
    /// Start a recording session.
    Start,
    /// Stop the current recording session.
    Stop,
    /// Toggle the pause state.
    TogglePause,
    /// Set the pause state explicitly.
    SetPaused(bool),
    /// Save a replay with the given duration.
    SaveReplay {
        /// Duration of the replay to save in seconds.
        duration_secs: u64,
    },
    /// Save the current replay buffer.
    ReplaySave,
    /// Start regular recording mode.
    StartRegularRecording,
    /// Stop regular recording mode.
    StopRegularRecording,
}

/// Asynchronous engine events published to the UI.
///
/// These are sent over a separate mpsc channel for one-shot notifications.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    /// A recording session has started.
    RecordingStarted,
    /// The recording session has stopped.
    RecordingStopped,
    /// A replay has been saved to the given path.
    ReplaySaved {
        /// The file path of the saved replay.
        path: String,
    },
    /// The engine has exited.
    EngineExited,
    /// A command was rejected by the engine.
    CommandRejected {
        /// The type/name of the command that was rejected.
        command_type: String,
        /// The reason for rejection.
        reason: String,
    },
}
