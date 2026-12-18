use lugsnap_core::application::{
    ApplicationError, CaptureError, ClipboardError, EditorError, OcrError, ToolError,
};
use lugsnap_io::config::ConfigError;
use thiserror::Error;

/// Stable error classification used in JSON error output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Missing external program.
    MissingDependency,
    /// Wayland session unavailable or unsupported.
    UnsupportedSession,
    /// Compositor exposes no supported native capture protocol.
    MissingProtocol,
    /// Command-line usage failure.
    Usage,
    /// Any other application/runtime failure.
    Application,
}

impl ErrorKind {
    /// Stable string used in JSON error objects.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingDependency => "missing_dependency",
            Self::UnsupportedSession => "unsupported_session",
            Self::MissingProtocol => "missing_capture_protocol",
            Self::Usage => "usage_error",
            Self::Application => "application_error",
        }
    }

    /// Process exit code documented by the CLI help.
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::MissingDependency | Self::UnsupportedSession | Self::MissingProtocol => 3,
            Self::Usage => 2,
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

    /// Creates a usage error with exit code 2.
    #[cfg(test)]
    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Usage,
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
            ApplicationError::Capture(CaptureError::UnsupportedSession(_))
            | ApplicationError::Clipboard(ClipboardError::UnsupportedSession(_)) => {
                ErrorKind::UnsupportedSession
            }
            ApplicationError::Capture(CaptureError::MissingProtocol(_)) => {
                ErrorKind::MissingProtocol
            }
            ApplicationError::Clipboard(ClipboardError::Tool(ToolError::MissingProgram {
                ..
            }))
            | ApplicationError::Ocr(OcrError::Tool(ToolError::MissingProgram { .. }))
            | ApplicationError::Editor(EditorError::MissingProgram { .. }) => {
                ErrorKind::MissingDependency
            }
            ApplicationError::Ocr(OcrError::MissingLanguages { .. }) => {
                ErrorKind::MissingDependency
            }
            ApplicationError::Capture(_)
            | ApplicationError::Export(_)
            | ApplicationError::Clipboard(_)
            | ApplicationError::Ocr(_)
            | ApplicationError::Image(_)
            | ApplicationError::Editor(_) => ErrorKind::Application,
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
        if json && self.kind != ErrorKind::Usage {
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
    fn classifies_unsupported_session_and_protocol_as_exit_three() {
        let error = CliError::from_application(ApplicationError::Capture(
            CaptureError::UnsupportedSession("WAYLAND_DISPLAY is not set".to_owned()),
        ));
        assert_eq!(error.kind(), "unsupported_session");
        assert_eq!(error.exit_code(), 3);

        let error = CliError::from_application(ApplicationError::Capture(
            CaptureError::MissingProtocol("no protocol".to_owned()),
        ));
        assert_eq!(error.kind(), "missing_capture_protocol");
        assert_eq!(error.exit_code(), 3);
    }

    #[test]
    fn classifies_general_failure_and_usage() {
        let error = CliError::application("boom");
        assert_eq!(error.kind(), "application_error");
        assert_eq!(error.exit_code(), 1);
        assert_eq!(CliError::usage("bad").exit_code(), 2);
    }
}
