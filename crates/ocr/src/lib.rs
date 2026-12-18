//! Tesseract 5 OCR adapter.
//!
//! The adapter invokes the system `tesseract` executable directly (no shell),
//! requests TSV output, and converts it into the domain's structured document
//! model. Swapping OCR engines only requires providing another implementation
//! of [`lugsnap_application::OcrEngine`].

#![forbid(unsafe_code)]

mod parser;

use lugsnap_application::{OcrEngine, OcrError, OcrRequest, ToolError};
use lugsnap_domain::OcrDocument;
use lugsnap_process::{CommandRequest, ProcessError, ProcessRunner, SystemRunner};

use crate::parser::parse_tsv;

/// Recognizes text by spawning the system Tesseract executable.
#[derive(Debug, Clone, Copy, Default)]
pub struct TesseractEngine;

impl TesseractEngine {
    /// Creates an engine backed by the system `tesseract` command.
    pub fn new() -> Self {
        Self
    }
}

impl OcrEngine for TesseractEngine {
    fn recognize(&self, request: &OcrRequest) -> Result<OcrDocument, OcrError> {
        recognize_with(&SystemRunner, request)
    }
}

fn recognize_with(
    runner: &dyn ProcessRunner,
    request: &OcrRequest,
) -> Result<OcrDocument, OcrError> {
    if !request.image_path.is_file() {
        return Err(OcrError::InputNotFound(request.image_path.clone()));
    }

    let language = request.options.language().clone();
    let command = CommandRequest::new("tesseract")
        .arg(request.image_path.as_os_str().to_os_string())
        .arg("stdout")
        .arg("-l")
        .arg(language.as_str())
        .arg("tsv");

    let output = runner.run(&command).map_err(map_process_error)?;
    if !output.success {
        let message = output.error_message();
        return Err(OcrError::Tool(ToolError::CommandFailed {
            program: "tesseract".to_owned(),
            status: output.status,
            message,
        }));
    }

    parse_tsv(language, &output.stdout)
}

fn map_process_error(error: ProcessError) -> OcrError {
    OcrError::Tool(match error {
        ProcessError::MissingProgram { program, hint } => {
            ToolError::MissingProgram { program, hint }
        }
        ProcessError::Io { program, source } => ToolError::Io { program, source },
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::ffi::OsString;
    use std::path::PathBuf;

    use lugsnap_domain::{OcrLanguage, OcrOptions};
    use lugsnap_process::{CommandOutput, ProcessError};

    use super::*;

    struct ScriptedRunner {
        calls: RefCell<Vec<(String, Vec<OsString>)>>,
        results: RefCell<VecDeque<Result<CommandOutput, ProcessError>>>,
    }

    impl ScriptedRunner {
        fn new(results: Vec<Result<CommandOutput, ProcessError>>) -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                results: RefCell::new(VecDeque::from(results)),
            }
        }
    }

    impl ProcessRunner for ScriptedRunner {
        fn run(&self, request: &CommandRequest<'_>) -> Result<CommandOutput, ProcessError> {
            self.calls
                .borrow_mut()
                .push((request.program.to_owned(), request.args.clone()));
            self.results.borrow_mut().pop_front().unwrap_or_else(|| {
                Err(ProcessError::Io {
                    program: request.program.to_owned(),
                    source: std::io::Error::other("no scripted result"),
                })
            })
        }
    }

    fn header() -> &'static str {
        "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext"
    }

    fn temp_image() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("note.png");
        std::fs::write(&path, b"fixture").expect("write fixture");
        (dir, path)
    }

    fn request(path: PathBuf, language: &str) -> OcrRequest {
        OcrRequest {
            image_path: path,
            options: OcrOptions::new(OcrLanguage::new(language).expect("valid language")),
        }
    }

    fn success(stdout: &str) -> Result<CommandOutput, ProcessError> {
        Ok(CommandOutput {
            success: true,
            status: "exit status: 0".to_owned(),
            exit_code: Some(0),
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        })
    }

    #[test]
    fn invokes_tesseract_with_expected_arguments() {
        let (_dir, path) = temp_image();
        let stdout = format!(
            "{}\n5\t1\t1\t1\t1\t1\t10\t20\t30\t12\t91.5\tlugsnap\n",
            header()
        );
        let runner = ScriptedRunner::new(vec![success(&stdout)]);

        let document = recognize_with(&runner, &request(path.clone(), "eng+deu"))
            .expect("recognition succeeds");

        let calls = runner.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "tesseract");
        assert_eq!(
            calls[0].1,
            vec![
                path.into_os_string(),
                OsString::from("stdout"),
                OsString::from("-l"),
                OsString::from("eng+deu"),
                OsString::from("tsv"),
            ]
        );
        assert_eq!(document.language().as_str(), "eng+deu");
        assert_eq!(document.text(), "lugsnap");
    }

    #[test]
    fn missing_input_file_returns_input_not_found_without_running() {
        let runner = ScriptedRunner::new(Vec::new());
        let request = request(PathBuf::from("/definitely/not/here.png"), "eng");

        let error = recognize_with(&runner, &request).expect_err("must fail");

        assert!(matches!(error, OcrError::InputNotFound(_)));
        assert!(runner.calls.borrow().is_empty());
    }

    #[test]
    fn nonzero_exit_maps_to_command_failed_with_stderr() {
        let (_dir, path) = temp_image();
        let runner = ScriptedRunner::new(vec![Ok(CommandOutput {
            success: false,
            status: "exit status: 1".to_owned(),
            exit_code: Some(1),
            stdout: Vec::new(),
            stderr: b"Error opening data file eng.traineddata".to_vec(),
        })]);

        let error = recognize_with(&runner, &request(path, "eng")).expect_err("must fail");

        match error {
            OcrError::Tool(ToolError::CommandFailed {
                program, message, ..
            }) => {
                assert_eq!(program, "tesseract");
                assert_eq!(message, "Error opening data file eng.traineddata");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn missing_program_maps_to_tool_error() {
        let (_dir, path) = temp_image();
        let runner = ScriptedRunner::new(vec![Err(ProcessError::MissingProgram {
            program: "tesseract".to_owned(),
            hint: "install tesseract".to_owned(),
        })]);

        let error = recognize_with(&runner, &request(path, "eng")).expect_err("must fail");
        assert!(matches!(
            error,
            OcrError::Tool(ToolError::MissingProgram { ref program, .. }) if program == "tesseract"
        ));
    }
}
