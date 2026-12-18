use lugsnap_application::{ApplicationError, CaptureError, ClipboardError, OcrError, ToolError};
use lugsnap_config::ConfigError;
use thiserror::Error;

/// Stable error classification used in JSON error output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Missing external program or unsupported Wayland session.
    MissingDependency,
    /// A capture could not run because the session is not Wayland.
    UnsupportedSession,
    /// The user dismissed region selection.
    CaptureCancelled,
    /// Any other application/runtime failure.
    Application,
}

impl ErrorKind {
    /// Stable string used in JSON error objects.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingDependency => "missing_dependency",
            Self::UnsupportedSession => "unsupported_session",
            Self::CaptureCancelled => "capture_cancelled",
            Self::Application => "application_error",
        }
    }

    /// Process exit code documented by the CLI help.
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::MissingDependency | Self::UnsupportedSession => 3,
            Self::CaptureCancelled => 4,
            Self::Application => 1,
        }
    }
}

/// Error type rendered according to the CLI's human/JSON conventions.
#[derive(Debug, Error)]
#[error("{message}")]
pub struct CliError {
    kind: ErrorKind,
    message: String,
}

impl CliError {
    /// Creates an application error with exit code 1.
    pub fn application(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Application,
            message: message.into(),
        }
    }

    /// Maps a configuration failure to a runtime application error.
    pub fn from_config(error: ConfigError) -> Self {
        Self::application(error.to_string())
    }

    /// Classifies an application-layer failure into the documented exit codes.
    pub fn from_application(error: ApplicationError) -> Self {
        let message = error.to_string();
        let kind = match &error {
            ApplicationError::Capture(CaptureError::Cancelled) => ErrorKind::CaptureCancelled,
            ApplicationError::Capture(CaptureError::UnsupportedSession(_))
            | ApplicationError::Clipboard(ClipboardError::UnsupportedSession(_)) => {
                ErrorKind::UnsupportedSession
            }
            ApplicationError::Capture(CaptureError::Tool(ToolError::MissingProgram { .. }))
            | ApplicationError::Clipboard(ClipboardError::Tool(ToolError::MissingProgram {
                ..
            }))
            | ApplicationError::Ocr(OcrError::Tool(ToolError::MissingProgram { .. })) => {
                ErrorKind::MissingDependency
            }
            ApplicationError::Capture(_)
            | ApplicationError::Export(_)
            | ApplicationError::Clipboard(_)
            | ApplicationError::Ocr(_) => ErrorKind::Application,
        };
        Self { kind, message }
    }

    /// Stable error kind string.
    #[cfg(test)]
    pub const fn kind(&self) -> &'static str {
        self.kind.as_str()
    }

    /// Process exit code for this failure.
    pub const fn exit_code(&self) -> u8 {
        self.kind.exit_code()
    }

    /// Human-readable message.
    #[cfg(test)]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Writes the error to stderr in human or JSON form.
    pub fn report(&self, json: bool) {
        if json {
            let payload = serde_json::json!({
                "error": {
                    "kind": self.kind.as_str(),
                    "message": self.message,
                }
            });
            eprintln!("{payload}");
        } else {
            eprintln!("error: {}", self.message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_cancelled_capture_as_exit_four() {
        let error = CliError::from_application(ApplicationError::Capture(CaptureError::Cancelled));
        assert_eq!(error.kind(), "capture_cancelled");
        assert_eq!(error.exit_code(), 4);
    }

    #[test]
    fn classifies_missing_program_as_exit_three() {
        let app_error = ApplicationError::Ocr(OcrError::Tool(ToolError::MissingProgram {
            program: "tesseract".to_owned(),
            hint: "install tesseract".to_owned(),
        }));
        let error = CliError::from_application(app_error);
        assert_eq!(error.kind(), "missing_dependency");
        assert_eq!(error.exit_code(), 3);
        assert!(error.message().contains("tesseract"));
    }

    #[test]
    fn classifies_unsupported_session_as_exit_three() {
        let app_error = ApplicationError::Capture(CaptureError::UnsupportedSession(
            "WAYLAND_DISPLAY is not set".to_owned(),
        ));
        let error = CliError::from_application(app_error);
        assert_eq!(error.kind(), "unsupported_session");
        assert_eq!(error.exit_code(), 3);
    }

    #[test]
    fn classifies_general_failure_as_exit_one() {
        let error = CliError::application("boom");
        assert_eq!(error.kind(), "application_error");
        assert_eq!(error.exit_code(), 1);
    }
}
