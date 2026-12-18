//! Linux Wayland session detection and executable lookup helpers.

#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use thiserror::Error;

/// A verified Wayland session environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaylandSession {
    display: String,
}

impl WaylandSession {
    /// Detects the current process environment as a Wayland session.
    pub fn detect() -> Result<Self, SessionError> {
        let display = env::var_os("WAYLAND_DISPLAY");
        let session_type = env::var_os("XDG_SESSION_TYPE");
        Self::detect_from(display.as_deref(), session_type.as_deref())
    }

    /// Detects a session from explicit environment values.
    ///
    /// `WAYLAND_DISPLAY` must be present and non-empty. If `XDG_SESSION_TYPE`
    /// is present, it must be `wayland` (case-insensitive); an unset or empty
    /// value is tolerated when a display name is available.
    pub fn detect_from(
        wayland_display: Option<&OsStr>,
        session_type: Option<&OsStr>,
    ) -> Result<Self, SessionError> {
        if let Some(session_type) = session_type {
            let session_type = session_type.to_string_lossy();
            if !session_type.is_empty() && !session_type.eq_ignore_ascii_case("wayland") {
                return Err(SessionError::NotWaylandSession {
                    session_type: session_type.into_owned(),
                });
            }
        }

        let Some(display) = wayland_display else {
            return Err(SessionError::MissingDisplay);
        };
        let display = display.to_string_lossy();
        if display.is_empty() {
            return Err(SessionError::MissingDisplay);
        }

        Ok(Self {
            display: display.into_owned(),
        })
    }

    /// Value of `WAYLAND_DISPLAY` for this session.
    pub fn display(&self) -> &str {
        &self.display
    }
}

/// Reasons a Wayland session could not be confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SessionError {
    #[error("WAYLAND_DISPLAY is not set; a Wayland session is required")]
    MissingDisplay,
    #[error("XDG_SESSION_TYPE is `{session_type}`, not `wayland`")]
    NotWaylandSession { session_type: String },
}

/// Looks up an executable on `PATH`.
pub fn find_program(program: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH");
    find_in_path(program, path.as_deref())
}

pub(crate) fn find_in_path(program: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    let path = path?;
    env::split_paths(path)
        .map(|directory| directory.join(program))
        .find(|candidate| is_executable_file(candidate))
}

fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    let Ok(metadata) = path.metadata() else {
        return false;
    };
    metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn os(value: &str) -> OsString {
        OsString::from(value)
    }

    #[test]
    fn accepts_wayland_display() {
        let session = WaylandSession::detect_from(Some(&os("wayland-1")), Some(&os("wayland")))
            .expect("valid wayland session");
        assert_eq!(session.display(), "wayland-1");
    }

    #[test]
    fn tolerates_missing_session_type_when_display_exists() {
        assert!(WaylandSession::detect_from(Some(&os("wayland-0")), None).is_ok());
        assert!(WaylandSession::detect_from(Some(&os("wayland-0")), Some(&os(""))).is_ok());
    }

    #[test]
    fn rejects_missing_or_empty_display() {
        assert_eq!(
            WaylandSession::detect_from(None, Some(&os("wayland"))),
            Err(SessionError::MissingDisplay)
        );
        assert_eq!(
            WaylandSession::detect_from(Some(&os("")), Some(&os("wayland"))),
            Err(SessionError::MissingDisplay)
        );
    }

    #[test]
    fn rejects_non_wayland_session_type() {
        let result = WaylandSession::detect_from(Some(&os("wayland-1")), Some(&os("x11")));
        assert_eq!(
            result,
            Err(SessionError::NotWaylandSession {
                session_type: "x11".to_owned()
            })
        );
    }

    #[test]
    fn finds_executable_programs_on_path() {
        let dir = tempfile::tempdir().expect("temp dir");
        let program = dir.path().join("lugsnap-fake-tool");
        fs::write(&program, b"#!/bin/sh\n").expect("write program");
        let mut permissions = fs::metadata(&program).expect("metadata").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&program, permissions).expect("chmod");

        let path = env::join_paths([dir.path()]).expect("join paths");
        let found = find_in_path("lugsnap-fake-tool", Some(path.as_os_str()));

        assert_eq!(found, Some(program));
        assert_eq!(find_in_path("lugsnap-fake-tool", None), None);
    }

    #[test]
    fn ignores_non_executable_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let program = dir.path().join("lugsnap-not-executable");
        fs::write(&program, b"data").expect("write file");
        let mut permissions = fs::metadata(&program).expect("metadata").permissions();
        permissions.set_mode(0o644);
        fs::set_permissions(&program, permissions).expect("chmod");

        let path = env::join_paths([dir.path()]).expect("join paths");
        assert_eq!(
            find_in_path("lugsnap-not-executable", Some(path.as_os_str())),
            None
        );
    }
}
