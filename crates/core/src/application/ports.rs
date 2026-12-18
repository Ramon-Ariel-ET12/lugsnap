use std::path::{Path, PathBuf};

use crate::application::editor::EditorOpenOptions;
use crate::application::error::{
    CaptureError, ClipboardError, EditorError, ExportError, ImageError, OcrError,
};
use crate::domain::{CaptureTarget, CapturedScreenshot, EncodedImage, OcrDocument, OcrOptions};

/// Captures a screenshot through any backend.
pub trait ScreenCapture {
    /// Captures the requested target and returns encoded image data.
    fn capture(&self, target: &CaptureTarget) -> Result<CapturedScreenshot, CaptureError>;
}

/// Data needed to persist an image.
#[derive(Debug, Clone, Copy)]
pub struct ExportRequest<'a> {
    /// Encoded image bytes and their format.
    pub image: &'a EncodedImage,
    /// Explicit destination, or `None` to use the exporter's default path.
    pub destination: Option<&'a Path>,
}

/// Persists an image and reports the final path.
pub trait ImageExporter {
    /// Writes the image as PNG and returns the path that was written.
    fn export(&self, request: &ExportRequest<'_>) -> Result<PathBuf, ExportError>;
}

/// Copies screenshots or recognized text to the system clipboard.
pub trait Clipboard {
    /// Copies image data as an `image/png` clipboard selection.
    fn copy_image(&self, image: &EncodedImage) -> Result<(), ClipboardError>;

    /// Copies UTF-8 text to the clipboard.
    fn copy_text(&self, text: &str) -> Result<(), ClipboardError>;
}

/// Input passed to an OCR engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrRequest {
    /// Path to an existing image file.
    pub image_path: PathBuf,
    /// Recognition options such as language selection.
    pub options: OcrOptions,
}

/// Recognizes text in an existing image.
pub trait OcrEngine {
    /// Runs recognition and returns structured blocks, lines, and words.
    fn recognize(&self, request: &OcrRequest) -> Result<OcrDocument, OcrError>;

    /// Runs recognition on encoded image bytes (for example an exported
    /// editor frame) without requiring the caller to manage temporary files.
    fn recognize_encoded(
        &self,
        image: &EncodedImage,
        options: &OcrOptions,
    ) -> Result<OcrDocument, OcrError>;

    /// Lists language data names reported as installed by the engine.
    fn available_languages(&self) -> Result<Vec<String>, OcrError>;
}

/// A validated image loaded from a path or standard input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputImage {
    /// Encoded image bytes that were validated by decoding once.
    pub image: EncodedImage,
    /// Display name such as the file name or `stdin`.
    pub name: String,
}

/// Loads and validates an image from an input source.
pub trait ImageInput {
    /// Reads the source, validates that it decodes, and returns the encoded data.
    fn read(&self) -> Result<InputImage, ImageError>;
}

/// Request sent to a desktop editor launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorLaunchRequest {
    /// Validated encoded image data.
    pub image: EncodedImage,
    /// Display name for the editor window.
    pub name: String,
    /// Resolved launch and behavior options.
    pub options: EditorOpenOptions,
}

/// Starts the desktop editor with an image and launch settings.
pub trait EditorLauncher {
    /// Launches the editor and returns when it has closed.
    fn launch(&self, request: &EditorLaunchRequest) -> Result<(), EditorError>;
}
