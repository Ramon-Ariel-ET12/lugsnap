//! Zoom/pan viewport model shared by the editor canvas.

use crate::Point;

/// Pure viewport state: either fit-to-canvas or a manual zoom/pan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportState {
    fit: bool,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
}

/// Resulting canvas transform for an image in a canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportTransform {
    /// Canvas pixels per image pixel.
    pub scale: f32,
    /// Horizontal offset of the image in canvas coordinates.
    pub offset_x: f32,
    /// Vertical offset of the image in canvas coordinates.
    pub offset_y: f32,
}

const MIN_ZOOM: f32 = 0.05;
const MAX_ZOOM: f32 = 32.0;

/// Converts a vertical wheel delta into a zoom factor.
///
/// Positive `delta_y` is wheel-up (Slint/winit convention) and zooms in;
/// negative is wheel-down and zooms out.
pub fn scroll_zoom_factor(delta_y: f32) -> Option<f32> {
    if !delta_y.is_finite() || delta_y == 0.0 {
        return None;
    }
    Some(if delta_y > 0.0 { 1.12 } else { 1.0 / 1.12 })
}

impl ViewportState {
    /// Creates initial viewport state; `fit` starts fitted to the canvas,
    /// otherwise at 100% manual zoom.
    pub fn new(fit: bool) -> Self {
        Self {
            fit,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }

    /// Whether the viewport is currently fitted to the canvas.
    pub fn is_fit(&self) -> bool {
        self.fit
    }

    /// Manual zoom factor in canvas pixels per image pixel (meaningful when not fitted).
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Pan offset in canvas pixels.
    pub fn pan(&self) -> (f32, f32) {
        (self.pan_x, self.pan_y)
    }

    /// Returns to fit mode, clearing pan.
    pub fn fit(&mut self) {
        self.fit = true;
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    /// Computes the canvas transform for the given dimensions.
    pub fn transform(
        &self,
        image_width: u32,
        image_height: u32,
        canvas_width: f32,
        canvas_height: f32,
    ) -> ViewportTransform {
        if image_width == 0 || image_height == 0 || canvas_width <= 0.0 || canvas_height <= 0.0 {
            return ViewportTransform {
                scale: 0.0,
                offset_x: 0.0,
                offset_y: 0.0,
            };
        }
        let iw = image_width as f32;
        let ih = image_height as f32;
        let (scale, pan_x, pan_y) = if self.fit {
            let scale = (canvas_width / iw).min(canvas_height / ih);
            (scale, 0.0, 0.0)
        } else {
            (self.zoom, self.pan_x, self.pan_y)
        };
        ViewportTransform {
            scale,
            offset_x: (canvas_width - iw * scale) / 2.0 + pan_x,
            offset_y: (canvas_height - ih * scale) / 2.0 + pan_y,
        }
    }

    /// Zooms relative to the current effective scale, converting from fit mode
    /// to manual mode when needed.
    pub fn zoom_by(
        &mut self,
        factor: f32,
        image_width: u32,
        image_height: u32,
        canvas_width: f32,
        canvas_height: f32,
    ) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let current = self
            .transform(image_width, image_height, canvas_width, canvas_height)
            .scale;
        let base = if self.fit { current } else { self.zoom };
        let next = (base * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if self.fit {
            self.fit = false;
            self.pan_x = 0.0;
            self.pan_y = 0.0;
        }
        self.zoom = next;
    }

    /// Zooms by `factor` while keeping the image point under `(anchor_x, anchor_y)`
    /// fixed on the canvas. Returns `false` when the zoom is clamped or invalid.
    pub fn zoom_at(
        &mut self,
        factor: f32,
        anchor: Point,
        image: (u32, u32),
        canvas: (f32, f32),
    ) -> bool {
        let (image_width, image_height) = image;
        let (canvas_width, canvas_height) = canvas;
        let anchor_x = anchor.x;
        let anchor_y = anchor.y;
        if !factor.is_finite()
            || factor <= 0.0
            || image_width == 0
            || image_height == 0
            || canvas_width <= 0.0
            || canvas_height <= 0.0
        {
            return false;
        }
        let current = self.transform(image_width, image_height, canvas_width, canvas_height);
        if current.scale <= f32::EPSILON {
            return false;
        }
        let next = (current.scale * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if (next - current.scale).abs() <= current.scale * 1e-6 {
            return false;
        }
        let iw = image_width as f32;
        let ih = image_height as f32;
        let ix = ((anchor_x - current.offset_x) / current.scale).clamp(0.0, iw);
        let iy = ((anchor_y - current.offset_y) / current.scale).clamp(0.0, ih);
        let center_x = (canvas_width - iw * next) / 2.0;
        let center_y = (canvas_height - ih * next) / 2.0;
        self.fit = false;
        self.zoom = next;
        self.pan_x = anchor_x - ix * next - center_x;
        self.pan_y = anchor_y - iy * next - center_y;
        true
    }

    /// Pans by a canvas-pixel delta, converting from fit mode to manual mode
    /// when needed.
    pub fn pan_by(
        &mut self,
        dx: f32,
        dy: f32,
        image_width: u32,
        image_height: u32,
        canvas_width: f32,
        canvas_height: f32,
    ) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        if self.fit {
            let scale = self
                .transform(image_width, image_height, canvas_width, canvas_height)
                .scale;
            self.fit = false;
            self.zoom = scale.clamp(MIN_ZOOM, MAX_ZOOM);
            self.pan_x = 0.0;
            self.pan_y = 0.0;
        }
        self.pan_x += dx;
        self.pan_y += dy;
    }

    /// Converts a canvas-space point to image pixel coordinates.
    pub fn canvas_to_image(
        &self,
        x: f32,
        y: f32,
        image_width: u32,
        image_height: u32,
        canvas_width: f32,
        canvas_height: f32,
    ) -> crate::Point {
        let transform = self.transform(image_width, image_height, canvas_width, canvas_height);
        if transform.scale <= f32::EPSILON || image_width == 0 || image_height == 0 {
            return crate::Point { x: 0.0, y: 0.0 };
        }
        let max_x = image_width.saturating_sub(1) as f32;
        let max_y = image_height.saturating_sub(1) as f32;
        crate::Point {
            x: ((x - transform.offset_x) / transform.scale).clamp(0.0, max_x),
            y: ((y - transform.offset_y) / transform.scale).clamp(0.0, max_y),
        }
    }

    /// Converts an image pixel point to canvas coordinates.
    pub fn image_to_canvas(
        &self,
        point: crate::Point,
        image_width: u32,
        image_height: u32,
        canvas_width: f32,
        canvas_height: f32,
    ) -> (f32, f32) {
        let transform = self.transform(image_width, image_height, canvas_width, canvas_height);
        (
            transform.offset_x + point.x * transform.scale,
            transform.offset_y + point.y * transform.scale,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_centers_and_contains_image() {
        let viewport = ViewportState::new(true);
        let t = viewport.transform(100, 50, 200.0, 200.0);
        assert!((t.scale - 2.0).abs() < 0.001);
        assert!((t.offset_y - 50.0).abs() < 0.001);
        let point = viewport.canvas_to_image(100.0, 100.0, 100, 50, 200.0, 200.0);
        assert!((point.x - 50.0).abs() < 0.001);
        assert!((point.y - 25.0).abs() < 0.001);
    }

    #[test]
    fn manual_zoom_and_pan_transform_and_map() {
        let mut viewport = ViewportState::new(false);
        assert!(!viewport.is_fit());
        let t = viewport.transform(100, 100, 200.0, 200.0);
        assert!((t.scale - 1.0).abs() < 0.001);
        assert!((t.offset_x - 50.0).abs() < 0.001);

        viewport.zoom_by(2.0, 100, 100, 200.0, 200.0);
        assert!(!viewport.is_fit());
        assert!((viewport.zoom() - 2.0).abs() < 0.001);
        viewport.pan_by(10.0, -5.0, 100, 100, 200.0, 200.0);
        let t = viewport.transform(100, 100, 200.0, 200.0);
        assert!((t.scale - 2.0).abs() < 0.001);
        assert!((t.offset_x - 10.0).abs() < 0.001);
        assert!((t.offset_y + 5.0).abs() < 0.001);
        let p = viewport.canvas_to_image(10.0, -5.0, 100, 100, 200.0, 200.0);
        assert!(p.x.abs() < 0.001 && p.y.abs() < 0.001);
    }

    #[test]
    fn zooming_from_fit_preserves_effective_scale() {
        let mut viewport = ViewportState::new(true);
        // 100x100 image in 200x200 canvas: fit scale is 2.
        viewport.zoom_by(1.5, 100, 100, 200.0, 200.0);
        assert!(!viewport.is_fit());
        assert!((viewport.zoom() - 3.0).abs() < 0.001);
        viewport.fit();
        assert!(viewport.is_fit());
        let t = viewport.transform(100, 100, 200.0, 200.0);
        assert!((t.scale - 2.0).abs() < 0.001);
    }

    #[test]
    fn panning_from_fit_converts_to_manual_scale() {
        let mut viewport = ViewportState::new(true);
        viewport.pan_by(12.0, 4.0, 100, 100, 200.0, 200.0);
        assert!(!viewport.is_fit());
        assert!((viewport.zoom() - 2.0).abs() < 0.001);
        assert_eq!(viewport.pan(), (12.0, 4.0));
    }

    #[test]
    fn scroll_zoom_factor_maps_wheel_up_to_zoom_in() {
        assert_eq!(scroll_zoom_factor(60.0), Some(1.12));
        assert!(scroll_zoom_factor(-60.0).expect("factor") < 1.0);
        assert_eq!(scroll_zoom_factor(0.0), None);
        assert_eq!(scroll_zoom_factor(f32::NAN), None);
    }

    #[test]
    fn zoom_at_preserves_cursor_anchor_in_manual_mode() {
        let mut viewport = ViewportState::new(false);
        viewport.pan_by(13.0, -7.0, 100, 100, 200.0, 200.0);
        let cursor = (140.0, 80.0);
        let before = viewport.canvas_to_image(cursor.0, cursor.1, 100, 100, 200.0, 200.0);
        assert!(viewport.zoom_at(
            1.12,
            Point {
                x: cursor.0,
                y: cursor.1
            },
            (100, 100),
            (200.0, 200.0)
        ));
        let after = viewport.canvas_to_image(cursor.0, cursor.1, 100, 100, 200.0, 200.0);
        assert!((before.x - after.x).abs() < 0.01);
        assert!((before.y - after.y).abs() < 0.01);
    }

    #[test]
    fn zoom_at_from_fit_keeps_anchor_and_leaves_fit() {
        let mut viewport = ViewportState::new(true);
        let cursor = (30.0, 40.0);
        let before = viewport.canvas_to_image(cursor.0, cursor.1, 100, 50, 200.0, 200.0);
        assert!(viewport.zoom_at(
            1.2,
            Point {
                x: cursor.0,
                y: cursor.1
            },
            (100, 50),
            (200.0, 200.0)
        ));
        assert!(!viewport.is_fit());
        let after = viewport.canvas_to_image(cursor.0, cursor.1, 100, 50, 200.0, 200.0);
        assert!((before.x - after.x).abs() < 0.01);
        assert!((before.y - after.y).abs() < 0.01);
        assert!((viewport.zoom() - 2.4).abs() < 0.001);
        viewport.fit();
        assert!(viewport.is_fit());
    }

    #[test]
    fn zoom_at_clamps_without_panning_when_scale_is_unchanged() {
        let mut viewport = ViewportState::new(false);
        let anchor = Point { x: 120.0, y: 90.0 };
        assert!(viewport.zoom_at(1000.0, anchor, (100, 100), (200.0, 200.0)));
        let transform = viewport.transform(100, 100, 200.0, 200.0);
        assert!((transform.scale - MAX_ZOOM).abs() < 0.001);
        assert!(!viewport.zoom_at(1.5, anchor, (100, 100), (200.0, 200.0)));
        let after = viewport.transform(100, 100, 200.0, 200.0);
        assert_eq!(transform, after);
        assert!(viewport.zoom_at(
            0.0001,
            Point { x: 100.0, y: 100.0 },
            (100, 100),
            (200.0, 200.0)
        ));
        assert!((viewport.transform(100, 100, 200.0, 200.0).scale - MIN_ZOOM).abs() < 0.001);
    }

    #[test]
    fn zoom_at_letterbox_cursor_clamps_anchor_to_image_edge() {
        let mut viewport = ViewportState::new(true);
        assert!(viewport.zoom_at(
            0.5,
            Point {
                x: -100.0,
                y: -100.0
            },
            (100, 100),
            (200.0, 400.0)
        ));
        let transform = viewport.transform(100, 100, 200.0, 400.0);
        assert!(transform.scale.is_finite() && transform.scale > 0.0);
        assert!(transform.offset_x.is_finite() && transform.offset_y.is_finite());
    }

    #[test]
    fn zero_canvas_is_safe() {
        let viewport = ViewportState::new(true);
        assert_eq!(viewport.transform(100, 100, 0.0, 0.0).scale, 0.0);
        assert_eq!(
            viewport.canvas_to_image(5.0, 5.0, 100, 100, 0.0, 0.0),
            crate::Point { x: 0.0, y: 0.0 }
        );
    }
}
