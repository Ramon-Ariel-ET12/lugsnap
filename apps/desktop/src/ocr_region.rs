//! OCR region selection geometry, target state, and in-memory extraction.
//!
//! OCR region coordinates are image/composition pixels, independent from the
//! document's Crop tool state.

use lugsnap_core::domain::{RasterImage, Rect};
use lugsnap_editor::{Bounds, Point, ViewportState};

use crate::preview::CanvasMapping;

/// Minimum OCR region side length in image pixels.
pub const MIN_OCR_REGION_SIZE: f32 = 8.0;

/// Lifecycle phase of the OCR interaction, independent from editor tools and
/// the document's crop state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OcrPhase {
    /// OCR interaction is not active.
    #[default]
    Idle,
    /// Waiting for or dragging a new OCR region rectangle.
    SelectingRegion,
    /// Background recognition for the active region/full image is running.
    Processing,
    /// Recognized text is available for character/word/line/block selection.
    Ready,
    /// Pointer drag is selecting recognized text.
    SelectingText,
    /// Last recognition failed; Retry/Dismiss are available.
    Error,
}

impl OcrPhase {
    /// Stable string used by Slint properties.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::SelectingRegion => "selecting-region",
            Self::Processing => "processing",
            Self::Ready => "ready",
            Self::SelectingText => "selecting-text",
            Self::Error => "error",
        }
    }

    /// Whether OCR owns canvas interactions in this phase.
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Idle)
    }
}

/// One OCR recognition target: a selected region or the full image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrTarget {
    /// Region rectangle in image/composition coordinates.
    Region(Rect),
    /// Full current image (cropped composition and privacy effects).
    FullImage,
}

impl OcrTarget {
    /// Cache key: `None` for full-image OCR, `Some(rect)` for a region.
    pub const fn cache_key(self) -> Option<Rect> {
        match self {
            Self::Region(rect) => Some(rect),
            Self::FullImage => None,
        }
    }

    /// OCR document origin in view/composition coordinates.
    pub const fn origin(self) -> (i32, i32) {
        match self {
            Self::Region(rect) => (rect.x(), rect.y()),
            Self::FullImage => (0, 0),
        }
    }

    /// Clips the target to the given image dimensions, rejecting tiny regions.
    pub fn clamped_to(self, width: u32, height: u32) -> Option<Self> {
        match self {
            Self::FullImage => Rect::new(0, 0, width, height).ok().map(|_| Self::FullImage),
            Self::Region(rect) => {
                let left = i64::from(rect.x()).max(0);
                let top = i64::from(rect.y()).max(0);
                let right = (i64::from(rect.x()) + i64::from(rect.width()))
                    .min(i64::from(width))
                    .max(left);
                let bottom = (i64::from(rect.y()) + i64::from(rect.height()))
                    .min(i64::from(height))
                    .max(top);
                let rect_width = u32::try_from(right - left).ok()?;
                let rect_height = u32::try_from(bottom - top).ok()?;
                if rect_width < MIN_OCR_REGION_SIZE as u32
                    || rect_height < MIN_OCR_REGION_SIZE as u32
                {
                    return None;
                }
                Rect::new(
                    i32::try_from(left).ok()?,
                    i32::try_from(top).ok()?,
                    rect_width,
                    rect_height,
                )
                .ok()
                .map(Self::Region)
            }
        }
    }
}

/// Transient region-selection drag in clamped image coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OcrRegionDrag {
    /// Image-space drag start.
    pub start: Point,
    /// Image-space current pointer position.
    pub current: Point,
}

impl OcrRegionDrag {
    /// Creates a drag starting at `start`.
    pub const fn new(start: Point) -> Self {
        Self {
            start,
            current: start,
        }
    }

    /// Updated rectangle bounds clamped to the image, if non-empty.
    pub fn bounds(&self, image_width: u32, image_height: u32) -> Option<Bounds> {
        let raw = Bounds::from_points(self.start, self.current);
        clamp_bounds_to_image(raw, image_width, image_height)
    }

    /// Final integer pixel rectangle, rejecting extremely small selections.
    pub fn pixel_rect(&self, image_width: u32, image_height: u32) -> Option<Rect> {
        let bounds = self.bounds(image_width, image_height)?;
        if bounds.width < MIN_OCR_REGION_SIZE || bounds.height < MIN_OCR_REGION_SIZE {
            return None;
        }
        bounds_to_pixel_rect(bounds, image_width, image_height)
    }
}

/// Clamps bounds to `[0,width] × [0,height]`, returning `None` when empty.
pub fn clamp_bounds_to_image(
    bounds: Bounds,
    image_width: u32,
    image_height: u32,
) -> Option<Bounds> {
    let width = image_width as f32;
    let height = image_height as f32;
    let left = bounds.x.max(0.0).min(width);
    let top = bounds.y.max(0.0).min(height);
    let right = bounds.right().max(0.0).min(width);
    let bottom = bounds.bottom().max(0.0).min(height);
    if right <= left || bottom <= top {
        return None;
    }
    Some(Bounds {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

/// Converts clamped fractional bounds into a positive image-pixel rectangle.
pub fn bounds_to_pixel_rect(bounds: Bounds, image_width: u32, image_height: u32) -> Option<Rect> {
    let left = bounds.x.floor().max(0.0) as i64;
    let top = bounds.y.floor().max(0.0) as i64;
    let right = (bounds.right().ceil() as i64).min(i64::from(image_width));
    let bottom = (bounds.bottom().ceil() as i64).min(i64::from(image_height));
    if right <= left || bottom <= top {
        return None;
    }
    Rect::new(
        i32::try_from(left).ok()?,
        i32::try_from(top).ok()?,
        u32::try_from(right - left).ok()?,
        u32::try_from(bottom - top).ok()?,
    )
    .ok()
}

/// Maps a canvas point to clamped image coordinates for region selection.
pub fn canvas_to_region_point(
    viewport: &ViewportState,
    image_width: u32,
    image_height: u32,
    canvas_width: f32,
    canvas_height: f32,
    canvas_x: f32,
    canvas_y: f32,
) -> Option<Point> {
    if canvas_width <= 0.0 || canvas_height <= 0.0 {
        return None;
    }
    let mapping = CanvasMapping::from_viewport(
        viewport,
        image_width,
        image_height,
        canvas_width,
        canvas_height,
    );
    if mapping.scale <= f32::EPSILON {
        return None;
    }
    Some(Point {
        x: ((canvas_x - mapping.offset_x) / mapping.scale).clamp(0.0, image_width as f32),
        y: ((canvas_y - mapping.offset_y) / mapping.scale).clamp(0.0, image_height as f32),
    })
}

/// Extracts an in-memory RGBA sub-raster for an OCR region.
pub fn crop_raster_region(raster: &RasterImage, rect: Rect) -> Option<RasterImage> {
    let x = u32::try_from(rect.x()).ok()?;
    let y = u32::try_from(rect.y()).ok()?;
    let width = rect.width();
    let height = rect.height();
    if width == 0 || height == 0 {
        return None;
    }
    let right = x.checked_add(width)?;
    let bottom = y.checked_add(height)?;
    if right > raster.width() || bottom > raster.height() {
        return None;
    }
    let source_stride = raster.width() as usize * 4;
    let row_bytes = width as usize * 4;
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for row in y..bottom {
        let start = row as usize * source_stride + x as usize * 4;
        rgba.extend_from_slice(&raster.rgba()[start..start + row_bytes]);
    }
    RasterImage::new(width, height, rgba).ok()
}

/// Decides whether an OCR result callback is still current.
pub fn should_accept_ocr_result(
    callback_operation: u64,
    current_operation: u64,
    phase: OcrPhase,
    pending_revision: Option<u64>,
    current_revision: u64,
) -> bool {
    callback_operation == current_operation
        && phase == OcrPhase::Processing
        && pending_revision == Some(current_revision)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    #[test]
    fn region_selection_normalizes_all_four_drag_directions() {
        let expected = Rect::new(20, 30, 80, 60).expect("rect");
        let cases = [
            (point(20.0, 30.0), point(100.0, 90.0)),
            (point(100.0, 90.0), point(20.0, 30.0)),
            (point(100.0, 30.0), point(20.0, 90.0)),
            (point(20.0, 90.0), point(100.0, 30.0)),
        ];
        for (start, end) in cases {
            let drag = OcrRegionDrag {
                start,
                current: end,
            };
            assert_eq!(drag.pixel_rect(200, 200), Some(expected));
        }
    }

    #[test]
    fn region_selection_clamps_to_image_boundaries() {
        let drag = OcrRegionDrag {
            start: point(-40.0, -10.0),
            current: point(260.0, 140.0),
        };
        let bounds = drag.bounds(200, 100).expect("bounds");
        assert_eq!(
            bounds,
            Bounds {
                x: 0.0,
                y: 0.0,
                width: 200.0,
                height: 100.0
            }
        );
        assert_eq!(
            drag.pixel_rect(200, 100),
            Some(Rect::new(0, 0, 200, 100).expect("rect"))
        );
    }

    #[test]
    fn region_selection_rejects_small_and_outside_regions() {
        let tiny = OcrRegionDrag {
            start: point(10.0, 10.0),
            current: point(15.0, 18.0),
        };
        assert!(tiny.bounds(100, 100).is_some());
        assert_eq!(tiny.pixel_rect(100, 100), None);

        let outside = OcrRegionDrag {
            start: point(120.0, 10.0),
            current: point(150.0, 50.0),
        };
        assert_eq!(outside.bounds(100, 100), None);
        assert_eq!(outside.pixel_rect(100, 100), None);
    }

    #[test]
    fn region_selection_respects_viewport_zoom_and_pan() {
        let mut viewport = ViewportState::new(false);
        viewport.zoom_at(2.0, point(100.0, 50.0), (200, 100), (400.0, 200.0));
        viewport.pan_by(20.0, -10.0, 200, 100, 400.0, 200.0);
        let start =
            canvas_to_region_point(&viewport, 200, 100, 400.0, 200.0, 120.0, 60.0).expect("start");
        let end =
            canvas_to_region_point(&viewport, 200, 100, 400.0, 200.0, 220.0, 140.0).expect("end");
        let drag = OcrRegionDrag {
            start,
            current: end,
        };
        let rect = drag.pixel_rect(200, 100).expect("region");
        assert!(rect.width() >= MIN_OCR_REGION_SIZE as u32);
        assert!(rect.height() >= MIN_OCR_REGION_SIZE as u32);
        assert!(rect.x() >= 0 && rect.y() >= 0);
        assert!(rect.x() + rect.width() as i32 <= 200);
        assert!(rect.y() + rect.height() as i32 <= 100);

        let clamped = canvas_to_region_point(&viewport, 200, 100, 400.0, 200.0, -500.0, 900.0)
            .expect("clamped");
        assert_eq!(clamped, point(0.0, 100.0));
    }

    #[test]
    fn region_target_clamping_and_cache_keys() {
        let rect = Rect::new(-10, -5, 100, 60).expect("rect");
        let target = OcrTarget::Region(rect)
            .clamped_to(200, 100)
            .expect("clamped");
        assert_eq!(
            target,
            OcrTarget::Region(Rect::new(0, 0, 90, 55).expect("rect"))
        );
        assert_eq!(
            target.cache_key(),
            Some(Rect::new(0, 0, 90, 55).expect("rect"))
        );
        assert_eq!(target.origin(), (0, 0));
        assert_eq!(OcrTarget::FullImage.cache_key(), None);
        assert_eq!(OcrTarget::FullImage.clamped_to(0, 10), None);
        assert_eq!(
            OcrTarget::FullImage.clamped_to(10, 10),
            Some(OcrTarget::FullImage)
        );
        let tiny = OcrTarget::Region(Rect::new(0, 0, 4, 4).expect("rect"));
        assert_eq!(tiny.clamped_to(100, 100), None);
    }

    #[test]
    fn crop_raster_region_extracts_exact_pixels() {
        let mut rgba = Vec::new();
        for value in 0..16u8 {
            rgba.extend_from_slice(&[value, 0, 0, 255]);
        }
        let raster = RasterImage::new(4, 4, rgba).expect("raster");
        let cropped =
            crop_raster_region(&raster, Rect::new(1, 1, 2, 2).expect("rect")).expect("crop");
        assert_eq!((cropped.width(), cropped.height()), (2, 2));
        assert_eq!(
            cropped.rgba(),
            &[5, 0, 0, 255, 6, 0, 0, 255, 9, 0, 0, 255, 10, 0, 0, 255]
        );
        assert!(crop_raster_region(&raster, Rect::new(3, 3, 2, 2).expect("rect")).is_none());
    }

    #[test]
    fn stale_ocr_results_are_rejected() {
        assert!(should_accept_ocr_result(
            4,
            4,
            OcrPhase::Processing,
            Some(7),
            7
        ));
        assert!(!should_accept_ocr_result(
            3,
            4,
            OcrPhase::Processing,
            Some(7),
            7
        ));
        assert!(!should_accept_ocr_result(
            4,
            4,
            OcrPhase::SelectingRegion,
            Some(7),
            7
        ));
        assert!(!should_accept_ocr_result(
            4,
            4,
            OcrPhase::Processing,
            Some(6),
            7
        ));
        assert!(!should_accept_ocr_result(4, 4, OcrPhase::Idle, Some(7), 7));
    }

    #[test]
    fn phase_strings_and_activity() {
        assert_eq!(OcrPhase::default(), OcrPhase::Idle);
        assert_eq!(OcrPhase::Idle.as_str(), "idle");
        assert!(!OcrPhase::Idle.is_active());
        for phase in [
            OcrPhase::SelectingRegion,
            OcrPhase::Processing,
            OcrPhase::Ready,
            OcrPhase::SelectingText,
            OcrPhase::Error,
        ] {
            assert!(phase.is_active());
            assert_ne!(phase.as_str(), "idle");
        }
    }
}
