use std::path::PathBuf;

use lugsnap_domain::{OcrDocument, OcrOptions};

use crate::error::ApplicationError;
use crate::ports::{Clipboard, OcrEngine, OcrRequest};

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
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use lugsnap_domain::{Confidence, OcrBlock, OcrLanguage, OcrLine, OcrWord, Rect};

    use super::*;
    use crate::error::{ClipboardError, OcrError};
    use crate::ports::Clipboard;

    struct MockEngine {
        requests: RefCell<Vec<OcrRequest>>,
        fail: bool,
    }

    impl OcrEngine for MockEngine {
        fn recognize(&self, request: &OcrRequest) -> Result<OcrDocument, OcrError> {
            self.requests.borrow_mut().push(request.clone());
            if self.fail {
                return Err(OcrError::InvalidOutput("mock failure".to_owned()));
            }
            let rect = Rect::new(0, 0, 10, 10).expect("valid rectangle");
            let confidence = Confidence::new(88.5).expect("valid confidence");
            let word = OcrWord::new("lugsnap", rect, confidence);
            let line = OcrLine::new("lugsnap", rect, confidence, vec![word]);
            let block = OcrBlock::new("lugsnap", rect, confidence, vec![line]);
            Ok(OcrDocument::new(
                request.options.language().clone(),
                vec![block],
            ))
        }
    }

    #[derive(Default)]
    struct MockClipboard {
        texts: RefCell<Vec<String>>,
    }

    impl Clipboard for MockClipboard {
        fn copy_image_png(&self, _png: &[u8]) -> Result<(), ClipboardError> {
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
    fn engine_failure_is_propagated_without_copy() {
        let (_dir, path) = temp_image();
        let engine = MockEngine {
            requests: RefCell::new(Vec::new()),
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
