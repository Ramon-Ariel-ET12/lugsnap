//! Editor document model: tools, annotations, crop, privacy effects,
//! selection/resizing, undo/redo, and rasterization.

use std::cell::RefCell;
use std::sync::Arc;

use ab_glyph::FontVec;
use fontdb::{Database, Family, Query, Stretch, Style, Weight};
use lugsnap_core::domain::{EditorTool, RasterImage, TextAlign};
use thiserror::Error;

use crate::raster::{
    DEFAULT_COLOR, DEFAULT_EFFECT_STRENGTH, DEFAULT_FILL_COLOR, DEFAULT_FONT_SIZE, DEFAULT_OPACITY,
    DEFAULT_STROKE_WIDTH, apply_privacy_effect, draw_annotation, draw_preview_outline, text_bounds,
};

const MAX_HISTORY_STEPS: usize = 64;
const HIT_TEST_MARGIN: f32 = 6.0;
const HANDLE_MARGIN: f32 = 5.0;
/// Distance in view/image pixels from the top-center resize handle to the rotation handle.
pub const ROTATION_HANDLE_OFFSET: f32 = 24.0;
const ROTATION_HANDLE_HIT_RADIUS: f32 = 9.0;

/// A point in image pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Horizontal coordinate.
    pub x: f32,
    /// Vertical coordinate.
    pub y: f32,
}

/// An axis-aligned rectangle in image pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Left coordinate.
    pub x: f32,
    /// Top coordinate.
    pub y: f32,
    /// Width; non-negative for normalized bounds.
    pub width: f32,
    /// Height; non-negative for normalized bounds.
    pub height: f32,
}

impl Bounds {
    /// Builds normalized bounds from two arbitrary corners.
    pub fn from_points(a: Point, b: Point) -> Self {
        let x = a.x.min(b.x);
        let y = a.y.min(b.y);
        Self {
            x,
            y,
            width: (a.x.max(b.x) - x).max(0.0),
            height: (a.y.max(b.y) - y).max(0.0),
        }
    }

    /// Right edge coordinate.
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    /// Bottom edge coordinate.
    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// Whether a point lies within the bounds expanded by `margin`.
    pub fn contains(self, point: Point, margin: f32) -> bool {
        point.x >= self.x - margin
            && point.x <= self.right() + margin
            && point.y >= self.y - margin
            && point.y <= self.bottom() + margin
    }

    /// Expands all sides by `amount`.
    pub fn expand(self, amount: f32) -> Self {
        Self {
            x: self.x - amount,
            y: self.y - amount,
            width: self.width + amount * 2.0,
            height: self.height + amount * 2.0,
        }
    }

    /// Center point of the rectangle.
    pub fn center(self) -> Point {
        Point {
            x: self.x + self.width / 2.0,
            y: self.y + self.height / 2.0,
        }
    }
}

/// Normalizes an angle in radians to the range `(-PI, PI]`.
pub fn normalize_angle(angle: f32) -> f32 {
    if !angle.is_finite() {
        return 0.0;
    }
    let two_pi = std::f32::consts::TAU;
    let mut normalized = angle % two_pi;
    if normalized <= -std::f32::consts::PI {
        normalized += two_pi;
    } else if normalized > std::f32::consts::PI {
        normalized -= two_pi;
    }
    normalized
}

/// Rotates a point around a center by `angle` radians.
pub fn rotate_point(point: Point, center: Point, angle: f32) -> Point {
    if angle == 0.0 {
        return point;
    }
    let (sin, cos) = angle.sin_cos();
    let dx = point.x - center.x;
    let dy = point.y - center.y;
    Point {
        x: center.x + dx * cos - dy * sin,
        y: center.y + dx * sin + dy * cos,
    }
}

fn rotation_handle_above(bounds: Bounds) -> bool {
    bounds.y - ROTATION_HANDLE_OFFSET >= 0.0
}

/// Base point on the selection box from which the rotation handle stem starts.
pub fn rotation_handle_base(bounds: Bounds, rotation: f32) -> Point {
    let center = bounds.center();
    let y = if rotation_handle_above(bounds) {
        bounds.y
    } else {
        bounds.bottom()
    };
    rotate_point(Point { x: center.x, y }, center, rotation)
}

/// Position of the rotation handle above (or below near the top edge) a
/// possibly rotated bounds rectangle.
pub fn rotation_handle_position(bounds: Bounds, rotation: f32) -> Point {
    let center = bounds.center();
    let y = if rotation_handle_above(bounds) {
        bounds.y - ROTATION_HANDLE_OFFSET
    } else {
        bounds.bottom() + ROTATION_HANDLE_OFFSET
    };
    rotate_point(Point { x: center.x, y }, center, rotation)
}

/// Visual style of an annotation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnnotationStyle {
    /// RGBA outline/text color.
    pub color: [u8; 4],
    /// Whether rectangle and ellipse interiors are filled.
    pub fill_enabled: bool,
    /// RGBA fill color for filled shapes.
    pub fill_color: [u8; 4],
    /// Overall opacity in `0..=1` applied to stroke, fill, and text.
    pub opacity: f32,
    /// Stroke width in image pixels.
    pub stroke_width: f32,
    /// Font size in image pixels for text annotations.
    pub font_size: f32,
    /// Whether text uses a bold face when available.
    pub font_bold: bool,
    /// Whether text uses an italic face when available.
    pub font_italic: bool,
    /// Horizontal alignment for multi-line text annotations.
    pub text_align: TextAlign,
    /// Blur radius or pixelation block size for privacy effects.
    pub effect_strength: f32,
}

impl AnnotationStyle {
    fn normalized(mut self) -> Self {
        self.stroke_width = self.stroke_width.clamp(1.0, 32.0);
        self.font_size = self.font_size.clamp(8.0, 200.0);
        self.effect_strength = self.effect_strength.clamp(1.0, 64.0);
        self.opacity = if self.opacity.is_finite() {
            self.opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self
    }
}

impl Default for AnnotationStyle {
    fn default() -> Self {
        Self {
            color: DEFAULT_COLOR,
            fill_enabled: false,
            fill_color: DEFAULT_FILL_COLOR,
            opacity: DEFAULT_OPACITY,
            stroke_width: DEFAULT_STROKE_WIDTH,
            font_size: DEFAULT_FONT_SIZE,
            font_bold: false,
            font_italic: false,
            text_align: TextAlign::Left,
            effect_strength: DEFAULT_EFFECT_STRENGTH,
        }
    }
}

/// High-level transient interaction state for the current pointer gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionKind {
    /// No active pointer gesture.
    Idle,
    /// Drawing a new annotation or crop region.
    Drawing,
    /// Moving a selected annotation.
    Moving,
    /// Resizing a selected annotation.
    Resizing,
    /// Rotating a selected annotation around its center.
    Rotating,
    /// Creating, moving, or resizing the crop region.
    Cropping,
}

/// Handles available on selection and crop rectangles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResizeHandle {
    /// Top-left corner.
    TopLeft,
    /// Top edge midpoint.
    Top,
    /// Top-right corner.
    TopRight,
    /// Right edge midpoint.
    Right,
    /// Bottom-right corner.
    BottomRight,
    /// Bottom edge midpoint.
    Bottom,
    /// Bottom-left corner.
    BottomLeft,
    /// Left edge midpoint.
    Left,
}

impl ResizeHandle {
    /// All handles in clockwise order from top-left.
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Right,
        Self::BottomRight,
        Self::Bottom,
        Self::BottomLeft,
        Self::Left,
    ];

    /// Center of this handle for a rectangle.
    pub fn position(self, bounds: Bounds) -> Point {
        let mid_x = bounds.x + bounds.width / 2.0;
        let mid_y = bounds.y + bounds.height / 2.0;
        match self {
            Self::TopLeft => Point {
                x: bounds.x,
                y: bounds.y,
            },
            Self::Top => Point {
                x: mid_x,
                y: bounds.y,
            },
            Self::TopRight => Point {
                x: bounds.right(),
                y: bounds.y,
            },
            Self::Right => Point {
                x: bounds.right(),
                y: mid_y,
            },
            Self::BottomRight => Point {
                x: bounds.right(),
                y: bounds.bottom(),
            },
            Self::Bottom => Point {
                x: mid_x,
                y: bounds.bottom(),
            },
            Self::BottomLeft => Point {
                x: bounds.x,
                y: bounds.bottom(),
            },
            Self::Left => Point {
                x: bounds.x,
                y: mid_y,
            },
        }
    }

    fn moves_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::Left | Self::BottomLeft)
    }

    fn moves_right(self) -> bool {
        matches!(self, Self::TopRight | Self::Right | Self::BottomRight)
    }

    fn moves_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::Top | Self::TopRight)
    }

    fn moves_bottom(self) -> bool {
        matches!(self, Self::BottomLeft | Self::Bottom | Self::BottomRight)
    }
}

/// Live preview geometry for an in-progress drag operation.
#[derive(Debug, Clone, PartialEq)]
pub enum PreviewShape {
    /// Rectangle annotation preview.
    Rectangle {
        /// Normalized rectangle bounds.
        bounds: Bounds,
    },
    /// Ellipse annotation preview.
    Ellipse {
        /// Normalized ellipse bounds.
        bounds: Bounds,
    },
    /// Arrow annotation preview.
    Arrow {
        /// Tail point.
        start: Point,
        /// Head point.
        end: Point,
    },
    /// Straight line preview.
    Line {
        /// Start point.
        start: Point,
        /// End point.
        end: Point,
    },
    /// Freehand stroke preview.
    Freehand {
        /// Sampled stroke points.
        points: Vec<Point>,
    },
    /// Crop selection preview.
    Crop {
        /// Normalized crop bounds.
        bounds: Bounds,
    },
    /// Blur region preview.
    Blur {
        /// Normalized blur bounds.
        bounds: Bounds,
    },
    /// Pixelate region preview.
    Pixelate {
        /// Normalized pixelate bounds.
        bounds: Bounds,
    },
}

/// Editor failures that should be shown to the user without crashing.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EditorError {
    /// A text annotation was submitted with no visible characters.
    #[error("text annotation cannot be empty")]
    EmptyText,
    /// No usable system font was found for text annotations.
    #[error("no system sans-serif font is available for text annotations")]
    FontUnavailable,
    /// Text rasterization failed.
    #[error("failed to render text annotation: {0}")]
    TextRender(String),
    /// Image conversion or crop failed.
    #[error("image operation failed: {0}")]
    Image(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Annotation {
    pub(crate) kind: AnnotationKind,
    pub(crate) style: AnnotationStyle,
    pub(crate) rotation: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum AnnotationKind {
    Rectangle {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
    Ellipse {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
    Arrow {
        start: Point,
        end: Point,
    },
    Line {
        start: Point,
        end: Point,
    },
    Text {
        position: Point,
        text: String,
        font_size: f32,
        width: f32,
        height: f32,
    },
    Freehand {
        points: Vec<Point>,
    },
    Blur {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
    Pixelate {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
}

impl Annotation {
    fn rect(bounds: Bounds, style: AnnotationStyle) -> Self {
        Self {
            kind: AnnotationKind::Rectangle {
                x: bounds.x,
                y: bounds.y,
                width: bounds.width,
                height: bounds.height,
            },
            style,
            rotation: 0.0,
        }
    }

    fn ellipse(bounds: Bounds, style: AnnotationStyle) -> Self {
        Self {
            kind: AnnotationKind::Ellipse {
                x: bounds.x,
                y: bounds.y,
                width: bounds.width,
                height: bounds.height,
            },
            style,
            rotation: 0.0,
        }
    }

    fn arrow(start: Point, end: Point, style: AnnotationStyle) -> Self {
        Self {
            kind: AnnotationKind::Arrow { start, end },
            style,
            rotation: 0.0,
        }
    }

    fn line(start: Point, end: Point, style: AnnotationStyle) -> Self {
        Self {
            kind: AnnotationKind::Line { start, end },
            style,
            rotation: 0.0,
        }
    }

    fn freehand(points: Vec<Point>, style: AnnotationStyle) -> Self {
        Self {
            kind: AnnotationKind::Freehand { points },
            style,
            rotation: 0.0,
        }
    }

    fn text(
        position: Point,
        text: String,
        width: f32,
        height: f32,
        style: AnnotationStyle,
    ) -> Self {
        Self {
            kind: AnnotationKind::Text {
                position,
                text,
                font_size: style.font_size,
                width,
                height,
            },
            style,
            rotation: 0.0,
        }
    }

    fn privacy(tool: EditorTool, bounds: Bounds, style: AnnotationStyle) -> Option<Self> {
        let kind = match tool {
            EditorTool::Blur => AnnotationKind::Blur {
                x: bounds.x,
                y: bounds.y,
                width: bounds.width,
                height: bounds.height,
            },
            EditorTool::Pixelate => AnnotationKind::Pixelate {
                x: bounds.x,
                y: bounds.y,
                width: bounds.width,
                height: bounds.height,
            },
            _ => return None,
        };
        Some(Self {
            kind,
            style,
            rotation: 0.0,
        })
    }

    pub(crate) fn is_privacy(&self) -> bool {
        matches!(
            self.kind,
            AnnotationKind::Blur { .. } | AnnotationKind::Pixelate { .. }
        )
    }

    pub(crate) fn bounds(&self) -> Bounds {
        match &self.kind {
            AnnotationKind::Rectangle {
                x,
                y,
                width,
                height,
            }
            | AnnotationKind::Ellipse {
                x,
                y,
                width,
                height,
            }
            | AnnotationKind::Blur {
                x,
                y,
                width,
                height,
            }
            | AnnotationKind::Pixelate {
                x,
                y,
                width,
                height,
            } => Bounds {
                x: *x,
                y: *y,
                width: *width,
                height: *height,
            },
            AnnotationKind::Arrow { start, end } => {
                let head = (self.style.stroke_width * 4.0).max(12.0);
                Bounds::from_points(*start, *end).expand(head.max(self.style.stroke_width / 2.0))
            }
            AnnotationKind::Line { start, end } => {
                Bounds::from_points(*start, *end).expand(self.style.stroke_width / 2.0)
            }
            AnnotationKind::Text {
                position,
                width,
                height,
                ..
            } => Bounds {
                x: position.x,
                y: position.y,
                width: *width,
                height: *height,
            },
            AnnotationKind::Freehand { points } => {
                let mut min_x = f32::MAX;
                let mut min_y = f32::MAX;
                let mut max_x = f32::MIN;
                let mut max_y = f32::MIN;
                for point in points {
                    min_x = min_x.min(point.x);
                    min_y = min_y.min(point.y);
                    max_x = max_x.max(point.x);
                    max_y = max_y.max(point.y);
                }
                if points.is_empty() {
                    Bounds {
                        x: 0.0,
                        y: 0.0,
                        width: 0.0,
                        height: 0.0,
                    }
                } else {
                    Bounds::from_points(Point { x: min_x, y: min_y }, Point { x: max_x, y: max_y })
                }
            }
        }
    }

    fn center(&self) -> Point {
        self.bounds().center()
    }

    fn contains(&self, point: Point, margin: f32) -> bool {
        let center = self.center();
        let local = rotate_point(point, center, -self.rotation);
        self.bounds().contains(local, margin)
    }

    fn set_rotation(&mut self, angle: f32) {
        self.rotation = normalize_angle(angle);
    }

    pub(crate) fn translate(&mut self, dx: f32, dy: f32) {
        match &mut self.kind {
            AnnotationKind::Rectangle { x, y, .. }
            | AnnotationKind::Ellipse { x, y, .. }
            | AnnotationKind::Blur { x, y, .. }
            | AnnotationKind::Pixelate { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            AnnotationKind::Arrow { start, end } | AnnotationKind::Line { start, end } => {
                start.x += dx;
                start.y += dy;
                end.x += dx;
                end.y += dy;
            }
            AnnotationKind::Text { position, .. } => {
                position.x += dx;
                position.y += dy;
            }
            AnnotationKind::Freehand { points } => {
                for point in points {
                    point.x += dx;
                    point.y += dy;
                }
            }
        }
    }

    fn resize_to_bounds(&mut self, original: Bounds, next: Bounds, font: Option<&FontVec>) {
        let map_point = |point: Point| -> Point {
            let x = if original.width.abs() > f32::EPSILON {
                next.x + (point.x - original.x) / original.width * next.width
            } else {
                next.x + (point.x - original.x)
            };
            let y = if original.height.abs() > f32::EPSILON {
                next.y + (point.y - original.y) / original.height * next.height
            } else {
                next.y + (point.y - original.y)
            };
            Point { x, y }
        };
        match &mut self.kind {
            AnnotationKind::Rectangle {
                x,
                y,
                width,
                height,
            }
            | AnnotationKind::Ellipse {
                x,
                y,
                width,
                height,
            }
            | AnnotationKind::Blur {
                x,
                y,
                width,
                height,
            }
            | AnnotationKind::Pixelate {
                x,
                y,
                width,
                height,
            } => {
                *x = next.x;
                *y = next.y;
                *width = next.width;
                *height = next.height;
            }
            AnnotationKind::Arrow { start, end } | AnnotationKind::Line { start, end } => {
                *start = map_point(*start);
                *end = map_point(*end);
            }
            AnnotationKind::Freehand { points } => {
                for point in points {
                    *point = map_point(*point);
                }
            }
            AnnotationKind::Text {
                position,
                text,
                font_size,
                width,
                height,
            } => {
                let scale = if original.height > 1.0 && next.height > 0.0 {
                    next.height / original.height
                } else if original.width > 1.0 && next.width > 0.0 {
                    next.width / original.width
                } else {
                    1.0
                };
                let new_font_size = (self.style.font_size * scale).clamp(8.0, 200.0);
                self.style.font_size = new_font_size;
                *font_size = new_font_size;
                *position = Point {
                    x: next.x,
                    y: next.y,
                };
                if let Some(font) = font {
                    let (w, h) = text_bounds(text, new_font_size, font);
                    *width = w as f32;
                    *height = h as f32;
                } else {
                    *width = next.width;
                    *height = next.height;
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PixelCrop {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl PixelCrop {
    fn full(source: &RasterImage) -> Self {
        Self {
            x: 0,
            y: 0,
            width: source.width(),
            height: source.height(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct EditorState {
    source_crop: PixelCrop,
    annotations: Vec<Annotation>,
}

struct RenderCache {
    state: EditorState,
    full_source: bool,
    skip_annotation: Option<usize>,
    live_index: usize,
    source_revision: u64,
    base: image::RgbaImage,
}

#[derive(Debug, Clone)]
enum DragState {
    Shape {
        tool: EditorTool,
        start: Point,
        current: Point,
    },
    Freehand {
        points: Vec<Point>,
    },
    Crop {
        start: Point,
        current: Point,
    },
    CropMove {
        start: Point,
        original: Bounds,
        current: Point,
    },
    CropResize {
        handle: ResizeHandle,
        original: Bounds,
        current: Point,
    },
    SelectMove {
        index: usize,
        start: Point,
        current: Point,
        original: Annotation,
        before: EditorState,
    },
    SelectResize {
        index: usize,
        handle: ResizeHandle,
        current: Point,
        original: Annotation,
        before: EditorState,
    },
    Rotate {
        index: usize,
        center: Point,
        start_angle: f32,
        current_angle: f32,
        original: Annotation,
        before: EditorState,
    },
    SelectEmpty,
}

enum SelectionControl {
    Rotate { center: Point, start_angle: f32 },
    Resize(ResizeHandle),
}

fn selection_control_at(
    annotation: &Annotation,
    view_bounds: Bounds,
    view_point: Point,
) -> Option<SelectionControl> {
    let rotation = annotation.rotation;
    let rotation_handle = rotation_handle_position(view_bounds, rotation);
    let dx = view_point.x - rotation_handle.x;
    let dy = view_point.y - rotation_handle.y;
    if dx * dx + dy * dy <= ROTATION_HANDLE_HIT_RADIUS * ROTATION_HANDLE_HIT_RADIUS {
        let center = view_bounds.center();
        return Some(SelectionControl::Rotate {
            center,
            start_angle: (view_point.y - center.y).atan2(view_point.x - center.x),
        });
    }
    let center = view_bounds.center();
    let local_point = rotate_point(view_point, center, -rotation);
    handle_at(view_bounds, local_point).map(SelectionControl::Resize)
}

/// Mutable editor document with non-destructive crop, annotations, privacy
/// effects, selection, undo/redo history, and tool state.
pub struct EditorDocument {
    tool: EditorTool,
    source: Arc<RasterImage>,
    state: EditorState,
    saved_state: EditorState,
    undo_stack: Vec<EditorState>,
    redo_stack: Vec<EditorState>,
    selected: Option<usize>,
    drag: Option<DragState>,
    crop_aspect: Option<f32>,
    default_style: AnnotationStyle,
    fonts: Option<FontSet>,
    source_revision: u64,
    render_cache: RefCell<Option<RenderCache>>,
}

/// Sendable snapshot of the OCR-relevant source, crop, and privacy effects.
///
/// Rendered on a worker thread so starting OCR never blocks the UI event loop.
#[derive(Clone)]
pub struct OcrRenderSnapshot {
    source: Arc<RasterImage>,
    crop: PixelCrop,
    privacy: Vec<Annotation>,
}

impl OcrRenderSnapshot {
    /// Renders the cropped composition with privacy effects and no ordinary
    /// annotations, matching [`EditorDocument::render_for_ocr`].
    pub fn render(&self) -> Result<RasterImage, EditorError> {
        let source_width = self.source.width();
        let full = self.crop.x == 0
            && self.crop.y == 0
            && self.crop.width == source_width
            && self.crop.height == self.source.height();
        let mut canvas = if full {
            image::RgbaImage::from_raw(
                self.source.width(),
                self.source.height(),
                self.source.rgba().to_vec(),
            )
            .ok_or_else(|| EditorError::Image("failed to create OCR canvas".to_owned()))?
        } else {
            let row_bytes = (self.crop.width * 4) as usize;
            let mut bytes = Vec::with_capacity(row_bytes * self.crop.height as usize);
            for row in self.crop.y..self.crop.y + self.crop.height {
                let start = ((row * source_width + self.crop.x) * 4) as usize;
                bytes.extend_from_slice(&self.source.rgba()[start..start + row_bytes]);
            }
            image::RgbaImage::from_raw(self.crop.width, self.crop.height, bytes).ok_or_else(
                || EditorError::Image("failed to create cropped OCR canvas".to_owned()),
            )?
        };
        for annotation in &self.privacy {
            let mut translated = annotation.clone();
            translated.translate(-(self.crop.x as f32), -(self.crop.y as f32));
            apply_privacy_effect(&mut canvas, &translated).map_err(EditorError::TextRender)?;
        }
        RasterImage::new(canvas.width(), canvas.height(), canvas.into_raw())
            .map_err(|error| EditorError::Image(error.to_string()))
    }
}

struct FontSet {
    regular: FontVec,
    bold: Option<FontVec>,
    italic: Option<FontVec>,
    bold_italic: Option<FontVec>,
}

impl FontSet {
    fn select(&self, bold: bool, italic: bool) -> &FontVec {
        match (bold, italic) {
            (false, false) => &self.regular,
            (true, false) => self.bold.as_ref().unwrap_or(&self.regular),
            (false, true) => self.italic.as_ref().unwrap_or(&self.regular),
            (true, true) => self.bold_italic.as_ref().unwrap_or(&self.regular),
        }
    }
}

impl EditorDocument {
    /// Creates a document from a validated raster image.
    pub fn new(image: RasterImage) -> Self {
        let source = Arc::new(image);
        let state = EditorState {
            source_crop: PixelCrop::full(&source),
            annotations: Vec::new(),
        };
        Self {
            tool: EditorTool::Select,
            source,
            saved_state: state.clone(),
            state,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            selected: None,
            drag: None,
            crop_aspect: None,
            default_style: AnnotationStyle::default(),
            fonts: None,
            source_revision: 0,
            render_cache: RefCell::new(None),
        }
    }

    /// Active editing tool.
    pub fn tool(&self) -> EditorTool {
        self.tool
    }

    /// Changes the active tool, cancelling an unfinished drag while preserving
    /// the committed crop and annotations.
    pub fn set_tool(&mut self, tool: EditorTool) {
        if self.tool != tool {
            self.cancel_drag();
            self.tool = tool;
            self.selected = None;
        }
    }

    /// Width of the current composition (active crop) in pixels.
    pub fn width(&self) -> u32 {
        self.state.source_crop.width
    }

    /// Height of the current composition (active crop) in pixels.
    pub fn height(&self) -> u32 {
        self.state.source_crop.height
    }

    /// Width displayed while editing: full source under Crop, otherwise the
    /// cropped composition.
    pub fn view_width(&self) -> u32 {
        if self.tool == EditorTool::Crop {
            self.source.width()
        } else {
            self.width()
        }
    }

    /// Height displayed while editing: full source under Crop, otherwise the
    /// cropped composition.
    pub fn view_height(&self) -> u32 {
        if self.tool == EditorTool::Crop {
            self.source.height()
        } else {
            self.height()
        }
    }

    /// Width of the untouched original source image.
    pub fn source_width(&self) -> u32 {
        self.source.width()
    }

    /// Height of the untouched original source image.
    pub fn source_height(&self) -> u32 {
        self.source.height()
    }

    /// Converts a view-space point to source-image coordinates.
    pub fn view_to_source(&self, point: Point) -> Point {
        let (x, y) = self.view_source_origin();
        Point {
            x: point.x + x,
            y: point.y + y,
        }
    }

    /// Converts a source-image point to current view coordinates.
    pub fn source_to_view(&self, point: Point) -> Point {
        let (x, y) = self.view_source_origin();
        Point {
            x: point.x - x,
            y: point.y - y,
        }
    }

    fn view_source_origin(&self) -> (f32, f32) {
        if self.tool == EditorTool::Crop {
            (0.0, 0.0)
        } else {
            (
                self.state.source_crop.x as f32,
                self.state.source_crop.y as f32,
            )
        }
    }

    fn source_bounds_to_view(&self, bounds: Bounds) -> Bounds {
        let (x, y) = self.view_source_origin();
        Bounds {
            x: bounds.x - x,
            y: bounds.y - y,
            width: bounds.width,
            height: bounds.height,
        }
    }

    fn view_source_bounds(&self) -> Bounds {
        let (x, y) = self.view_source_origin();
        Bounds {
            x,
            y,
            width: self.view_width() as f32,
            height: self.view_height() as f32,
        }
    }

    /// Number of annotations/effects in the current document.
    pub fn annotation_count(&self) -> usize {
        self.state.annotations.len()
    }

    /// Index of the selected annotation, if any.
    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    /// Topmost annotation at view-space `(x, y)`, if any.
    pub fn annotation_at(&self, x: f32, y: f32) -> Option<usize> {
        let point = self.view_to_source(Point { x, y });
        self.hit_test(point)
    }

    /// Selects the annotation at `index`, or clears the selection.
    pub fn select_annotation(&mut self, index: Option<usize>) {
        self.selected = index.filter(|index| *index < self.state.annotations.len());
    }

    /// Bounds of the selected annotation in current view coordinates.
    pub fn selection_bounds(&self) -> Option<Bounds> {
        self.selected
            .and_then(|index| self.live_annotation_or(index))
            .map(|annotation| self.source_bounds_to_view(annotation.bounds()))
    }

    /// Rotation of the selected annotation in radians (`(-PI, PI]`).
    pub fn selected_rotation(&self) -> f32 {
        self.selected
            .and_then(|index| self.live_annotation_or(index))
            .map_or(0.0, |annotation| annotation.rotation)
    }

    /// Rotation handle position for the current selection in view coordinates.
    pub fn selection_rotation_handle(&self) -> Option<Point> {
        let bounds = self.selection_bounds()?;
        Some(rotation_handle_position(bounds, self.selected_rotation()))
    }

    /// Dimensions of the selected annotation in image pixels.
    pub fn selected_dimensions(&self) -> Option<(f32, f32)> {
        let annotation = self.selected.and_then(|i| self.live_annotation_or(i))?;
        let bounds = annotation.bounds();
        Some((bounds.width, bounds.height))
    }

    /// Dimensions in current view coordinates for an annotation.
    pub fn annotation_bounds(&self, index: usize) -> Option<Bounds> {
        self.live_annotation_or(index)
            .map(|annotation| self.source_bounds_to_view(annotation.bounds()))
    }

    fn live_annotation_or(&self, index: usize) -> Option<Annotation> {
        if let Some((live_index, live)) = self.live_select_annotation()
            && live_index == index
        {
            return Some(live);
        }
        self.state.annotations.get(index).cloned()
    }

    fn live_select_annotation(&self) -> Option<(usize, Annotation)> {
        match self.drag.as_ref()? {
            DragState::SelectMove {
                index,
                start,
                current,
                original,
                ..
            } => Some((
                *index,
                moved_annotation(original, *start, *current, self.view_source_bounds()),
            )),
            DragState::SelectResize {
                index,
                handle,
                current,
                original,
                ..
            } => {
                let font = self.fonts.as_ref().map(|fonts| {
                    fonts.select(original.style.font_bold, original.style.font_italic)
                });
                Some((
                    *index,
                    resized_annotation(
                        original,
                        *handle,
                        *current,
                        self.view_source_bounds(),
                        font,
                    ),
                ))
            }
            DragState::Rotate {
                index,
                start_angle,
                current_angle,
                original,
                ..
            } => {
                let mut rotated = original.clone();
                rotated.set_rotation(original.rotation + (current_angle - start_angle));
                Some((*index, rotated))
            }
            _ => None,
        }
    }

    /// Resizes the selected annotation directly from its top-left corner.
    pub fn set_selected_size(&mut self, width: f32, height: f32) -> bool {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return false;
        }
        let Some(index) = self.selected else {
            return false;
        };
        let Some(annotation) = self.state.annotations.get(index).cloned() else {
            return false;
        };
        let original_bounds = annotation.bounds();
        let view_rect = self.view_source_bounds();
        if view_rect.width <= 0.0 || view_rect.height <= 0.0 {
            return false;
        }
        let anchor = Point {
            x: original_bounds
                .x
                .clamp(view_rect.x, (view_rect.right() - 1.0).max(view_rect.x)),
            y: original_bounds
                .y
                .clamp(view_rect.y, (view_rect.bottom() - 1.0).max(view_rect.y)),
        };
        let max_width = (view_rect.right() - anchor.x).max(0.0);
        let max_height = (view_rect.bottom() - anchor.y).max(0.0);
        if max_width < 1.0 || max_height < 1.0 {
            return false;
        }
        let next_bounds = Bounds {
            x: anchor.x,
            y: anchor.y,
            width: width.clamp(1.0, max_width),
            height: height.clamp(1.0, max_height),
        };
        let mut resized = annotation.clone();
        {
            let font = self.font_for_style(annotation.style);
            resized.resize_to_bounds(original_bounds, next_bounds, font);
        }
        if resized == annotation {
            return false;
        }
        let before = self.state.clone();
        self.state.annotations[index] = resized;
        self.commit_change(before);
        true
    }

    /// Eight resize handle positions for the current selection in view coordinates,
    /// rotated with the selected annotation.
    pub fn selection_handles(&self) -> Option<[Point; 8]> {
        let bounds = self.selection_bounds()?;
        let center = bounds.center();
        let rotation = self.selected_rotation();
        let mut handles = [Point { x: 0.0, y: 0.0 }; 8];
        for (slot, handle) in handles.iter_mut().zip(ResizeHandle::ALL) {
            *slot = rotate_point(handle.position(bounds), center, rotation);
        }
        Some(handles)
    }

    /// Kind/tool associated with the selected annotation.
    pub fn selected_kind(&self) -> Option<EditorTool> {
        let annotation = self.selected.and_then(|i| self.state.annotations.get(i))?;
        Some(match annotation.kind {
            AnnotationKind::Rectangle { .. } => EditorTool::Rectangle,
            AnnotationKind::Ellipse { .. } => EditorTool::Ellipse,
            AnnotationKind::Arrow { .. } => EditorTool::Arrow,
            AnnotationKind::Line { .. } => EditorTool::Line,
            AnnotationKind::Text { .. } => EditorTool::Text,
            AnnotationKind::Freehand { .. } => EditorTool::Freehand,
            AnnotationKind::Blur { .. } => EditorTool::Blur,
            AnnotationKind::Pixelate { .. } => EditorTool::Pixelate,
        })
    }

    /// Text content of the selected annotation when it is a text annotation.
    pub fn selected_text(&self) -> Option<&str> {
        let annotation = self.selected.and_then(|i| self.state.annotations.get(i))?;
        match &annotation.kind {
            AnnotationKind::Text { text, .. } => Some(text),
            _ => None,
        }
    }

    /// Default style applied to new annotations.
    pub fn style(&self) -> AnnotationStyle {
        self.default_style
    }

    /// Style of the selected annotation, or the default style when none is selected.
    pub fn selected_style(&self) -> Option<AnnotationStyle> {
        self.selected
            .and_then(|index| self.state.annotations.get(index))
            .map(|annotation| annotation.style)
    }

    /// Whether the current state differs from the last saved state.
    pub fn is_dirty(&self) -> bool {
        self.state != self.saved_state
    }

    /// Marks the current state as saved.
    pub fn mark_saved(&mut self) {
        self.saved_state = self.state.clone();
    }

    /// Whether an undo step is available.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Whether a redo step is available.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Monotonic revision of pixels that OCR depends on (source crop and
    /// privacy effects). Ordinary annotations do not invalidate OCR caches.
    pub fn source_revision(&self) -> u64 {
        self.source_revision
    }

    /// Undoes the last edit. Returns `true` when state changed.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo_stack.pop() else {
            return false;
        };
        self.drag = None;
        self.clear_render_cache();
        let current = std::mem::replace(&mut self.state, previous);
        if ocr_relevant_changed(&current, &self.state) {
            self.source_revision = self.source_revision.wrapping_add(1);
        }
        self.redo_stack.push(current);
        self.clamp_selection();
        true
    }

    /// Redoes the next edit. Returns `true` when state changed.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.drag = None;
        self.clear_render_cache();
        let current = std::mem::replace(&mut self.state, next);
        if ocr_relevant_changed(&current, &self.state) {
            self.source_revision = self.source_revision.wrapping_add(1);
        }
        self.undo_stack.push(current);
        self.clamp_selection();
        true
    }

    /// Cancels an in-progress pointer drag without modifying committed state.
    pub fn cancel_drag(&mut self) {
        self.drag = None;
        self.clear_render_cache();
    }

    fn clear_render_cache(&mut self) {
        *self.render_cache.get_mut() = None;
    }

    /// Whether any pointer gesture is currently in progress.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Current high-level interaction state.
    pub fn interaction_kind(&self) -> InteractionKind {
        match self.drag {
            None => InteractionKind::Idle,
            Some(DragState::SelectMove { .. }) => InteractionKind::Moving,
            Some(DragState::SelectResize { .. }) => InteractionKind::Resizing,
            Some(DragState::Rotate { .. }) => InteractionKind::Rotating,
            Some(
                DragState::Crop { .. } | DragState::CropMove { .. } | DragState::CropResize { .. },
            ) => InteractionKind::Cropping,
            Some(DragState::Shape { .. } | DragState::Freehand { .. } | DragState::SelectEmpty) => {
                InteractionKind::Drawing
            }
        }
    }

    /// Whether the active gesture changes rendered annotation pixels while moving.
    pub fn drag_changes_rendering(&self) -> bool {
        matches!(
            self.drag,
            Some(
                DragState::SelectMove { .. }
                    | DragState::SelectResize { .. }
                    | DragState::Rotate { .. }
            )
        )
    }

    /// Clears the current selection without changing annotations.
    pub fn clear_selection(&mut self) {
        self.selected = None;
    }

    /// Committed crop rectangle in source-image coordinates.
    pub fn crop_bounds(&self) -> Bounds {
        let crop = self.state.source_crop;
        Bounds {
            x: crop.x as f32,
            y: crop.y as f32,
            width: crop.width as f32,
            height: crop.height as f32,
        }
    }

    /// Whether the active crop covers the full source image.
    pub fn crop_is_full(&self) -> bool {
        self.state.source_crop == PixelCrop::full(&self.source)
    }

    /// Active crop aspect constraint, when one is selected.
    pub fn crop_aspect(&self) -> Option<f32> {
        self.crop_aspect
    }

    /// Live crop overlay in view coordinates while Crop is active.
    pub fn crop_overlay(&self) -> Option<Bounds> {
        if self.tool != EditorTool::Crop {
            return None;
        }
        self.crop_drag_bounds().or_else(|| Some(self.crop_bounds()))
    }

    fn crop_drag_bounds(&self) -> Option<Bounds> {
        let sw = self.source.width();
        let sh = self.source.height();
        match self.drag.as_ref()? {
            DragState::Crop { start, current } => {
                let raw = clamped_bounds(Bounds::from_points(*start, *current), sw, sh);
                Some(match self.crop_aspect {
                    Some(ratio) => fit_ratio_bounds(raw, ratio),
                    None => raw,
                })
            }
            DragState::CropMove {
                start,
                original,
                current,
            } => Some(move_crop_bounds(
                *original, *start, *current, sw as f32, sh as f32,
            )),
            DragState::CropResize {
                handle,
                original,
                current,
            } => Some(resize_crop_bounds_with_aspect(
                *original,
                *handle,
                *current,
                sw as f32,
                sh as f32,
                self.crop_aspect,
            )),
            _ => None,
        }
    }

    /// Sets the active crop aspect constraint, reshaping the crop immediately as
    /// one undoable step when a ratio is supplied.
    pub fn set_crop_aspect(&mut self, aspect: Option<f32>) -> Result<bool, EditorError> {
        if let Some(ratio) = aspect
            && (!ratio.is_finite() || ratio <= 0.0)
        {
            return Err(EditorError::Image(
                "crop aspect ratio must be a positive finite number".to_owned(),
            ));
        }
        self.crop_aspect = aspect;
        let Some(ratio) = aspect else {
            return Ok(false);
        };
        let seed = self.crop_bounds();
        let adjusted = fit_ratio_bounds(seed, ratio);
        let Some(next) =
            pixel_crop_from_bounds(adjusted, self.source.width(), self.source.height())
        else {
            return Ok(false);
        };
        self.commit_crop(next)
    }

    /// Resets the crop to the full source image as one undo step.
    pub fn reset_crop(&mut self) -> bool {
        let full = PixelCrop::full(&self.source);
        if self.state.source_crop == full {
            self.crop_aspect = None;
            return false;
        }
        self.drag = None;
        self.clear_render_cache();
        self.crop_aspect = None;
        let before = self.state.clone();
        self.state.source_crop = full;
        self.commit_change(before);
        true
    }

    /// Replaces the committed crop using a rectangle in source coordinates.
    pub fn set_crop_bounds(&mut self, bounds: Bounds) -> Result<bool, EditorError> {
        let Some(next) = pixel_crop_from_bounds(bounds, self.source.width(), self.source.height())
        else {
            return Ok(false);
        };
        if next == self.state.source_crop {
            return Ok(false);
        }
        let before = self.state.clone();
        self.state.source_crop = next;
        self.commit_change(before);
        Ok(true)
    }

    /// Cancels an unfinished crop drag without changing the committed crop.
    pub fn cancel_crop(&mut self) -> bool {
        let had_drag = matches!(
            self.drag,
            Some(
                DragState::Crop { .. } | DragState::CropMove { .. } | DragState::CropResize { .. }
            )
        );
        if had_drag {
            self.drag = None;
            self.clear_render_cache();
        }
        had_drag
    }

    /// Live preview of the current drag in view coordinates.
    pub fn preview_shape(&self) -> Option<PreviewShape> {
        let drag = self.drag.as_ref()?;
        match drag {
            DragState::Shape {
                tool,
                start,
                current,
            } => {
                let start_view = self.source_to_view(*start);
                let current_view = self.source_to_view(*current);
                let bounds = Bounds::from_points(start_view, current_view);
                match tool {
                    EditorTool::Rectangle => Some(PreviewShape::Rectangle { bounds }),
                    EditorTool::Ellipse => Some(PreviewShape::Ellipse { bounds }),
                    EditorTool::Arrow => Some(PreviewShape::Arrow {
                        start: start_view,
                        end: current_view,
                    }),
                    EditorTool::Line => Some(PreviewShape::Line {
                        start: start_view,
                        end: current_view,
                    }),
                    EditorTool::Blur => Some(PreviewShape::Blur { bounds }),
                    EditorTool::Pixelate => Some(PreviewShape::Pixelate { bounds }),
                    _ => None,
                }
            }
            DragState::Freehand { points } => Some(PreviewShape::Freehand {
                points: points
                    .iter()
                    .map(|point| self.source_to_view(*point))
                    .collect(),
            }),
            DragState::Crop { .. } | DragState::CropMove { .. } | DragState::CropResize { .. } => {
                self.crop_drag_bounds()
                    .map(|bounds| PreviewShape::Crop { bounds })
            }
            DragState::SelectMove { .. }
            | DragState::SelectResize { .. }
            | DragState::Rotate { .. } => self
                .selection_bounds()
                .map(|bounds| PreviewShape::Rectangle { bounds }),
            DragState::SelectEmpty => None,
        }
    }

    /// Begins a pointer interaction at view coordinates `(x, y)`.
    pub fn pointer_down(&mut self, x: f32, y: f32) {
        self.cancel_drag();
        let raw_view_point = Point { x, y };
        let view_point = self.clamp_view_point(raw_view_point);
        let source_point = self.view_to_source(view_point);
        let inside_view = raw_view_point.x >= 0.0
            && raw_view_point.y >= 0.0
            && raw_view_point.x <= self.view_width() as f32
            && raw_view_point.y <= self.view_height() as f32;
        self.drag = match self.tool {
            EditorTool::Text => None,
            EditorTool::Select => {
                let control_drag = self.selected.and_then(|index| {
                    let annotation = self.state.annotations.get(index)?;
                    let view_bounds = self.source_bounds_to_view(annotation.bounds());
                    let control = selection_control_at(annotation, view_bounds, raw_view_point)?;
                    Some((index, control, annotation.clone(), self.state.clone()))
                });
                if let Some((index, control, original, before)) = control_drag {
                    match control {
                        SelectionControl::Rotate {
                            center,
                            start_angle,
                        } => Some(DragState::Rotate {
                            index,
                            center,
                            start_angle,
                            current_angle: start_angle,
                            original,
                            before,
                        }),
                        SelectionControl::Resize(handle) => Some(DragState::SelectResize {
                            index,
                            handle,
                            current: source_point,
                            original,
                            before,
                        }),
                    }
                } else if inside_view && let Some(index) = self.hit_test(source_point) {
                    self.selected = Some(index);
                    let original = self.state.annotations[index].clone();
                    let before = self.state.clone();
                    Some(DragState::SelectMove {
                        index,
                        start: source_point,
                        current: source_point,
                        original,
                        before,
                    })
                } else {
                    self.selected = None;
                    Some(DragState::SelectEmpty)
                }
            }
            EditorTool::Crop => {
                let crop = self.crop_bounds();
                if let Some(handle) = handle_at(crop, source_point) {
                    Some(DragState::CropResize {
                        handle,
                        original: crop,
                        current: source_point,
                    })
                } else if !self.crop_is_full() && crop.contains(source_point, 1.0) {
                    Some(DragState::CropMove {
                        start: source_point,
                        original: crop,
                        current: source_point,
                    })
                } else {
                    Some(DragState::Crop {
                        start: source_point,
                        current: source_point,
                    })
                }
            }
            tool => {
                if let Some(index) = self.selected
                    && let Some(annotation) = self.state.annotations.get(index)
                    && annotation_matches_tool(&annotation.kind, tool)
                {
                    let view_bounds = self.source_bounds_to_view(annotation.bounds());
                    if let Some(control) =
                        selection_control_at(annotation, view_bounds, raw_view_point)
                    {
                        let before = self.state.clone();
                        self.drag = Some(match control {
                            SelectionControl::Rotate {
                                center,
                                start_angle,
                            } => DragState::Rotate {
                                index,
                                center,
                                start_angle,
                                current_angle: start_angle,
                                original: annotation.clone(),
                                before,
                            },
                            SelectionControl::Resize(handle) => DragState::SelectResize {
                                index,
                                handle,
                                current: source_point,
                                original: annotation.clone(),
                                before,
                            },
                        });
                        return;
                    }
                }
                if let Some(index) = self.hit_test_kind(source_point, tool) {
                    self.selected = Some(index);
                    let original = self.state.annotations[index].clone();
                    let before = self.state.clone();
                    Some(DragState::SelectMove {
                        index,
                        start: source_point,
                        current: source_point,
                        original,
                        before,
                    })
                } else {
                    self.selected = None;
                    if tool == EditorTool::Freehand {
                        Some(DragState::Freehand {
                            points: vec![source_point],
                        })
                    } else {
                        Some(DragState::Shape {
                            tool,
                            start: source_point,
                            current: source_point,
                        })
                    }
                }
            }
        };
    }

    /// Updates an in-progress pointer interaction at view coordinates `(x, y)`.
    pub fn pointer_move(&mut self, x: f32, y: f32) {
        let view_point = self.clamp_view_point(Point { x, y });
        let source_point = self.view_to_source(view_point);
        match self.drag.as_mut() {
            Some(DragState::Shape { current, .. })
            | Some(DragState::Crop { current, .. })
            | Some(DragState::CropMove { current, .. })
            | Some(DragState::CropResize { current, .. })
            | Some(DragState::SelectMove { current, .. })
            | Some(DragState::SelectResize { current, .. }) => {
                *current = source_point;
            }
            Some(DragState::Rotate {
                center,
                current_angle,
                ..
            }) => {
                *current_angle = (view_point.y - center.y).atan2(view_point.x - center.x);
            }
            Some(DragState::Freehand { points }) => {
                let should_push = points.last().is_none_or(|last| {
                    (last.x - source_point.x).abs() >= 1.0 || (last.y - source_point.y).abs() >= 1.0
                });
                if should_push {
                    points.push(source_point);
                }
            }
            Some(DragState::SelectEmpty) | None => {}
        }
    }

    /// Ends a pointer interaction, committing any valid edit immediately.
    pub fn pointer_up(&mut self, x: f32, y: f32) -> Result<bool, EditorError> {
        let view_point = self.clamp_view_point(Point { x, y });
        let source_point = self.view_to_source(view_point);
        let view_rect = self.view_source_bounds();
        let source_width = self.source.width();
        let source_height = self.source.height();
        let Some(mut drag) = self.drag.take() else {
            return Ok(false);
        };
        self.clear_render_cache();
        match &mut drag {
            DragState::Shape { current, .. }
            | DragState::Crop { current, .. }
            | DragState::CropMove { current, .. }
            | DragState::CropResize { current, .. }
            | DragState::SelectMove { current, .. }
            | DragState::SelectResize { current, .. } => {
                *current = source_point;
            }
            DragState::Rotate {
                center,
                current_angle,
                ..
            } => {
                *current_angle = (view_point.y - center.y).atan2(view_point.x - center.x);
            }
            DragState::Freehand { .. } | DragState::SelectEmpty => {}
        }
        match drag {
            DragState::Shape {
                tool,
                start,
                current,
            } => {
                let bounds = Bounds::from_points(start, current);
                let style = self.default_style.normalized();
                let annotation = match tool {
                    EditorTool::Rectangle => {
                        if bounds.width < 2.0 || bounds.height < 2.0 {
                            return Ok(false);
                        }
                        Annotation::rect(bounds, style)
                    }
                    EditorTool::Ellipse => {
                        if bounds.width < 2.0 || bounds.height < 2.0 {
                            return Ok(false);
                        }
                        Annotation::ellipse(bounds, style)
                    }
                    EditorTool::Arrow => {
                        let distance =
                            ((current.x - start.x).powi(2) + (current.y - start.y).powi(2)).sqrt();
                        if distance < 4.0 {
                            return Ok(false);
                        }
                        Annotation::arrow(start, current, style)
                    }
                    EditorTool::Line => {
                        let distance =
                            ((current.x - start.x).powi(2) + (current.y - start.y).powi(2)).sqrt();
                        if distance < 4.0 {
                            return Ok(false);
                        }
                        Annotation::line(start, current, style)
                    }
                    EditorTool::Blur | EditorTool::Pixelate => {
                        if bounds.width < 2.0 || bounds.height < 2.0 {
                            return Ok(false);
                        }
                        let Some(annotation) = Annotation::privacy(tool, bounds, style) else {
                            return Ok(false);
                        };
                        annotation
                    }
                    _ => return Ok(false),
                };
                self.push_annotation(annotation);
                Ok(true)
            }
            DragState::Freehand { mut points } => {
                if points.last().is_none_or(|last| {
                    (last.x - source_point.x).abs() >= 1.0 || (last.y - source_point.y).abs() >= 1.0
                }) {
                    points.push(source_point);
                }
                if points.len() < 2 {
                    return Ok(false);
                }
                let style = self.default_style.normalized();
                self.push_annotation(Annotation::freehand(points, style));
                Ok(true)
            }
            DragState::Crop { start, current } => {
                let raw = clamped_bounds(
                    Bounds::from_points(start, current),
                    source_width,
                    source_height,
                );
                let bounds = match self.crop_aspect {
                    Some(ratio) => fit_ratio_bounds(raw, ratio),
                    None => raw,
                };
                let Some(next) = pixel_crop_from_bounds(bounds, source_width, source_height) else {
                    return Ok(false);
                };
                self.commit_crop(next)
            }
            DragState::CropMove {
                start,
                original,
                current,
            } => {
                let moved = move_crop_bounds(
                    original,
                    start,
                    current,
                    source_width as f32,
                    source_height as f32,
                );
                let Some(next) = pixel_crop_from_move(original, moved, source_width, source_height)
                else {
                    return Ok(false);
                };
                self.commit_crop(next)
            }
            DragState::CropResize {
                handle,
                original,
                current,
            } => {
                let bounds = resize_crop_bounds_with_aspect(
                    original,
                    handle,
                    current,
                    source_width as f32,
                    source_height as f32,
                    self.crop_aspect,
                );
                let Some(next) = pixel_crop_from_bounds(bounds, source_width, source_height) else {
                    return Ok(false);
                };
                self.commit_crop(next)
            }
            DragState::SelectMove {
                index,
                start,
                current,
                original,
                before,
            } => {
                let moved = moved_annotation(&original, start, current, view_rect);
                if moved == original {
                    return Ok(false);
                }
                if let Some(slot) = self.state.annotations.get_mut(index) {
                    *slot = moved;
                }
                self.commit_change(before);
                self.selected = Some(index);
                Ok(true)
            }
            DragState::SelectResize {
                index,
                handle,
                current,
                original,
                before,
            } => {
                let font = self.fonts.as_ref().map(|fonts| {
                    fonts.select(original.style.font_bold, original.style.font_italic)
                });
                let resized = resized_annotation(&original, handle, current, view_rect, font);
                if resized == original {
                    return Ok(false);
                }
                if let Some(slot) = self.state.annotations.get_mut(index) {
                    *slot = resized;
                }
                self.commit_change(before);
                self.selected = Some(index);
                Ok(true)
            }
            DragState::Rotate {
                index,
                start_angle,
                current_angle,
                original,
                before,
                ..
            } => {
                let mut rotated = original.clone();
                rotated.set_rotation(original.rotation + (current_angle - start_angle));
                if rotated == original {
                    return Ok(false);
                }
                if let Some(slot) = self.state.annotations.get_mut(index) {
                    *slot = rotated;
                }
                self.commit_change(before);
                self.selected = Some(index);
                Ok(true)
            }
            DragState::SelectEmpty => Ok(false),
        }
    }

    /// Adds a text annotation at view coordinates `(x, y)` using the default style.
    pub fn add_text(&mut self, x: f32, y: f32, text: &str) -> Result<bool, EditorError> {
        let style = self.default_style.normalized();
        self.add_text_with_style(x, y, text, style)
    }

    /// Adds a text annotation with an explicit style, selecting it after creation.
    pub fn add_text_with_style(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        style: AnnotationStyle,
    ) -> Result<bool, EditorError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(EditorError::EmptyText);
        }
        let view_point = self.clamp_view_point(Point { x, y });
        let point = self.view_to_source(view_point);
        let style = style.normalized();
        let (width, height) = {
            let fonts = self.ensure_fonts()?;
            text_bounds(
                text,
                style.font_size,
                fonts.select(style.font_bold, style.font_italic),
            )
        };
        let annotation =
            Annotation::text(point, text.to_owned(), width as f32, height as f32, style);
        self.push_annotation(annotation);
        Ok(true)
    }

    /// Updates the text of the selected text annotation and recomputes its bounds.
    pub fn update_selected_text(&mut self, text: &str) -> Result<bool, EditorError> {
        self.update_selected_text_internal(text, None)
    }

    /// Atomically updates the selected text annotation's text and style.
    pub fn update_selected_text_with_style(
        &mut self,
        text: &str,
        style: AnnotationStyle,
    ) -> Result<bool, EditorError> {
        self.update_selected_text_internal(text, Some(style.normalized()))
    }

    fn update_selected_text_internal(
        &mut self,
        text: &str,
        style: Option<AnnotationStyle>,
    ) -> Result<bool, EditorError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(EditorError::EmptyText);
        }
        let Some(index) = self.selected else {
            return Ok(false);
        };
        let Some(original) = self.state.annotations.get(index).cloned() else {
            return Ok(false);
        };
        if !matches!(original.kind, AnnotationKind::Text { .. }) {
            return Ok(false);
        }
        let next_style = style.unwrap_or(original.style).normalized();
        let (width, height) = {
            let fonts = self.ensure_fonts()?;
            text_bounds(
                text,
                next_style.font_size,
                fonts.select(next_style.font_bold, next_style.font_italic),
            )
        };
        let mut next = original.clone();
        next.style = next_style;
        if let AnnotationKind::Text {
            text: current,
            font_size,
            width: w,
            height: h,
            ..
        } = &mut next.kind
        {
            *current = text.to_owned();
            *font_size = next_style.font_size;
            *w = width as f32;
            *h = height as f32;
        }
        if next == original {
            return Ok(false);
        }
        let before = self.state.clone();
        self.state.annotations[index] = next;
        self.commit_change(before);
        Ok(true)
    }

    /// Sets the default style used for the next annotation without changing selection.
    pub fn set_default_style(&mut self, style: AnnotationStyle) {
        self.default_style = style.normalized();
    }

    /// Deletes the currently selected annotation.
    pub fn delete_selected(&mut self) -> bool {
        let Some(index) = self.selected else {
            return false;
        };
        if index >= self.state.annotations.len() {
            self.selected = None;
            return false;
        }
        let before = self.state.clone();
        self.state.annotations.remove(index);
        self.selected = None;
        self.commit_change(before);
        true
    }

    /// Sets annotation outline/text color for the selection, or the default style.
    pub fn set_color(&mut self, color: [u8; 4]) {
        self.update_style(|style| style.color = color);
    }

    /// Enables or disables fill for rectangle/ellipse styling.
    pub fn set_fill_enabled(&mut self, enabled: bool) {
        self.update_style(|style| style.fill_enabled = enabled);
    }

    /// Sets fill color for the selection, or the default style.
    pub fn set_fill_color(&mut self, color: [u8; 4]) {
        self.update_style(|style| style.fill_color = color);
    }

    /// Sets opacity in `0..=1` for the selection, or the default style.
    pub fn set_opacity(&mut self, opacity: f32) {
        if !opacity.is_finite() {
            return;
        }
        self.update_style(|style| style.opacity = opacity.clamp(0.0, 1.0));
    }

    /// Sets stroke width for the selection, or the default style when none is selected.
    pub fn set_stroke_width(&mut self, width: f32) {
        let width = width.clamp(1.0, 32.0);
        self.update_style(|style| style.stroke_width = width);
    }

    /// Sets font size for the selected text annotation, or the default style.
    pub fn set_font_size(&mut self, size: f32) {
        let size = size.clamp(8.0, 200.0);
        self.update_style(|style| style.font_size = size);
    }

    /// Sets bold text styling for the selection, or the default style.
    pub fn set_font_bold(&mut self, bold: bool) {
        self.update_style(|style| style.font_bold = bold);
    }

    /// Sets italic text styling for the selection, or the default style.
    pub fn set_font_italic(&mut self, italic: bool) {
        self.update_style(|style| style.font_italic = italic);
    }

    /// Sets text alignment for the selection, or the default style.
    pub fn set_text_align(&mut self, align: TextAlign) {
        self.update_style(|style| style.text_align = align);
    }

    /// Sets blur radius/pixel block size for the selection, or the default style.
    pub fn set_effect_strength(&mut self, strength: f32) {
        let strength = strength.clamp(1.0, 64.0);
        self.update_style(|style| style.effect_strength = strength);
    }

    fn update_style<F>(&mut self, change: F)
    where
        F: FnOnce(&mut AnnotationStyle),
    {
        let Some(index) = self.selected else {
            change(&mut self.default_style);
            self.default_style = self.default_style.normalized();
            return;
        };
        let Some(annotation) = self.state.annotations.get(index).cloned() else {
            change(&mut self.default_style);
            self.default_style = self.default_style.normalized();
            return;
        };
        let is_text = matches!(annotation.kind, AnnotationKind::Text { .. });
        let mut next_style = annotation.style;
        change(&mut next_style);
        next_style = next_style.normalized();
        if next_style == annotation.style {
            return;
        }
        let before = self.state.clone();
        let text_data = match &annotation.kind {
            AnnotationKind::Text { text, .. } => Some(text.clone()),
            _ => None,
        };
        let recomputed_bounds = if is_text {
            text_data.as_deref().and_then(|text| {
                let fonts = self.ensure_fonts().ok()?;
                Some(text_bounds(
                    text,
                    next_style.font_size,
                    fonts.select(next_style.font_bold, next_style.font_italic),
                ))
            })
        } else {
            None
        };
        if let Some(annotation) = self.state.annotations.get_mut(index) {
            annotation.style = next_style;
            if let AnnotationKind::Text {
                font_size,
                width: w,
                height: h,
                ..
            } = &mut annotation.kind
            {
                *font_size = next_style.font_size;
                if let Some((width, height)) = recomputed_bounds {
                    *w = width as f32;
                    *h = height as f32;
                }
            }
        }
        self.commit_change(before);
    }

    /// Renders the active cropped composition for export/copy/save.
    pub fn render(&self) -> Result<RasterImage, EditorError> {
        self.render_cropped(None)
    }

    /// Captures a sendable snapshot for rendering OCR input off the UI thread.
    pub fn ocr_snapshot(&self) -> OcrRenderSnapshot {
        OcrRenderSnapshot {
            source: Arc::clone(&self.source),
            crop: self.state.source_crop,
            privacy: self
                .state
                .annotations
                .iter()
                .filter(|annotation| annotation.is_privacy())
                .cloned()
                .collect(),
        }
    }

    /// Renders the OCR input: active cropped composition with privacy effects
    /// applied, without ordinary annotations or text. Coordinates originate at
    /// the active crop's top-left corner.
    pub fn render_for_ocr(&self) -> Result<RasterImage, EditorError> {
        let crop = self.state.source_crop;
        let mut canvas = self.crop_source_to_rgba()?;
        for annotation in self.state.annotations.iter().filter(|a| a.is_privacy()) {
            let mut translated = annotation.clone();
            translated.translate(-(crop.x as f32), -(crop.y as f32));
            apply_privacy_effect(&mut canvas, &translated).map_err(EditorError::TextRender)?;
        }
        RasterImage::new(canvas.width(), canvas.height(), canvas.into_raw())
            .map_err(|error| EditorError::Image(error.to_string()))
    }

    /// Renders the current editing view: full source under Crop, otherwise the
    /// cropped composition. `skip_annotation` hides one annotation for inline
    /// text editing.
    pub fn render_view(&self, skip_annotation: Option<usize>) -> Result<RasterImage, EditorError> {
        if self.tool == EditorTool::Crop {
            self.render_full_source(skip_annotation)
        } else {
            self.render_cropped(skip_annotation)
        }
    }

    fn render_cropped(&self, skip_annotation: Option<usize>) -> Result<RasterImage, EditorError> {
        if let Some((live_index, live)) = self.live_select_annotation()
            && skip_annotation != Some(live_index)
        {
            return self.render_with_live(false, skip_annotation, live_index, &live);
        }
        let crop = self.state.source_crop;
        let mut canvas = self.crop_source_to_rgba()?;
        self.draw_annotations_onto(
            &mut canvas,
            skip_annotation,
            -(crop.x as f32),
            -(crop.y as f32),
        )?;
        RasterImage::new(canvas.width(), canvas.height(), canvas.into_raw())
            .map_err(|error| EditorError::Image(error.to_string()))
    }

    fn render_full_source(
        &self,
        skip_annotation: Option<usize>,
    ) -> Result<RasterImage, EditorError> {
        if let Some((live_index, live)) = self.live_select_annotation()
            && skip_annotation != Some(live_index)
        {
            return self.render_with_live(true, skip_annotation, live_index, &live);
        }
        let mut canvas = self.source_canvas()?;
        self.draw_annotations_onto(&mut canvas, skip_annotation, 0.0, 0.0)?;
        RasterImage::new(canvas.width(), canvas.height(), canvas.into_raw())
            .map_err(|error| EditorError::Image(error.to_string()))
    }

    fn draw_annotations_onto(
        &self,
        canvas: &mut image::RgbaImage,
        skip_annotation: Option<usize>,
        dx: f32,
        dy: f32,
    ) -> Result<(), EditorError> {
        let live = self.live_select_annotation();
        let annotation_at = |index: usize| -> Option<&Annotation> {
            if let Some((live_index, live_annotation)) = live.as_ref()
                && *live_index == index
            {
                return Some(live_annotation);
            }
            self.state.annotations.get(index)
        };
        let needs_font = (0..self.state.annotations.len()).any(|index| {
            Some(index) != skip_annotation
                && annotation_at(index)
                    .is_some_and(|a| matches!(a.kind, AnnotationKind::Text { .. }))
        });
        if needs_font && self.fonts.is_none() {
            return Err(EditorError::FontUnavailable);
        }
        for index in 0..self.state.annotations.len() {
            if Some(index) == skip_annotation {
                continue;
            }
            let Some(annotation) = annotation_at(index) else {
                continue;
            };
            if !annotation.is_privacy() {
                continue;
            }
            let mut translated = annotation.clone();
            translated.translate(dx, dy);
            apply_privacy_effect(canvas, &translated).map_err(EditorError::TextRender)?;
        }
        for index in 0..self.state.annotations.len() {
            if Some(index) == skip_annotation {
                continue;
            }
            let Some(annotation) = annotation_at(index) else {
                continue;
            };
            if annotation.is_privacy() {
                continue;
            }
            let mut translated = annotation.clone();
            translated.translate(dx, dy);
            let font = self.font_for_style(annotation.style);
            draw_annotation(canvas, &translated, font).map_err(EditorError::TextRender)?;
        }
        Ok(())
    }

    fn render_with_live(
        &self,
        full_source: bool,
        skip_annotation: Option<usize>,
        live_index: usize,
        live: &Annotation,
    ) -> Result<RasterImage, EditorError> {
        let order = self.render_order();
        let Some(live_position) = order.iter().position(|index| *index == live_index) else {
            return Err(EditorError::Image(
                "dragged annotation is missing from document state".to_owned(),
            ));
        };
        let (dx, dy) = if full_source {
            (0.0, 0.0)
        } else {
            (
                -(self.state.source_crop.x as f32),
                -(self.state.source_crop.y as f32),
            )
        };
        self.ensure_fonts_for_render(skip_annotation, Some((live_index, live)))?;

        let cached_base = {
            let cache = self.render_cache.borrow();
            cache.as_ref().and_then(|entry| {
                if entry.full_source == full_source
                    && entry.skip_annotation == skip_annotation
                    && entry.live_index == live_index
                    && entry.source_revision == self.source_revision
                    && entry.state == self.state
                {
                    Some(entry.base.clone())
                } else {
                    None
                }
            })
        };

        let mut canvas = match cached_base {
            Some(base) => base,
            None => {
                let mut base = if full_source {
                    self.source_canvas()?
                } else {
                    self.crop_source_to_rgba()?
                };
                for index in order.iter().take(live_position) {
                    if Some(*index) == skip_annotation {
                        continue;
                    }
                    let Some(annotation) = self.state.annotations.get(*index) else {
                        continue;
                    };
                    self.draw_translated_annotation(&mut base, annotation, dx, dy)?;
                }
                let cached = RenderCache {
                    state: self.state.clone(),
                    full_source,
                    skip_annotation,
                    live_index,
                    source_revision: self.source_revision,
                    base: base.clone(),
                };
                self.render_cache.replace(Some(cached));
                base
            }
        };

        self.draw_translated_annotation(&mut canvas, live, dx, dy)?;
        for index in order.iter().skip(live_position + 1) {
            if Some(*index) == skip_annotation {
                continue;
            }
            let Some(annotation) = self.state.annotations.get(*index) else {
                continue;
            };
            self.draw_translated_annotation(&mut canvas, annotation, dx, dy)?;
        }

        RasterImage::new(canvas.width(), canvas.height(), canvas.into_raw())
            .map_err(|error| EditorError::Image(error.to_string()))
    }

    fn render_order(&self) -> Vec<usize> {
        let mut order = Vec::with_capacity(self.state.annotations.len());
        for (index, annotation) in self.state.annotations.iter().enumerate() {
            if annotation.is_privacy() {
                order.push(index);
            }
        }
        for (index, annotation) in self.state.annotations.iter().enumerate() {
            if !annotation.is_privacy() {
                order.push(index);
            }
        }
        order
    }

    fn ensure_fonts_for_render(
        &self,
        skip_annotation: Option<usize>,
        live: Option<(usize, &Annotation)>,
    ) -> Result<(), EditorError> {
        let needs_font = (0..self.state.annotations.len()).any(|index| {
            if Some(index) == skip_annotation {
                return false;
            }
            let annotation = match live {
                Some((live_index, live_annotation)) if live_index == index => live_annotation,
                _ => match self.state.annotations.get(index) {
                    Some(annotation) => annotation,
                    None => return false,
                },
            };
            matches!(annotation.kind, AnnotationKind::Text { .. })
        });
        if needs_font && self.fonts.is_none() {
            return Err(EditorError::FontUnavailable);
        }
        Ok(())
    }

    fn draw_translated_annotation(
        &self,
        canvas: &mut image::RgbaImage,
        annotation: &Annotation,
        dx: f32,
        dy: f32,
    ) -> Result<(), EditorError> {
        let mut translated = annotation.clone();
        translated.translate(dx, dy);
        if translated.is_privacy() {
            apply_privacy_effect(canvas, &translated).map_err(EditorError::TextRender)?;
        } else {
            let font = self.font_for_style(translated.style);
            draw_annotation(canvas, &translated, font).map_err(EditorError::TextRender)?;
        }
        Ok(())
    }

    /// Renders the view with the active preview outline on top.
    pub fn render_with_preview(&self) -> Result<RasterImage, EditorError> {
        let rendered = self.render_view(None)?;
        let Some(preview) = self.preview_shape() else {
            return Ok(rendered);
        };
        let mut canvas =
            image::RgbaImage::from_raw(rendered.width(), rendered.height(), rendered.into_rgba())
                .ok_or_else(|| EditorError::Image("failed to create preview canvas".to_owned()))?;
        draw_preview_outline(&mut canvas, &preview, [101, 179, 255, 255]);
        RasterImage::new(canvas.width(), canvas.height(), canvas.into_raw())
            .map_err(|error| EditorError::Image(error.to_string()))
    }

    fn crop_source_to_rgba(&self) -> Result<image::RgbaImage, EditorError> {
        let crop = self.state.source_crop;
        let source_width = self.source.width();
        if crop.x == 0
            && crop.y == 0
            && crop.width == source_width
            && crop.height == self.source.height()
        {
            return self.source_canvas();
        }
        let row_bytes = (crop.width * 4) as usize;
        let mut bytes = Vec::with_capacity(row_bytes * crop.height as usize);
        for row in crop.y..crop.y + crop.height {
            let start = ((row * source_width + crop.x) * 4) as usize;
            bytes.extend_from_slice(&self.source.rgba()[start..start + row_bytes]);
        }
        image::RgbaImage::from_raw(crop.width, crop.height, bytes)
            .ok_or_else(|| EditorError::Image("failed to create cropped canvas".to_owned()))
    }

    fn source_canvas(&self) -> Result<image::RgbaImage, EditorError> {
        image::RgbaImage::from_raw(
            self.source.width(),
            self.source.height(),
            self.source.rgba().to_vec(),
        )
        .ok_or_else(|| EditorError::Image("failed to create canvas from source".to_owned()))
    }

    fn push_annotation(&mut self, annotation: Annotation) {
        let before = self.state.clone();
        self.state.annotations.push(annotation);
        self.selected = Some(self.state.annotations.len() - 1);
        self.commit_change(before);
    }

    fn commit_change(&mut self, before: EditorState) {
        self.clear_render_cache();
        if ocr_relevant_changed(&before, &self.state) {
            self.source_revision = self.source_revision.wrapping_add(1);
        }
        self.undo_stack.push(before);
        if self.undo_stack.len() > MAX_HISTORY_STEPS {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn commit_crop(&mut self, next: PixelCrop) -> Result<bool, EditorError> {
        if next == self.state.source_crop {
            return Ok(false);
        }
        let before = self.state.clone();
        self.state.source_crop = next;
        self.commit_change(before);
        Ok(true)
    }

    fn clamp_selection(&mut self) {
        if let Some(index) = self.selected
            && index >= self.state.annotations.len()
        {
            self.selected = None;
        }
    }

    fn hit_test(&self, point: Point) -> Option<usize> {
        self.state
            .annotations
            .iter()
            .enumerate()
            .rev()
            .find(|(_, annotation)| annotation.contains(point, HIT_TEST_MARGIN))
            .map(|(index, _)| index)
    }

    fn hit_test_kind(&self, point: Point, tool: EditorTool) -> Option<usize> {
        self.state
            .annotations
            .iter()
            .enumerate()
            .rev()
            .find(|(_, annotation)| {
                annotation_matches_tool(&annotation.kind, tool)
                    && annotation.contains(point, HIT_TEST_MARGIN)
            })
            .map(|(index, _)| index)
    }

    fn clamp_view_point(&self, point: Point) -> Point {
        if self.tool == EditorTool::Crop {
            Point {
                x: point.x.clamp(0.0, self.source.width() as f32),
                y: point.y.clamp(0.0, self.source.height() as f32),
            }
        } else {
            Point {
                x: point
                    .x
                    .clamp(0.0, self.view_width().saturating_sub(1) as f32),
                y: point
                    .y
                    .clamp(0.0, self.view_height().saturating_sub(1) as f32),
            }
        }
    }

    fn ensure_fonts(&mut self) -> Result<&FontSet, EditorError> {
        if self.fonts.is_none() {
            self.fonts = load_system_fonts();
        }
        self.fonts.as_ref().ok_or(EditorError::FontUnavailable)
    }

    fn font_for_style(&self, style: AnnotationStyle) -> Option<&FontVec> {
        self.fonts
            .as_ref()
            .map(|fonts| fonts.select(style.font_bold, style.font_italic))
    }
}

fn moved_annotation(
    original: &Annotation,
    start: Point,
    current: Point,
    view_rect: Bounds,
) -> Annotation {
    let dx = current.x - start.x;
    let dy = current.y - start.y;
    let bounds = original.bounds();
    let min_dx = view_rect.x - bounds.x;
    let max_dx = view_rect.right() - bounds.right();
    let min_dy = view_rect.y - bounds.y;
    let max_dy = view_rect.bottom() - bounds.bottom();
    let dx = if min_dx <= max_dx {
        dx.clamp(min_dx, max_dx)
    } else {
        0.0
    };
    let dy = if min_dy <= max_dy {
        dy.clamp(min_dy, max_dy)
    } else {
        0.0
    };
    let mut moved = original.clone();
    moved.translate(dx, dy);
    moved
}

fn resized_annotation(
    original: &Annotation,
    handle: ResizeHandle,
    current: Point,
    view_rect: Bounds,
    font: Option<&FontVec>,
) -> Annotation {
    let original_bounds = original.bounds();
    let view_original = Bounds {
        x: original_bounds.x - view_rect.x,
        y: original_bounds.y - view_rect.y,
        width: original_bounds.width,
        height: original_bounds.height,
    };
    let view_center = view_original.center();
    let pointer_view = Point {
        x: current.x - view_rect.x,
        y: current.y - view_rect.y,
    };
    let local_pointer = rotate_point(pointer_view, view_center, -original.rotation);
    let next_view = resize_bounds(
        view_original,
        handle,
        local_pointer,
        view_rect.width,
        view_rect.height,
        4.0,
    );
    let next_view_center = next_view.center();
    let delta = rotate_point(
        Point {
            x: next_view_center.x - view_center.x,
            y: next_view_center.y - view_center.y,
        },
        Point { x: 0.0, y: 0.0 },
        original.rotation,
    );
    let source_center = original_bounds.center();
    let next_bounds = Bounds {
        x: source_center.x + delta.x - next_view.width / 2.0,
        y: source_center.y + delta.y - next_view.height / 2.0,
        width: next_view.width,
        height: next_view.height,
    };
    let mut resized = original.clone();
    resized.resize_to_bounds(original_bounds, next_bounds, font);
    resized
}

fn fit_ratio_bounds(area: Bounds, ratio: f32) -> Bounds {
    if area.width <= 0.0 || area.height <= 0.0 || !ratio.is_finite() || ratio <= 0.0 {
        return area;
    }
    let area_ratio = area.width / area.height;
    let (width, height) = if area_ratio > ratio {
        ((area.height * ratio).round().max(2.0), area.height)
    } else {
        (area.width, (area.width / ratio).round().max(2.0))
    };
    Bounds {
        x: (area.x + (area.width - width) / 2.0).round(),
        y: (area.y + (area.height - height) / 2.0).round(),
        width,
        height,
    }
}

fn resize_crop_bounds_with_aspect(
    original: Bounds,
    handle: ResizeHandle,
    point: Point,
    max_width: f32,
    max_height: f32,
    ratio: Option<f32>,
) -> Bounds {
    let proposed = resize_crop_bounds(original, handle, point, max_width, max_height);
    let Some(ratio) = ratio else {
        return proposed;
    };
    let horizontal = handle.moves_left() || handle.moves_right();
    let vertical = handle.moves_top() || handle.moves_bottom();
    let mut width = proposed.width.max(2.0);
    let mut height = proposed.height.max(2.0);
    match (horizontal, vertical) {
        (true, true) => {
            if width / height > ratio {
                height = width / ratio;
            } else {
                width = height * ratio;
            }
        }
        (true, false) => height = width / ratio,
        (false, true) => width = height * ratio,
        _ => {}
    }
    if width > max_width {
        width = max_width;
        height = width / ratio;
    }
    if height > max_height {
        height = max_height;
        width = height * ratio;
    }
    width = width.clamp(2.0, max_width.max(2.0));
    height = height.clamp(2.0, max_height.max(2.0));
    let x = if handle.moves_left() {
        original.right() - width
    } else if handle.moves_right() {
        original.x
    } else {
        original.x + (original.width - width) / 2.0
    };
    let y = if handle.moves_top() {
        original.bottom() - height
    } else if handle.moves_bottom() {
        original.y
    } else {
        original.y + (original.height - height) / 2.0
    };
    Bounds {
        x: x.clamp(0.0, (max_width - width).max(0.0)),
        y: y.clamp(0.0, (max_height - height).max(0.0)),
        width,
        height,
    }
}

fn annotation_matches_tool(kind: &AnnotationKind, tool: EditorTool) -> bool {
    matches!(
        (kind, tool),
        (AnnotationKind::Rectangle { .. }, EditorTool::Rectangle)
            | (AnnotationKind::Ellipse { .. }, EditorTool::Ellipse)
            | (AnnotationKind::Arrow { .. }, EditorTool::Arrow)
            | (AnnotationKind::Line { .. }, EditorTool::Line)
            | (AnnotationKind::Freehand { .. }, EditorTool::Freehand)
            | (AnnotationKind::Blur { .. }, EditorTool::Blur)
            | (AnnotationKind::Pixelate { .. }, EditorTool::Pixelate)
    )
}

fn ocr_relevant_changed(before: &EditorState, after: &EditorState) -> bool {
    if before.source_crop != after.source_crop {
        return true;
    }
    let before_privacy: Vec<&Annotation> = before
        .annotations
        .iter()
        .filter(|annotation| annotation.is_privacy())
        .collect();
    let after_privacy: Vec<&Annotation> = after
        .annotations
        .iter()
        .filter(|annotation| annotation.is_privacy())
        .collect();
    before_privacy != after_privacy
}

fn handle_at(bounds: Bounds, point: Point) -> Option<ResizeHandle> {
    ResizeHandle::ALL.into_iter().find(|handle| {
        let center = handle.position(bounds);
        (center.x - point.x).abs() <= HANDLE_MARGIN && (center.y - point.y).abs() <= HANDLE_MARGIN
    })
}

fn clamped_bounds(bounds: Bounds, width: u32, height: u32) -> Bounds {
    let x0 = bounds.x.clamp(0.0, width as f32);
    let y0 = bounds.y.clamp(0.0, height as f32);
    let x1 = bounds.right().clamp(x0, width as f32);
    let y1 = bounds.bottom().clamp(y0, height as f32);
    Bounds {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

fn resize_bounds(
    original: Bounds,
    handle: ResizeHandle,
    point: Point,
    max_width: f32,
    max_height: f32,
    min_size: f32,
) -> Bounds {
    let mut left = original.x;
    let mut top = original.y;
    let mut right = original.right();
    let mut bottom = original.bottom();
    let px = point.x.clamp(0.0, max_width);
    let py = point.y.clamp(0.0, max_height);
    if handle.moves_left() {
        left = px.min(right - min_size).max(0.0);
    }
    if handle.moves_right() {
        right = px.max(left + min_size).min(max_width);
    }
    if handle.moves_top() {
        top = py.min(bottom - min_size).max(0.0);
    }
    if handle.moves_bottom() {
        bottom = py.max(top + min_size).min(max_height);
    }
    Bounds {
        x: left,
        y: top,
        width: (right - left).max(0.0),
        height: (bottom - top).max(0.0),
    }
}

fn pixel_crop_from_bounds(
    bounds: Bounds,
    source_width: u32,
    source_height: u32,
) -> Option<PixelCrop> {
    let x0 = bounds.x.floor().clamp(0.0, source_width as f32) as u32;
    let y0 = bounds.y.floor().clamp(0.0, source_height as f32) as u32;
    let x1 = bounds.right().ceil().clamp(0.0, source_width as f32) as u32;
    let y1 = bounds.bottom().ceil().clamp(0.0, source_height as f32) as u32;
    let width = x1.saturating_sub(x0);
    let height = y1.saturating_sub(y0);
    (width >= 2 && height >= 2).then_some(PixelCrop {
        x: x0,
        y: y0,
        width,
        height,
    })
}

fn move_crop_bounds(
    original: Bounds,
    start: Point,
    point: Point,
    max_width: f32,
    max_height: f32,
) -> Bounds {
    let mut dx = point.x - start.x;
    let mut dy = point.y - start.y;
    let min_dx = -original.x;
    let max_dx = max_width - original.right();
    let min_dy = -original.y;
    let max_dy = max_height - original.bottom();
    dx = if min_dx <= max_dx {
        dx.clamp(min_dx, max_dx)
    } else {
        0.0
    };
    dy = if min_dy <= max_dy {
        dy.clamp(min_dy, max_dy)
    } else {
        0.0
    };
    Bounds {
        x: original.x + dx,
        y: original.y + dy,
        width: original.width,
        height: original.height,
    }
}

fn resize_crop_bounds(
    original: Bounds,
    handle: ResizeHandle,
    point: Point,
    max_width: f32,
    max_height: f32,
) -> Bounds {
    let snapped = Point {
        x: point.x.round(),
        y: point.y.round(),
    };
    resize_bounds(original, handle, snapped, max_width, max_height, 2.0)
}

fn pixel_crop_from_move(
    original: Bounds,
    translated: Bounds,
    source_width: u32,
    source_height: u32,
) -> Option<PixelCrop> {
    let width = original.width.round() as u32;
    let height = original.height.round() as u32;
    if width < 2 || height < 2 || width > source_width || height > source_height {
        return None;
    }
    let x = translated
        .x
        .round()
        .clamp(0.0, source_width.saturating_sub(width) as f32) as u32;
    let y = translated
        .y
        .round()
        .clamp(0.0, source_height.saturating_sub(height) as f32) as u32;
    Some(PixelCrop {
        x,
        y,
        width,
        height,
    })
}

fn load_system_fonts() -> Option<FontSet> {
    let mut database = Database::new();
    database.load_system_fonts();
    let regular_id = query_face(&database, false, false, true)?;
    let regular = face_to_font(&database, regular_id)?;
    let variant = |bold, italic| {
        query_face(&database, bold, italic, false)
            .filter(|id| *id != regular_id)
            .and_then(|id| face_to_font(&database, id))
    };
    Some(FontSet {
        regular,
        bold: variant(true, false),
        italic: variant(false, true),
        bold_italic: variant(true, true),
    })
}

fn query_face(
    database: &Database,
    bold: bool,
    italic: bool,
    fallback_first: bool,
) -> Option<fontdb::ID> {
    let sans_serif = [Family::SansSerif];
    let query = Query {
        families: &sans_serif,
        weight: if bold { Weight::BOLD } else { Weight::NORMAL },
        stretch: Stretch::Normal,
        style: if italic { Style::Italic } else { Style::Normal },
    };
    database.query(&query).or_else(|| {
        if fallback_first {
            database.faces().next().map(|face| face.id)
        } else {
            None
        }
    })
}

fn face_to_font(database: &Database, id: fontdb::ID) -> Option<FontVec> {
    let (data, index) = database.with_face_data(id, |data, index| (data.to_vec(), index))?;
    FontVec::try_from_vec_and_index(data, index).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lugsnap_core::domain::{ImageFormat, RasterImage};

    fn solid_image(width: u32, height: u32, pixel: [u8; 4]) -> RasterImage {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            rgba.extend_from_slice(&pixel);
        }
        RasterImage::new(width, height, rgba).expect("valid raster")
    }

    fn document(width: u32, height: u32) -> EditorDocument {
        EditorDocument::new(solid_image(width, height, [20, 20, 20, 255]))
    }

    fn drag(doc: &mut EditorDocument, from: (f32, f32), to: (f32, f32)) -> bool {
        doc.pointer_down(from.0, from.1);
        doc.pointer_move(to.0, to.1);
        doc.pointer_up(to.0, to.1).expect("pointer up succeeds")
    }

    fn changed_pixel_count(before: &RasterImage, after: &RasterImage) -> usize {
        before
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(after.rgba().as_chunks::<4>().0.iter())
            .filter(|(left, right)| left != right)
            .count()
    }

    #[test]
    fn rectangle_tool_adds_rendered_annotation_and_undo_redo_work() {
        let mut doc = document(64, 48);
        doc.set_tool(EditorTool::Rectangle);
        let before = doc.render().expect("render");

        assert!(drag(&mut doc, (8.0, 8.0), (48.0, 32.0)));
        assert_eq!(doc.annotation_count(), 1);
        assert!(doc.is_dirty());
        let after = doc.render().expect("render");
        assert!(changed_pixel_count(&before, &after) > 0);

        assert!(doc.undo());
        assert_eq!(doc.annotation_count(), 0);
        assert!(!doc.is_dirty());
        assert!(doc.redo());
        assert_eq!(doc.annotation_count(), 1);
        assert!(doc.is_dirty());
    }

    #[test]
    fn ellipse_arrow_and_line_render_pixels() {
        let mut doc = document(64, 64);
        let base = doc.render().expect("render");

        doc.set_tool(EditorTool::Ellipse);
        assert!(drag(&mut doc, (8.0, 8.0), (40.0, 40.0)));
        doc.set_tool(EditorTool::Arrow);
        assert!(drag(&mut doc, (10.0, 50.0), (50.0, 50.0)));
        doc.set_tool(EditorTool::Line);
        assert!(drag(&mut doc, (5.0, 55.0), (50.0, 55.0)));

        let rendered = doc.render().expect("render");
        assert_eq!(doc.annotation_count(), 3);
        assert!(changed_pixel_count(&base, &rendered) > 0);
        let line_index = (((55 * 64) + 30) * 4) as usize;
        assert_ne!(
            &rendered.rgba()[line_index..line_index + 4],
            &[20, 20, 20, 255]
        );
    }

    #[test]
    fn freehand_captures_points_and_renders() {
        let mut doc = document(48, 48);
        let before = doc.render().expect("render");
        doc.set_tool(EditorTool::Freehand);

        doc.pointer_down(4.0, 4.0);
        doc.pointer_move(20.0, 20.0);
        doc.pointer_move(40.0, 10.0);
        assert!(matches!(
            doc.preview_shape(),
            Some(PreviewShape::Freehand { .. })
        ));
        assert!(doc.pointer_up(40.0, 10.0).expect("up"));
        assert_eq!(doc.annotation_count(), 1);
        let after = doc.render().expect("render");
        assert!(changed_pixel_count(&before, &after) > 0);
    }

    #[test]
    fn tiny_shapes_are_ignored() {
        let mut doc = document(40, 40);
        doc.set_tool(EditorTool::Rectangle);
        assert!(!drag(&mut doc, (10.0, 10.0), (10.5, 10.5)));
        doc.set_tool(EditorTool::Arrow);
        assert!(!drag(&mut doc, (10.0, 10.0), (11.0, 10.0)));
        assert_eq!(doc.annotation_count(), 0);
        assert!(!doc.is_dirty());
    }

    #[test]
    fn preview_shape_tracks_drag_before_commit() {
        let mut doc = document(40, 40);
        doc.set_tool(EditorTool::Ellipse);
        doc.pointer_down(5.0, 5.0);
        doc.pointer_move(25.0, 35.0);
        assert_eq!(
            doc.preview_shape(),
            Some(PreviewShape::Ellipse {
                bounds: Bounds {
                    x: 5.0,
                    y: 5.0,
                    width: 20.0,
                    height: 30.0
                }
            })
        );
        doc.cancel_drag();
        assert_eq!(doc.preview_shape(), None);
        assert_eq!(doc.annotation_count(), 0);
    }

    #[test]
    fn crop_is_immediate_non_destructive_and_undoable() {
        let mut doc = document(40, 30);
        doc.set_tool(EditorTool::Rectangle);
        assert!(drag(&mut doc, (12.0, 12.0), (28.0, 24.0)));
        doc.set_tool(EditorTool::Crop);
        assert_eq!((doc.view_width(), doc.view_height()), (40, 30));
        assert!(drag(&mut doc, (8.0, 6.0), (32.0, 26.0)));
        assert_eq!((doc.width(), doc.height()), (24, 20));
        assert_eq!(
            doc.crop_bounds(),
            Bounds {
                x: 8.0,
                y: 6.0,
                width: 24.0,
                height: 20.0
            }
        );
        assert_eq!((doc.source_width(), doc.source_height()), (40, 30));
        assert_eq!(doc.annotation_count(), 1);
        assert_eq!(
            doc.crop_overlay(),
            Some(Bounds {
                x: 8.0,
                y: 6.0,
                width: 24.0,
                height: 20.0
            })
        );

        assert!(doc.undo());
        assert_eq!((doc.width(), doc.height()), (40, 30));
        assert_eq!(doc.annotation_count(), 1);

        assert!(doc.redo());
        assert_eq!((doc.width(), doc.height()), (24, 20));
    }

    #[test]
    fn crop_can_be_moved_resized_cancelled_and_survives_tool_changes() {
        let mut doc = document(100, 100);
        doc.set_tool(EditorTool::Crop);
        assert!(drag(&mut doc, (10.0, 10.0), (40.0, 40.0)));
        let crop = doc.crop_bounds();
        assert_eq!((crop.width, crop.height), (30.0, 30.0));

        // Move crop by dragging inside it.
        assert!(drag(&mut doc, (25.0, 25.0), (35.0, 30.0)));
        let moved = doc.crop_bounds();
        assert!((moved.x - crop.x - 10.0).abs() < 0.01);
        assert!((moved.y - crop.y - 5.0).abs() < 0.01);

        // Resize from bottom-right handle.
        let br = ResizeHandle::BottomRight.position(moved);
        assert!(drag(&mut doc, (br.x, br.y), (br.x + 15.0, br.y + 10.0)));
        let resized = doc.crop_bounds();
        assert!((resized.width - moved.width - 15.0).abs() < 0.01);
        assert!((resized.height - moved.height - 10.0).abs() < 0.01);

        // Switching tools preserves crop and returning to Crop restores overlay.
        doc.set_tool(EditorTool::Rectangle);
        assert_eq!(doc.crop_overlay(), None);
        assert_eq!((doc.width(), doc.height()), (45, 40));
        assert_eq!((doc.view_width(), doc.view_height()), (45, 40));
        doc.set_tool(EditorTool::Crop);
        assert_eq!((doc.view_width(), doc.view_height()), (100, 100));
        assert_eq!(doc.crop_overlay(), Some(resized));

        // Escape/cancel of an unfinished drag restores the established crop.
        doc.pointer_down(60.0, 60.0);
        doc.pointer_move(80.0, 80.0);
        assert!(doc.preview_shape().is_some());
        assert!(doc.cancel_crop());
        assert_eq!(doc.crop_bounds(), resized);
        assert!(doc.crop_overlay().is_some());

        // Reset is one undoable step.
        assert!(doc.reset_crop());
        assert!(doc.crop_is_full());
        assert!(doc.undo());
        assert_eq!(doc.crop_bounds(), resized);
    }

    #[test]
    fn crop_small_drag_is_ignored_and_full_crop_works_after_cropping() {
        let mut doc = document(20, 20);
        doc.set_tool(EditorTool::Crop);
        assert!(!drag(&mut doc, (8.0, 8.0), (8.5, 8.5)));
        assert!(doc.crop_is_full());
        assert!(!doc.is_dirty());
        assert!(drag(&mut doc, (0.0, 0.0), (19.0, 19.0)));
        assert!(drag(&mut doc, (6.0, 3.0), (12.0, 12.0)));
        assert!(!doc.crop_is_full());
        assert!(drag(&mut doc, (18.0, 18.0), (20.0, 20.0)));
        assert!(drag(&mut doc, (0.0, 0.0), (20.0, 20.0)));
        assert!(doc.crop_is_full());
    }

    #[test]
    fn select_moves_resizes_and_deletes_annotations() {
        let mut doc = document(100, 80);
        doc.set_tool(EditorTool::Rectangle);
        assert!(drag(&mut doc, (10.0, 10.0), (30.0, 30.0)));
        doc.set_tool(EditorTool::Select);
        assert_eq!(doc.selected_index(), None);

        doc.pointer_down(20.0, 20.0);
        assert_eq!(doc.selected_index(), Some(0));
        let before = doc.selection_bounds().expect("selected bounds");
        doc.pointer_move(40.0, 35.0);
        assert!(doc.pointer_up(40.0, 35.0).expect("up"));
        let bounds = doc.selection_bounds().expect("selected bounds");
        assert!(((bounds.x - before.x) - 20.0).abs() < 0.01);
        assert!(((bounds.y - before.y) - 15.0).abs() < 0.01);

        // Resize from bottom-right corner handle by +10,+10.
        let br = ResizeHandle::BottomRight.position(bounds);
        doc.pointer_down(br.x, br.y);
        doc.pointer_move(br.x + 10.0, br.y + 10.0);
        assert!(doc.pointer_up(br.x + 10.0, br.y + 10.0).expect("resize up"));
        let resized = doc.selection_bounds().expect("resized bounds");
        assert!((resized.width - bounds.width - 10.0).abs() < 0.01);
        assert!((resized.height - bounds.height - 10.0).abs() < 0.01);

        assert!(doc.delete_selected());
        assert_eq!(doc.annotation_count(), 0);
        assert_eq!(doc.selected_index(), None);
        assert!(doc.undo());
        assert_eq!(doc.annotation_count(), 1);
    }

    #[test]
    fn select_click_empty_deselects_and_overlapping_selects_topmost() {
        let mut doc = document(60, 60);
        doc.set_tool(EditorTool::Rectangle);
        drag(&mut doc, (5.0, 5.0), (30.0, 30.0));
        doc.set_tool(EditorTool::Ellipse);
        drag(&mut doc, (6.0, 6.0), (25.0, 25.0));
        doc.set_tool(EditorTool::Select);
        doc.pointer_down(15.0, 15.0);
        assert_eq!(doc.selected_index(), Some(1));
        doc.pointer_up(15.0, 15.0).expect("up");

        doc.pointer_down(50.0, 50.0);
        doc.pointer_up(50.0, 50.0).expect("up");
        assert_eq!(doc.selected_index(), None);
    }

    #[test]
    fn privacy_effects_are_real_and_ordered_before_annotations() {
        let mut rgba = Vec::new();
        for y in 0..40u32 {
            for x in 0..60u32 {
                rgba.extend_from_slice(&[(x * 4) as u8, (y * 6) as u8, 80, 255]);
            }
        }
        let mut doc = EditorDocument::new(RasterImage::new(60, 40, rgba).expect("raster"));
        let original = doc.render().expect("render");

        doc.set_tool(EditorTool::Pixelate);
        doc.set_effect_strength(8.0);
        assert!(drag(&mut doc, (10.0, 10.0), (30.0, 25.0)));
        let pixelated = doc.render().expect("render");
        assert_eq!(doc.annotation_count(), 1);
        // Pixelated block is uniform inside region.
        let index_at = |x: u32, y: u32| ((y * 60 + x) * 4) as usize;
        let a = index_at(12, 12);
        let b = index_at(14, 12);
        assert_eq!(&pixelated.rgba()[a..a + 4], &pixelated.rgba()[b..b + 4]);
        // Outside region untouched.
        let outside = index_at(55, 35);
        assert_eq!(
            &pixelated.rgba()[outside..outside + 4],
            &original.rgba()[outside..outside + 4]
        );
        assert!(changed_pixel_count(&original, &pixelated) > 0);

        doc.set_tool(EditorTool::Blur);
        doc.set_effect_strength(4.0);
        assert!(drag(&mut doc, (35.0, 5.0), (55.0, 30.0)));
        let blurred = doc.render().expect("render");
        assert_ne!(blurred.rgba(), pixelated.rgba());
        assert_eq!(doc.annotation_count(), 2);

        // Privacy effects remain undoable/selectable/deletable.
        doc.set_tool(EditorTool::Select);
        doc.pointer_down(12.0, 12.0);
        doc.pointer_up(12.0, 12.0).expect("up");
        assert_eq!(doc.selected_kind(), Some(EditorTool::Pixelate));
        assert!(doc.delete_selected());
        assert_eq!(doc.annotation_count(), 1);
        assert!(doc.undo());
        assert_eq!(doc.annotation_count(), 2);
    }

    #[test]
    fn privacy_effects_do_not_blur_annotations_drawn_on_top() {
        let mut doc = document(40, 40);
        doc.set_tool(EditorTool::Pixelate);
        drag(&mut doc, (0.0, 0.0), (35.0, 35.0));
        doc.set_tool(EditorTool::Rectangle);
        doc.set_color([255, 255, 255, 255]);
        doc.set_stroke_width(2.0);
        drag(&mut doc, (5.0, 5.0), (30.0, 30.0));
        let rendered = doc.render().expect("render");
        let index = ((5 * 40 + 15) * 4) as usize;
        assert_eq!(&rendered.rgba()[index..index + 4], &[255, 255, 255, 255]);
    }

    #[test]
    fn text_annotation_supports_multiline_alignment_and_editing() {
        let mut doc = document(180, 100);
        let error = doc.add_text(5.0, 5.0, "   ").expect_err("empty text");
        assert_eq!(error, EditorError::EmptyText);

        match doc.add_text(5.0, 5.0, "Hello\nWorld") {
            Ok(true) => {
                assert_eq!(doc.annotation_count(), 1);
                assert!(doc.is_dirty());
                assert_eq!(doc.selected_text(), Some("Hello\nWorld"));
                let rendered = doc.render().expect("render text");
                assert_eq!(rendered.width(), 180);

                doc.set_text_align(TextAlign::Right);
                doc.set_font_size(36.0);
                let style = doc.selected_style().expect("selected style");
                assert_eq!(style.text_align, TextAlign::Right);
                assert!((style.font_size - 36.0).abs() < 0.01);
                assert!(doc.update_selected_text("Changed").expect("update"));
                assert_eq!(doc.selected_text(), Some("Changed"));
                assert!(doc.undo());
                assert_eq!(doc.selected_text(), Some("Hello\nWorld"));
            }
            Err(EditorError::FontUnavailable) => {
                // Headless minimal environments may have no fonts installed.
            }
            other => panic!("unexpected add_text result: {other:?}"),
        }
    }

    #[test]
    fn selection_exposes_eight_handles_and_history_is_bounded() {
        let mut doc = document(260, 140);
        doc.set_tool(EditorTool::Rectangle);
        assert!(drag(&mut doc, (2.0, 2.0), (8.0, 8.0)));
        let handles = doc.selection_handles().expect("handles");
        assert_eq!(handles.len(), 8);
        for index in 0..80 {
            let col = (index % 16) as f32;
            let row = (index / 16) as f32;
            let x = 30.0 + col * 14.0;
            let y = 8.0 + row * 24.0;
            assert!(drag(&mut doc, (x, y), (x + 4.0, y + 4.0)));
        }
        assert_eq!(doc.annotation_count(), 81);
        let mut undone = 0;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_HISTORY_STEPS);
        assert_eq!(doc.annotation_count(), 81 - MAX_HISTORY_STEPS);
    }

    #[test]
    fn style_updates_default_or_selected_and_history_is_bounded() {
        let mut doc = document(50, 50);
        doc.set_color([0, 255, 0, 255]);
        doc.set_stroke_width(8.0);
        assert_eq!(doc.style().color, [0, 255, 0, 255]);
        assert!((doc.style().stroke_width - 8.0).abs() < 0.01);

        doc.set_tool(EditorTool::Rectangle);
        drag(&mut doc, (5.0, 5.0), (25.0, 25.0));
        let style = doc.selected_style().expect("style");
        assert_eq!(style.color, [0, 255, 0, 255]);
        doc.set_color([0, 0, 255, 255]);
        assert_eq!(doc.selected_style().expect("style").color, [0, 0, 255, 255]);
        assert!(doc.undo());
        assert_eq!(doc.selected_style().expect("style").color, [0, 255, 0, 255]);
    }

    #[test]
    fn source_revision_changes_only_for_destructive_pixel_operations() {
        let mut doc = document(60, 60);
        let initial = doc.source_revision();
        doc.set_tool(EditorTool::Rectangle);
        drag(&mut doc, (5.0, 5.0), (25.0, 25.0));
        assert_eq!(doc.source_revision(), initial);

        doc.set_tool(EditorTool::Blur);
        drag(&mut doc, (30.0, 30.0), (50.0, 50.0));
        let after_blur = doc.source_revision();
        assert_ne!(after_blur, initial);

        doc.set_tool(EditorTool::Crop);
        assert!(drag(&mut doc, (10.0, 10.0), (40.0, 40.0)));
        let after_crop = doc.source_revision();
        assert_ne!(after_crop, after_blur);

        assert!(doc.undo());
        assert_ne!(doc.source_revision(), after_crop);
        assert!(doc.undo());
        assert_ne!(doc.source_revision(), after_blur);
    }

    #[test]
    fn mark_saved_clears_dirty_and_undo_restores_dirty() {
        let mut doc = document(30, 30);
        doc.set_tool(EditorTool::Rectangle);
        drag(&mut doc, (4.0, 4.0), (16.0, 16.0));
        doc.mark_saved();
        assert!(!doc.is_dirty());
        drag(&mut doc, (2.0, 2.0), (12.0, 12.0));
        assert!(doc.is_dirty());
        doc.undo();
        assert!(!doc.is_dirty());
    }

    #[test]
    fn rendered_image_can_be_encoded_as_png() {
        let mut doc = document(16, 16);
        doc.set_tool(EditorTool::Rectangle);
        drag(&mut doc, (2.0, 2.0), (12.0, 12.0));
        let rendered = doc.render().expect("render");
        let png = lugsnap_io::image::encode_png(&rendered).expect("encode");
        let decoded = lugsnap_io::image::decode(&png).expect("decode");
        assert_eq!(decoded.rgba(), rendered.rgba());
        assert!(matches!(
            lugsnap_io::image::detect_format(&png),
            Ok(ImageFormat::Png)
        ));
    }

    fn pixel(raster: &RasterImage, x: u32, y: u32) -> [u8; 4] {
        let index = ((y * raster.width() + x) * 4) as usize;
        let bytes = &raster.rgba()[index..index + 4];
        [bytes[0], bytes[1], bytes[2], bytes[3]]
    }

    #[test]
    fn filled_rectangles_and_ellipses_render_real_interiors() {
        let mut doc = document(80, 60);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([0, 200, 0, 255]);
        doc.set_color([255, 0, 0, 255]);
        drag(&mut doc, (10.0, 10.0), (35.0, 30.0));
        let rendered = doc.render().expect("render");
        assert_eq!(pixel(&rendered, 20, 20), [0, 200, 0, 255]);
        assert_eq!(pixel(&rendered, 10, 10), [255, 0, 0, 255]);

        doc.set_tool(EditorTool::Ellipse);
        doc.set_fill_enabled(true);
        doc.set_fill_color([0, 0, 220, 255]);
        drag(&mut doc, (45.0, 10.0), (75.0, 45.0));
        let rendered = doc.render().expect("render");
        assert_eq!(pixel(&rendered, 60, 27), [0, 0, 220, 255]);
        assert_eq!(pixel(&rendered, 46, 11), [20, 20, 20, 255]);

        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(false);
        drag(&mut doc, (10.0, 38.0), (35.0, 55.0));
        let outline = doc.render().expect("render");
        assert_eq!(pixel(&outline, 20, 46), [20, 20, 20, 255]);
        assert_ne!(pixel(&outline, 20, 38), [20, 20, 20, 255]);
    }

    #[test]
    fn opacity_style_and_direct_size_work_without_changing_active_tool() {
        let mut doc = document(100, 80);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_color([255, 255, 255, 255]);
        doc.set_fill_enabled(true);
        doc.set_fill_color([255, 255, 255, 255]);
        doc.set_opacity(0.5);
        drag(&mut doc, (10.0, 10.0), (40.0, 30.0));
        let rendered = doc.render().expect("render");
        let center = pixel(&rendered, 20, 20);
        assert!((i32::from(center[0]) - 138).abs() <= 2);
        assert_eq!(center[3], 255);

        assert_eq!(doc.tool(), EditorTool::Rectangle);
        assert_eq!(doc.selected_dimensions(), Some((30.0, 20.0)));
        doc.set_fill_enabled(false);
        assert_eq!(doc.tool(), EditorTool::Rectangle);
        assert!(!doc.selected_style().expect("selected").fill_enabled);
        assert_eq!(doc.selected_dimensions(), Some((30.0, 20.0)));
        assert!(doc.set_selected_size(45.0, 25.0));
        assert_eq!(doc.tool(), EditorTool::Rectangle);
        assert_eq!(doc.selected_dimensions(), Some((45.0, 25.0)));
        assert_eq!(
            doc.selection_bounds(),
            Some(Bounds {
                x: 10.0,
                y: 10.0,
                width: 45.0,
                height: 25.0
            })
        );
        assert!(doc.undo());
        assert_eq!(doc.selected_dimensions(), Some((30.0, 20.0)));
        assert!(doc.undo());
        assert!(doc.selected_style().expect("selected").fill_enabled);
        assert!(!doc.set_selected_size(-1.0, 10.0));
    }

    #[test]
    fn active_shape_tool_selects_existing_compatible_shape_for_editing() {
        let mut doc = document(80, 80);
        doc.set_tool(EditorTool::Rectangle);
        drag(&mut doc, (10.0, 10.0), (30.0, 30.0));
        assert_eq!(doc.annotation_count(), 1);

        doc.pointer_down(20.0, 20.0);
        doc.pointer_move(30.0, 25.0);
        assert!(doc.pointer_up(30.0, 25.0).expect("move"));
        assert_eq!(doc.annotation_count(), 1);
        assert_eq!(doc.tool(), EditorTool::Rectangle);
        assert_eq!(doc.selected_index(), Some(0));
        let bounds = doc.selection_bounds().expect("bounds");
        assert!((bounds.x - 20.0).abs() < 0.01);
        assert!((bounds.y - 15.0).abs() < 0.01);
        doc.set_stroke_width(9.0);
        assert_eq!(doc.tool(), EditorTool::Rectangle);
        assert_eq!(doc.selected_style().expect("style").stroke_width, 9.0);
    }

    #[test]
    fn crop_clips_render_and_keeps_annotations_in_source_coordinates() {
        let mut doc = document(80, 60);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([255, 255, 255, 255]);
        drag(&mut doc, (5.0, 5.0), (35.0, 35.0));
        doc.select_annotation(None);
        doc.set_tool(EditorTool::Ellipse);
        doc.set_fill_color([255, 0, 0, 255]);
        drag(&mut doc, (0.0, 0.0), (8.0, 8.0));
        doc.set_tool(EditorTool::Crop);
        drag(&mut doc, (15.0, 15.0), (45.0, 45.0));
        assert_eq!((doc.width(), doc.height()), (30, 30));
        let cropped = doc.render().expect("cropped render");
        assert_eq!((cropped.width(), cropped.height()), (30, 30));
        assert_eq!(pixel(&cropped, 5, 5), [255, 255, 255, 255]);
        // Annotations outside the crop are clipped away in export.
        assert_eq!(pixel(&cropped, 29, 29), [20, 20, 20, 255]);

        // Crop view renders the full source with annotations intact.
        let view = doc.render_view(None).expect("view render");
        assert_eq!((view.width(), view.height()), (80, 60));
        assert_eq!(pixel(&view, 10, 10), [255, 255, 255, 255]);
        assert_eq!(pixel(&view, 4, 4), [255, 0, 0, 255]);

        // Drawing in view coordinates after cropping maps back to source coords.
        doc.set_tool(EditorTool::Ellipse);
        drag(&mut doc, (18.0, 18.0), (28.0, 25.0));
        assert_eq!(
            doc.selection_bounds(),
            Some(Bounds {
                x: 18.0,
                y: 18.0,
                width: 10.0,
                height: 7.0
            })
        );

        assert!(doc.reset_crop());
        let full = doc.render().expect("full render");
        assert_eq!((full.width(), full.height()), (80, 60));
        assert_eq!(pixel(&full, 10, 10), [255, 255, 255, 255]);
    }

    #[test]
    fn render_for_ocr_uses_crop_and_privacy_without_ordinary_annotations() {
        let mut rgba = Vec::new();
        for y in 0..40u32 {
            for x in 0..60u32 {
                rgba.extend_from_slice(&[(x * 4) as u8, (y * 6) as u8, 80, 255]);
            }
        }
        let mut doc = EditorDocument::new(RasterImage::new(60, 40, rgba).expect("raster"));
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([255, 0, 0, 255]);
        assert!(drag(&mut doc, (5.0, 5.0), (25.0, 25.0)));
        doc.select_annotation(None);
        doc.set_tool(EditorTool::Pixelate);
        doc.set_effect_strength(8.0);
        assert!(drag(&mut doc, (30.0, 5.0), (50.0, 25.0)));
        doc.set_tool(EditorTool::Crop);
        assert!(drag(&mut doc, (10.0, 0.0), (50.0, 40.0)));

        let exported = doc.render().expect("export render");
        let ocr = doc.render_for_ocr().expect("ocr render");
        assert_eq!((exported.width(), exported.height()), (40, 40));
        assert_eq!((ocr.width(), ocr.height()), (40, 40));
        // The red annotated rectangle is in the export but absent from OCR input.
        assert_eq!(pixel(&exported, 10, 10), [255, 0, 0, 255]);
        assert_ne!(pixel(&ocr, 10, 10), [255, 0, 0, 255]);
        // Privacy redaction is present and pixelated inside the cropped OCR input.
        let a = pixel(&ocr, 22, 10);
        let b = pixel(&ocr, 24, 10);
        assert_eq!(a, b);
        assert_eq!(pixel(&exported, 22, 10), a);
    }

    #[test]
    fn render_view_can_hide_one_annotation_for_inline_editing() {
        let mut doc = document(64, 40);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([255, 0, 0, 255]);
        drag(&mut doc, (5.0, 5.0), (25.0, 25.0));
        doc.select_annotation(None);
        doc.set_fill_color([0, 255, 0, 255]);
        drag(&mut doc, (35.0, 5.0), (55.0, 25.0));
        let all = doc.render_view(None).expect("all");
        let skip_first = doc.render_view(Some(0)).expect("skip first");
        assert_eq!(pixel(&all, 10, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&skip_first, 10, 10), [20, 20, 20, 255]);
        assert_eq!(pixel(&skip_first, 40, 10), [0, 255, 0, 255]);
    }

    #[test]
    fn text_style_commit_is_atomic_and_supports_bold_italic() {
        let mut doc = document(160, 80);
        match doc.add_text(10.0, 10.0, "Hello") {
            Ok(true) => {
                let mut style = doc.selected_style().expect("style");
                style.color = [0, 128, 255, 255];
                style.font_size = 32.0;
                style.font_bold = true;
                style.font_italic = true;
                style.text_align = TextAlign::Center;
                doc.set_font_bold(true);
                assert!(doc.selected_style().expect("style").font_bold);
                assert!(!doc.selected_style().expect("style").font_italic);
                doc.set_font_italic(true);
                assert!(doc.selected_style().expect("style").font_italic);
                assert!(doc.undo());
                assert!(!doc.selected_style().expect("style").font_italic);
                assert!(doc.selected_style().expect("style").font_bold);
                assert!(
                    doc.update_selected_text_with_style("Changed\nLines", style)
                        .expect("update")
                );
                assert_eq!(doc.selected_text(), Some("Changed\nLines"));
                let updated = doc.selected_style().expect("style");
                assert_eq!(updated.color, style.color);
                assert!(updated.font_bold && updated.font_italic);
                assert_eq!(updated.text_align, TextAlign::Center);
                assert!(doc.undo());
                assert_eq!(doc.selected_text(), Some("Hello"));
                assert!(doc.selected_style().expect("style").font_bold);
                assert!(!doc.selected_style().expect("style").font_italic);
                assert_eq!(
                    doc.update_selected_text_with_style("   ", style),
                    Err(EditorError::EmptyText)
                );
            }
            Err(EditorError::FontUnavailable) => {}
            other => panic!("unexpected add_text result: {other:?}"),
        }
    }

    #[test]
    fn select_move_previews_pixels_live_and_commits_one_history_step() {
        let mut doc = document(120, 90);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([255, 0, 0, 255]);
        assert!(drag(&mut doc, (10.0, 10.0), (30.0, 30.0)));
        doc.set_tool(EditorTool::Select);
        doc.select_annotation(Some(0));
        doc.mark_saved();
        let baseline = doc.render_view(None).expect("baseline");

        doc.pointer_down(20.0, 20.0);
        doc.pointer_move(55.0, 45.0);
        assert_eq!(doc.interaction_kind(), InteractionKind::Moving);
        assert!(doc.drag_changes_rendering());
        assert!(doc.is_dragging());
        assert!(
            !doc.is_dirty(),
            "transient drag must not dirty the document"
        );
        let live_bounds = doc.selection_bounds().expect("live bounds");
        assert!((live_bounds.x - 45.0).abs() < 0.01);
        assert!((live_bounds.y - 35.0).abs() < 0.01);
        let preview = doc.render_view(None).expect("preview");
        assert_ne!(preview.rgba(), baseline.rgba());
        assert_eq!(pixel(&preview, 20, 20), [20, 20, 20, 255]);
        assert_eq!(pixel(&preview, 50, 40), [255, 0, 0, 255]);

        assert!(doc.pointer_up(55.0, 45.0).expect("commit"));
        assert_eq!(doc.interaction_kind(), InteractionKind::Idle);
        assert!(doc.is_dirty());
        let committed = doc.selection_bounds().expect("committed bounds");
        assert!((committed.x - live_bounds.x).abs() < 0.01);
        assert!((committed.y - live_bounds.y).abs() < 0.01);
        assert!(doc.undo());
        assert!(!doc.is_dirty(), "one undo must restore the pre-drag state");
        assert_eq!(doc.annotation_count(), 1);
        assert_eq!(
            pixel(&doc.render_view(None).expect("restored"), 20, 20),
            [255, 0, 0, 255]
        );
    }

    #[test]
    fn select_move_cancel_restores_pixels_without_history() {
        let mut doc = document(100, 80);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([0, 0, 255, 255]);
        assert!(drag(&mut doc, (10.0, 10.0), (30.0, 30.0)));
        doc.set_tool(EditorTool::Select);
        doc.select_annotation(Some(0));
        doc.mark_saved();
        let baseline = doc.render_view(None).expect("baseline");
        let original = doc.selection_bounds().expect("original");
        doc.pointer_down(20.0, 20.0);
        doc.pointer_move(60.0, 50.0);
        assert_ne!(
            doc.render_view(None).expect("preview").rgba(),
            baseline.rgba()
        );
        doc.cancel_drag();
        assert_eq!(doc.selection_bounds(), Some(original));
        assert_eq!(
            doc.render_view(None).expect("restored").rgba(),
            baseline.rgba()
        );
        assert!(!doc.is_dirty());
        assert!(!doc.pointer_up(60.0, 50.0).expect("release after cancel"));
        assert_eq!(doc.selection_bounds(), Some(original));
        assert!(!doc.is_dirty());
    }

    #[test]
    fn select_resize_previews_handles_and_pixels_live_and_cancels_cleanly() {
        let mut doc = document(120, 90);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([0, 200, 0, 255]);
        assert!(drag(&mut doc, (10.0, 10.0), (30.0, 30.0)));
        doc.set_tool(EditorTool::Select);
        doc.select_annotation(Some(0));
        doc.mark_saved();
        let baseline = doc.render_view(None).expect("baseline");
        let original = doc.selection_bounds().expect("original");
        let handle = ResizeHandle::BottomRight.position(original);

        doc.pointer_down(handle.x, handle.y);
        doc.pointer_move(handle.x + 40.0, handle.y + 30.0);
        assert_eq!(doc.interaction_kind(), InteractionKind::Resizing);
        assert!(doc.drag_changes_rendering());
        assert!(!doc.is_dirty());
        let live = doc.selection_bounds().expect("live");
        assert!((live.width - 60.0).abs() < 0.01);
        assert!((live.height - 50.0).abs() < 0.01);
        let resized_handles = doc.selection_handles().expect("handles");
        assert!((resized_handles[4].x - 70.0).abs() < 0.01);
        let preview = doc.render_view(None).expect("preview");
        assert_eq!(pixel(&preview, 60, 50), [0, 200, 0, 255]);
        assert_eq!(pixel(&preview, 45, 40), [0, 200, 0, 255]);
        assert_ne!(preview.rgba(), baseline.rgba());

        // Escape/cancel clears transient preview and later release cannot commit.
        doc.cancel_drag();
        assert_eq!(doc.interaction_kind(), InteractionKind::Idle);
        assert_eq!(doc.selection_bounds(), Some(original));
        assert_eq!(
            doc.render_view(None).expect("restored").rgba(),
            baseline.rgba()
        );
        assert!(!doc.is_dirty());
        assert!(
            !doc.pointer_up(handle.x + 40.0, handle.y + 30.0)
                .expect("no-op")
        );
        assert_eq!(doc.selection_bounds(), Some(original));
        assert!(!doc.is_dirty());

        // A fresh resize commits one matching step.
        doc.pointer_down(handle.x, handle.y);
        doc.pointer_move(handle.x + 40.0, handle.y + 30.0);
        assert!(
            doc.pointer_up(handle.x + 40.0, handle.y + 30.0)
                .expect("resize")
        );
        let committed = doc.selection_bounds().expect("committed");
        assert!((committed.width - 60.0).abs() < 0.01);
        assert!((committed.height - 50.0).abs() < 0.01);
        assert!(doc.undo());
        assert!(!doc.is_dirty());
        assert_eq!(doc.selection_bounds(), Some(original));
    }

    #[test]
    fn shape_preview_tracks_each_move_and_commit_matches_release_preview() {
        let mut doc = document(100, 80);
        doc.set_tool(EditorTool::Rectangle);
        doc.pointer_down(5.0, 5.0);
        doc.pointer_move(30.0, 25.0);
        assert_eq!(
            doc.preview_shape(),
            Some(PreviewShape::Rectangle {
                bounds: Bounds {
                    x: 5.0,
                    y: 5.0,
                    width: 25.0,
                    height: 20.0
                }
            })
        );
        doc.pointer_move(50.0, 45.0);
        assert_eq!(
            doc.preview_shape(),
            Some(PreviewShape::Rectangle {
                bounds: Bounds {
                    x: 5.0,
                    y: 5.0,
                    width: 45.0,
                    height: 40.0
                }
            })
        );
        assert!(!doc.is_dirty());
        assert_eq!(doc.annotation_count(), 0);
        assert!(doc.pointer_up(55.0, 50.0).expect("commit"));
        let bounds = doc.selection_bounds().expect("committed bounds");
        assert_eq!(
            bounds,
            Bounds {
                x: 5.0,
                y: 5.0,
                width: 50.0,
                height: 45.0
            }
        );
        assert!(doc.undo());
        assert_eq!(doc.annotation_count(), 0);
        assert!(!doc.is_dirty());
    }

    #[test]
    fn escape_style_cancel_discards_shape_crop_and_release_does_not_apply() {
        let mut doc = document(80, 60);
        doc.set_tool(EditorTool::Rectangle);
        doc.pointer_down(5.0, 5.0);
        doc.pointer_move(30.0, 25.0);
        doc.cancel_drag();
        assert!(!doc.pointer_up(40.0, 35.0).expect("release after cancel"));
        assert_eq!(doc.annotation_count(), 0);
        assert!(!doc.is_dirty());

        doc.set_tool(EditorTool::Crop);
        doc.pointer_down(5.0, 5.0);
        doc.pointer_move(30.0, 25.0);
        doc.cancel_drag();
        assert!(!doc.pointer_up(40.0, 35.0).expect("release after cancel"));
        assert!(doc.crop_is_full());
        assert!(!doc.is_dirty());
        assert!(!doc.can_undo());
    }

    #[test]
    fn full_crop_edge_handle_resizes_existing_crop() {
        let mut doc = document(100, 80);
        doc.set_tool(EditorTool::Crop);
        assert!(doc.crop_is_full());
        // Drag the top-right handle inward; this resizes the full crop rather than
        // starting an unrelated new crop from that corner.
        doc.pointer_down(100.0, 0.0);
        doc.pointer_move(80.0, 20.0);
        assert!(doc.pointer_up(80.0, 20.0).expect("crop resize"));
        let bounds = doc.crop_bounds();
        assert!((bounds.x - 0.0).abs() < 0.01);
        assert!((bounds.y - 20.0).abs() < 0.01);
        assert!((bounds.width - 80.0).abs() < 0.01);
        assert!((bounds.height - 60.0).abs() < 0.01);
    }

    #[test]
    fn crop_aspect_preview_and_commit_are_one_undo_step() {
        let mut doc = document(100, 80);
        doc.set_tool(EditorTool::Crop);
        assert!(doc.set_crop_aspect(Some(1.0)).expect("aspect"));
        assert_eq!(doc.crop_bounds().width, 80.0);
        assert_eq!(doc.crop_bounds().height, 80.0);
        assert!(doc.undo());
        assert!(doc.crop_is_full());

        assert!(doc.set_crop_aspect(Some(1.0)).expect("aspect"));
        doc.pointer_down(5.0, 5.0);
        doc.pointer_move(60.0, 35.0);
        match doc.preview_shape() {
            Some(PreviewShape::Crop { bounds }) => {
                assert!((bounds.width - bounds.height).abs() < 1.0);
            }
            other => panic!("expected crop preview, got {other:?}"),
        }
        assert!(doc.pointer_up(60.0, 35.0).expect("crop commit"));
        let bounds = doc.crop_bounds();
        assert!((bounds.width - bounds.height).abs() < 1.0);
        assert_eq!(doc.crop_aspect(), Some(1.0));
        assert!(doc.undo());
        assert_eq!(doc.crop_bounds().width, 80.0);
    }

    #[test]
    fn rotation_handle_rotates_live_and_commits_one_undo() {
        let mut doc = document(140, 120);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([255, 0, 0, 255]);
        assert!(drag(&mut doc, (40.0, 40.0), (100.0, 60.0)));
        doc.set_tool(EditorTool::Select);
        doc.select_annotation(Some(0));
        doc.mark_saved();
        let baseline = doc.render_view(None).expect("baseline");
        let bounds = doc.selection_bounds().expect("bounds");
        let handle = doc.selection_rotation_handle().expect("rotation handle");
        assert!((handle.x - 70.0).abs() < 0.01);
        assert!((handle.y - 16.0).abs() < 0.01);

        doc.pointer_down(handle.x, handle.y);
        assert_eq!(doc.interaction_kind(), InteractionKind::Rotating);
        assert!(doc.drag_changes_rendering());
        let center = bounds.center();
        doc.pointer_move(center.x + 40.0, center.y);
        assert!(!doc.is_dirty(), "rotation preview must be transient");
        assert!((doc.selected_rotation() - std::f32::consts::FRAC_PI_2).abs() < 0.01);
        let rotated_handle = doc.selection_rotation_handle().expect("rotated handle");
        assert!((rotated_handle.x - 104.0).abs() < 0.5);
        assert!((rotated_handle.y - 50.0).abs() < 0.5);
        let preview = doc.render_view(None).expect("preview");
        assert_ne!(preview.rgba(), baseline.rgba());
        assert_eq!(pixel(&preview, 45, 50), [20, 20, 20, 255]);
        assert_eq!(pixel(&preview, 70, 25), [255, 0, 0, 255]);

        assert!(doc.pointer_up(center.x + 40.0, center.y).expect("commit"));
        assert!(doc.is_dirty());
        assert!((doc.selected_rotation() - std::f32::consts::FRAC_PI_2).abs() < 0.01);
        assert_eq!(doc.annotation_at(70.0, 25.0), Some(0));
        assert_eq!(doc.annotation_at(45.0, 50.0), None);
        assert!(doc.undo());
        assert!(!doc.is_dirty());
        assert_eq!(doc.selected_rotation(), 0.0);
        assert_eq!(
            doc.render_view(None).expect("restored").rgba(),
            baseline.rgba()
        );
    }

    #[test]
    fn rotation_cancel_restores_state_and_later_release_does_not_commit() {
        let mut doc = document(140, 120);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        assert!(drag(&mut doc, (40.0, 40.0), (100.0, 60.0)));
        doc.set_tool(EditorTool::Select);
        doc.select_annotation(Some(0));
        doc.mark_saved();
        let baseline = doc.render_view(None).expect("baseline");
        let bounds = doc.selection_bounds().expect("bounds");
        let handle = doc.selection_rotation_handle().expect("handle");
        let center = bounds.center();
        doc.pointer_down(handle.x, handle.y);
        doc.pointer_move(center.x + 30.0, center.y - 30.0);
        assert_ne!(doc.selected_rotation(), 0.0);
        doc.cancel_drag();
        assert_eq!(doc.selected_rotation(), 0.0);
        assert_eq!(
            doc.render_view(None).expect("restored").rgba(),
            baseline.rgba()
        );
        assert!(
            !doc.pointer_up(center.x + 30.0, center.y - 30.0)
                .expect("no-op")
        );
        assert!(!doc.is_dirty());
        assert_eq!(doc.selected_rotation(), 0.0);
    }

    #[test]
    fn rotated_shape_resize_preserves_rotation() {
        let mut doc = document(160, 140);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([0, 0, 255, 255]);
        assert!(drag(&mut doc, (40.0, 50.0), (100.0, 70.0)));
        doc.set_tool(EditorTool::Select);
        doc.select_annotation(Some(0));
        let bounds = doc.selection_bounds().expect("bounds");
        let center = bounds.center();
        let handle = doc.selection_rotation_handle().expect("rotate handle");
        doc.pointer_down(handle.x, handle.y);
        doc.pointer_move(center.x + 40.0, center.y);
        assert!(doc.pointer_up(center.x + 40.0, center.y).expect("rotate"));
        assert!((doc.selected_rotation() - std::f32::consts::FRAC_PI_2).abs() < 0.01);
        let before = doc.selected_dimensions().expect("dimensions");
        let rotated_handles = doc.selection_handles().expect("handles");
        let bottom_right = rotated_handles[4];
        doc.pointer_down(bottom_right.x, bottom_right.y);
        assert_eq!(doc.interaction_kind(), InteractionKind::Resizing);
        doc.pointer_move(bottom_right.x - 20.0, bottom_right.y + 20.0);
        assert!(
            doc.pointer_up(bottom_right.x - 20.0, bottom_right.y + 20.0)
                .expect("resize")
        );
        assert!((doc.selected_rotation() - std::f32::consts::FRAC_PI_2).abs() < 0.01);
        let after = doc.selected_dimensions().expect("dimensions");
        assert!(after != before);
        assert!(
            doc.annotation_at(center.x, center.y - 10.0).is_some() || doc.annotation_count() == 1
        );
    }

    #[test]
    fn rotated_privacy_effect_updates_pixels_and_source_revision() {
        let mut rgba = Vec::new();
        for y in 0..90u32 {
            for x in 0..120u32 {
                rgba.extend_from_slice(&[(x * 2) as u8, (y * 2) as u8, 80, 255]);
            }
        }
        let mut doc = EditorDocument::new(RasterImage::new(120, 90, rgba).expect("raster"));
        doc.set_tool(EditorTool::Pixelate);
        doc.set_effect_strength(8.0);
        assert!(drag(&mut doc, (30.0, 35.0), (90.0, 55.0)));
        doc.set_tool(EditorTool::Select);
        doc.select_annotation(Some(0));
        let baseline = doc.render_for_ocr().expect("baseline ocr");
        let revision = doc.source_revision();
        let bounds = doc.selection_bounds().expect("bounds");
        let center = bounds.center();
        let handle = doc.selection_rotation_handle().expect("handle");
        doc.pointer_down(handle.x, handle.y);
        doc.pointer_move(center.x + 40.0, center.y);
        assert!(doc.pointer_up(center.x + 40.0, center.y).expect("rotate"));
        assert!(doc.source_revision() > revision);
        let rotated = doc.render_for_ocr().expect("rotated ocr");
        assert_ne!(rotated.rgba(), baseline.rgba());
    }

    #[test]
    fn angle_helpers_normalize_and_flip_handle_near_top_edge() {
        assert!((normalize_angle(std::f32::consts::PI * 3.0) - std::f32::consts::PI).abs() < 0.001);
        assert!((normalize_angle(-std::f32::consts::PI) - std::f32::consts::PI).abs() < 0.001);
        let near_top = Bounds {
            x: 10.0,
            y: 5.0,
            width: 40.0,
            height: 20.0,
        };
        let handle = rotation_handle_position(near_top, 0.0);
        assert!(
            handle.y > near_top.bottom(),
            "handle should flip below near top edge"
        );
        let normal = Bounds {
            x: 10.0,
            y: 80.0,
            width: 40.0,
            height: 20.0,
        };
        let handle = rotation_handle_position(normal, 0.0);
        assert!(handle.y < normal.y);
    }

    #[test]
    fn view_mapping_and_handles_use_view_coordinates() {
        let mut doc = document(80, 60);
        doc.set_tool(EditorTool::Crop);
        drag(&mut doc, (10.0, 10.0), (50.0, 40.0));
        doc.set_tool(EditorTool::Select);
        assert_eq!((doc.view_width(), doc.view_height()), (40, 30));
        let source = doc.view_to_source(Point { x: 5.0, y: 4.0 });
        assert_eq!(source, Point { x: 15.0, y: 14.0 });
        let back = doc.source_to_view(source);
        assert_eq!(back, Point { x: 5.0, y: 4.0 });
        assert!(doc.annotation_at(20.0, 20.0).is_none());
    }

    fn render_uncached(doc: &EditorDocument, skip: Option<usize>) -> RasterImage {
        let full = doc.tool() == EditorTool::Crop;
        let mut canvas = if full {
            doc.source_canvas().expect("source canvas")
        } else {
            doc.crop_source_to_rgba().expect("cropped canvas")
        };
        let crop = doc.state.source_crop;
        let (dx, dy) = if full {
            (0.0, 0.0)
        } else {
            (-(crop.x as f32), -(crop.y as f32))
        };
        doc.draw_annotations_onto(&mut canvas, skip, dx, dy)
            .expect("draw annotations");
        RasterImage::new(canvas.width(), canvas.height(), canvas.into_raw()).expect("raster")
    }

    #[test]
    fn cached_live_drag_matches_uncached_render_with_multiple_annotations() {
        let mut doc = document(120, 90);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([255, 0, 0, 255]);
        assert!(drag(&mut doc, (10.0, 10.0), (40.0, 40.0)));
        doc.select_annotation(None);
        doc.set_tool(EditorTool::Ellipse);
        doc.set_fill_enabled(true);
        doc.set_fill_color([0, 255, 0, 255]);
        assert!(drag(&mut doc, (25.0, 25.0), (55.0, 55.0)));
        doc.select_annotation(None);
        doc.set_tool(EditorTool::Pixelate);
        doc.set_effect_strength(4.0);
        assert!(drag(&mut doc, (5.0, 50.0), (25.0, 80.0)));
        doc.set_tool(EditorTool::Select);
        doc.select_annotation(Some(0));

        doc.pointer_down(20.0, 20.0);
        doc.pointer_move(50.0, 35.0);
        let cached = doc.render_view(None).expect("cached");
        assert!(doc.render_cache.borrow().is_some());
        let uncached = render_uncached(&doc, None);
        assert_eq!(cached.rgba(), uncached.rgba());

        doc.pointer_move(60.0, 45.0);
        let cached_again = doc.render_view(None).expect("cached again");
        let uncached_again = render_uncached(&doc, None);
        assert_eq!(cached_again.rgba(), uncached_again.rgba());
    }

    #[test]
    fn cached_live_privacy_drag_matches_uncached_render_in_order() {
        let mut rgba = Vec::new();
        for y in 0..60u32 {
            for x in 0..80u32 {
                rgba.extend_from_slice(&[(x * 3) as u8, (y * 4) as u8, 90, 255]);
            }
        }
        let mut doc = EditorDocument::new(RasterImage::new(80, 60, rgba).expect("raster"));
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([255, 255, 255, 255]);
        assert!(drag(&mut doc, (10.0, 10.0), (35.0, 35.0)));
        doc.select_annotation(None);
        doc.set_tool(EditorTool::Blur);
        doc.set_effect_strength(5.0);
        assert!(drag(&mut doc, (20.0, 15.0), (55.0, 45.0)));
        doc.set_tool(EditorTool::Select);
        doc.select_annotation(Some(1));

        doc.pointer_down(35.0, 30.0);
        doc.pointer_move(45.0, 35.0);
        let cached = doc.render_view(None).expect("cached privacy");
        assert_eq!(cached.rgba(), render_uncached(&doc, None).rgba());
        doc.pointer_move(50.0, 40.0);
        let cached_again = doc.render_view(None).expect("cached privacy again");
        assert_eq!(cached_again.rgba(), render_uncached(&doc, None).rgba());
    }

    #[test]
    fn render_cache_invalidates_on_cancel_commit_undo_and_crop() {
        let mut doc = document(120, 90);
        doc.set_tool(EditorTool::Rectangle);
        doc.set_fill_enabled(true);
        doc.set_fill_color([255, 0, 0, 255]);
        assert!(drag(&mut doc, (10.0, 10.0), (30.0, 30.0)));
        doc.set_tool(EditorTool::Select);
        doc.select_annotation(Some(0));
        let baseline = doc.render_view(None).expect("baseline");

        doc.pointer_down(20.0, 20.0);
        doc.pointer_move(45.0, 35.0);
        let preview = doc.render_view(None).expect("preview");
        assert!(doc.render_cache.borrow().is_some());
        assert_eq!(preview.rgba(), render_uncached(&doc, None).rgba());

        doc.cancel_drag();
        assert!(doc.render_cache.borrow().is_none());
        assert_eq!(
            doc.render_view(None).expect("after cancel").rgba(),
            baseline.rgba()
        );

        doc.pointer_down(20.0, 20.0);
        doc.pointer_move(40.0, 30.0);
        let moved_preview = doc.render_view(None).expect("moved preview");
        assert_eq!(moved_preview.rgba(), render_uncached(&doc, None).rgba());
        assert!(doc.render_cache.borrow().is_some());
        assert!(doc.pointer_up(40.0, 30.0).expect("commit"));
        assert!(doc.render_cache.borrow().is_none());
        let committed = doc.render_view(None).expect("committed");
        assert_eq!(committed.rgba(), render_uncached(&doc, None).rgba());
        assert_ne!(committed.rgba(), baseline.rgba());

        assert!(doc.undo());
        assert!(doc.render_cache.borrow().is_none());
        assert_eq!(doc.render_view(None).expect("undo").rgba(), baseline.rgba());

        doc.set_tool(EditorTool::Crop);
        assert!(drag(&mut doc, (5.0, 5.0), (60.0, 50.0)));
        assert!(doc.render_cache.borrow().is_none());
        let crop_view = doc.render_view(None).expect("crop view");
        assert_eq!((crop_view.width(), crop_view.height()), (120, 90));
        assert_eq!(crop_view.rgba(), render_uncached(&doc, None).rgba());
        doc.set_tool(EditorTool::Select);
        let composed = doc.render_view(None).expect("cropped composition");
        assert_eq!((composed.width(), composed.height()), (60, 40));
        assert_eq!(composed.rgba(), render_uncached(&doc, None).rgba());
    }
}
