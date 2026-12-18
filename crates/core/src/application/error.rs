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

/// Failure during native Wayland screenshot capture.
#[derive(Debug, Error)]
pub enum CaptureError {
    /// The session is not a supported Wayland session.
    #[error("Wayland capture is unavailable: {0}")]
    UnsupportedSession(String),
    /// The compositor exposes neither required native capture protocol.
    #[error("Wayland capture protocol unavailable: {0}")]
    MissingProtocol(String),
    /// The compositor advertised no outputs.
    #[error("no Wayland outputs available to capture")]
    NoOutputs,
    /// The requested output name was not advertised by the compositor.
    #[error("Wayland output `{0}` was not found")]
    OutputNotFound(String),
    /// Multiple outputs were advertised while capture was restricted to one
    /// and no preferred output was selected.
    #[error(
        "multiple outputs are available; select one with --monitor or capture.preferred_output: {0}"
    )]
    MultipleOutputs(String),
    /// The compositor did not deliver a frame before the deadline.
    #[error("Wayland capture timed out waiting for a frame")]
    Timeout,
    /// Connecting to Wayland or capturing from the compositor failed.
    #[error("Wayland capture failed: {0}")]
    Failed(String),
    /// The captured pixels could not be converted into a usable image.
    #[error("capture produced invalid image data: {0}")]
    InvalidOutput(String),
}

/// Failure while copying to the system clipboard.
#[derive(Debug, Error)]
pub enum ClipboardError {
    /// The session has no supported clipboard integration.
    #[error("clipboard is unavailable: {0}")]
    UnsupportedSession(String),
    /// The image could not be converted to PNG for the clipboard.
    #[error("failed to encode image for the clipboard: {0}")]
    Encode(String),
    /// The clipboard tool failed.
    #[error(transparent)]
    Tool(#[from] ToolError),
}

/// Failure while writing an image to disk.
#[derive(Debug, Error)]
pub enum ExportError {
    /// No destination was supplied and no default screenshot directory exists.
    #[error("no output path was supplied and no default screenshot directory is available: {0}")]
    NoDestination(String),
    /// A configured output directory could not be used.
    #[error("configured output directory `{path}` is not usable: {reason}")]
    InvalidDirectory { path: PathBuf, reason: String },
    /// Writing the image failed.
    #[error("failed to write screenshot to `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The resolved default screenshot directory could not be created.
    #[error("failed to create screenshot directory `{path}`: {source}")]
    CreateDirectory {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// A configured filename pattern failed while rendering.
    #[error("invalid screenshot filename pattern `{pattern}`: {reason}")]
    InvalidFilename { pattern: String, reason: String },
    /// Exhausted all collision suffixes for a generated filename.
    #[error(
        "could not find an unused screenshot filename for `{stem}.{extension}` in `{directory}` after trying suffixes -001 to -{max:03}"
    )]
    NameExhausted {
        directory: PathBuf,
        stem: String,
        extension: String,
        max: u32,
    },
    /// Encoding the image as PNG failed.
    #[error("failed to encode image as PNG: {0}")]
    Encode(String),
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
    /// Requested Tesseract language data is not installed.
    #[error("OCR language data not installed: {}; available languages: {}; {hint}", missing.join(", "), if available.is_empty() { "(none)".to_owned() } else { available.join(", ") })]
    MissingLanguages {
        /// Missing language codes in request order, deduplicated.
        missing: Vec<String>,
        /// Installed language codes reported by the engine, sorted.
        available: Vec<String>,
        /// Platform-specific installation hint.
        hint: String,
    },
}

/// Failure while reading or decoding an image input.
#[derive(Debug, Error)]
pub enum ImageError {
    /// Standard input or a file contained no bytes.
    #[error("no image data was provided")]
    EmptyInput,
    /// Input exceeded the configured encoded-byte limit.
    #[error("image input exceeds the {limit_bytes} byte limit")]
    TooLarge { limit_bytes: usize },
    /// The requested image file does not exist.
    #[error("image file `{path}` does not exist")]
    NotFound { path: PathBuf },
    /// The image path is not a regular file.
    #[error("image path `{path}` is not a regular file")]
    NotAFile { path: PathBuf },
    /// Reading an image file failed.
    #[error("failed to read image file `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// Reading standard input failed.
    #[error("failed to read image from stdin: {source}")]
    StdinIo {
        #[source]
        source: io::Error,
    },
    /// The image magic or format is not one of the supported formats.
    #[error("unsupported image format: {0}")]
    UnsupportedFormat(String),
    /// The encoded image data could not be decoded.
    #[error("failed to decode image: {0}")]
    Decode(String),
    /// Decoded dimensions or buffer data were invalid.
    #[error("invalid decoded image: {0}")]
    InvalidImage(String),
    /// Encoding the raster image failed.
    #[error("failed to encode image: {0}")]
    Encode(String),
}

/// Failure while starting or running the desktop editor.
#[derive(Debug, Error)]
pub enum EditorError {
    /// The desktop editor executable could not be located.
    #[error("required program `{program}` was not found; {hint}")]
    MissingProgram { program: String, hint: String },
    /// Spawning or communicating with the editor failed.
    #[error("failed to communicate with the editor: {source}")]
    Io {
        #[source]
        source: io::Error,
    },
    /// The editor process exited unsuccessfully.
    #[error("editor exited with {status}: {message}")]
    Exited { status: String, message: String },
    /// The persistent editor rejected a request or failed internally.
    #[error("editor request failed: {0}")]
    Remote(String),
}

/// Top-level application failure shared by presentation crates.
#[derive(Debug, Error)]
pub enum ApplicationError {
    /// Screen capture failed.
    #[error(transparent)]
    Capture(#[from] CaptureError),
    /// Writing an image failed.
    #[error(transparent)]
    Export(#[from] ExportError),
    /// Clipboard integration failed.
    #[error(transparent)]
    Clipboard(#[from] ClipboardError),
    /// OCR failed.
    #[error(transparent)]
    Ocr(#[from] OcrError),
    /// Image input or codec failed.
    #[error(transparent)]
    Image(#[from] ImageError),
    /// Desktop editor launch failed.
    #[error(transparent)]
    Editor(#[from] EditorError),
}
