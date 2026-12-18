//! Canvas/image coordinate mapping and SVG path generation for Slint overlays.

use lugsnap_editor::{
    Bounds, Point, PreviewShape, ViewportState, rotate_point, rotation_handle_base,
    rotation_handle_position,
};

/// Scale and offset mapping image pixels into canvas coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasMapping {
    /// Pixels per image pixel.
    pub scale: f32,
    /// Horizontal offset of the displayed image in the canvas.
    pub offset_x: f32,
    /// Vertical offset of the displayed image in the canvas.
    pub offset_y: f32,
}

impl CanvasMapping {
    /// Computes the canvas mapping from the shared viewport state.
    pub fn from_viewport(
        viewport: &ViewportState,
        image_width: u32,
        image_height: u32,
        canvas_width: f32,
        canvas_height: f32,
    ) -> Self {
        let transform = viewport.transform(image_width, image_height, canvas_width, canvas_height);
        Self {
            scale: transform.scale,
            offset_x: transform.offset_x,
            offset_y: transform.offset_y,
        }
    }

    /// Converts an image pixel point to canvas coordinates.
    pub fn image_to_canvas(self, point: Point) -> (f32, f32) {
        (
            self.offset_x + point.x * self.scale,
            self.offset_y + point.y * self.scale,
        )
    }
}

/// Builds a closed rectangle path in canvas coordinates.
pub fn rectangle_path(bounds: Bounds, mapping: CanvasMapping) -> String {
    let (x0, y0) = mapping.image_to_canvas(Point {
        x: bounds.x,
        y: bounds.y,
    });
    let (x1, y1) = mapping.image_to_canvas(Point {
        x: bounds.right(),
        y: bounds.bottom(),
    });
    format!("M {x0:.2} {y0:.2} L {x1:.2} {y0:.2} L {x1:.2} {y1:.2} L {x0:.2} {y1:.2} Z")
}

/// Builds an even-odd mask path that darkens everything outside the crop
/// region within the displayed image rectangle.
pub fn crop_mask_path(
    view_width: u32,
    view_height: u32,
    crop: Bounds,
    mapping: CanvasMapping,
) -> String {
    let image = Bounds {
        x: 0.0,
        y: 0.0,
        width: view_width as f32,
        height: view_height as f32,
    };
    format!(
        "{} {}",
        rectangle_path(image, mapping),
        rectangle_path(crop, mapping)
    )
}

/// Builds a path containing small square handles around a selection.
pub fn handles_path(bounds: Bounds, mapping: CanvasMapping) -> String {
    let size = 8.0;
    let mut path = String::new();
    for handle in lugsnap_editor::ResizeHandle::ALL {
        let center = handle.position(bounds);
        let (cx, cy) = mapping.image_to_canvas(center);
        let (x0, y0) = ((cx - size / 2.0).max(0.0), (cy - size / 2.0).max(0.0));
        let x1 = cx + size / 2.0;
        let y1 = cy + size / 2.0;
        path.push_str(&format!(
            "M {x0:.2} {y0:.2} L {x1:.2} {y0:.2} L {x1:.2} {y1:.2} L {x0:.2} {y1:.2} Z "
        ));
    }
    path
}

fn push_canvas_polygon(path: &mut String, points: &[Point], mapping: CanvasMapping) {
    for (index, point) in points.iter().enumerate() {
        let (x, y) = mapping.image_to_canvas(*point);
        if index == 0 {
            path.push_str(&format!("M {x:.2} {y:.2}"));
        } else {
            path.push_str(&format!(" L {x:.2} {y:.2}"));
        }
    }
    path.push_str(" Z");
}

/// Builds an oriented rectangle path for a possibly rotated selection bounds.
pub fn oriented_rectangle_path(bounds: Bounds, rotation: f32, mapping: CanvasMapping) -> String {
    let center = bounds.center();
    let corners = [
        Point {
            x: bounds.x,
            y: bounds.y,
        },
        Point {
            x: bounds.right(),
            y: bounds.y,
        },
        Point {
            x: bounds.right(),
            y: bounds.bottom(),
        },
        Point {
            x: bounds.x,
            y: bounds.bottom(),
        },
    ]
    .map(|point| rotate_point(point, center, rotation));
    let mut path = String::new();
    push_canvas_polygon(&mut path, &corners, mapping);
    path
}

/// Builds the rotation handle stem from the rotated top-center to the rotation handle.
pub fn selection_stem_path(bounds: Bounds, rotation: f32, mapping: CanvasMapping) -> String {
    let base = rotation_handle_base(bounds, rotation);
    let handle = rotation_handle_position(bounds, rotation);
    let (base_x, base_y) = mapping.image_to_canvas(base);
    let (handle_x, handle_y) = mapping.image_to_canvas(handle);
    format!("M {base_x:.2} {base_y:.2} L {handle_x:.2} {handle_y:.2}")
}

/// Builds eight small rotated resize handles for a selection.
pub fn oriented_handles_path(bounds: Bounds, rotation: f32, mapping: CanvasMapping) -> String {
    let size = 8.0;
    let center = bounds.center();
    let mut path = String::new();
    for handle in lugsnap_editor::ResizeHandle::ALL {
        let rotated = rotate_point(handle.position(bounds), center, rotation);
        let (cx, cy) = mapping.image_to_canvas(rotated);
        let x0 = cx - size / 2.0;
        let y0 = cy - size / 2.0;
        let x1 = cx + size / 2.0;
        let y1 = cy + size / 2.0;
        path.push_str(&format!(
            "M {x0:.2} {y0:.2} L {x1:.2} {y0:.2} L {x1:.2} {y1:.2} L {x0:.2} {y1:.2} Z "
        ));
    }
    path
}

/// Builds a circular rotation handle at the end of the selection stem.
pub fn rotation_handle_path(bounds: Bounds, rotation: f32, mapping: CanvasMapping) -> String {
    let handle = rotation_handle_position(bounds, rotation);
    let (cx, cy) = mapping.image_to_canvas(handle);
    let radius = 6.0;
    format!(
        "M {:.2} {:.2} A {radius:.2} {radius:.2} 0 1 0 {:.2} {:.2} A {radius:.2} {radius:.2} 0 1 0 {:.2} {:.2} Z",
        cx - radius,
        cy,
        cx + radius,
        cy,
        cx - radius,
        cy
    )
}

/// Builds an SVG path string for a live preview shape in canvas coordinates.
pub fn preview_path(preview: &PreviewShape, mapping: CanvasMapping) -> String {
    match preview {
        PreviewShape::Rectangle { bounds }
        | PreviewShape::Crop { bounds }
        | PreviewShape::Blur { bounds }
        | PreviewShape::Pixelate { bounds } => rectangle_path(*bounds, mapping),
        PreviewShape::Ellipse { bounds } => {
            let (cx, cy) = mapping.image_to_canvas(Point {
                x: bounds.x + bounds.width / 2.0,
                y: bounds.y + bounds.height / 2.0,
            });
            let rx = (bounds.width / 2.0) * mapping.scale;
            let ry = (bounds.height / 2.0) * mapping.scale;
            format!(
                "M {:.2} {:.2} A {rx:.2} {ry:.2} 0 1 0 {:.2} {:.2} A {rx:.2} {ry:.2} 0 1 0 {:.2} {:.2} Z",
                cx - rx,
                cy,
                cx + rx,
                cy,
                cx - rx,
                cy
            )
        }
        PreviewShape::Arrow { start, end } => {
            let (start_x, start_y) = mapping.image_to_canvas(*start);
            let (end_x, end_y) = mapping.image_to_canvas(*end);
            let dx = start.x - end.x;
            let dy = start.y - end.y;
            let length = (dx * dx + dy * dy).sqrt();
            if length <= f32::EPSILON {
                return format!("M {start_x:.2} {start_y:.2} L {end_x:.2} {end_y:.2}");
            }
            let unit_x = dx / length;
            let unit_y = dy / length;
            let head_length = (4.0_f32 * 4.0).max(12.0).min(length * 0.6);
            let (sin, cos) = 0.5_f32.sin_cos();
            let left = Point {
                x: end.x + (unit_x * cos - unit_y * sin) * head_length,
                y: end.y + (unit_x * sin + unit_y * cos) * head_length,
            };
            let right = Point {
                x: end.x + (unit_x * cos + unit_y * sin) * head_length,
                y: end.y + (-unit_x * sin + unit_y * cos) * head_length,
            };
            let (left_x, left_y) = mapping.image_to_canvas(left);
            let (right_x, right_y) = mapping.image_to_canvas(right);
            format!(
                "M {start_x:.2} {start_y:.2} L {end_x:.2} {end_y:.2} M {end_x:.2} {end_y:.2} L {left_x:.2} {left_y:.2} M {end_x:.2} {end_y:.2} L {right_x:.2} {right_y:.2}"
            )
        }
        PreviewShape::Line { start, end } => {
            let (start_x, start_y) = mapping.image_to_canvas(*start);
            let (end_x, end_y) = mapping.image_to_canvas(*end);
            format!("M {start_x:.2} {start_y:.2} L {end_x:.2} {end_y:.2}")
        }
        PreviewShape::Freehand { points } => {
            if points.is_empty() {
                return String::new();
            }
            let mut path = String::new();
            for (index, point) in points.iter().enumerate() {
                let (x, y) = mapping.image_to_canvas(*point);
                if index == 0 {
                    path.push_str(&format!("M {x:.2} {y:.2}"));
                } else {
                    path.push_str(&format!(" L {x:.2} {y:.2}"));
                }
            }
            path
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contain_mapping_centers_letterboxed_images() {
        let viewport = ViewportState::new(true);
        let mapping = CanvasMapping::from_viewport(&viewport, 100, 50, 200.0, 200.0);
        assert!((mapping.scale - 2.0).abs() < 0.001);
        assert!((mapping.offset_x - 0.0).abs() < 0.001);
        assert!((mapping.offset_y - 50.0).abs() < 0.001);
        let (x, y) = mapping.image_to_canvas(Point { x: 50.0, y: 25.0 });
        assert!((x - 100.0).abs() < 0.001);
        assert!((y - 100.0).abs() < 0.001);
    }

    #[test]
    fn zero_canvas_returns_safe_defaults() {
        let viewport = ViewportState::new(true);
        let mapping = CanvasMapping::from_viewport(&viewport, 100, 100, 0.0, 0.0);
        assert_eq!(mapping.scale, 0.0);
    }

    #[test]
    fn builds_all_preview_paths_and_handles() {
        let viewport = ViewportState::new(true);
        let mapping = CanvasMapping::from_viewport(&viewport, 100, 100, 100.0, 100.0);
        let bounds = Bounds {
            x: 10.0,
            y: 20.0,
            width: 30.0,
            height: 40.0,
        };
        assert_eq!(
            rectangle_path(bounds, mapping),
            "M 10.00 20.00 L 40.00 20.00 L 40.00 60.00 L 10.00 60.00 Z"
        );
        assert!(preview_path(&PreviewShape::Ellipse { bounds }, mapping).contains(" A "));
        assert!(
            preview_path(
                &PreviewShape::Line {
                    start: Point { x: 1.0, y: 2.0 },
                    end: Point { x: 3.0, y: 4.0 },
                },
                mapping
            )
            .contains("L 3.00 4.00")
        );
        assert!(preview_path(&PreviewShape::Blur { bounds }, mapping).starts_with("M "));
        assert!(preview_path(&PreviewShape::Pixelate { bounds }, mapping).starts_with("M "));
        let handles = handles_path(bounds, mapping);
        assert_eq!(handles.matches('M').count(), 8);
        let mask = crop_mask_path(100, 100, bounds, mapping);
        assert_eq!(mask.matches('M').count(), 2);
        let oriented = oriented_rectangle_path(bounds, 0.5, mapping);
        assert_eq!(oriented.matches('M').count(), 1);
        let rotated_handles = oriented_handles_path(bounds, 0.5, mapping);
        assert_eq!(rotated_handles.matches('M').count(), 8);
        let stem = selection_stem_path(bounds, 0.5, mapping);
        assert_eq!(stem.matches('M').count(), 1);
        let rotate = rotation_handle_path(bounds, 0.5, mapping);
        assert!(rotate.contains(" A "));
    }
}
