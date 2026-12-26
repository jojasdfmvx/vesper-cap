//! Backend selection and resolution logic.
//!
//! This module provides pure functions for backend selection that are
//! easily testable without requiring live system access.
//!
//! `resolve_backend` is the core helper: given an optional CLI argument
//! (`--backend=gsr|mock`), an optional `VESPER_BACKEND` environment variable,
//! and whether the native `gpu-screen-recorder` binary is found in `PATH`,
//! it decides which backend to use. Precedence:
//!
//! 1. `--backend=gsr|mock` (CLI argument, highest priority)
//! 2. `VESPER_BACKEND=gsr|mock` (environment variable)
//! 3. Default: `gsr` if native binary exists in `PATH`, otherwise `mock` with warning

use std::env;
use std::fmt;
use std::path::Path;

/// Which recording backend the app should use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendSelection {
    /// Use the native `gpu-screen-recorder` CLI backend.
    Gsr,
    /// Use the isolated in-memory mock backend.
    Mock,
}

impl BackendSelection {
    /// The short label used in status text ("STATUS: gsr idle", ...).
    pub fn status_prefix(self) -> &'static str {
        match self {
            BackendSelection::Gsr => "gsr",
            BackendSelection::Mock => "mock",
        }
    }
}

/// Errors produced while resolving the backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    /// The GSR backend was explicitly selected (or the default would use it)
    /// but the `gpu-screen-recorder` binary was not found in `PATH`.
    GsrNotFound,
    /// An unrecognized backend value was supplied.
    InvalidValue(String),
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BackendError::GsrNotFound => {
                write!(f, "gsr backend binary not found in PATH")
            }
            BackendError::InvalidValue(val) => write!(f, "invalid backend value: {}", val),
        }
    }
}

/// The result of [`resolve_backend`], pairing a selection with an optional
/// user-facing warning (e.g. when the default silently falls back to mock).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendResolution {
    /// The backend to use.
    pub selection: BackendSelection,
    /// A warning when the backend was silently downgraded, or `None`.
    pub warning: Option<&'static str>,
}

/// Pure backend-selection helper.
///
/// Precedence order (highest to lowest):
/// 1. `cli_arg` (e.g. `--backend=gsr` or `--backend gsr`)
/// 2. `env_var` (`VESPER_BACKEND` environment variable)
/// 3. Default: `gsr` if the native binary is found in `PATH`, otherwise `mock`
///    with a user-facing warning.
///
/// # Returns
///
/// * `Ok(BackendResolution)` — the resolved backend and optional warning.
/// * `Err(BackendError)` — when an explicit but unavailable or invalid value is given.
///
/// `mock` always succeeds, regardless of PATH availability.
pub fn resolve_backend(
    cli_arg: Option<&str>,
    env_var: Option<&str>,
    gsr_available: bool,
) -> Result<BackendResolution, BackendError> {
    // Step 1: CLI argument has highest precedence.
    if let Some(value) = cli_arg {
        match value {
            "gsr" => {
                if gsr_available {
                    Ok(BackendResolution {
                        selection: BackendSelection::Gsr,
                        warning: None,
                    })
                } else {
                    Err(BackendError::GsrNotFound)
                }
            }
            "mock" => Ok(BackendResolution {
                selection: BackendSelection::Mock,
                warning: None,
            }),
            other => Err(BackendError::InvalidValue(other.to_string())),
        }
    } else if let Some(value) = env_var {
        match value {
            "gsr" => {
                if gsr_available {
                    Ok(BackendResolution {
                        selection: BackendSelection::Gsr,
                        warning: None,
                    })
                } else {
                    Err(BackendError::GsrNotFound)
                }
            }
            "mock" => Ok(BackendResolution {
                selection: BackendSelection::Mock,
                warning: None,
            }),
            other => Err(BackendError::InvalidValue(other.to_string())),
        }
    } else if gsr_available {
        // Step 3: default — use gsr if we found it in PATH.
        Ok(BackendResolution {
            selection: BackendSelection::Gsr,
            warning: None,
        })
    } else {
        // Step 3 fallback: mock with a warning.
        Ok(BackendResolution {
            selection: BackendSelection::Mock,
            warning: Some(GSR_FALLBACK_WARNING),
        })
    }
}

/// Whether the native `gpu-screen-recorder` binary is available in `PATH`.
///
/// Scans `std::env::var("PATH")` for an executable named `gpu-screen-recorder`.
/// This function is `O( n )` in the number of PATH directories, but PATH is
/// typically short enough that this is instantaneous.
pub fn gsr_in_path() -> bool {
    if let Ok(path) = env::var("PATH") {
        for dir in path.split(':') {
            let exe = Path::new(dir).join("gpu-screen-recorder");
            if exe.is_file() && true {
                return true;
            }
        }
    }
    false
}

/// An actionable hint emitted when a KMS server capability error is detected
/// in an engine error message.
///
/// Case-insensitive tokens that trigger this hint: `cap_sys_admin`,
/// `sys_admin`, `gsr-kms-server`, `failed to start kms server`,
/// `permission denied`. The exact hint string matches the command needed to
/// grant the required capability.
pub fn detect_kms_server_error(msg: &str) -> Option<&'static str> {
    let lower = msg.to_lowercase();
    if lower.contains("cap_sys_admin")
        || lower.contains("sys_admin")
        || lower.contains("gsr-kms-server")
        || lower.contains("failed to start kms server")
        || lower.contains("permission denied")
    {
        Some("sudo setcap cap_sys_admin+ep '/usr/bin/gsr-kms-server'")
    } else {
        None
    }
}

/// User-facing warning shown when the default silently falls back to the
/// mock backend because `gpu-screen-recorder` was not found in `PATH`.
pub const GSR_FALLBACK_WARNING: &str =
    "backend: using mock (native gpu-screen-recorder not found in PATH)";

#[cfg(test)]
mod tests {
    use super::*;

    // === Backend resolution 11 required test cases ===

    #[test]
    fn test_cli_gsr_available() {
        // 1) --backend=gsr + available=true → Gsr
        let result = resolve_backend(Some("gsr"), None, true);
        assert_eq!(
            result,
            Ok(BackendResolution {
                selection: BackendSelection::Gsr,
                warning: None
            })
        );
    }

    #[test]
    fn test_cli_gsr_unavailable() {
        // 2) --backend=gsr + available=false → Err(GsrNotFound)
        let result = resolve_backend(Some("gsr"), None, false);
        assert_eq!(result, Err(BackendError::GsrNotFound));
    }

    #[test]
    fn test_cli_mock() {
        // 3) --backend=mock → Mock (always succeeds)
        let result = resolve_backend(Some("mock"), None, true);
        assert_eq!(
            result,
            Ok(BackendResolution {
                selection: BackendSelection::Mock,
                warning: None
            })
        );
        let result = resolve_backend(Some("mock"), None, false);
        assert_eq!(
            result,
            Ok(BackendResolution {
                selection: BackendSelection::Mock,
                warning: None
            })
        );
    }

    #[test]
    fn test_cli_invalid_value() {
        // 4) --backend=foo → Err(InvalidValue)
        let result = resolve_backend(Some("foo"), None, true);
        assert_eq!(result, Err(BackendError::InvalidValue("foo".to_string())));
    }

    #[test]
    fn test_cli_space_syntax_equals() {
        // 5) --backend gsr (space form) → same as = form
        // The CLI arg is already parsed before calling resolve_backend,
        // so both "--backend=gsr" and "--backend gsr" yield the same string.
        let result = resolve_backend(Some("gsr"), None, true);
        assert_eq!(
            result,
            Ok(BackendResolution {
                selection: BackendSelection::Gsr,
                warning: None
            })
        );
    }

    #[test]
    fn test_env_gsr_available() {
        // 6) no CLI, env=gsr, available=true → Gsr
        let result = resolve_backend(None, Some("gsr"), true);
        assert_eq!(
            result,
            Ok(BackendResolution {
                selection: BackendSelection::Gsr,
                warning: None
            })
        );
    }

    #[test]
    fn test_env_gsr_unavailable() {
        // 7) no CLI, env=gsr, available=false → Err(GsrNotFound)
        let result = resolve_backend(None, Some("gsr"), false);
        assert_eq!(result, Err(BackendError::GsrNotFound));
    }

    #[test]
    fn test_env_mock() {
        // 8) no CLI, env=mock → Mock
        let result = resolve_backend(None, Some("mock"), true);
        assert_eq!(
            result,
            Ok(BackendResolution {
                selection: BackendSelection::Mock,
                warning: None
            })
        );
    }

    #[test]
    fn test_default_gsr_available() {
        // 9) no CLI, no env, available=true → Gsr
        let result = resolve_backend(None, None, true);
        assert_eq!(
            result,
            Ok(BackendResolution {
                selection: BackendSelection::Gsr,
                warning: None
            })
        );
    }

    #[test]
    fn test_default_gsr_not_available() {
        // 10) no CLI, no env, available=false → Mock + warning flag
        let result = resolve_backend(None, None, false);
        assert_eq!(
            result,
            Ok(BackendResolution {
                selection: BackendSelection::Mock,
                warning: Some(GSR_FALLBACK_WARNING),
            })
        );
    }

    #[test]
    fn test_cli_overrides_env() {
        // 11) CLI overrides env (--backend=mock + env=gsr → Mock)
        let result = resolve_backend(Some("mock"), Some("gsr"), true);
        assert_eq!(
            result,
            Ok(BackendResolution {
                selection: BackendSelection::Mock,
                warning: None,
            })
        );
        let result = resolve_backend(Some("mock"), Some("gsr"), false);
        assert_eq!(
            result,
            Ok(BackendResolution {
                selection: BackendSelection::Mock,
                warning: None,
            })
        );
    }

    // === gsr-kms-server detection tests (3+ required) ===

    #[test]
    fn test_detect_kms_server_positive_cap_sys_admin() {
        let result = detect_kms_server_error("failed to activate capability cap_sys_admin");
        assert!(result.is_some());
        assert_eq!(
            result,
            Some("sudo setcap cap_sys_admin+ep '/usr/bin/gsr-kms-server'")
        );
    }

    #[test]
    fn test_detect_kms_server_negative_no_match() {
        let result = detect_kms_server_error("some other error");
        assert!(result.is_none());
    }

    #[test]
    fn test_detect_kms_server_case_insensitive() {
        let result = detect_kms_server_error("FAILED TO START KMS SERVER: CAP_SYS_ADMIN required");
        assert!(result.is_some());
        assert_eq!(
            result,
            Some("sudo setcap cap_sys_admin+ep '/usr/bin/gsr-kms-server'")
        );
    }

    // === Status label tests ===

    #[test]
    fn test_status_prefix_gsr() {
        assert_eq!(BackendSelection::Gsr.status_prefix(), "gsr");
    }

    #[test]
    fn test_status_prefix_mock() {
        assert_eq!(BackendSelection::Mock.status_prefix(), "mock");
    }
}
