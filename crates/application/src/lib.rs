//! Application use cases and port contracts.
//!
//! Use cases coordinate domain objects and call infrastructure through the
//! traits in [`ports`]. Presentation crates construct concrete adapters and
//! pass them to [`CaptureService`], [`EditorOpenService`], or [`OcrService`].

#![forbid(unsafe_code)]

pub mod capture;
pub mod editor;
pub mod error;
pub mod ocr;
pub mod ports;

pub use capture::{CaptureCommand, CaptureResult, CaptureService};
pub use editor::{
    EditorOpenOptions, EditorOpenResult, EditorOpenService, EditorOutputService, EditorSaveResult,
};
pub use error::{
    ApplicationError, CaptureError, ClipboardError, EditorError, ExportError, ImageError, OcrError,
    ToolError,
};
pub use ocr::{OcrCommand, OcrResult, OcrService};
pub use ports::{
    Clipboard, EditorLaunchRequest, EditorLauncher, ExportRequest, ImageExporter, ImageInput,
    InputImage, OcrEngine, OcrRequest, ScreenCapture,
};
