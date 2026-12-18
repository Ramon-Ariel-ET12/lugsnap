//! Rasterization primitives for editor annotations and privacy effects.

use ab_glyph::{Font, FontVec, GlyphId, OutlinedGlyph, PxScale, ScaleFont, point};
use image::RgbaImage;
use lugsnap_core::domain::TextAlign;

use crate::document::{Annotation, AnnotationKind, Bounds, Point, PreviewShape, rotate_point};

pub(crate) const DEFAULT_COLOR: [u8; 4] = [255, 59, 48, 255];
pub(crate) const DEFAULT_FILL_COLOR: [u8; 4] = [255, 59, 48, 255];
pub(crate) const DEFAULT_OPACITY: f32 = 1.0;
pub(crate) const DEFAULT_STROKE_WIDTH: f32 = 4.0;
pub(crate) const DEFAULT_FONT_SIZE: f32 = 28.0;
pub(crate) const DEFAULT_EFFECT_STRENGTH: f32 = 8.0;

pub(crate) fn draw_annotation(
    canvas: &mut RgbaImage,
    annotation: &Annotation,
    font: Option<&FontVec>,
) -> Result<(), String> {
    if annotation.rotation.abs() > 1e-4 {
        return draw_rotated_annotation(canvas, annotation, font);
    }
    draw_annotation_unrotated(canvas, annotation, font)
}

fn draw_annotation_unrotated(
    canvas: &mut RgbaImage,
    annotation: &Annotation,
    font: Option<&FontVec>,
) -> Result<(), String> {
    let style = &annotation.style;
    let opacity = if style.opacity.is_finite() {
        style.opacity.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let color = scale_alpha(style.color, opacity);
    let fill_color = scale_alpha(style.fill_color, opacity);
    match &annotation.kind {
        AnnotationKind::Rectangle {
            x,
            y,
            width: w,
            height: h,
        } => {
            let bounds = Bounds {
                x: *x,
                y: *y,
                width: *w,
                height: *h,
            };
            if style.fill_enabled {
                fill_rect(canvas, bounds, fill_color);
            }
            draw_rect_outline(canvas, bounds, style.stroke_width, color);
        }
        AnnotationKind::Ellipse {
            x,
            y,
            width: w,
            height: h,
        } => {
            let bounds = Bounds {
                x: *x,
                y: *y,
                width: *w,
                height: *h,
            };
            if style.fill_enabled {
                fill_ellipse(canvas, bounds, fill_color);
            }
            draw_ellipse_outline(canvas, bounds, style.stroke_width, color);
        }
        AnnotationKind::Arrow { start, end } => {
            draw_arrow(canvas, *start, *end, style.stroke_width, color);
        }
        AnnotationKind::Line { start, end } => {
            let width = canvas.width();
            let height = canvas.height();
            let pixels: &mut [u8] = &mut *canvas;
            draw_segment(
                pixels,
                width,
                height,
                *start,
                *end,
                style.stroke_width,
                color,
            );
        }
        AnnotationKind::Text {
            position,
            text,
            font_size,
            width,
            ..
        } => {
            let font = font.ok_or_else(|| "no font available for text annotation".to_owned())?;
            draw_text(
                canvas,
                TextRender {
                    text,
                    position: *position,
                    font_size: *font_size,
                    color,
                    align: style.text_align,
                    box_width: *width,
                },
                font,
            );
        }
        AnnotationKind::Freehand { points } => {
            draw_polyline(canvas, points, style.stroke_width, color);
        }
        AnnotationKind::Blur { .. } | AnnotationKind::Pixelate { .. } => {}
    }
    Ok(())
}

fn annotation_render_bounds(annotation: &Annotation) -> Bounds {
    let bounds = annotation.bounds();
    let stroke = annotation.style.stroke_width.max(1.0);
    match annotation.kind {
        AnnotationKind::Rectangle { .. }
        | AnnotationKind::Ellipse { .. }
        | AnnotationKind::Freehand { .. } => bounds.expand(stroke / 2.0 + 2.0),
        AnnotationKind::Arrow { .. }
        | AnnotationKind::Line { .. }
        | AnnotationKind::Text { .. } => bounds.expand(2.0),
        AnnotationKind::Blur { .. } | AnnotationKind::Pixelate { .. } => bounds,
    }
}

fn draw_rotated_annotation(
    canvas: &mut RgbaImage,
    annotation: &Annotation,
    font: Option<&FontVec>,
) -> Result<(), String> {
    if annotation.is_privacy() {
        return Ok(());
    }
    let bounds = annotation.bounds();
    let render_bounds = annotation_render_bounds(annotation);
    let temp_width = render_bounds.width.ceil().max(1.0) as u32;
    let temp_height = render_bounds.height.ceil().max(1.0) as u32;
    let mut temp = RgbaImage::new(temp_width, temp_height);
    let mut local = annotation.clone();
    local.rotation = 0.0;
    local.translate(-render_bounds.x, -render_bounds.y);
    draw_annotation_unrotated(&mut temp, &local, font)?;
    let source_center = Point {
        x: bounds.center().x - render_bounds.x,
        y: bounds.center().y - render_bounds.y,
    };
    composite_rotated(
        canvas,
        &temp,
        source_center,
        bounds.center(),
        annotation.rotation,
    );
    Ok(())
}

fn composite_rotated(
    target: &mut RgbaImage,
    source: &RgbaImage,
    source_center: Point,
    target_center: Point,
    angle: f32,
) {
    let (sin, cos) = angle.sin_cos();
    let rotate_around = |point: Point, center: Point| -> Point {
        let dx = point.x - center.x;
        let dy = point.y - center.y;
        Point {
            x: center.x + dx * cos - dy * sin,
            y: center.y + dx * sin + dy * cos,
        }
    };
    let corners = [
        Point { x: 0.0, y: 0.0 },
        Point {
            x: source.width() as f32,
            y: 0.0,
        },
        Point {
            x: source.width() as f32,
            y: source.height() as f32,
        },
        Point {
            x: 0.0,
            y: source.height() as f32,
        },
    ];
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for corner in corners {
        let relative = Point {
            x: corner.x - source_center.x,
            y: corner.y - source_center.y,
        };
        let rotated = rotate_around(relative, Point { x: 0.0, y: 0.0 });
        let x = target_center.x + rotated.x;
        let y = target_center.y + rotated.y;
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    let width = target.width();
    let height = target.height();
    let x0 = (min_x.floor() as i32).max(0);
    let y0 = (min_y.floor() as i32).max(0);
    let x1 = (max_x.ceil() as i32).min(width as i32);
    let y1 = (max_y.ceil() as i32).min(height as i32);
    let pixels: &mut [u8] = &mut *target;
    for y in y0..y1 {
        for x in x0..x1 {
            let dest = Point {
                x: x as f32 + 0.5,
                y: y as f32 + 0.5,
            };
            let dx = dest.x - target_center.x;
            let dy = dest.y - target_center.y;
            let local = Point {
                x: source_center.x + dx * cos + dy * sin,
                y: source_center.y - dx * sin + dy * cos,
            };
            let sample = sample_bilinear(source, local.x - 0.5, local.y - 0.5);
            if sample[3] == 0 {
                continue;
            }
            blend_pixel(pixels, width, height, x, y, sample, 1.0);
        }
    }
}

fn sample_bilinear(image: &RgbaImage, u: f32, v: f32) -> [u8; 4] {
    let width = image.width() as i32;
    let height = image.height() as i32;
    let x0 = u.floor() as i32;
    let y0 = v.floor() as i32;
    let tx = u - x0 as f32;
    let ty = v - y0 as f32;
    let mut rgba = [0.0_f32; 4];
    let mut alpha = [0.0_f32; 4];
    for (dx, dy, weight) in [
        (0, 0, (1.0 - tx) * (1.0 - ty)),
        (1, 0, tx * (1.0 - ty)),
        (0, 1, (1.0 - tx) * ty),
        (1, 1, tx * ty),
    ] {
        let x = x0 + dx;
        let y = y0 + dy;
        if x < 0 || y < 0 || x >= width || y >= height {
            continue;
        }
        let pixel = image.get_pixel(x as u32, y as u32).0;
        let a = f32::from(pixel[3]) / 255.0;
        for channel in 0..3 {
            rgba[channel] += f32::from(pixel[channel]) * a * weight;
        }
        alpha[0] += a * weight;
    }
    let a = alpha[0];
    if a <= 0.0 {
        return [0; 4];
    }
    [
        (rgba[0] / a).round().clamp(0.0, 255.0) as u8,
        (rgba[1] / a).round().clamp(0.0, 255.0) as u8,
        (rgba[2] / a).round().clamp(0.0, 255.0) as u8,
        (a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn scale_alpha(color: [u8; 4], opacity: f32) -> [u8; 4] {
    let factor = if opacity.is_finite() {
        opacity.clamp(0.0, 1.0)
    } else {
        1.0
    };
    [
        color[0],
        color[1],
        color[2],
        (f32::from(color[3]) * factor).round().clamp(0.0, 255.0) as u8,
    ]
}

fn fill_rect(canvas: &mut RgbaImage, bounds: Bounds, color: [u8; 4]) {
    if bounds.width <= 0.0 || bounds.height <= 0.0 || color[3] == 0 {
        return;
    }
    let width = canvas.width();
    let height = canvas.height();
    let min_x = bounds.x.floor().max(0.0) as i32;
    let min_y = bounds.y.floor().max(0.0) as i32;
    let max_x = (bounds.right().ceil().min(width as f32) as i32 - 1).min(width as i32 - 1);
    let max_y = (bounds.bottom().ceil().min(height as f32) as i32 - 1).min(height as i32 - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    let pixels: &mut [u8] = &mut *canvas;
    for y in min_y..=max_y {
        let oy = ((y as f32 + 1.0).min(bounds.bottom()) - (y as f32).max(bounds.y)).clamp(0.0, 1.0);
        if oy <= 0.0 {
            continue;
        }
        for x in min_x..=max_x {
            let ox =
                ((x as f32 + 1.0).min(bounds.right()) - (x as f32).max(bounds.x)).clamp(0.0, 1.0);
            if ox > 0.0 {
                blend_pixel(pixels, width, height, x, y, color, ox * oy);
            }
        }
    }
}

fn fill_ellipse(canvas: &mut RgbaImage, bounds: Bounds, color: [u8; 4]) {
    let width = canvas.width();
    let height = canvas.height();
    let rx = bounds.width / 2.0;
    let ry = bounds.height / 2.0;
    if rx <= 0.5 || ry <= 0.5 || color[3] == 0 {
        return;
    }
    let cx = bounds.x + rx;
    let cy = bounds.y + ry;
    let min_x = (bounds.x.floor().max(0.0) as i32).max(0);
    let max_x = ((bounds.right().ceil() as i32) - 1).min(width as i32 - 1);
    let min_y = (bounds.y.floor().max(0.0) as i32).max(0);
    let max_y = ((bounds.bottom().ceil() as i32) - 1).min(height as i32 - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    let pixels: &mut [u8] = &mut *canvas;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let dx = (px - cx) / rx;
            let dy = (py - cy) / ry;
            let f = dx * dx + dy * dy - 1.0;
            let gx = 2.0 * dx / rx;
            let gy = 2.0 * dy / ry;
            let gradient = (gx * gx + gy * gy).sqrt();
            let coverage = if gradient <= f32::EPSILON {
                if f < 0.0 { 1.0 } else { 0.0 }
            } else {
                ((-f / gradient) + 0.5).clamp(0.0, 1.0)
            };
            if coverage > 0.0 {
                blend_pixel(pixels, width, height, x, y, color, coverage);
            }
        }
    }
}

struct TextRender<'a> {
    text: &'a str,
    position: Point,
    font_size: f32,
    color: [u8; 4],
    align: TextAlign,
    box_width: f32,
}

fn layout_glyphs<F>(scale: PxScale, font: &FontVec, text: &str, mut on_glyph: F) -> (u32, u32)
where
    F: FnMut(&OutlinedGlyph),
{
    if text.is_empty() {
        return (0, 0);
    }
    let scaled = font.as_scaled(scale);
    let mut width = 0.0_f32;
    let mut previous: Option<GlyphId> = None;
    for character in text.chars() {
        let glyph_id = scaled.glyph_id(character);
        let glyph = glyph_id.with_scale_and_position(scale, point(width, scaled.ascent()));
        width += scaled.h_advance(glyph_id);
        if let Some(outlined) = scaled.outline_glyph(glyph) {
            if let Some(previous) = previous {
                width += scaled.kern(glyph_id, previous);
            }
            previous = Some(glyph_id);
            on_glyph(&outlined);
        }
    }
    let width = width.ceil().max(0.0);
    let height = scaled.height().ceil().max(0.0);
    (1 + width as u32, height as u32)
}

fn measure_text(scale: PxScale, font: &FontVec, text: &str) -> (u32, u32) {
    layout_glyphs(scale, font, text, |_| {})
}

fn draw_text_line(
    canvas: &mut RgbaImage,
    color: [u8; 4],
    x: i32,
    y: i32,
    scale: PxScale,
    font: &FontVec,
    text: &str,
) {
    let width = canvas.width();
    let height = canvas.height();
    layout_glyphs(scale, font, text, |glyph| {
        let bounds = glyph.px_bounds();
        let x_shift = x.saturating_add(bounds.min.x.round() as i32);
        let y_shift = y.saturating_add(bounds.min.y.round() as i32);
        let pixels: &mut [u8] = &mut *canvas;
        glyph.draw(|gx, gy, coverage| {
            let image_x = (gx as i32).saturating_add(x_shift);
            let image_y = (gy as i32).saturating_add(y_shift);
            if image_x >= 0 && image_y >= 0 && image_x < width as i32 && image_y < height as i32 {
                blend_pixel(
                    pixels,
                    width,
                    height,
                    image_x,
                    image_y,
                    color,
                    coverage.clamp(0.0, 1.0),
                );
            }
        });
    });
}

fn draw_text(canvas: &mut RgbaImage, render: TextRender<'_>, font: &FontVec) {
    let scale = PxScale::from(render.font_size);
    let line_height = (render.font_size * 1.25).ceil().max(1.0);
    let color = render.color;
    for (index, line) in render.text.split('\n').enumerate() {
        let (line_width, _) = measure_text(scale, font, line);
        let offset = match render.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => ((render.box_width - line_width as f32) / 2.0).max(0.0),
            TextAlign::Right => (render.box_width - line_width as f32).max(0.0),
        };
        let x = (render.position.x + offset).round() as i32;
        let y = (render.position.y + index as f32 * line_height).round() as i32;
        draw_text_line(canvas, color, x, y, scale, font, line);
    }
}

pub(crate) fn text_bounds(text: &str, font_size: f32, font: &FontVec) -> (u32, u32) {
    if text.is_empty() {
        return (0, 0);
    }
    let scale = PxScale::from(font_size);
    let line_height = (font_size * 1.25).ceil().max(1.0) as u32;
    let mut width = 0u32;
    let mut lines = 0u32;
    for line in text.split('\n') {
        lines = lines.saturating_add(1);
        let (line_width, _) = measure_text(scale, font, line);
        width = width.max(line_width);
    }
    (
        width.max(1),
        line_height.saturating_mul(lines.max(1)).max(1),
    )
}

pub(crate) fn apply_privacy_effect(
    canvas: &mut RgbaImage,
    annotation: &Annotation,
) -> Result<(), String> {
    let (bounds, strength) = match &annotation.kind {
        AnnotationKind::Blur {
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
        } => (
            Bounds {
                x: *x,
                y: *y,
                width: *width,
                height: *height,
            },
            annotation.style.effect_strength,
        ),
        _ => return Ok(()),
    };
    let image_width = canvas.width();
    let image_height = canvas.height();
    let rotated = annotation.rotation.abs() > 1e-4;
    let region = if rotated {
        rotated_bounds_aabb(bounds, annotation.rotation)
    } else {
        bounds
    };
    let x0 = region.x.floor().clamp(0.0, image_width as f32) as u32;
    let y0 = region.y.floor().clamp(0.0, image_height as f32) as u32;
    let x1 = region.right().ceil().clamp(0.0, image_width as f32) as u32;
    let y1 = region.bottom().ceil().clamp(0.0, image_height as f32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return Ok(());
    }
    match &annotation.kind {
        AnnotationKind::Blur { .. } => {
            let radius = strength.round().clamp(1.0, 64.0) as u32;
            if rotated {
                let mut effect = copy_region(canvas, x0, y0, x1, y1);
                let effect_width = effect.width();
                let effect_height = effect.height();
                apply_blur(&mut effect, 0, 0, effect_width, effect_height, radius);
                blend_rotated_privacy(canvas, &effect, bounds, annotation.rotation, x0, y0);
            } else {
                apply_blur(canvas, x0, y0, x1, y1, radius);
            }
        }
        AnnotationKind::Pixelate { .. } => {
            let block = strength.round().clamp(2.0, 128.0) as u32;
            if rotated {
                let mut effect = copy_region(canvas, x0, y0, x1, y1);
                let effect_width = effect.width();
                let effect_height = effect.height();
                apply_pixelate(&mut effect, 0, 0, effect_width, effect_height, block);
                blend_rotated_privacy(canvas, &effect, bounds, annotation.rotation, x0, y0);
            } else {
                apply_pixelate(canvas, x0, y0, x1, y1, block);
            }
        }
        _ => {}
    }
    Ok(())
}

fn rotated_bounds_aabb(bounds: Bounds, rotation: f32) -> Bounds {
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
    ];
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for corner in corners {
        let point = rotate_point(corner, center, rotation);
        min_x = min_x.min(point.x);
        min_y = min_y.min(point.y);
        max_x = max_x.max(point.x);
        max_y = max_y.max(point.y);
    }
    Bounds {
        x: min_x,
        y: min_y,
        width: (max_x - min_x).max(0.0),
        height: (max_y - min_y).max(0.0),
    }
}

fn copy_region(canvas: &RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> RgbaImage {
    let width = x1 - x0;
    let height = y1 - y0;
    let mut effect = RgbaImage::new(width, height);
    let row_bytes = (width * 4) as usize;
    let canvas_width = canvas.width();
    let source = canvas.as_raw();
    let effect_pixels: &mut [u8] = effect.as_mut();
    for row in 0..height {
        let start = (((y0 + row) * canvas_width + x0) * 4) as usize;
        let dest = (row * width * 4) as usize;
        effect_pixels[dest..dest + row_bytes].copy_from_slice(&source[start..start + row_bytes]);
    }
    effect
}

fn blend_rotated_privacy(
    target: &mut RgbaImage,
    effect: &RgbaImage,
    bounds: Bounds,
    rotation: f32,
    x0: u32,
    y0: u32,
) {
    let center = bounds.center();
    let width = target.width();
    let effect_width = effect.width();
    let x1 = x0 + effect.width();
    let y1 = y0 + effect.height();
    let pixels: &mut [u8] = &mut *target;
    let effect_pixels = effect.as_raw();
    for y in y0..y1 {
        for x in x0..x1 {
            let point = Point {
                x: x as f32 + 0.5,
                y: y as f32 + 0.5,
            };
            let local = rotate_point(point, center, -rotation);
            let distance = (local.x - bounds.x)
                .min(bounds.right() - local.x)
                .min(local.y - bounds.y)
                .min(bounds.bottom() - local.y);
            let coverage = (distance + 0.5).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let index = ((y * width + x) * 4) as usize;
            let effect_index = (((y - y0) * effect_width + (x - x0)) * 4) as usize;
            for channel in 0..4 {
                let source = f32::from(effect_pixels[effect_index + channel]);
                let dest = f32::from(pixels[index + channel]);
                pixels[index + channel] = (dest + (source - dest) * coverage)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn apply_pixelate(canvas: &mut RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32, block: u32) {
    let width = canvas.width();
    let pixels: &mut [u8] = &mut *canvas;
    let mut block_y = y0;
    while block_y < y1 {
        let next_y = (block_y + block).min(y1);
        let mut block_x = x0;
        while block_x < x1 {
            let next_x = (block_x + block).min(x1);
            let mut sum = [0u64; 4];
            let mut count = 0u64;
            for y in block_y..next_y {
                for x in block_x..next_x {
                    let index = ((y * width + x) * 4) as usize;
                    for channel in 0..4 {
                        sum[channel] += u64::from(pixels[index + channel]);
                    }
                    count += 1;
                }
            }
            let count = count.max(1);
            let average = [
                (sum[0] / count) as u8,
                (sum[1] / count) as u8,
                (sum[2] / count) as u8,
                (sum[3] / count) as u8,
            ];
            for y in block_y..next_y {
                for x in block_x..next_x {
                    let index = ((y * width + x) * 4) as usize;
                    pixels[index..index + 4].copy_from_slice(&average);
                }
            }
            block_x = next_x;
        }
        block_y = next_y;
    }
}

fn apply_blur(canvas: &mut RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32, radius: u32) {
    let width = canvas.width();
    let region_width = (x1 - x0) as usize;
    let region_height = (y1 - y0) as usize;
    let mut region = vec![0u8; region_width * region_height * 4];
    let pixels: &mut [u8] = &mut *canvas;
    for row in 0..region_height {
        let source_start = (((y0 as usize + row) * width as usize) + x0 as usize) * 4;
        let dest_start = row * region_width * 4;
        region[dest_start..dest_start + region_width * 4]
            .copy_from_slice(&pixels[source_start..source_start + region_width * 4]);
    }

    let mut horizontal = vec![0u8; region.len()];
    let radius_i = i64::from(radius);
    let window = radius * 2 + 1;

    for row in 0..region_height {
        let row_start = row * region_width * 4;
        let last_x = region_width as i64 - 1;
        let mut sum = [0u32; 4];
        for offset in -radius_i..=radius_i {
            let sx = offset.clamp(0, last_x) as usize;
            let index = row_start + sx * 4;
            for channel in 0..4 {
                sum[channel] += u32::from(region[index + channel]);
            }
        }
        for x in 0..region_width {
            let dest = row_start + x * 4;
            for channel in 0..4 {
                horizontal[dest + channel] = (sum[channel] / window) as u8;
            }
            if x + 1 < region_width {
                let remove_offset = x as i64 - radius_i;
                let add_offset = x as i64 + radius_i + 1;
                let remove_index = row_start + (remove_offset.clamp(0, last_x) as usize) * 4;
                let add_index = row_start + (add_offset.clamp(0, last_x) as usize) * 4;
                for channel in 0..4 {
                    sum[channel] -= u32::from(region[remove_index + channel]);
                    sum[channel] += u32::from(region[add_index + channel]);
                }
            }
        }
    }

    let last_y = region_height as i64 - 1;
    let mut sums = vec![[0u32; 4]; region_width];
    for offset in -radius_i..=radius_i {
        let sy = offset.clamp(0, last_y) as usize;
        let row_start = sy * region_width * 4;
        for (x, sum) in sums.iter_mut().enumerate() {
            let index = row_start + x * 4;
            for channel in 0..4 {
                sum[channel] += u32::from(horizontal[index + channel]);
            }
        }
    }
    for y in 0..region_height {
        let dest_row_abs = y0 as usize + y;
        for (x, sum) in sums.iter().enumerate() {
            let dest_index = (dest_row_abs * width as usize + (x0 as usize + x)) * 4;
            for channel in 0..4 {
                pixels[dest_index + channel] = (sum[channel] / window) as u8;
            }
        }
        if y + 1 < region_height {
            let remove_offset = y as i64 - radius_i;
            let add_offset = y as i64 + radius_i + 1;
            let remove_row = (remove_offset.clamp(0, last_y) as usize) * region_width * 4;
            let add_row = (add_offset.clamp(0, last_y) as usize) * region_width * 4;
            for (x, sum) in sums.iter_mut().enumerate() {
                let remove_index = remove_row + x * 4;
                let add_index = add_row + x * 4;
                for channel in 0..4 {
                    sum[channel] -= u32::from(horizontal[remove_index + channel]);
                    sum[channel] += u32::from(horizontal[add_index + channel]);
                }
            }
        }
    }
}

pub(crate) fn draw_preview_outline(canvas: &mut RgbaImage, preview: &PreviewShape, color: [u8; 4]) {
    let stroke_width = 2.0;
    match preview {
        PreviewShape::Rectangle { bounds }
        | PreviewShape::Crop { bounds }
        | PreviewShape::Blur { bounds }
        | PreviewShape::Pixelate { bounds } => {
            draw_rect_outline(canvas, *bounds, stroke_width, color);
        }
        PreviewShape::Ellipse { bounds } => {
            draw_ellipse_outline(canvas, *bounds, stroke_width, color);
        }
        PreviewShape::Arrow { start, end } => {
            draw_arrow(canvas, *start, *end, stroke_width, color);
        }
        PreviewShape::Line { start, end } => {
            let width = canvas.width();
            let height = canvas.height();
            let pixels: &mut [u8] = &mut *canvas;
            draw_segment(pixels, width, height, *start, *end, stroke_width, color);
        }
        PreviewShape::Freehand { points } => {
            draw_polyline(canvas, points, stroke_width, color);
        }
    }
}

pub(crate) fn draw_rect_outline(
    canvas: &mut RgbaImage,
    bounds: Bounds,
    stroke_width: f32,
    color: [u8; 4],
) {
    let x0 = bounds.x;
    let y0 = bounds.y;
    let x1 = bounds.x + bounds.width;
    let y1 = bounds.y + bounds.height;
    let width = canvas.width();
    let height = canvas.height();
    let pixels: &mut [u8] = &mut *canvas;
    draw_segment(
        pixels,
        width,
        height,
        Point { x: x0, y: y0 },
        Point { x: x1, y: y0 },
        stroke_width,
        color,
    );
    draw_segment(
        pixels,
        width,
        height,
        Point { x: x1, y: y0 },
        Point { x: x1, y: y1 },
        stroke_width,
        color,
    );
    draw_segment(
        pixels,
        width,
        height,
        Point { x: x1, y: y1 },
        Point { x: x0, y: y1 },
        stroke_width,
        color,
    );
    draw_segment(
        pixels,
        width,
        height,
        Point { x: x0, y: y1 },
        Point { x: x0, y: y0 },
        stroke_width,
        color,
    );
}

pub(crate) fn draw_ellipse_outline(
    canvas: &mut RgbaImage,
    bounds: Bounds,
    stroke_width: f32,
    color: [u8; 4],
) {
    let width = canvas.width();
    let height = canvas.height();
    let rx = bounds.width / 2.0;
    let ry = bounds.height / 2.0;
    if rx <= 0.5 || ry <= 0.5 {
        return;
    }
    let cx = bounds.x + rx;
    let cy = bounds.y + ry;
    let half = stroke_width.max(1.0) / 2.0;
    let pad = half + 1.0;
    let min_x = ((bounds.x - pad).floor() as i32).max(0);
    let max_x = ((bounds.x + bounds.width + pad).ceil() as i32).min(width as i32 - 1);
    let min_y = ((bounds.y - pad).floor() as i32).max(0);
    let max_y = ((bounds.y + bounds.height + pad).ceil() as i32).min(height as i32 - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    let pixels: &mut [u8] = &mut *canvas;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let dx = (px - cx) / rx;
            let dy = (py - cy) / ry;
            let f = dx * dx + dy * dy - 1.0;
            let gx = 2.0 * dx / rx;
            let gy = 2.0 * dy / ry;
            let gradient = (gx * gx + gy * gy).sqrt();
            if gradient <= f32::EPSILON {
                continue;
            }
            let distance = f.abs() / gradient;
            let coverage = (half + 0.5 - distance).clamp(0.0, 1.0);
            if coverage > 0.0 {
                blend_pixel(pixels, width, height, x, y, color, coverage);
            }
        }
    }
}

pub(crate) fn draw_arrow(
    canvas: &mut RgbaImage,
    start: Point,
    end: Point,
    stroke_width: f32,
    color: [u8; 4],
) {
    let width = canvas.width();
    let height = canvas.height();
    let pixels: &mut [u8] = &mut *canvas;
    draw_segment(pixels, width, height, start, end, stroke_width, color);

    let dx = start.x - end.x;
    let dy = start.y - end.y;
    let length = (dx * dx + dy * dy).sqrt();
    if length <= f32::EPSILON {
        return;
    }
    let unit_x = dx / length;
    let unit_y = dy / length;
    let head_length = (stroke_width * 4.0).max(12.0).min(length * 0.6);
    let angle = 0.5_f32;
    let (sin, cos) = angle.sin_cos();
    let left = Point {
        x: end.x + (unit_x * cos - unit_y * sin) * head_length,
        y: end.y + (unit_x * sin + unit_y * cos) * head_length,
    };
    let right = Point {
        x: end.x + (unit_x * cos + unit_y * sin) * head_length,
        y: end.y + (-unit_x * sin + unit_y * cos) * head_length,
    };
    draw_segment(pixels, width, height, end, left, stroke_width, color);
    draw_segment(pixels, width, height, end, right, stroke_width, color);
}

pub(crate) fn draw_polyline(
    canvas: &mut RgbaImage,
    points: &[Point],
    stroke_width: f32,
    color: [u8; 4],
) {
    if points.is_empty() {
        return;
    }
    let width = canvas.width();
    let height = canvas.height();
    let pixels: &mut [u8] = &mut *canvas;
    if points.len() == 1 {
        let point = points[0];
        draw_segment(pixels, width, height, point, point, stroke_width, color);
        return;
    }
    for pair in points.windows(2) {
        draw_segment(pixels, width, height, pair[0], pair[1], stroke_width, color);
    }
}

pub(crate) fn draw_segment(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    start: Point,
    end: Point,
    stroke_width: f32,
    color: [u8; 4],
) {
    let half = stroke_width.max(1.0) / 2.0;
    let pad = half + 1.0;
    let min_x = ((start.x.min(end.x) - pad).floor() as i32).max(0);
    let max_x = ((start.x.max(end.x) + pad).ceil() as i32).min(width as i32 - 1);
    let min_y = ((start.y.min(end.y) - pad).floor() as i32).max(0);
    let max_y = ((start.y.max(end.y) + pad).ceil() as i32).min(height as i32 - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let segment_x = end.x - start.x;
    let segment_y = end.y - start.y;
    let segment_len_sq = segment_x * segment_x + segment_y * segment_y;

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let distance = if segment_len_sq <= f32::EPSILON {
                ((px - start.x).powi(2) + (py - start.y).powi(2)).sqrt()
            } else {
                let t = (((px - start.x) * segment_x + (py - start.y) * segment_y)
                    / segment_len_sq)
                    .clamp(0.0, 1.0);
                let proj_x = start.x + t * segment_x;
                let proj_y = start.y + t * segment_y;
                ((px - proj_x).powi(2) + (py - proj_y).powi(2)).sqrt()
            };
            let coverage = (half + 0.5 - distance).clamp(0.0, 1.0);
            if coverage > 0.0 {
                blend_pixel(pixels, width, height, x, y, color, coverage);
            }
        }
    }
}

fn blend_pixel(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    color: [u8; 4],
    coverage: f32,
) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return;
    }
    let sa = coverage.clamp(0.0, 1.0) * (f32::from(color[3]) / 255.0);
    if sa <= 0.0 {
        return;
    }
    let index = ((y as u32 * width + x as u32) * 4) as usize;
    if index + 3 >= pixels.len() {
        return;
    }
    let da = f32::from(pixels[index + 3]) / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        return;
    }
    for channel in 0..3 {
        let src = f32::from(color[channel]) / 255.0;
        let dst = f32::from(pixels[index + channel]) / 255.0;
        let out = (src * sa + dst * da * (1.0 - sa)) / out_a;
        pixels[index + channel] = (out * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    pixels[index + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn test_font() -> FontVec {
        const CANDIDATES: &[&str] = &[
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        ];
        let path = CANDIDATES
            .iter()
            .find(|candidate| std::path::Path::new(candidate).is_file())
            .unwrap_or_else(|| panic!("DejaVuSans.ttf not found; checked {CANDIDATES:?}"));
        let bytes = std::fs::read(path)
            .unwrap_or_else(|error| panic!("failed to read font {path}: {error}"));
        FontVec::try_from_vec(bytes)
            .unwrap_or_else(|error| panic!("failed to parse font {path}: {error}"))
    }

    #[test]
    fn empty_text_has_zero_metrics() {
        let font = test_font();
        assert_eq!(text_bounds("", 28.0, &font), (0, 0));
        assert_eq!(measure_text(PxScale::from(28.0), &font, ""), (0, 0));
        assert_eq!(text_bounds("A", 28.0, &font).1, 35);
        assert_eq!(text_bounds("A\nB", 28.0, &font).1, 70);
    }

    #[test]
    fn multiline_text_alignment_draws_in_expected_columns() {
        let font = test_font();
        let render_for = |align: TextAlign| -> RgbaImage {
            let mut canvas = RgbaImage::from_pixel(220, 90, Rgba([0, 0, 0, 255]));
            draw_text(
                &mut canvas,
                TextRender {
                    text: "Hi\nThere",
                    position: Point { x: 10.0, y: 5.0 },
                    font_size: 28.0,
                    color: [255, 255, 255, 255],
                    align,
                    box_width: 200.0,
                },
                &font,
            );
            canvas
        };
        let left = render_for(TextAlign::Left);
        let center = render_for(TextAlign::Center);
        let right = render_for(TextAlign::Right);
        let min_x = |image: &RgbaImage| {
            image
                .enumerate_pixels()
                .filter(|(_, _, pixel)| pixel[0] > 0)
                .map(|(x, _, _)| x)
                .min()
        };
        let left_x = min_x(&left).expect("left ink");
        let center_x = min_x(&center).expect("center ink");
        let right_x = min_x(&right).expect("right ink");
        assert!(
            left_x < center_x && center_x < right_x,
            "{left_x} {center_x} {right_x}"
        );
        let has_ink = |image: &RgbaImage, y0: u32, y1: u32| {
            image
                .enumerate_pixels()
                .any(|(_, y, pixel)| y >= y0 && y < y1 && pixel[0] > 10)
        };
        assert!(has_ink(&left, 0, 40), "first line rendered");
        assert!(has_ink(&left, 40, 90), "second line rendered");
    }

    #[test]
    fn non_ascii_cjk_and_missing_glyphs_do_not_panic() {
        let font = test_font();
        for text in ["café", "你好世界", "🙂", "A\u{200b}B"] {
            let (width, height) = text_bounds(text, 24.0, &font);
            assert!(width >= 1 && height >= 1, "{text:?}");
            let mut canvas = RgbaImage::from_pixel(40, 40, Rgba([0, 0, 0, 255]));
            draw_text(
                &mut canvas,
                TextRender {
                    text,
                    position: Point { x: 2.0, y: 2.0 },
                    font_size: 24.0,
                    color: [255, 255, 255, 255],
                    align: TextAlign::Left,
                    box_width: 36.0,
                },
                &font,
            );
        }
    }

    #[test]
    fn text_rendering_blends_antialiased_pixels() {
        let font = test_font();
        let mut canvas = RgbaImage::from_pixel(160, 70, Rgba([0, 0, 0, 255]));
        draw_text(
            &mut canvas,
            TextRender {
                text: "Hello",
                position: Point { x: 4.0, y: 4.0 },
                font_size: 32.0,
                color: [255, 255, 255, 255],
                align: TextAlign::Left,
                box_width: 150.0,
            },
            &font,
        );
        let ink_count = canvas
            .pixels()
            .filter(|pixel| pixel[0] > 0 || pixel[1] > 0 || pixel[2] > 0)
            .count();
        assert!(ink_count > 20, "expected rendered glyph pixels");
        assert!(canvas.pixels().all(|pixel| pixel[3] == 255));
        assert!(
            canvas.pixels().any(|pixel| pixel[0] > 0 && pixel[0] < 255),
            "expected antialiased edge coverage"
        );
    }

    fn naive_blur(canvas: &mut RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32, radius: u32) {
        let width = canvas.width();
        let region_width = (x1 - x0) as usize;
        let region_height = (y1 - y0) as usize;
        let mut region = vec![0u8; region_width * region_height * 4];
        let pixels: &mut [u8] = &mut *canvas;
        for row in 0..region_height {
            let source_start = (((y0 as usize + row) * width as usize) + x0 as usize) * 4;
            let dest_start = row * region_width * 4;
            region[dest_start..dest_start + region_width * 4]
                .copy_from_slice(&pixels[source_start..source_start + region_width * 4]);
        }
        let mut horizontal = vec![0u8; region.len()];
        let radius_i = radius as i64;
        let window = (radius_i * 2 + 1) as u32;
        for row in 0..region_height {
            let row_start = row * region_width * 4;
            for x in 0..region_width {
                let mut sum = [0u32; 4];
                for offset in -radius_i..=radius_i {
                    let sx = (x as i64 + offset).clamp(0, region_width as i64 - 1) as usize;
                    let index = row_start + sx * 4;
                    for channel in 0..4 {
                        sum[channel] += u32::from(region[index + channel]);
                    }
                }
                let dest = row_start + x * 4;
                for channel in 0..4 {
                    horizontal[dest + channel] = (sum[channel] / window) as u8;
                }
            }
        }
        for y in 0..region_height {
            for x in 0..region_width {
                let mut sum = [0u32; 4];
                for offset in -radius_i..=radius_i {
                    let sy = (y as i64 + offset).clamp(0, region_height as i64 - 1) as usize;
                    let index = (sy * region_width + x) * 4;
                    for channel in 0..4 {
                        sum[channel] += u32::from(horizontal[index + channel]);
                    }
                }
                let dest_row_abs = y0 as usize + y;
                let dest_index = (dest_row_abs * width as usize + (x0 as usize + x)) * 4;
                for channel in 0..4 {
                    pixels[dest_index + channel] = (sum[channel] / window) as u8;
                }
            }
        }
    }

    #[test]
    fn separable_blur_matches_naive_reference_exactly() {
        let cases = [
            (1u32, 1u32, 0u32, 0u32, 1u32, 1u32),
            (13, 9, 0, 0, 13, 9),
            (19, 14, 3, 2, 17, 11),
            (29, 7, 0, 0, 29, 7),
        ];
        for (width, height, x0, y0, x1, y1) in cases {
            let mut original = RgbaImage::new(width, height);
            for y in 0..height {
                for x in 0..width {
                    let pixel = [
                        ((x * 37 + y * 17) % 256) as u8,
                        ((x * 11 + y * 53 + 7) % 256) as u8,
                        ((x * 97 + y * 3 + 19) % 256) as u8,
                        40 + ((x + y) * 29 % 216) as u8,
                    ];
                    original.put_pixel(x, y, Rgba(pixel));
                }
            }
            for radius in 1..=64 {
                let mut expected = original.clone();
                naive_blur(&mut expected, x0, y0, x1, y1, radius);
                let mut actual = original.clone();
                apply_blur(&mut actual, x0, y0, x1, y1, radius);
                assert_eq!(
                    actual.as_raw(),
                    expected.as_raw(),
                    "mismatch for size {width}x{height}, region {x0},{y0}-{x1},{y1}, radius {radius}"
                );
            }
        }
    }
}
