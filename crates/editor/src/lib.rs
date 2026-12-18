//! Editor document core: tools, annotations, crop, privacy effects,
//! selection/resizing, viewport transformations, undo/redo, and rasterization.
//!
//! This crate is independent of Slint and process execution. The desktop
//! presentation layer renders [`EditorDocument`] output into a Slint image and
//! forwards pointer/keyboard actions to it.

#![forbid(unsafe_code)]

mod document;
mod raster;
mod viewport;

pub use document::{
    AnnotationStyle, Bounds, EditorDocument, EditorError, InteractionKind, OcrRenderSnapshot,
    Point, PreviewShape, ROTATION_HANDLE_OFFSET, ResizeHandle, normalize_angle, rotate_point,
    rotation_handle_base, rotation_handle_position,
};
pub use viewport::{ViewportState, ViewportTransform, scroll_zoom_factor};
