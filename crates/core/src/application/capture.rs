use std::path::PathBuf;

use crate::application::editor::{EditorOpenOptions, EditorOpenService};
use crate::application::error::ApplicationError;
use crate::application::ports::{
    Clipboard, EditorLauncher, ExportRequest, ImageExporter, ScreenCapture,
};
use crate::domain::CaptureTarget;

/// A screen capture request from the presentation layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureCommand {
    /// Whole desktop or a named monitor.
    pub target: CaptureTarget,
    /// Explicit output file, if requested.
    pub output: Option<PathBuf>,
    /// Whether to copy the captured image to the clipboard.
    pub copy: bool,
    /// When present, open the editor with the capture using these options.
    pub edit: Option<EditorOpenOptions>,
}

/// Details of a completed capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureResult {
    /// What was captured.
    pub target: CaptureTarget,
    /// File that was written, or `None` when only copying or editing.
    pub exported_path: Option<PathBuf>,
    /// Whether the image was copied to the clipboard.
    pub copied: bool,
    /// Whether the capture was opened in the desktop editor.
    pub editor_launched: bool,
}

/// Coordinates capture, optional export/copy, and editor launch.
pub struct CaptureService<C, E, B, L> {
    capture: C,
    exporter: E,
    clipboard: B,
    editor: EditorOpenService<L>,
}

impl<C, E, B, L> CaptureService<C, E, B, L>
where
    C: ScreenCapture,
    E: ImageExporter,
    B: Clipboard,
    L: EditorLauncher,
{
    /// Creates a capture service from its infrastructure ports.
    pub fn new(capture: C, exporter: E, clipboard: B, launcher: L) -> Self {
        Self {
            capture,
            exporter,
            clipboard,
            editor: EditorOpenService::new(launcher),
        }
    }

    /// Captures the target and either opens the editor or exports/copies the image.
    ///
    /// In edit mode no file is written yet: the editor receives the output
    /// destination and saves the edited image when asked. Capture finishes
    /// before the editor is launched, so the editor never appears in the
    /// captured pixels. In capture-only mode the image is exported before
    /// copying so a failed write never leaves a misleading clipboard state.
    pub fn execute(&self, command: CaptureCommand) -> Result<CaptureResult, ApplicationError> {
        let screenshot = self.capture.capture(&command.target)?;

        if let Some(options) = command.edit {
            if command.copy {
                self.clipboard.copy_image(screenshot.image())?;
            }
            self.editor
                .launch_image(screenshot.image().clone(), "Screenshot", options)?;
            return Ok(CaptureResult {
                target: command.target,
                exported_path: None,
                copied: command.copy,
                editor_launched: true,
            });
        }

        let exported_path = if command.output.is_some() || !command.copy {
            let request = ExportRequest {
                image: screenshot.image(),
                destination: command.output.as_deref(),
            };
            Some(self.exporter.export(&request)?)
        } else {
            None
        };

        if command.copy {
            self.clipboard.copy_image(screenshot.image())?;
        }

        Ok(CaptureResult {
            target: command.target,
            exported_path,
            copied: command.copy,
            editor_launched: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};

    use crate::domain::{CapturedScreenshot, EditorTool, EncodedImage, ImageFormat, MonitorName};

    use super::*;
    use crate::application::error::{CaptureError, ClipboardError, EditorError, ExportError};
    use crate::application::ports::EditorLaunchRequest;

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

    type ExportRecord = (ImageFormat, Vec<u8>, Option<PathBuf>);

    #[derive(Default)]
    struct MockExporter {
        requests: RefCell<Vec<ExportRecord>>,
        fail: RefCell<bool>,
    }

    impl ImageExporter for MockExporter {
        fn export(&self, request: &ExportRequest<'_>) -> Result<PathBuf, ExportError> {
            self.requests.borrow_mut().push((
                request.image.format(),
                request.image.bytes().to_vec(),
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
        fail: RefCell<bool>,
    }

    impl Clipboard for MockClipboard {
        fn copy_image(&self, image: &EncodedImage) -> Result<(), ClipboardError> {
            if *self.fail.borrow() {
                return Err(ClipboardError::Tool(
                    crate::application::error::ToolError::MissingProgram {
                        program: "wl-copy".to_owned(),
                        hint: "mock failure".to_owned(),
                    },
                ));
            }
            self.images.borrow_mut().push(image.bytes().to_vec());
            Ok(())
        }

        fn copy_text(&self, _text: &str) -> Result<(), ClipboardError> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct MockLauncher {
        requests: RefCell<Vec<EditorLaunchRequest>>,
        fail: RefCell<bool>,
    }

    impl EditorLauncher for MockLauncher {
        fn launch(&self, request: &EditorLaunchRequest) -> Result<(), EditorError> {
            self.requests.borrow_mut().push(request.clone());
            if *self.fail.borrow() {
                return Err(EditorError::MissingProgram {
                    program: "lugsnap-desktop".to_owned(),
                    hint: "mock failure".to_owned(),
                });
            }
            Ok(())
        }
    }

    fn png() -> EncodedImage {
        EncodedImage::new(ImageFormat::Png, b"captured-png".to_vec()).expect("non-empty")
    }

    fn screenshot() -> CapturedScreenshot {
        CapturedScreenshot::new(png())
    }

    fn options() -> EditorOpenOptions {
        EditorOpenOptions {
            output: None,
            fullscreen: true,
            initial_tool: EditorTool::Select,
        }
    }

    fn capture_only(target: CaptureTarget, output: Option<PathBuf>, copy: bool) -> CaptureCommand {
        CaptureCommand {
            target,
            output,
            copy,
            edit: None,
        }
    }

    type ServiceFixture = (CaptureService<MockCapture, MockExporter, MockClipboard, MockLauncher>,);

    fn service_with_result(result: Result<CapturedScreenshot, CaptureError>) -> ServiceFixture {
        let capture = MockCapture::default();
        capture.result.replace(Some(result));
        (CaptureService::new(
            capture,
            MockExporter::default(),
            MockClipboard::default(),
            MockLauncher::default(),
        ),)
    }

    #[test]
    fn capture_only_exports_desktop_by_default() {
        let (service,) = service_with_result(Ok(screenshot()));
        let result = service
            .execute(capture_only(CaptureTarget::Desktop, None, false))
            .expect("capture succeeds");

        assert_eq!(result.target, CaptureTarget::Desktop);
        assert_eq!(
            result.exported_path,
            Some(PathBuf::from("/tmp/default.png"))
        );
        assert!(!result.copied);
        assert!(!result.editor_launched);
        assert_eq!(
            service.capture.calls.borrow().as_slice(),
            [CaptureTarget::Desktop]
        );
        assert_eq!(service.exporter.requests.borrow().len(), 1);
        assert_eq!(service.exporter.requests.borrow()[0].1, b"captured-png");
        assert!(service.clipboard.images.borrow().is_empty());
        assert!(service.editor.launcher.requests.borrow().is_empty());
    }

    #[test]
    fn capture_only_with_copy_copies_without_default_file() {
        let (service,) = service_with_result(Ok(screenshot()));
        let result = service
            .execute(capture_only(CaptureTarget::Desktop, None, true))
            .expect("capture succeeds");

        assert_eq!(result.exported_path, None);
        assert!(result.copied);
        assert!(service.exporter.requests.borrow().is_empty());
        assert_eq!(
            service.clipboard.images.borrow().as_slice(),
            [b"captured-png".to_vec()]
        );
    }

    #[test]
    fn capture_only_with_explicit_output_and_copy_exports_before_copying() {
        let (service,) = service_with_result(Ok(screenshot()));
        let result = service
            .execute(capture_only(
                CaptureTarget::Desktop,
                Some(PathBuf::from("/tmp/out.png")),
                true,
            ))
            .expect("capture succeeds");

        assert_eq!(result.exported_path, Some(PathBuf::from("/tmp/out.png")));
        assert!(result.copied);
        assert_eq!(service.exporter.requests.borrow().len(), 1);
        assert_eq!(service.clipboard.images.borrow().len(), 1);
    }

    #[test]
    fn failed_export_prevents_clipboard_copy() {
        let (service,) = service_with_result(Ok(screenshot()));
        service.exporter.fail.replace(true);
        let error = service
            .execute(capture_only(
                CaptureTarget::Desktop,
                Some(PathBuf::from("/tmp/out.png")),
                true,
            ))
            .expect_err("export must fail");
        assert!(matches!(error, ApplicationError::Export(_)));
        assert!(service.clipboard.images.borrow().is_empty());
    }

    #[test]
    fn edit_mode_launches_editor_with_captured_image_and_does_not_export() {
        let (service,) = service_with_result(Ok(screenshot()));
        let opts = options();
        let result = service
            .execute(CaptureCommand {
                target: CaptureTarget::Desktop,
                output: None,
                copy: false,
                edit: Some(opts.clone()),
            })
            .expect("capture succeeds");

        assert!(result.editor_launched);
        assert_eq!(result.exported_path, None);
        assert!(!result.copied);
        assert!(service.exporter.requests.borrow().is_empty());
        let requests = service.editor.launcher.requests.borrow();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].name, "Screenshot");
        assert_eq!(requests[0].image.bytes(), b"captured-png");
        assert_eq!(requests[0].options, opts);
    }

    #[test]
    fn edit_mode_with_copy_copies_before_launching() {
        let (service,) = service_with_result(Ok(screenshot()));
        let result = service
            .execute(CaptureCommand {
                target: CaptureTarget::Desktop,
                output: None,
                copy: true,
                edit: Some(options()),
            })
            .expect("capture succeeds");

        assert!(result.copied);
        assert!(result.editor_launched);
        assert_eq!(service.clipboard.images.borrow().len(), 1);
        assert_eq!(service.editor.launcher.requests.borrow().len(), 1);
    }

    #[test]
    fn monitor_capture_target_is_passed_through() {
        let (service,) = service_with_result(Ok(screenshot()));
        let monitor = MonitorName::new("DP-1").expect("valid monitor");
        let result = service
            .execute(capture_only(
                CaptureTarget::Monitor(monitor.clone()),
                None,
                false,
            ))
            .expect("capture succeeds");
        assert_eq!(result.target, CaptureTarget::Monitor(monitor));
    }

    #[test]
    fn capture_errors_prevent_export_launch_and_copy() {
        let (service,) =
            service_with_result(Err(CaptureError::MissingProtocol("no protocol".to_owned())));
        let error = service
            .execute(CaptureCommand {
                target: CaptureTarget::Desktop,
                output: Some(PathBuf::from("/tmp/out.png")),
                copy: true,
                edit: Some(options()),
            })
            .expect_err("capture must fail");
        assert!(matches!(
            error,
            ApplicationError::Capture(CaptureError::MissingProtocol(_))
        ));
        assert!(service.exporter.requests.borrow().is_empty());
        assert!(service.clipboard.images.borrow().is_empty());
        assert!(service.editor.launcher.requests.borrow().is_empty());
    }

    #[test]
    fn launcher_errors_propagate_after_capture() {
        let (service,) = service_with_result(Ok(screenshot()));
        service.editor.launcher.fail.replace(true);
        let error = service
            .execute(CaptureCommand {
                target: CaptureTarget::Desktop,
                output: None,
                copy: false,
                edit: Some(options()),
            })
            .expect_err("launcher error must propagate");
        assert!(matches!(error, ApplicationError::Editor(_)));
    }

    #[test]
    fn capture_completes_before_editor_launch_is_requested() {
        let events = std::rc::Rc::new(RefCell::new(Vec::<String>::new()));

        struct OrderedCapture(std::rc::Rc<RefCell<Vec<String>>>);
        impl ScreenCapture for OrderedCapture {
            fn capture(&self, _target: &CaptureTarget) -> Result<CapturedScreenshot, CaptureError> {
                self.0.borrow_mut().push("capture".to_owned());
                Ok(screenshot())
            }
        }
        struct OrderedLauncher(std::rc::Rc<RefCell<Vec<String>>>);
        impl EditorLauncher for OrderedLauncher {
            fn launch(&self, _request: &EditorLaunchRequest) -> Result<(), EditorError> {
                self.0.borrow_mut().push("launch".to_owned());
                Ok(())
            }
        }
        struct NoopExporter;
        impl ImageExporter for NoopExporter {
            fn export(&self, request: &ExportRequest<'_>) -> Result<PathBuf, ExportError> {
                Ok(request
                    .destination
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("/tmp/out.png")))
            }
        }
        struct NoopClipboard;
        impl Clipboard for NoopClipboard {
            fn copy_image(&self, _image: &EncodedImage) -> Result<(), ClipboardError> {
                Ok(())
            }
            fn copy_text(&self, _text: &str) -> Result<(), ClipboardError> {
                Ok(())
            }
        }

        let service = CaptureService::new(
            OrderedCapture(events.clone()),
            NoopExporter,
            NoopClipboard,
            OrderedLauncher(events.clone()),
        );
        service
            .execute(CaptureCommand {
                target: CaptureTarget::Desktop,
                output: None,
                copy: false,
                edit: Some(options()),
            })
            .expect("capture succeeds");
        assert_eq!(*events.borrow(), ["capture", "launch"]);
    }

    #[test]
    fn output_destination_is_forwarded_unchanged() {
        let (service,) = service_with_result(Ok(screenshot()));
        let target = PathBuf::from("/tmp/custom.png");
        let result = service
            .execute(capture_only(
                CaptureTarget::Desktop,
                Some(target.clone()),
                false,
            ))
            .expect("capture succeeds");
        assert_eq!(result.exported_path, Some(target.clone()));
        assert_eq!(
            service.exporter.requests.borrow()[0].2,
            Some(target.clone())
        );
        assert!(!Path::new("/unused").exists());
    }
}
