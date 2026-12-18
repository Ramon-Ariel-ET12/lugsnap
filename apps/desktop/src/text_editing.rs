//! Pure inline text-editing state and canvas overlay helpers.
//!
//! The controller keeps at most one [`TextEditingState`] while the inline text
//! editor is open. The document is not modified until the draft is committed.

use lugsnap_core::domain::TextAlign;
use lugsnap_editor::{AnnotationStyle, Point};

const MIN_FONT_SIZE: f32 = 8.0;
const MAX_FONT_SIZE: f32 = 200.0;
const MIN_STROKE_WIDTH: f32 = 1.0;
const MAX_STROKE_WIDTH: f32 = 32.0;
const MIN_EFFECT_STRENGTH: f32 = 1.0;
const MAX_EFFECT_STRENGTH: f32 = 64.0;
const OVERLAY_WIDTH_SLACK: f32 = 12.0;
const OVERLAY_HEIGHT_SLACK: f32 = 4.0;

/// Image-to-canvas projection used to place inline text and previews.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasProjection {
    /// Canvas pixels per image pixel.
    pub scale: f32,
    /// Horizontal offset of the displayed image in the canvas.
    pub offset_x: f32,
    /// Vertical offset of the displayed image in the canvas.
    pub offset_y: f32,
}

impl CanvasProjection {
    /// Creates a projection from scale and offset values.
    pub const fn new(scale: f32, offset_x: f32, offset_y: f32) -> Self {
        Self {
            scale,
            offset_x,
            offset_y,
        }
    }

    /// Converts an image/view-space point to canvas coordinates.
    pub fn image_to_canvas(self, point: Point) -> (f32, f32) {
        (
            self.offset_x + point.x * self.scale,
            self.offset_y + point.y * self.scale,
        )
    }
}

/// Where a finished inline text session applies its content.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextEditTarget {
    /// Create a new text annotation at the view-space position.
    New {
        /// View-space anchor of the new annotation.
        position: Point,
    },
    /// Replace the text and style of an existing text annotation.
    Existing {
        /// Index of the text annotation in the editor document.
        index: usize,
    },
}

/// Committed text and style produced by [`TextEditingState::take_commit`].
#[derive(Debug, Clone, PartialEq)]
pub struct TextCommit {
    /// Document operation to perform.
    pub target: TextEditTarget,
    /// Trimmed, non-empty draft text with internal newlines preserved.
    pub text: String,
    /// Final draft style chosen while the inline editor was open.
    pub style: AnnotationStyle,
}

/// Result of ending an inline text session through a UI gesture.
#[derive(Debug, Clone, PartialEq)]
pub enum TextEditOutcome {
    /// Apply this commit to the document and close the inline editor.
    Commit(TextCommit),
    /// Apply nothing. `existing_unchanged` is true when an existing annotation
    /// was being edited and must remain unchanged.
    Cancelled {
        /// Whether an existing annotation remains unchanged in the document.
        existing_unchanged: bool,
    },
}

/// Transient draft for the inline text editor.
#[derive(Debug, Clone, PartialEq)]
pub struct TextEditingState {
    annotation_index: Option<usize>,
    position: Point,
    draft_text: String,
    draft_style: AnnotationStyle,
}

impl TextEditingState {
    /// Starts creating a new text annotation at view-space `(x, y)`.
    pub fn begin_new(x: f32, y: f32, style: AnnotationStyle) -> Self {
        Self {
            annotation_index: None,
            position: Point { x, y },
            draft_text: String::new(),
            draft_style: Self::sanitize_style(style),
        }
    }

    /// Starts editing the existing text annotation `index`.
    pub fn begin_existing(
        index: usize,
        x: f32,
        y: f32,
        text: impl Into<String>,
        style: AnnotationStyle,
    ) -> Self {
        Self {
            annotation_index: Some(index),
            position: Point { x, y },
            draft_text: text.into(),
            draft_style: Self::sanitize_style(style),
        }
    }

    /// Index of the existing annotation being edited, if any.
    pub fn annotation_index(&self) -> Option<usize> {
        self.annotation_index
    }

    /// View-space anchor of the annotation.
    pub fn position(&self) -> Point {
        self.position
    }

    /// Current draft text.
    pub fn text(&self) -> &str {
        &self.draft_text
    }

    /// Current draft style.
    pub fn style(&self) -> AnnotationStyle {
        self.draft_style
    }

    /// Replaces draft text, preserving internal newlines.
    pub fn update_text(&mut self, text: impl Into<String>) {
        self.draft_text = text.into();
    }

    /// Sets draft text/outline color.
    pub fn set_color(&mut self, color: [u8; 4]) {
        self.draft_style.color = color;
    }

    /// Sets draft font size.
    pub fn set_font_size(&mut self, size: f32) {
        self.draft_style.font_size = size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
    }

    /// Steps draft font size by `delta`.
    pub fn step_font_size(&mut self, delta: f32) {
        self.set_font_size(self.draft_style.font_size + delta);
    }

    /// Sets draft bold flag.
    pub fn set_font_bold(&mut self, bold: bool) {
        self.draft_style.font_bold = bold;
    }

    /// Sets draft italic flag.
    pub fn set_font_italic(&mut self, italic: bool) {
        self.draft_style.font_italic = italic;
    }

    /// Sets draft alignment.
    pub fn set_text_align(&mut self, align: TextAlign) {
        self.draft_style.text_align = align;
    }

    /// Whether the draft has non-whitespace text and may be committed.
    pub fn can_commit(&self) -> bool {
        !self.draft_text.trim().is_empty()
    }

    /// Escape policy: always cancel; never commit.
    pub fn on_escape(self) -> TextEditOutcome {
        TextEditOutcome::Cancelled {
            existing_unchanged: self.annotation_index.is_some(),
        }
    }

    /// Click-outside policy: commit a non-empty draft; otherwise discard.
    pub fn on_outside_click(self) -> TextEditOutcome {
        match self.make_commit() {
            Some(commit) => TextEditOutcome::Commit(commit),
            None => TextEditOutcome::Cancelled {
                existing_unchanged: self.annotation_index.is_some(),
            },
        }
    }

    fn make_commit(&self) -> Option<TextCommit> {
        if !self.can_commit() {
            return None;
        }
        let target = match self.annotation_index {
            Some(index) => TextEditTarget::Existing { index },
            None => TextEditTarget::New {
                position: self.position,
            },
        };
        Some(TextCommit {
            target,
            text: self.draft_text.trim().to_owned(),
            style: self.draft_style,
        })
    }

    fn sanitize_style(mut style: AnnotationStyle) -> AnnotationStyle {
        style.stroke_width = style.stroke_width.clamp(MIN_STROKE_WIDTH, MAX_STROKE_WIDTH);
        style.font_size = style.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        style.effect_strength = style
            .effect_strength
            .clamp(MIN_EFFECT_STRENGTH, MAX_EFFECT_STRENGTH);
        style.opacity = if style.opacity.is_finite() {
            style.opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        style
    }
}

/// Canvas-space placement and styling for the Slint inline text editor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InlineTextOverlay {
    /// Left edge in canvas pixels.
    pub x: f32,
    /// Top edge in canvas pixels.
    pub y: f32,
    /// Overlay width in canvas pixels.
    pub width: f32,
    /// Overlay height in canvas pixels.
    pub height: f32,
    /// Font size in canvas pixels.
    pub font_size: f32,
    /// Line height in canvas pixels.
    pub line_height: f32,
    /// Text color as RGBA.
    pub color: [u8; 4],
    /// Horizontal alignment.
    pub align: TextAlign,
}

/// Estimates view-space text extent for overlay sizing before rasterization.
pub fn estimate_text_extent(text: &str, font_size: f32) -> (f32, f32) {
    let line_height = (font_size * 1.25).ceil().max(1.0);
    let mut line_count = 0usize;
    let mut longest_chars = 0usize;
    for line in text.split('\n') {
        line_count += 1;
        longest_chars = longest_chars.max(line.chars().count());
    }
    let width = (longest_chars as f32 * font_size * 0.6)
        .max(font_size)
        .max(1.0);
    let height = line_height * line_count.max(1) as f32;
    (width, height)
}

/// Computes inline editor bounds, color, scaled font size, and alignment.
///
/// `known_extent` is an existing annotation's view-space `(width, height)`.
pub fn inline_text_overlay(
    position: Point,
    style: AnnotationStyle,
    draft_text: &str,
    projection: CanvasProjection,
    known_extent: Option<(f32, f32)>,
) -> InlineTextOverlay {
    let scale = projection.scale.max(0.0);
    let (x, y) = projection.image_to_canvas(position);
    let (image_width, image_height) =
        known_extent.unwrap_or_else(|| estimate_text_extent(draft_text, style.font_size));
    InlineTextOverlay {
        x,
        y,
        width: (image_width * scale + OVERLAY_WIDTH_SLACK).max(1.0),
        height: (image_height * scale + OVERLAY_HEIGHT_SLACK).max(1.0),
        font_size: (style.font_size * scale).max(1.0),
        line_height: ((style.font_size * 1.25).ceil().max(1.0) * scale).max(0.0),
        color: style.color,
        align: style.text_align,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_style() -> AnnotationStyle {
        AnnotationStyle {
            color: [255, 0, 0, 255],
            fill_enabled: false,
            fill_color: [255, 59, 48, 255],
            opacity: 1.0,
            stroke_width: 4.0,
            font_size: 24.0,
            font_bold: false,
            font_italic: false,
            text_align: TextAlign::Left,
            effect_strength: 8.0,
        }
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.001,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn new_text_lifecycle_commits_position_text_and_style() {
        let base = base_style();
        let mut state = TextEditingState::begin_new(12.5, 30.0, base);
        assert_eq!(state.annotation_index(), None);
        assert_eq!(state.position(), Point { x: 12.5, y: 30.0 });
        assert!(!state.can_commit());
        state.update_text("  Hello\nWorld  ");
        let TextEditOutcome::Commit(commit) = state.on_outside_click() else {
            panic!("expected commit");
        };
        assert_eq!(
            commit.target,
            TextEditTarget::New {
                position: Point { x: 12.5, y: 30.0 }
            }
        );
        assert_eq!(commit.text, "Hello\nWorld");
        assert_eq!(commit.style, base);
    }

    #[test]
    fn existing_text_lifecycle_commits_with_original_index() {
        let base = base_style();
        let mut state = TextEditingState::begin_existing(3, 40.0, 50.0, "Old", base);
        assert_eq!(state.annotation_index(), Some(3));
        state.update_text("New\nLines");
        let TextEditOutcome::Commit(commit) = state.on_outside_click() else {
            panic!("expected commit");
        };
        assert_eq!(commit.target, TextEditTarget::Existing { index: 3 });
        assert_eq!(commit.text, "New\nLines");
    }

    #[test]
    fn empty_and_whitespace_drafts_do_not_commit() {
        let mut state = TextEditingState::begin_new(0.0, 0.0, base_style());
        state.update_text(" \n\t ");
        assert!(!state.can_commit());
        assert!(matches!(
            state.on_outside_click(),
            TextEditOutcome::Cancelled {
                existing_unchanged: false
            }
        ));
    }

    #[test]
    fn escape_always_cancels_without_commit() {
        let mut new_state = TextEditingState::begin_new(5.0, 6.0, base_style());
        new_state.update_text("Keep me");
        assert_eq!(
            new_state.on_escape(),
            TextEditOutcome::Cancelled {
                existing_unchanged: false
            }
        );
        let mut existing = TextEditingState::begin_existing(4, 5.0, 6.0, "Original", base_style());
        existing.update_text("Changed");
        assert_eq!(
            existing.on_escape(),
            TextEditOutcome::Cancelled {
                existing_unchanged: true
            }
        );
    }

    #[test]
    fn outside_click_commits_valid_drafts_and_discards_empty_ones() {
        let base = base_style();
        let mut state = TextEditingState::begin_new(7.0, 8.0, base);
        state.update_text("Commit me");
        assert!(matches!(
            state.on_outside_click(),
            TextEditOutcome::Commit(TextCommit {
                target: TextEditTarget::New { .. },
                ..
            })
        ));
        let empty = TextEditingState::begin_new(7.0, 8.0, base);
        assert!(matches!(
            empty.on_outside_click(),
            TextEditOutcome::Cancelled {
                existing_unchanged: false
            }
        ));
        let mut blank = TextEditingState::begin_existing(9, 7.0, 8.0, "Original", base);
        blank.update_text("  \n ");
        assert!(matches!(
            blank.on_outside_click(),
            TextEditOutcome::Cancelled {
                existing_unchanged: true
            }
        ));
    }

    #[test]
    fn multiline_draft_round_trips_and_trims_only_edges() {
        let mut state = TextEditingState::begin_new(1.0, 2.0, base_style());
        state.update_text("\n  line one\nline two  \n\n");
        let TextEditOutcome::Commit(commit) = state.on_outside_click() else {
            panic!("expected commit");
        };
        assert_eq!(commit.text, "line one\nline two");
    }

    #[test]
    fn style_updates_clamp_without_changing_identity() {
        let base = base_style();
        let mut state = TextEditingState::begin_existing(1, 2.0, 3.0, "Text", base);
        state.set_color([10, 20, 30, 255]);
        state.set_font_size(36.0);
        state.set_font_bold(true);
        state.set_font_italic(true);
        state.set_text_align(TextAlign::Center);
        let updated = state.style();
        assert_eq!(updated.color, [10, 20, 30, 255]);
        assert_close(updated.font_size, 36.0);
        assert!(updated.font_bold && updated.font_italic);
        assert_eq!(updated.text_align, TextAlign::Center);
        assert_eq!(state.annotation_index(), Some(1));
        state.set_font_size(1_000.0);
        assert_close(state.style().font_size, MAX_FONT_SIZE);
        state.step_font_size(-2.0);
        assert_close(state.style().font_size, MAX_FONT_SIZE - 2.0);
    }

    #[test]
    fn overlay_maps_position_scales_font_and_estimates_extent() {
        let projection = CanvasProjection::new(2.0, 10.0, 20.0);
        let mut base = base_style();
        base.font_size = 20.0;
        base.color = [1, 2, 3, 128];
        base.text_align = TextAlign::Right;
        let overlay = inline_text_overlay(
            Point { x: 5.0, y: 7.0 },
            base,
            "Existing",
            projection,
            Some((100.0, 50.0)),
        );
        assert_close(overlay.x, 20.0);
        assert_close(overlay.y, 34.0);
        assert_close(overlay.width, 100.0 * 2.0 + OVERLAY_WIDTH_SLACK);
        assert_close(overlay.height, 50.0 * 2.0 + OVERLAY_HEIGHT_SLACK);
        assert_close(overlay.font_size, 40.0);
        assert_eq!(overlay.color, [1, 2, 3, 128]);
        assert_eq!(overlay.align, TextAlign::Right);
        assert!(overlay.x < 25.0 && overlay.x + overlay.width > 25.0);
        let (width, height) = estimate_text_extent("Hi\nWorld", 10.0);
        assert_close(width, 30.0);
        assert_close(height, 26.0);
    }
}
