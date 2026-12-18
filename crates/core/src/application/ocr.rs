use std::path::PathBuf;

use crate::application::error::ApplicationError;
use crate::application::ports::{Clipboard, OcrEngine, OcrRequest};
use crate::domain::{EncodedImage, OcrDocument, OcrOptions};

/// Request to recognize text in an existing image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrCommand {
    /// Image file to recognize.
    pub image_path: PathBuf,
    /// Recognition options.
    pub options: OcrOptions,
    /// Whether to copy recognized text to the clipboard.
    pub copy: bool,
}

/// Result of an OCR use case invocation.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrResult {
    /// Structured recognition result.
    pub document: OcrDocument,
    /// Whether recognized text was copied to the clipboard.
    pub copied: bool,
}

/// Coordinates OCR recognition and optional clipboard copy.
pub struct OcrService<O, C> {
    engine: O,
    clipboard: C,
}

impl<O, C> OcrService<O, C>
where
    O: OcrEngine,
    C: Clipboard,
{
    /// Creates an OCR service from its engine and clipboard ports.
    pub fn new(engine: O, clipboard: C) -> Self {
        Self { engine, clipboard }
    }

    /// Recognizes text and optionally copies the recognized text.
    ///
    /// Input availability is validated by the OCR engine adapter, keeping
    /// filesystem access out of the application layer.
    pub fn execute(&self, command: OcrCommand) -> Result<OcrResult, ApplicationError> {
        let request = OcrRequest {
            image_path: command.image_path,
            options: command.options,
        };
        let document = self.engine.recognize(&request)?;

        if command.copy {
            self.clipboard.copy_text(&document.text())?;
        }

        Ok(OcrResult {
            document,
            copied: command.copy,
        })
    }

    /// Recognizes text in an in-memory encoded image without requiring the
    /// caller to create a temporary file.
    pub fn recognize_encoded(
        &self,
        image: &EncodedImage,
        options: OcrOptions,
    ) -> Result<OcrDocument, ApplicationError> {
        self.engine
            .recognize_encoded(image, &options)
            .map_err(Into::into)
    }

    /// Copies recognized text through the clipboard port.
    pub fn copy_text(&self, text: &str) -> Result<(), ApplicationError> {
        self.clipboard.copy_text(text).map_err(Into::into)
    }

    /// Lists language data names reported as installed by the engine.
    pub fn available_languages(&self) -> Result<Vec<String>, ApplicationError> {
        self.engine.available_languages().map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use crate::application::error::{ClipboardError, OcrError};
    use crate::application::ports::Clipboard;
    use crate::domain::{
        Confidence, EncodedImage, OcrBlock, OcrLanguage, OcrLine, OcrOptions, OcrWord, Rect,
    };

    use super::*;

    struct MockEngine {
        requests: RefCell<Vec<OcrRequest>>,
        encoded_requests: RefCell<Vec<(EncodedImage, OcrOptions)>>,
        fail: bool,
    }

    fn mock_document(language: &OcrLanguage) -> OcrDocument {
        let rect = Rect::new(0, 0, 10, 10).expect("valid rectangle");
        let confidence = Confidence::new(88.5).expect("valid confidence");
        let word = OcrWord::new("lugsnap", rect, confidence);
        let line = OcrLine::new("lugsnap", rect, confidence, vec![word]);
        let block = OcrBlock::new("lugsnap", rect, confidence, vec![line]);
        OcrDocument::new(language.clone(), vec![block])
    }

    impl OcrEngine for MockEngine {
        fn recognize(&self, request: &OcrRequest) -> Result<OcrDocument, OcrError> {
            self.requests.borrow_mut().push(request.clone());
            if self.fail {
                return Err(OcrError::InvalidOutput("mock failure".to_owned()));
            }
            Ok(mock_document(request.options.language()))
        }

        fn recognize_encoded(
            &self,
            image: &EncodedImage,
            options: &OcrOptions,
        ) -> Result<OcrDocument, OcrError> {
            self.encoded_requests
                .borrow_mut()
                .push((image.clone(), options.clone()));
            if self.fail {
                return Err(OcrError::InvalidOutput("mock failure".to_owned()));
            }
            Ok(mock_document(options.language()))
        }

        fn available_languages(&self) -> Result<Vec<String>, OcrError> {
            if self.fail {
                return Err(OcrError::InvalidOutput("mock failure".to_owned()));
            }
            Ok(vec!["eng".to_owned(), "deu".to_owned(), "spa".to_owned()])
        }
    }

    #[derive(Default)]
    struct MockClipboard {
        texts: RefCell<Vec<String>>,
    }

    impl Clipboard for MockClipboard {
        fn copy_image(&self, _image: &EncodedImage) -> Result<(), ClipboardError> {
            unreachable!("OCR tests do not copy images")
        }

        fn copy_text(&self, text: &str) -> Result<(), ClipboardError> {
            self.texts.borrow_mut().push(text.to_owned());
            Ok(())
        }
    }

    fn temp_image() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("image.png");
        std::fs::write(&path, b"not decoded by the mock").expect("write fixture");
        (dir, path)
    }

    #[test]
    fn recognizes_and_returns_document_without_copy() {
        let (_dir, path) = temp_image();
        let engine = MockEngine {
            requests: RefCell::new(Vec::new()),
            encoded_requests: RefCell::new(Vec::new()),
            fail: false,
        };
        let service = OcrService::new(engine, MockClipboard::default());
        let language = OcrLanguage::new("eng+deu").expect("valid language");

        let result = service
            .execute(OcrCommand {
                image_path: path.clone(),
                options: OcrOptions::new(language.clone()),
                copy: false,
            })
            .expect("OCR succeeds");

        assert_eq!(result.document.text(), "lugsnap");
        assert_eq!(result.document.language(), &language);
        assert!(!result.copied);
        let requests = service.engine.requests.borrow();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].image_path, path);
        assert_eq!(requests[0].options.language(), &language);
        assert!(service.clipboard.texts.borrow().is_empty());
    }

    #[test]
    fn copies_recognized_text_when_requested() {
        let (_dir, path) = temp_image();
        let engine = MockEngine {
            requests: RefCell::new(Vec::new()),
            encoded_requests: RefCell::new(Vec::new()),
            fail: false,
        };
        let service = OcrService::new(engine, MockClipboard::default());

        let result = service
            .execute(OcrCommand {
                image_path: path,
                options: OcrOptions::default(),
                copy: true,
            })
            .expect("OCR succeeds");

        assert!(result.copied);
        assert_eq!(service.clipboard.texts.borrow().as_slice(), ["lugsnap"]);
    }

    #[test]
    fn recognizes_encoded_image_through_engine_without_file() {
        let engine = MockEngine {
            requests: RefCell::new(Vec::new()),
            encoded_requests: RefCell::new(Vec::new()),
            fail: false,
        };
        let service = OcrService::new(engine, MockClipboard::default());
        let image =
            EncodedImage::new(crate::domain::ImageFormat::Png, b"png".to_vec()).expect("image");
        let language = OcrLanguage::new("spa").expect("language");

        let document = service
            .recognize_encoded(&image, OcrOptions::new(language.clone()))
            .expect("encoded OCR succeeds");
        assert_eq!(document.language(), &language);
        assert_eq!(document.text(), "lugsnap");
        let requests = service.engine.encoded_requests.borrow();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].0, image);
        assert_eq!(requests[0].1.language(), &language);
        assert!(service.engine.requests.borrow().is_empty());
    }

    #[test]
    fn lists_available_languages_through_engine() {
        let engine = MockEngine {
            requests: RefCell::new(Vec::new()),
            encoded_requests: RefCell::new(Vec::new()),
            fail: false,
        };
        let service = OcrService::new(engine, MockClipboard::default());
        assert_eq!(
            service.available_languages().expect("languages"),
            vec!["eng", "deu", "spa"]
        );
    }

    #[test]
    fn copies_text_through_clipboard_port() {
        let engine = MockEngine {
            requests: RefCell::new(Vec::new()),
            encoded_requests: RefCell::new(Vec::new()),
            fail: false,
        };
        let service = OcrService::new(engine, MockClipboard::default());
        service.copy_text("recognized").expect("copy text");
        assert_eq!(service.clipboard.texts.borrow().as_slice(), ["recognized"]);
    }

    #[test]
    fn engine_failure_is_propagated_without_copy() {
        let (_dir, path) = temp_image();
        let engine = MockEngine {
            requests: RefCell::new(Vec::new()),
            encoded_requests: RefCell::new(Vec::new()),
            fail: true,
        };
        let service = OcrService::new(engine, MockClipboard::default());

        let error = service
            .execute(OcrCommand {
                image_path: path,
                options: OcrOptions::default(),
                copy: true,
            })
            .expect_err("engine failure must propagate");

        assert!(matches!(
            error,
            ApplicationError::Ocr(OcrError::InvalidOutput(_))
        ));
        assert!(service.clipboard.texts.borrow().is_empty());
    }
}
