//! Native Wayland screenshot capture.
//!
//! The engine talks directly to the Wayland compositor through `wlr-capture`
//! (`ext-image-copy-capture-v1` when available, `zwlr-screencopy-v1` as the
//! compatibility fallback). No screenshot executable or shell is involved.
//!
//! Output geometry comes from the compositor's logical layout (`xdg-output`
//! when available), while frames are captured at their native physical pixel
//! resolution. Multi-output desktop captures are composed in the actual logical
//! layout, scaling mixed-resolution outputs to logical points and preserving
//! monitor positions, gaps, rotations, and negative coordinates.

use lugsnap_core::application::{CaptureError, ScreenCapture};
use lugsnap_core::domain::{
    CaptureTarget, CapturedScreenshot, EncodedImage, ImageFormat, RasterImage,
};
use lugsnap_io::image::{MAX_IMAGE_DIMENSION, MAX_IMAGE_PIXELS};

use crate::wayland::WaylandSession;
use wayland_client::protocol::wl_output::Transform;
use wlr_capture::wl::{CapturedImage, Client, Frame, Output};

/// Time budget for one output frame.
const CAPTURE_BUDGET: std::time::Duration = std::time::Duration::from_secs(2);

/// Summary of a capturable Wayland output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputSummary {
    /// Connector name such as `DP-1` or `HDMI-A-1`.
    pub name: String,
    /// Left edge in global logical coordinates.
    pub logical_x: i32,
    /// Top edge in global logical coordinates.
    pub logical_y: i32,
    /// Logical width in points.
    pub logical_width: i32,
    /// Logical height in points.
    pub logical_height: i32,
    /// Native capture width in physical pixels (orientation-normalized).
    pub capture_width: u32,
    /// Native capture height in physical pixels (orientation-normalized).
    pub capture_height: u32,
    /// Declared integer output scale.
    pub scale: i32,
    /// Output transform (`normal`, `90`, `180`, `270`, `flipped`, ...).
    pub transform: String,
}

/// Protocol and output information advertised by the current compositor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureProbe {
    /// Selected capture protocol interface name.
    pub protocol: String,
    /// Advertised outputs.
    pub outputs: Vec<OutputSummary>,
}

/// Captures screenshots on a wlroots-compatible Wayland session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaylandCapture {
    include_cursor: bool,
    capture_all_outputs: bool,
    preferred_output: Option<String>,
}

impl Default for WaylandCapture {
    fn default() -> Self {
        Self {
            include_cursor: true,
            capture_all_outputs: true,
            preferred_output: None,
        }
    }
}

impl WaylandCapture {
    /// Creates a capture adapter with cursor inclusion and all-output capture on
    /// by default.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets whether the compositor should paint the cursor into captured frames.
    pub fn with_include_cursor(mut self, include: bool) -> Self {
        self.include_cursor = include;
        self
    }

    /// Sets whether desktop capture composes every output or a single configured
    /// output.
    pub fn with_capture_all_outputs(mut self, capture_all: bool) -> Self {
        self.capture_all_outputs = capture_all;
        self
    }

    /// Sets the output used when all-output capture is disabled.
    pub fn with_preferred_output(mut self, output: Option<String>) -> Self {
        self.preferred_output = output;
        self
    }

    /// Connects to the compositor and reports the protocol and outputs that would
    /// be used for capture.
    pub fn probe() -> Result<CaptureProbe, CaptureError> {
        WaylandSession::detect()
            .map_err(|error| CaptureError::UnsupportedSession(error.to_string()))?;
        let mut backend = WlrBackend::connect(false)?;
        backend.probe()
    }
}

impl WaylandCapture {
    fn capture_with<B: CaptureBackend>(
        &self,
        backend: &mut B,
        target: &CaptureTarget,
    ) -> Result<CapturedScreenshot, CaptureError> {
        let outputs = backend.outputs()?;
        if outputs.is_empty() {
            return Err(CaptureError::NoOutputs);
        }

        let raster = match target {
            CaptureTarget::Monitor(monitor) => {
                if !outputs
                    .iter()
                    .any(|output| output.summary.name == monitor.as_str())
                {
                    return Err(CaptureError::OutputNotFound(monitor.to_string()));
                }
                capture_one(backend, monitor.as_str())?
            }
            CaptureTarget::Desktop => {
                if self.capture_all_outputs {
                    if outputs.len() == 1 {
                        capture_one(backend, &outputs[0].summary.name)?
                    } else {
                        let mut frames = Vec::with_capacity(outputs.len());
                        for output in &outputs {
                            frames.push(backend.capture_output(&output.summary.name)?);
                        }
                        compose_outputs(&frames)?
                    }
                } else {
                    let selected = match self.preferred_output.as_deref() {
                        Some(preferred) => {
                            if !outputs
                                .iter()
                                .any(|output| output.summary.name == preferred)
                            {
                                return Err(CaptureError::OutputNotFound(preferred.to_owned()));
                            }
                            preferred.to_owned()
                        }
                        None if outputs.len() == 1 => outputs[0].summary.name.clone(),
                        None => {
                            let mut names: Vec<&str> = outputs
                                .iter()
                                .map(|output| output.summary.name.as_str())
                                .collect();
                            names.sort_unstable();
                            return Err(CaptureError::MultipleOutputs(names.join(", ")));
                        }
                    };
                    capture_one(backend, &selected)?
                }
            }
        };

        validate_capture_dimensions(raster.width(), raster.height())?;
        // P6 PPM is an uncompressed transport format: capture-only paths
        // convert it to PNG once when exporting/copying, while the editor can
        // decode it without paying a PNG encode+decode round trip.
        let ppm = lugsnap_io::image::encode_ppm(&raster).map_err(|error| {
            CaptureError::Failed(format!(
                "failed to encode captured screenshot as PPM: {error}"
            ))
        })?;
        let encoded = EncodedImage::new(ImageFormat::Ppm, ppm)
            .map_err(|error| CaptureError::InvalidOutput(error.to_string()))?;
        Ok(CapturedScreenshot::new(encoded))
    }
}

impl ScreenCapture for WaylandCapture {
    fn capture(&self, target: &CaptureTarget) -> Result<CapturedScreenshot, CaptureError> {
        WaylandSession::detect()
            .map_err(|error| CaptureError::UnsupportedSession(error.to_string()))?;
        let mut backend = WlrBackend::connect(self.include_cursor)?;
        self.capture_with(&mut backend, target)
    }
}

fn capture_one<B: CaptureBackend>(
    backend: &mut B,
    name: &str,
) -> Result<RasterImage, CaptureError> {
    let frame = backend.capture_output(name)?;
    Ok(frame.image)
}

/// Metadata for one output, independent of Wayland protocol objects.
#[derive(Debug, Clone, PartialEq, Eq)]
struct OutputInfo {
    summary: OutputSummary,
}

impl OutputInfo {
    fn logical_rect(&self) -> LogicalRect {
        LogicalRect {
            x: self.summary.logical_x,
            y: self.summary.logical_y,
            width: self.summary.logical_width,
            height: self.summary.logical_height,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OutputFrame {
    info: OutputInfo,
    image: RasterImage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LogicalRect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl LogicalRect {
    fn right(self) -> i32 {
        self.x.saturating_add(self.width)
    }

    fn bottom(self) -> i32 {
        self.y.saturating_add(self.height)
    }

    fn intersect(self, other: Self) -> Option<Self> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        (x1 > x0 && y1 > y0).then_some(Self {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        })
    }
}

trait CaptureBackend {
    fn probe(&mut self) -> Result<CaptureProbe, CaptureError>;
    fn outputs(&mut self) -> Result<Vec<OutputInfo>, CaptureError>;
    fn capture_output(&mut self, name: &str) -> Result<OutputFrame, CaptureError>;
}

struct WlrBackend {
    client: Client,
}

impl WlrBackend {
    fn connect(include_cursor: bool) -> Result<Self, CaptureError> {
        let mut client = Client::connect().map_err(map_wlr_error)?;
        client.set_paint_cursors(include_cursor);
        Ok(Self { client })
    }

    fn info_for(output: &Output) -> OutputInfo {
        let (logical_width, logical_height) = output.logical_size();
        let (capture_width, capture_height) = output.capture_size();
        OutputInfo {
            summary: OutputSummary {
                name: output.name.clone(),
                logical_x: output.logical_x,
                logical_y: output.logical_y,
                logical_width,
                logical_height,
                capture_width: capture_width.max(0) as u32,
                capture_height: capture_height.max(0) as u32,
                scale: output.scale,
                transform: transform_name(output.transform).to_owned(),
            },
        }
    }
}

impl CaptureBackend for WlrBackend {
    fn probe(&mut self) -> Result<CaptureProbe, CaptureError> {
        let protocol = self.client.protocol().interface().to_owned();
        let outputs = self
            .client
            .outputs()
            .iter()
            .map(|output| Self::info_for(output).summary)
            .collect();
        Ok(CaptureProbe { protocol, outputs })
    }

    fn outputs(&mut self) -> Result<Vec<OutputInfo>, CaptureError> {
        Ok(self.client.outputs().iter().map(Self::info_for).collect())
    }

    fn capture_output(&mut self, name: &str) -> Result<OutputFrame, CaptureError> {
        let output = self
            .client
            .outputs()
            .iter()
            .find(|output| output.name == name)
            .cloned()
            .ok_or_else(|| CaptureError::OutputNotFound(name.to_owned()))?;
        let info = Self::info_for(&output);
        let frame = self
            .client
            .capture_output_once(&output, CAPTURE_BUDGET)
            .map_err(map_wlr_error)?;
        let image = frame_to_raster(frame)?;
        Ok(OutputFrame { info, image })
    }
}

fn frame_to_raster(frame: Frame) -> Result<RasterImage, CaptureError> {
    match frame {
        Frame::Shm(image) => captured_image_to_raster(image),
        Frame::Dmabuf(_) => Err(CaptureError::InvalidOutput(
            "compositor returned a dma-buf frame while native capture is configured for shm"
                .to_owned(),
        )),
    }
}

fn captured_image_to_raster(image: CapturedImage) -> Result<RasterImage, CaptureError> {
    RasterImage::new(image.width, image.height, image.rgba)
        .map_err(|error| CaptureError::InvalidOutput(error.to_string()))
}

fn transform_name(transform: Transform) -> &'static str {
    match transform {
        Transform::Normal => "normal",
        Transform::_90 => "90",
        Transform::_180 => "180",
        Transform::_270 => "270",
        Transform::Flipped => "flipped",
        Transform::Flipped90 => "flipped-90",
        Transform::Flipped180 => "flipped-180",
        Transform::Flipped270 => "flipped-270",
        _ => "unknown",
    }
}

fn map_wlr_error(error: wlr_capture::CaptureError) -> CaptureError {
    use wlr_capture::CaptureError as WlrError;
    match error {
        WlrError::NoOutputs => CaptureError::NoOutputs,
        WlrError::OutputNotFound(name) => CaptureError::OutputNotFound(name),
        WlrError::CaptureTimeout => CaptureError::Timeout,
        WlrError::Backend { context, source } => {
            let detail = source.map(|cause| cause.to_string()).unwrap_or_default();
            let full = if detail.is_empty() {
                context
            } else {
                format!("{context}: {detail}")
            };
            if full.contains("no capture protocol") || full.contains("ext_image_copy_capture") {
                CaptureError::MissingProtocol(format!(
                    "{full}. lugsnap requires ext-image-copy-capture-v1 (wlroots >= 0.20 / Sway >= 1.12) or zwlr-screencopy-v1; use a wlroots-compatible Wayland compositor that exposes one of them"
                ))
            } else {
                CaptureError::Failed(full)
            }
        }
        other => CaptureError::Failed(other.to_string()),
    }
}

/// Composes captured output frames into one raster image.
///
/// A single output keeps its native capture resolution. Multiple outputs are
/// composed on a shared logical-point canvas covering the bounding box of every
/// output in layout coordinates: each frame is cropped/scaled to its logical
/// intersection and placed at its real position. Uncovered gaps (for example an
/// L-shaped layout) are filled opaque black.
fn validate_capture_dimensions(width: u32, height: u32) -> Result<(), CaptureError> {
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if width == 0
        || height == 0
        || width > MAX_IMAGE_DIMENSION
        || height > MAX_IMAGE_DIMENSION
        || pixels > MAX_IMAGE_PIXELS
    {
        return Err(CaptureError::InvalidOutput(format!(
            "captured image {width}x{height} exceeds the editor limits ({MAX_IMAGE_DIMENSION}px per side, {MAX_IMAGE_PIXELS} pixels)"
        )));
    }
    Ok(())
}

fn compose_outputs(frames: &[OutputFrame]) -> Result<RasterImage, CaptureError> {
    if frames.is_empty() {
        return Err(CaptureError::NoOutputs);
    }
    if frames.len() == 1 {
        validate_capture_dimensions(frames[0].image.width(), frames[0].image.height())?;
        return Ok(frames[0].image.clone());
    }

    let mut left = i32::MAX;
    let mut top = i32::MAX;
    let mut right = i32::MIN;
    let mut bottom = i32::MIN;
    for frame in frames {
        let rect = frame.info.logical_rect();
        if rect.width <= 0 || rect.height <= 0 {
            return Err(CaptureError::InvalidOutput(format!(
                "output `{}` reported a non-positive logical size {}x{}",
                frame.info.summary.name, rect.width, rect.height
            )));
        }
        left = left.min(rect.x);
        top = top.min(rect.y);
        right = right.max(rect.right());
        bottom = bottom.max(rect.bottom());
    }
    let desktop_width_i64 = i64::from(right) - i64::from(left);
    let desktop_height_i64 = i64::from(bottom) - i64::from(top);
    if desktop_width_i64 <= 0
        || desktop_height_i64 <= 0
        || desktop_width_i64 > i64::from(i32::MAX)
        || desktop_height_i64 > i64::from(i32::MAX)
    {
        return Err(CaptureError::InvalidOutput(
            "composed desktop layout has invalid bounds".to_owned(),
        ));
    }
    let desktop_width = u32::try_from(desktop_width_i64).map_err(|_| {
        CaptureError::InvalidOutput("composed desktop width exceeds supported range".to_owned())
    })?;
    let desktop_height = u32::try_from(desktop_height_i64).map_err(|_| {
        CaptureError::InvalidOutput("composed desktop height exceeds supported range".to_owned())
    })?;
    validate_capture_dimensions(desktop_width, desktop_height)?;
    let canvas = LogicalRect {
        x: left,
        y: top,
        width: desktop_width as i32,
        height: desktop_height as i32,
    };
    let mut output =
        image::RgbaImage::from_pixel(desktop_width, desktop_height, image::Rgba([0, 0, 0, 255]));

    for frame in frames {
        let info = &frame.info.summary;
        let logical = frame.info.logical_rect();
        let intersection = canvas.intersect(logical).ok_or_else(|| {
            CaptureError::InvalidOutput(format!(
                "output `{}` does not overlap the composed desktop",
                info.name
            ))
        })?;
        let source = lugsnap_image_to_rgba(&frame.image)?;
        let crop =
            logical_to_pixel_crop(info, logical, intersection, source.width(), source.height())?;
        let cropped =
            image::imageops::crop_imm(&source, crop.x, crop.y, crop.width, crop.height).to_image();
        let target_width = intersection.width as u32;
        let target_height = intersection.height as u32;
        let resized = if cropped.width() == target_width && cropped.height() == target_height {
            cropped
        } else {
            image::imageops::resize(
                &cropped,
                target_width,
                target_height,
                image::imageops::FilterType::Triangle,
            )
        };
        let at_x = intersection.x - canvas.x;
        let at_y = intersection.y - canvas.y;
        image::imageops::overlay(&mut output, &resized, i64::from(at_x), i64::from(at_y));
    }

    for pixel in output.pixels_mut() {
        pixel[3] = 255;
    }
    let (width, height) = output.dimensions();
    RasterImage::new(width, height, output.into_raw())
        .map_err(|error| CaptureError::InvalidOutput(error.to_string()))
}

struct PixelCrop {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

fn logical_to_pixel_crop(
    output: &OutputSummary,
    logical: LogicalRect,
    intersection: LogicalRect,
    image_width: u32,
    image_height: u32,
) -> Result<PixelCrop, CaptureError> {
    if output.logical_width <= 0
        || output.logical_height <= 0
        || image_width == 0
        || image_height == 0
    {
        return Err(CaptureError::InvalidOutput(format!(
            "output `{}` has invalid logical/capture dimensions",
            output.name
        )));
    }
    let scale_x = f64::from(image_width) / f64::from(output.logical_width);
    let scale_y = f64::from(image_height) / f64::from(output.logical_height);
    let x = (((intersection.x - logical.x) as f64) * scale_x).round() as i64;
    let y = (((intersection.y - logical.y) as f64) * scale_y).round() as i64;
    let right = (((intersection.right() - logical.x) as f64) * scale_x).round() as i64;
    let bottom = (((intersection.bottom() - logical.y) as f64) * scale_y).round() as i64;
    let x = x.clamp(0, i64::from(image_width)) as u32;
    let y = y.clamp(0, i64::from(image_height)) as u32;
    let right = right.clamp(i64::from(x), i64::from(image_width)) as u32;
    let bottom = bottom.clamp(i64::from(y), i64::from(image_height)) as u32;
    if right <= x || bottom <= y {
        return Err(CaptureError::InvalidOutput(format!(
            "output `{}` logical intersection maps to empty pixels",
            output.name
        )));
    }
    Ok(PixelCrop {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

fn lugsnap_image_to_rgba(image: &RasterImage) -> Result<image::RgbaImage, CaptureError> {
    image::RgbaImage::from_raw(image.width(), image.height(), image.rgba().to_vec()).ok_or_else(
        || CaptureError::InvalidOutput("captured raster dimensions mismatch".to_owned()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lugsnap_core::domain::MonitorName;
    use wlr_capture::wl::{Protocol, select_protocol};

    fn info(
        name: &str,
        x: i32,
        y: i32,
        logical: (i32, i32),
        scale: i32,
        transform: &str,
    ) -> OutputInfo {
        let (lw, lh) = logical;
        let capture_scale = scale.max(1) as u32;
        info_full(
            name,
            x,
            y,
            logical,
            (
                lw.max(0) as u32 * capture_scale,
                lh.max(0) as u32 * capture_scale,
            ),
            scale,
            transform,
        )
    }

    fn info_full(
        name: &str,
        x: i32,
        y: i32,
        logical: (i32, i32),
        capture: (u32, u32),
        scale: i32,
        transform: &str,
    ) -> OutputInfo {
        OutputInfo {
            summary: OutputSummary {
                name: name.to_owned(),
                logical_x: x,
                logical_y: y,
                logical_width: logical.0,
                logical_height: logical.1,
                capture_width: capture.0,
                capture_height: capture.1,
                scale,
                transform: transform.to_owned(),
            },
        }
    }

    fn solid(width: u32, height: u32, rgba: [u8; 4]) -> RasterImage {
        RasterImage::new(width, height, rgba.repeat((width * height) as usize))
            .expect("valid raster")
    }

    struct MockBackend {
        protocol: String,
        outputs: Vec<OutputInfo>,
        frames: Vec<(String, RasterImage)>,
        captured: Vec<String>,
        fail_capture: Option<String>,
    }

    impl MockBackend {
        fn new(outputs: Vec<OutputInfo>, frames: Vec<(&str, RasterImage)>) -> Self {
            Self {
                protocol: "ext-image-copy-capture-v1".to_owned(),
                outputs,
                frames: frames
                    .into_iter()
                    .map(|(name, image)| (name.to_owned(), image))
                    .collect(),
                captured: Vec::new(),
                fail_capture: None,
            }
        }
    }

    impl CaptureBackend for MockBackend {
        fn probe(&mut self) -> Result<CaptureProbe, CaptureError> {
            Ok(CaptureProbe {
                protocol: self.protocol.clone(),
                outputs: self.outputs.iter().map(|o| o.summary.clone()).collect(),
            })
        }

        fn outputs(&mut self) -> Result<Vec<OutputInfo>, CaptureError> {
            Ok(self.outputs.clone())
        }

        fn capture_output(&mut self, name: &str) -> Result<OutputFrame, CaptureError> {
            if self.fail_capture.as_deref() == Some(name) {
                return Err(CaptureError::Timeout);
            }
            self.captured.push(name.to_owned());
            let Some((_, image)) = self.frames.iter().find(|(n, _)| n == name) else {
                return Err(CaptureError::OutputNotFound(name.to_owned()));
            };
            let info = self
                .outputs
                .iter()
                .find(|o| o.summary.name == name)
                .cloned()
                .ok_or_else(|| CaptureError::OutputNotFound(name.to_owned()))?;
            Ok(OutputFrame {
                info,
                image: image.clone(),
            })
        }
    }

    fn capture(
        backend: &mut MockBackend,
        capture: &WaylandCapture,
        target: CaptureTarget,
    ) -> Result<RasterImage, CaptureError> {
        let shot = capture.capture_with(backend, &target)?;
        let raster = lugsnap_io::image::decode(shot.bytes()).expect("valid captured image");
        Ok(raster)
    }

    #[test]
    fn defaults_include_cursor_all_outputs_no_preferred() {
        let capture = WaylandCapture::new();
        assert!(capture.include_cursor);
        assert!(capture.capture_all_outputs);
        assert_eq!(capture.preferred_output, None);
        let custom = WaylandCapture::new()
            .with_include_cursor(false)
            .with_capture_all_outputs(false)
            .with_preferred_output(Some("DP-1".to_owned()));
        assert!(!custom.include_cursor);
        assert!(!custom.capture_all_outputs);
        assert_eq!(custom.preferred_output.as_deref(), Some("DP-1"));
    }

    #[test]
    fn wlr_protocol_selection_prefers_ext_and_falls_back_to_screencopy() {
        let globals = |names: &[&str]| -> Vec<(String, u32)> {
            names.iter().map(|name| ((*name).to_owned(), 1)).collect()
        };
        assert_eq!(
            select_protocol(&globals(&[
                "ext_image_copy_capture_manager_v1",
                "ext_output_image_capture_source_manager_v1",
                "zwlr_screencopy_manager_v1"
            ])),
            Some(Protocol::ImageCopyCapture)
        );
        assert_eq!(
            select_protocol(&globals(&["zwlr_screencopy_manager_v1"])),
            Some(Protocol::Screencopy)
        );
        assert_eq!(
            select_protocol(&globals(&["ext_image_copy_capture_manager_v1"])),
            None
        );
        assert_eq!(select_protocol(&globals(&[])), None);
    }

    #[test]
    fn missing_protocol_error_includes_required_protocols_and_guidance() {
        let error = map_wlr_error(wlr_capture::CaptureError::msg(
            "no capture protocol: neither ext_image_copy_capture_manager_v1 + ext_output_image_capture_source_manager_v1 nor zwlr_screencopy_manager_v1",
        ));
        match error {
            CaptureError::MissingProtocol(message) => {
                assert!(message.contains("ext-image-copy-capture-v1"));
                assert!(message.contains("zwlr-screencopy-v1"));
                assert!(message.contains("wlroots"));
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn timeout_and_missing_output_errors_map() {
        assert!(matches!(
            map_wlr_error(wlr_capture::CaptureError::CaptureTimeout),
            CaptureError::Timeout
        ));
        assert!(matches!(
            map_wlr_error(wlr_capture::CaptureError::OutputNotFound("DP-2".to_owned())),
            CaptureError::OutputNotFound(name) if name == "DP-2"
        ));
        assert!(matches!(
            map_wlr_error(wlr_capture::CaptureError::NoOutputs),
            CaptureError::NoOutputs
        ));
    }

    #[test]
    fn probe_reports_protocol_and_output_metadata() {
        let mut backend = MockBackend::new(
            vec![info("DP-1", -1920, 0, (1920, 1080), 2, "normal")],
            vec![],
        );
        let probe = backend.probe().expect("probe");
        assert_eq!(probe.protocol, "ext-image-copy-capture-v1");
        assert_eq!(probe.outputs.len(), 1);
        assert_eq!(probe.outputs[0].logical_x, -1920);
        assert_eq!(probe.outputs[0].capture_width, 3840);
        assert_eq!(probe.outputs[0].scale, 2);
        assert_eq!(probe.outputs[0].transform, "normal");
    }

    #[test]
    fn single_output_desktop_capture_keeps_native_resolution() {
        let mut backend = MockBackend::new(
            vec![info("eDP-1", 0, 0, (1920, 1080), 2, "normal")],
            vec![("eDP-1", solid(3840, 2160, [10, 20, 30, 255]))],
        );
        let capture =
            capture(&mut backend, &WaylandCapture::new(), CaptureTarget::Desktop).expect("capture");
        assert_eq!((capture.width(), capture.height()), (3840, 2160));
        assert_eq!(backend.captured, ["eDP-1"]);
    }

    #[test]
    fn desktop_composes_multi_output_mixed_scale_layout() {
        // Left: HiDPI 3840x2160 panel at logical 1920x1080 scale 2.
        // Right: 1920x1080 panel at logical 1920x1080 scale 1.
        let mut backend = MockBackend::new(
            vec![
                info("DP-1", 0, 0, (1920, 1080), 2, "normal"),
                info("HDMI-A-1", 1920, 0, (1920, 1080), 1, "normal"),
            ],
            vec![
                ("DP-1", solid(3840, 2160, [255, 0, 0, 255])),
                ("HDMI-A-1", solid(1920, 1080, [0, 255, 0, 255])),
            ],
        );
        let capture =
            capture(&mut backend, &WaylandCapture::new(), CaptureTarget::Desktop).expect("capture");
        assert_eq!((capture.width(), capture.height()), (3840, 1080));
        let rgba = capture.rgba();
        let pixel = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * capture.width() + x) * 4) as usize;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };
        assert_eq!(pixel(100, 100), [255, 0, 0, 255]);
        assert_eq!(pixel(2000, 100), [0, 255, 0, 255]);
        assert_eq!(backend.captured, ["DP-1", "HDMI-A-1"]);
    }

    #[test]
    fn desktop_handles_negative_coordinates_and_sorted_layout() {
        let mut backend = MockBackend::new(
            vec![
                info("DP-1", -1920, 0, (1920, 1080), 1, "normal"),
                info("DP-2", 0, 0, (1920, 1080), 1, "normal"),
            ],
            vec![
                ("DP-1", solid(1920, 1080, [1, 2, 3, 255])),
                ("DP-2", solid(1920, 1080, [4, 5, 6, 255])),
            ],
        );
        let capture =
            capture(&mut backend, &WaylandCapture::new(), CaptureTarget::Desktop).expect("capture");
        assert_eq!((capture.width(), capture.height()), (3840, 1080));
        let left = &capture.rgba()[0..4];
        let right_index = (1921 * 4) as usize;
        let right = &capture.rgba()[right_index..right_index + 4];
        assert_eq!(left, &[1, 2, 3, 255]);
        assert_eq!(right, &[4, 5, 6, 255]);
    }

    #[test]
    fn desktop_fills_layout_gap_with_opaque_black() {
        let mut backend = MockBackend::new(
            vec![
                info("DP-1", 0, 0, (100, 100), 1, "normal"),
                info("DP-2", 150, 0, (100, 100), 1, "normal"),
            ],
            vec![
                ("DP-1", solid(100, 100, [255, 0, 0, 255])),
                ("DP-2", solid(100, 100, [0, 0, 255, 255])),
            ],
        );
        let capture =
            capture(&mut backend, &WaylandCapture::new(), CaptureTarget::Desktop).expect("capture");
        assert_eq!((capture.width(), capture.height()), (250, 100));
        let gap_index = (50 * 250 + 125) * 4;
        assert_eq!(&capture.rgba()[gap_index..gap_index + 4], &[0, 0, 0, 255]);
        let right_index = (50 * 250 + 200) * 4;
        assert_eq!(
            &capture.rgba()[right_index..right_index + 4],
            &[0, 0, 255, 255]
        );
    }

    #[test]
    fn fractional_scale_output_is_resized_to_logical_layout() {
        let mut backend = MockBackend::new(
            vec![
                info_full("DP-1", 0, 0, (1280, 720), (1920, 1080), 1, "normal"),
                info_full("DP-2", 1280, 0, (1280, 720), (1280, 720), 1, "normal"),
            ],
            vec![
                ("DP-1", solid(1920, 1080, [10, 10, 10, 255])),
                ("DP-2", solid(1280, 720, [20, 20, 20, 255])),
            ],
        );
        let capture =
            capture(&mut backend, &WaylandCapture::new(), CaptureTarget::Desktop).expect("capture");
        assert_eq!((capture.width(), capture.height()), (2560, 720));
        let at = |x: u32| -> [u8; 4] {
            let i = ((100 * capture.width() + x) * 4) as usize;
            [
                capture.rgba()[i],
                capture.rgba()[i + 1],
                capture.rgba()[i + 2],
                capture.rgba()[i + 3],
            ]
        };
        assert_eq!(at(10), [10, 10, 10, 255]);
        assert_eq!(at(1290), [20, 20, 20, 255]);
    }

    #[test]
    fn rotated_output_metadata_uses_swapped_capture_and_logical_size() {
        // 3840x2160 panel rotated 90 => capture and logical are 1080x1920-ish.
        let mut backend = MockBackend::new(
            vec![
                info("DP-1", 0, 0, (1080, 1920), 2, "90"),
                info("DP-2", 1080, 0, (1080, 1920), 2, "90"),
            ],
            vec![
                ("DP-1", solid(2160, 3840, [30, 0, 0, 255])),
                ("DP-2", solid(2160, 3840, [0, 30, 0, 255])),
            ],
        );
        let capture =
            capture(&mut backend, &WaylandCapture::new(), CaptureTarget::Desktop).expect("capture");
        assert_eq!((capture.width(), capture.height()), (2160, 1920));
        let at = |x: u32| -> [u8; 4] {
            let i = ((100 * capture.width() + x) * 4) as usize;
            [
                capture.rgba()[i],
                capture.rgba()[i + 1],
                capture.rgba()[i + 2],
                capture.rgba()[i + 3],
            ]
        };
        assert_eq!(at(10), [30, 0, 0, 255]);
        assert_eq!(at(1200), [0, 30, 0, 255]);
    }

    #[test]
    fn monitor_capture_selects_named_output_and_rejects_unknown() {
        let mut backend = MockBackend::new(
            vec![
                info("DP-1", 0, 0, (100, 100), 1, "normal"),
                info("HDMI-A-1", 100, 0, (200, 100), 2, "normal"),
            ],
            vec![
                ("DP-1", solid(100, 100, [1, 1, 1, 255])),
                ("HDMI-A-1", solid(400, 200, [2, 2, 2, 255])),
            ],
        );
        let monitor = MonitorName::new("HDMI-A-1").expect("name");
        let raster = capture(
            &mut backend,
            &WaylandCapture::new(),
            CaptureTarget::Monitor(monitor.clone()),
        )
        .expect("capture");
        assert_eq!((raster.width(), raster.height()), (400, 200));
        assert_eq!(backend.captured, ["HDMI-A-1"]);

        let missing = MonitorName::new("DP-9").expect("name");
        let error = capture(
            &mut backend,
            &WaylandCapture::new(),
            CaptureTarget::Monitor(missing),
        )
        .expect_err("missing output");
        assert!(matches!(error, CaptureError::OutputNotFound(name) if name == "DP-9"));
    }

    #[test]
    fn single_output_capture_without_all_outputs_uses_sole_output() {
        let mut backend = MockBackend::new(
            vec![info("eDP-1", 0, 0, (100, 100), 1, "normal")],
            vec![("eDP-1", solid(100, 100, [9, 9, 9, 255]))],
        );
        let capture = capture(
            &mut backend,
            &WaylandCapture::new().with_capture_all_outputs(false),
            CaptureTarget::Desktop,
        )
        .expect("capture");
        assert_eq!((capture.width(), capture.height()), (100, 100));
        assert_eq!(backend.captured, ["eDP-1"]);
    }

    #[test]
    fn single_output_capture_with_multiple_outputs_requires_preferred() {
        let mut backend = MockBackend::new(
            vec![
                info("DP-1", 0, 0, (100, 100), 1, "normal"),
                info("HDMI-A-1", 100, 0, (100, 100), 1, "normal"),
            ],
            vec![
                ("DP-1", solid(100, 100, [1, 1, 1, 255])),
                ("HDMI-A-1", solid(100, 100, [2, 2, 2, 255])),
            ],
        );
        let error = capture(
            &mut backend,
            &WaylandCapture::new().with_capture_all_outputs(false),
            CaptureTarget::Desktop,
        )
        .expect_err("must ask for output");
        match error {
            CaptureError::MultipleOutputs(names) => {
                assert!(names.contains("DP-1"));
                assert!(names.contains("HDMI-A-1"));
            }
            other => panic!("unexpected error: {other}"),
        }

        let capture = capture(
            &mut backend,
            &WaylandCapture::new()
                .with_capture_all_outputs(false)
                .with_preferred_output(Some("HDMI-A-1".to_owned())),
            CaptureTarget::Desktop,
        )
        .expect("preferred output capture");
        assert_eq!((capture.width(), capture.height()), (100, 100));
        assert_eq!(backend.captured, ["HDMI-A-1"]);
    }

    #[test]
    fn no_outputs_and_capture_failure_errors_are_returned() {
        let mut backend = MockBackend::new(vec![], vec![]);
        let error = capture(&mut backend, &WaylandCapture::new(), CaptureTarget::Desktop)
            .expect_err("no outputs");
        assert!(matches!(error, CaptureError::NoOutputs));

        let mut backend = MockBackend::new(
            vec![info("DP-1", 0, 0, (100, 100), 1, "normal")],
            vec![("DP-1", solid(100, 100, [1, 1, 1, 255]))],
        );
        backend.fail_capture = Some("DP-1".to_owned());
        let error = capture(&mut backend, &WaylandCapture::new(), CaptureTarget::Desktop)
            .expect_err("timeout");
        assert!(matches!(error, CaptureError::Timeout));
    }

    #[test]
    fn malformed_captured_buffer_is_invalid_output() {
        let bad = CapturedImage {
            width: 2,
            height: 2,
            rgba: vec![0; 3],
        };
        let error = captured_image_to_raster(bad).expect_err("bad buffer");
        assert!(matches!(error, CaptureError::InvalidOutput(_)));
    }

    #[test]
    fn oversized_composed_desktop_is_rejected_before_allocation() {
        let left = OutputFrame {
            info: info_full("DP-1", 0, 0, (10000, 100), (1, 1), 1, "normal"),
            image: solid(1, 1, [1, 2, 3, 255]),
        };
        let right = OutputFrame {
            info: info_full("DP-2", 10000, 0, (10000, 100), (1, 1), 1, "normal"),
            image: solid(1, 1, [4, 5, 6, 255]),
        };
        let error = compose_outputs(&[left, right]).expect_err("layout exceeds editor limits");
        match error {
            CaptureError::InvalidOutput(message) => {
                assert!(message.contains("exceeds the editor limits"), "{message}");
            }
            other => panic!("unexpected error: {other}"),
        }
    }
}
