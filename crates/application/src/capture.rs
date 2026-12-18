use std::path::PathBuf;

use lugsnap_domain::{CaptureTarget, Rect};

use crate::error::ApplicationError;
use crate::ports::{Clipboard, ExportRequest, ImageExporter, ScreenCapture};

/// A screen capture request from the presentation layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureCommand {
    /// Region, fullscreen, or a named monitor.
    pub target: CaptureTarget,
    /// Explicit output file, if requested.
    pub output: Option<PathBuf>,
    /// Whether to copy the image to the clipboard.
    pub copy: bool,
}

/// Details of a completed capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureResult {
    /// What was captured.
    pub target: CaptureTarget,
    /// Interactive selection geometry, when a region was selected.
    pub selected_region: Option<Rect>,
    /// File that was written, or `None` when only copying.
    pub exported_path: Option<PathBuf>,
    /// Whether the image was copied to the clipboard.
    pub copied: bool,
}

/// Coordinates capture, optional file export, and optional clipboard copy.
pub struct CaptureService<C, E, B> {
    capture: C,
    exporter: E,
    clipboard: B,
}

impl<C, E, B> CaptureService<C, E, B>
where
    C: ScreenCapture,
    E: ImageExporter,
    B: Clipboard,
{
    /// Creates a capture service from its three infrastructure ports.
    pub fn new(capture: C, exporter: E, clipboard: B) -> Self {
        Self {
            capture,
            exporter,
            clipboard,
        }
    }

    /// Captures the target and exports and/or copies the result.
    ///
    /// When neither `output` nor `copy` is set, the image is exported to the
    /// default screenshot location. Export happens before copying so a failed
    /// write never leaves a misleading clipboard state behind.
    pub fn execute(&self, command: CaptureCommand) -> Result<CaptureResult, ApplicationError> {
        let screenshot = self.capture.capture(&command.target)?;
        let selected_region = screenshot.selected_region();

        let exported_path = if command.output.is_some() || !command.copy {
            let request = ExportRequest {
                png_bytes: screenshot.png_bytes(),
                destination: command.output.as_deref(),
            };
            Some(self.exporter.export(&request)?)
        } else {
            None
        };

        if command.copy {
            self.clipboard.copy_image_png(screenshot.png_bytes())?;
        }

        Ok(CaptureResult {
            target: command.target,
            selected_region,
            exported_path,
            copied: command.copy,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};

    use lugsnap_domain::{CapturedScreenshot, MonitorName};

    use super::*;
    use crate::error::{CaptureError, ClipboardError, ExportError, ToolError};

    #[derive(Default)]
    struct MockCapture {
        calls: RefCell<Vec<CaptureTarget>>,
        result: RefCell<Option<Result<CapturedScreenshot, CaptureError>>>,
    }

    impl ScreenCapture for MockCapture {
        fn capture(&self, target: &CaptureTarget) -> Result<CapturedScreenshot, CaptureError> {
            self.calls.borrow_mut().push(target.clone());
            self.result.borrow_mut().take().unwrap_or_else(|| {
                Err(CaptureError::InvalidOutput(
                    "no result configured".to_owned(),
                ))
            })
        }
    }

    #[derive(Default)]
    struct MockExporter {
        requests: RefCell<Vec<(Vec<u8>, Option<PathBuf>)>>,
        fail: RefCell<bool>,
    }

    impl ImageExporter for MockExporter {
        fn export(&self, request: &ExportRequest<'_>) -> Result<PathBuf, ExportError> {
            self.requests.borrow_mut().push((
                request.png_bytes.to_vec(),
                request.destination.map(Path::to_path_buf),
            ));
            if *self.fail.borrow() {
                return Err(ExportError::NoDestination("mock failure".to_owned()));
            }
            Ok(request
                .destination
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("/tmp/default.png")))
        }
    }

    #[derive(Default)]
    struct MockClipboard {
        images: RefCell<Vec<Vec<u8>>>,
        texts: RefCell<Vec<String>>,
        fail: RefCell<bool>,
    }

    impl Clipboard for MockClipboard {
        fn copy_image_png(&self, png: &[u8]) -> Result<(), ClipboardError> {
            if *self.fail.borrow() {
                return Err(ClipboardError::Tool(ToolError::MissingProgram {
                    program: "wl-copy".to_owned(),
                    hint: "mock failure".to_owned(),
                }));
            }
            self.images.borrow_mut().push(png.to_vec());
            Ok(())
        }

        fn copy_text(&self, text: &str) -> Result<(), ClipboardError> {
            if *self.fail.borrow() {
                return Err(ClipboardError::Tool(ToolError::MissingProgram {
                    program: "wl-copy".to_owned(),
                    hint: "mock failure".to_owned(),
                }));
            }
            self.texts.borrow_mut().push(text.to_owned());
            Ok(())
        }
    }

    fn screenshot(bytes: &[u8]) -> CapturedScreenshot {
        let region = Rect::new(1, 2, 3, 4).expect("valid rectangle");
        CapturedScreenshot::new(bytes.to_vec(), Some(region)).expect("non-empty screenshot")
    }

    fn service_with(
        capture: MockCapture,
        exporter: MockExporter,
        clipboard: MockClipboard,
    ) -> CaptureService<MockCapture, MockExporter, MockClipboard> {
        CaptureService::new(capture, exporter, clipboard)
    }

    #[test]
    fn default_capture_exports_and_does_not_copy() {
        let capture = MockCapture::default();
        capture.result.replace(Some(Ok(screenshot(b"png"))));
        let exporter = MockExporter::default();
        let clipboard = MockClipboard::default();
        let service = service_with(capture, exporter, clipboard);

        let result = service
            .execute(CaptureCommand {
                target: CaptureTarget::Region,
                output: None,
                copy: false,
            })
            .expect("capture succeeds");

        assert_eq!(
            result.exported_path,
            Some(PathBuf::from("/tmp/default.png"))
        );
        assert!(!result.copied);
        assert_eq!(
            result.selected_region,
            Some(Rect::new(1, 2, 3, 4).expect("valid"))
        );
        assert_eq!(service.exporter.requests.borrow().len(), 1);
        assert_eq!(service.exporter.requests.borrow()[0].1, None);
        assert!(service.clipboard.images.borrow().is_empty());
    }

    #[test]
    fn copy_only_skips_export() {
        let capture = MockCapture::default();
        capture.result.replace(Some(Ok(screenshot(b"png"))));
        let service = service_with(capture, MockExporter::default(), MockClipboard::default());

        let result = service
            .execute(CaptureCommand {
                target: CaptureTarget::Fullscreen,
                output: None,
                copy: true,
            })
            .expect("capture succeeds");

        assert_eq!(result.exported_path, None);
        assert!(result.copied);
        assert!(service.exporter.requests.borrow().is_empty());
        assert_eq!(
            service.clipboard.images.borrow().as_slice(),
            [b"png".to_vec()]
        );
    }

    #[test]
    fn output_and_copy_both_run() {
        let capture = MockCapture::default();
        capture.result.replace(Some(Ok(screenshot(b"png"))));
        let service = service_with(capture, MockExporter::default(), MockClipboard::default());
        let output = PathBuf::from("/tmp/shot.png");

        let result = service
            .execute(CaptureCommand {
                target: CaptureTarget::Monitor(MonitorName::new("DP-1").expect("valid name")),
                output: Some(output.clone()),
                copy: true,
            })
            .expect("capture succeeds");

        assert_eq!(result.exported_path, Some(output));
        assert!(result.copied);
        assert_eq!(service.exporter.requests.borrow().len(), 1);
        assert_eq!(service.clipboard.images.borrow().len(), 1);
    }

    #[test]
    fn export_failure_prevents_copy() {
        let capture = MockCapture::default();
        capture.result.replace(Some(Ok(screenshot(b"png"))));
        let exporter = MockExporter::default();
        exporter.fail.replace(true);
        let service = service_with(capture, exporter, MockClipboard::default());

        let error = service
            .execute(CaptureCommand {
                target: CaptureTarget::Fullscreen,
                output: Some(PathBuf::from("/tmp/shot.png")),
                copy: true,
            })
            .expect_err("export should fail");

        assert!(matches!(error, ApplicationError::Export(_)));
        assert!(service.clipboard.images.borrow().is_empty());
    }

    #[test]
    fn capture_failure_skips_downstream_steps() {
        let capture = MockCapture::default();
        capture.result.replace(Some(Err(CaptureError::Cancelled)));
        let service = service_with(capture, MockExporter::default(), MockClipboard::default());

        let error = service
            .execute(CaptureCommand {
                target: CaptureTarget::Region,
                output: None,
                copy: true,
            })
            .expect_err("capture should fail");

        assert!(matches!(
            error,
            ApplicationError::Capture(CaptureError::Cancelled)
        ));
        assert!(service.exporter.requests.borrow().is_empty());
        assert!(service.clipboard.images.borrow().is_empty());
    }
}
