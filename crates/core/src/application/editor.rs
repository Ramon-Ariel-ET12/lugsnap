use std::path::{Path, PathBuf};

use crate::application::error::ApplicationError;
use crate::application::ports::{
    Clipboard, EditorLaunchRequest, EditorLauncher, ExportRequest, ImageExporter, ImageInput,
};
use crate::domain::{EditorTool, EncodedImage};

/// Defaults and launch behavior for opening the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorOpenOptions {
    /// Destination for the edited image; `None` uses the configured/default screenshot directory.
    pub output: Option<PathBuf>,
    /// Open the editor fullscreen (the default).
    pub fullscreen: bool,
    /// Tool selected when the editor opens.
    pub initial_tool: EditorTool,
}

impl Default for EditorOpenOptions {
    fn default() -> Self {
        Self {
            output: None,
            fullscreen: true,
            initial_tool: EditorTool::Select,
        }
    }
}

/// Outcome of a successful editor open request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorOpenResult {
    /// Display name passed to the editor.
    pub name: String,
    /// Effective resolved options.
    pub options: EditorOpenOptions,
}

/// Shared editor initialization use case for capture, files, and stdin.
pub struct EditorOpenService<L> {
    pub(crate) launcher: L,
}

impl<L> EditorOpenService<L>
where
    L: EditorLauncher,
{
    /// Creates an editor open service backed by a launcher.
    pub fn new(launcher: L) -> Self {
        Self { launcher }
    }

    /// Reads and validates an image input and launches the editor with it.
    pub fn open<I>(
        &self,
        input: &I,
        options: EditorOpenOptions,
    ) -> Result<EditorOpenResult, ApplicationError>
    where
        I: ImageInput,
    {
        let input = input.read()?;
        self.launch_image(input.image, input.name, options)
    }

    /// Launches the editor with already validated encoded image data.
    ///
    /// Capture workflows and file/stdin inputs all converge here so the
    /// editor initialization sequence exists in one place.
    pub fn launch_image(
        &self,
        image: EncodedImage,
        name: impl Into<String>,
        options: EditorOpenOptions,
    ) -> Result<EditorOpenResult, ApplicationError> {
        let name = name.into();
        self.launcher.launch(&EditorLaunchRequest {
            image,
            name: name.clone(),
            options: options.clone(),
        })?;
        Ok(EditorOpenResult { name, options })
    }
}

/// Result of saving edited output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorSaveResult {
    /// File that was written.
    pub path: PathBuf,
    /// Whether the saved image was also copied to the clipboard.
    pub copied: bool,
}

/// Coordinates saving and copying edited images.
pub struct EditorOutputService<E, C> {
    exporter: E,
    clipboard: C,
}

impl<E, C> EditorOutputService<E, C>
where
    E: ImageExporter,
    C: Clipboard,
{
    /// Creates an output service from exporter and clipboard ports.
    pub fn new(exporter: E, clipboard: C) -> Self {
        Self {
            exporter,
            clipboard,
        }
    }

    /// Saves the image to the destination (or the default screenshot directory),
    /// optionally copying it to the clipboard after a successful write.
    pub fn save(
        &self,
        image: &EncodedImage,
        destination: Option<&Path>,
        copy: bool,
    ) -> Result<EditorSaveResult, ApplicationError> {
        let path = self
            .exporter
            .export(&ExportRequest { image, destination })?;
        if copy {
            self.clipboard.copy_image(image)?;
        }
        Ok(EditorSaveResult { path, copied: copy })
    }

    /// Copies an edited image to the clipboard.
    pub fn copy(&self, image: &EncodedImage) -> Result<(), ApplicationError> {
        self.clipboard.copy_image(image)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use crate::domain::ImageFormat;

    use super::*;
    use crate::application::error::{ClipboardError, EditorError, ExportError, ImageError};
    use crate::application::ports::ExportRequest;

    fn png(bytes: &[u8]) -> EncodedImage {
        EncodedImage::new(ImageFormat::Png, bytes.to_vec()).expect("non-empty image")
    }

    struct MockInput {
        result: RefCell<Option<Result<crate::application::ports::InputImage, ImageError>>>,
    }

    impl MockInput {
        fn ok(image: &[u8], name: &str) -> Self {
            Self {
                result: RefCell::new(Some(Ok(crate::application::ports::InputImage {
                    image: png(image),
                    name: name.to_owned(),
                }))),
            }
        }

        fn err(error: ImageError) -> Self {
            Self {
                result: RefCell::new(Some(Err(error))),
            }
        }
    }

    impl ImageInput for MockInput {
        fn read(&self) -> Result<crate::application::ports::InputImage, ImageError> {
            self.result
                .borrow_mut()
                .take()
                .expect("mock input called once")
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
                return Err(ExportError::Io {
                    path: PathBuf::from("/mock.png"),
                    source: std::io::Error::other("mock export failure"),
                });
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

        fn copy_text(&self, text: &str) -> Result<(), ClipboardError> {
            self.texts.borrow_mut().push(text.to_owned());
            Ok(())
        }
    }

    #[test]
    fn default_editor_options_are_fullscreen_select() {
        let options = EditorOpenOptions::default();
        assert!(options.fullscreen);
        assert_eq!(options.initial_tool, EditorTool::Select);
        assert_eq!(options.output, None);
    }

    #[test]
    fn open_from_input_converges_on_editor_launcher() {
        let service = EditorOpenService::new(MockLauncher::default());
        let input = MockInput::ok(b"encoded", "shot.png");
        let options = EditorOpenOptions {
            output: Some(PathBuf::from("/tmp/out.png")),
            fullscreen: false,
            initial_tool: EditorTool::Arrow,
        };

        let result = service
            .open(&input, options.clone())
            .expect("open succeeds");
        let requests = service.launcher.requests.borrow();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].name, "shot.png");
        assert_eq!(requests[0].image.bytes(), b"encoded");
        assert_eq!(requests[0].options, options);
        assert_eq!(result.name, "shot.png");
        assert_eq!(result.options, options);
    }

    #[test]
    fn launched_image_uses_same_launcher_path() {
        let service = EditorOpenService::new(MockLauncher::default());
        let options = EditorOpenOptions::default();

        service
            .launch_image(png(b"captured"), "Screenshot", options.clone())
            .expect("launch succeeds");

        let requests = service.launcher.requests.borrow();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].name, "Screenshot");
        assert_eq!(requests[0].image.bytes(), b"captured");
        assert_eq!(requests[0].options, options);
    }

    #[test]
    fn input_errors_prevent_launch() {
        let service = EditorOpenService::new(MockLauncher::default());
        let input = MockInput::err(ImageError::EmptyInput);

        let error = service
            .open(&input, EditorOpenOptions::default())
            .expect_err("empty input must fail");

        assert!(matches!(
            error,
            ApplicationError::Image(ImageError::EmptyInput)
        ));
        assert!(service.launcher.requests.borrow().is_empty());
    }

    #[test]
    fn launcher_errors_propagate() {
        let launcher = MockLauncher::default();
        launcher.fail.replace(true);
        let service = EditorOpenService::new(launcher);

        let error = service
            .launch_image(png(b"x"), "x", EditorOpenOptions::default())
            .expect_err("launcher failure must propagate");

        assert!(matches!(
            error,
            ApplicationError::Editor(EditorError::MissingProgram { .. })
        ));
    }

    #[test]
    fn save_exports_then_copies_when_requested() {
        let service = EditorOutputService::new(MockExporter::default(), MockClipboard::default());
        let image = png(b"edited");
        let out = PathBuf::from("/tmp/edited.png");

        let result = service
            .save(&image, Some(&out), true)
            .expect("save succeeds");

        assert_eq!(result.path, out);
        assert!(result.copied);
        assert_eq!(service.exporter.requests.borrow().len(), 1);
        assert_eq!(
            service.clipboard.images.borrow().as_slice(),
            [b"edited".to_vec()]
        );
    }

    #[test]
    fn export_failure_prevents_clipboard_copy() {
        let exporter = MockExporter::default();
        exporter.fail.replace(true);
        let service = EditorOutputService::new(exporter, MockClipboard::default());

        let error = service
            .save(&png(b"edited"), Some(Path::new("/tmp/x.png")), true)
            .expect_err("export should fail");

        assert!(matches!(error, ApplicationError::Export(_)));
        assert!(service.clipboard.images.borrow().is_empty());
    }

    #[test]
    fn copy_only_copies_without_exporting() {
        let service = EditorOutputService::new(MockExporter::default(), MockClipboard::default());
        service.copy(&png(b"edited")).expect("copy succeeds");

        assert!(service.exporter.requests.borrow().is_empty());
        assert_eq!(
            service.clipboard.images.borrow().as_slice(),
            [b"edited".to_vec()]
        );
    }
}
