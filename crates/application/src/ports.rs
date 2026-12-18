use std::path::{Path, PathBuf};

use lugsnap_domain::{CaptureTarget, CapturedScreenshot, OcrDocument, OcrOptions};

use crate::error::{CaptureError, ClipboardError, ExportError, OcrError};

/// Captures a screenshot through any backend.
pub trait ScreenCapture {
    /// Captures the requested target and returns PNG-encoded pixels.
    fn capture(&self, target: &CaptureTarget) -> Result<CapturedScreenshot, CaptureError>;
}

/// Data needed to persist a captured image.
#[derive(Debug, Clone, Copy)]
pub struct ExportRequest<'a> {
    /// PNG-encoded image bytes.
    pub png_bytes: &'a [u8],
    /// Explicit destination, or `None` to use the exporter's default path.
    pub destination: Option<&'a Path>,
}

/// Persists a captured image and reports the final path.
pub trait ImageExporter {
    /// Writes the image and returns the path that was written.
    fn export(&self, request: &ExportRequest<'_>) -> Result<PathBuf, ExportError>;
}

/// Copies screenshots or recognized text to the system clipboard.
pub trait Clipboard {
    /// Copies PNG bytes as an `image/png` clipboard selection.
    fn copy_image_png(&self, png: &[u8]) -> Result<(), ClipboardError>;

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
}
