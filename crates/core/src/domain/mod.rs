//! Core domain types for lugsnap.
//!
//! This module is deliberately free of UI, process, filesystem, and serialization
//! concerns. It defines the vocabulary shared by the application and
//! infrastructure layers.

pub mod capture;
pub mod editor;
pub mod files;
pub mod geometry;
pub mod image;
pub mod ocr;
pub mod shortcuts;

pub use capture::{CaptureTarget, CapturedScreenshot, MonitorName, MonitorNameError};
pub use editor::{EditorOptionError, EditorTool, TextAlign, ThemePreference};
pub use files::{
    DEFAULT_FILE_EXTENSION, DEFAULT_FILENAME_PATTERN, FileExtension, FileExtensionError,
    FileNaming, FilenamePattern, FilenamePatternError, MAX_FILE_EXTENSION_LEN,
};
pub use geometry::{Rect, RectError};
pub use image::{EncodedImage, ImageDataError, ImageFormat, RasterImage};
pub use ocr::{
    Confidence, ConfidenceError, OcrBlock, OcrChar, OcrDocument, OcrLanguage, OcrLanguageError,
    OcrLine, OcrOptions, OcrWord,
};
pub use shortcuts::{KeyChord, ShortcutAction, ShortcutError, ShortcutMap};
