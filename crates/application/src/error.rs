use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Failure returned by an external program integration.
#[derive(Debug, Error)]
pub enum ToolError {
    /// The required executable is not installed or not on `PATH`.
    #[error("required program `{program}` was not found; {hint}")]
    MissingProgram { program: String, hint: String },
    /// The program ran but exited with a failure status.
    #[error("`{program}` failed ({status}): {message}")]
    CommandFailed {
        program: String,
        status: String,
        message: String,
    },
    /// The program could not be spawned or its output could not be read.
    #[error("failed to run `{program}`: {source}")]
    Io {
        program: String,
        #[source]
        source: io::Error,
    },
}

/// Failure during screenshot capture.
#[derive(Debug, Error)]
pub enum CaptureError {
    /// The session is not a supported Wayland session.
    #[error("Wayland capture is unavailable: {0}")]
    UnsupportedSession(String),
    /// An external capture tool failed.
    #[error(transparent)]
    Tool(#[from] ToolError),
    /// The user dismissed the interactive region selector.
    #[error("region selection was cancelled")]
    Cancelled,
    /// The capture tool returned data that is not a usable PNG image.
    #[error("capture produced invalid image data: {0}")]
    InvalidOutput(String),
}

/// Failure while copying to the system clipboard.
#[derive(Debug, Error)]
pub enum ClipboardError {
    /// The session has no supported clipboard integration.
    #[error("clipboard is unavailable: {0}")]
    UnsupportedSession(String),
    /// The clipboard tool failed.
    #[error(transparent)]
    Tool(#[from] ToolError),
}

/// Failure while writing a screenshot to disk.
#[derive(Debug, Error)]
pub enum ExportError {
    /// No destination was supplied and no default screenshot directory exists.
    #[error("no output path was supplied and no default screenshot directory is available: {0}")]
    NoDestination(String),
    /// Writing the image failed.
    #[error("failed to write screenshot to `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Failure during OCR recognition.
#[derive(Debug, Error)]
pub enum OcrError {
    /// The requested input image does not exist or is not a file.
    #[error("image file not found: `{0}`")]
    InputNotFound(PathBuf),
    /// The OCR program failed.
    #[error(transparent)]
    Tool(#[from] ToolError),
    /// The OCR program produced output that could not be interpreted.
    #[error("OCR produced invalid output: {0}")]
    InvalidOutput(String),
}

/// Top-level application failure shared by presentation crates.
#[derive(Debug, Error)]
pub enum ApplicationError {
    /// Screen capture failed.
    #[error(transparent)]
    Capture(#[from] CaptureError),
    /// Writing the captured image failed.
    #[error(transparent)]
    Export(#[from] ExportError),
    /// Clipboard integration failed.
    #[error(transparent)]
    Clipboard(#[from] ClipboardError),
    /// OCR failed.
    #[error(transparent)]
    Ocr(#[from] OcrError),
}
