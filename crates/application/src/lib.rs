//! Application use cases and port contracts.
//!
//! Use cases coordinate domain objects and call infrastructure through the
//! traits in [`ports`]. Presentation crates construct the concrete adapters
//! and pass them to [`CaptureService`] or [`OcrService`].

#![forbid(unsafe_code)]

pub mod capture;
pub mod error;
pub mod ocr;
pub mod ports;

pub use capture::{CaptureCommand, CaptureResult, CaptureService};
pub use error::{ApplicationError, CaptureError, ClipboardError, ExportError, OcrError, ToolError};
pub use ocr::{OcrCommand, OcrResult, OcrService};
pub use ports::{Clipboard, ExportRequest, ImageExporter, OcrEngine, OcrRequest, ScreenCapture};
