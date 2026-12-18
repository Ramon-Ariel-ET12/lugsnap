//! Core domain types for lugsnap.
//!
//! This crate is deliberately free of UI, process, filesystem, and serialization
//! concerns. It defines the vocabulary shared by the application and
//! infrastructure layers.

pub mod capture;
pub mod geometry;
pub mod ocr;

pub use capture::{
    CaptureImageError, CaptureTarget, CapturedScreenshot, MonitorName, MonitorNameError,
};
pub use geometry::{Rect, RectError};
pub use ocr::{
    Confidence, ConfidenceError, OcrBlock, OcrDocument, OcrLanguage, OcrLanguageError, OcrLine,
    OcrOptions, OcrWord,
};
