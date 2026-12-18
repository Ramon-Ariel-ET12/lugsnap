//! Tesseract 5 OCR adapter.
//!
//! The adapter invokes the system `tesseract` executable directly (no shell),
//! requests hOCR output with character boxes enabled, and converts it into the
//! domain's structured document model. Swapping OCR engines only requires
//! providing another implementation of [`lugsnap_core::application::OcrEngine`].

mod parser;

use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use lugsnap_core::application::{OcrEngine, OcrError, OcrRequest, ToolError};
use lugsnap_core::domain::{EncodedImage, OcrDocument, OcrLanguage, OcrOptions};
use lugsnap_io::process::{CommandRequest, ProcessError, ProcessRunner, SystemRunner};

use self::parser::parse_hocr;

/// Recognizes text by spawning the system Tesseract executable.
#[derive(Debug, Clone, Copy, Default)]
pub struct TesseractEngine;

impl TesseractEngine {
    /// Creates an engine backed by the system `tesseract` command.
    pub fn new() -> Self {
        Self
    }

    /// Lists language data names reported by the installed Tesseract binary.
    pub fn languages(&self) -> Result<Vec<String>, OcrError> {
        system_languages()
    }
}

impl OcrEngine for TesseractEngine {
    fn recognize(&self, request: &OcrRequest) -> Result<OcrDocument, OcrError> {
        if !request.image_path.is_file() {
            return Err(OcrError::InputNotFound(request.image_path.clone()));
        }
        validate_language_cached(request.options.language())?;
        run_tesseract_with(
            &SystemRunner,
            &request.image_path,
            request.options.language(),
        )
    }

    fn recognize_encoded(
        &self,
        image: &EncodedImage,
        options: &OcrOptions,
    ) -> Result<OcrDocument, OcrError> {
        validate_language_cached(options.language())?;
        recognize_encoded_command(&SystemRunner, image, options)
    }

    fn available_languages(&self) -> Result<Vec<String>, OcrError> {
        system_languages()
    }
}

fn system_languages() -> Result<Vec<String>, OcrError> {
    static CACHE: OnceLock<Vec<String>> = OnceLock::new();
    if let Some(languages) = CACHE.get() {
        return Ok(languages.clone());
    }
    let languages = list_languages_with(&SystemRunner)?;
    let _ = CACHE.set(languages.clone());
    Ok(languages)
}

fn validate_language_cached(language: &OcrLanguage) -> Result<(), OcrError> {
    let available = system_languages()?;
    validate_language_against_available(language, available)
}

fn recognize_encoded_command(
    runner: &dyn ProcessRunner,
    image: &EncodedImage,
    options: &OcrOptions,
) -> Result<OcrDocument, OcrError> {
    // Tesseract's `stdin` input keeps the recognized image in memory and avoids
    // creating a temporary file on disk.
    let command = CommandRequest::new("tesseract")
        .arg("stdin")
        .arg("stdout")
        .arg("-l")
        .arg(options.language().as_str())
        .arg("-c")
        .arg("hocr_char_boxes=1")
        .arg("hocr")
        .stdin(image.bytes())
        .timeout(Duration::from_secs(120));
    run_tesseract_command(runner, &command, options.language())
}

#[cfg(test)]
fn recognize_encoded_with(
    runner: &dyn ProcessRunner,
    image: &EncodedImage,
    options: &OcrOptions,
) -> Result<OcrDocument, OcrError> {
    validate_language_with(runner, options.language())?;
    recognize_encoded_command(runner, image, options)
}

#[cfg(test)]
fn recognize_with(
    runner: &dyn ProcessRunner,
    request: &OcrRequest,
) -> Result<OcrDocument, OcrError> {
    if !request.image_path.is_file() {
        return Err(OcrError::InputNotFound(request.image_path.clone()));
    }
    validate_language_with(runner, request.options.language())?;
    run_tesseract_with(runner, &request.image_path, request.options.language())
}

fn run_tesseract_with(
    runner: &dyn ProcessRunner,
    image_path: &Path,
    language: &OcrLanguage,
) -> Result<OcrDocument, OcrError> {
    let command = CommandRequest::new("tesseract")
        .arg(image_path.as_os_str().to_os_string())
        .arg("stdout")
        .arg("-l")
        .arg(language.as_str())
        .arg("-c")
        .arg("hocr_char_boxes=1")
        .arg("hocr")
        .timeout(Duration::from_secs(120));
    run_tesseract_command(runner, &command, language)
}

fn run_tesseract_command(
    runner: &dyn ProcessRunner,
    command: &CommandRequest<'_>,
    language: &OcrLanguage,
) -> Result<OcrDocument, OcrError> {
    let output = runner.run(command).map_err(map_process_error)?;
    if !output.success {
        let message = output.error_message();
        return Err(OcrError::Tool(ToolError::CommandFailed {
            program: "tesseract".to_owned(),
            status: output.status,
            message,
        }));
    }

    parse_hocr(language.clone(), &output.stdout)
}

fn list_languages_with(runner: &dyn ProcessRunner) -> Result<Vec<String>, OcrError> {
    let output = runner
        .run(
            &CommandRequest::new("tesseract")
                .arg("--list-langs")
                .timeout(Duration::from_secs(15)),
        )
        .map_err(map_process_error)?;
    if !output.success {
        let message = output.error_message();
        return Err(OcrError::Tool(ToolError::CommandFailed {
            program: "tesseract".to_owned(),
            status: output.status,
            message,
        }));
    }
    let bytes = if output.stdout.is_empty() {
        &output.stderr
    } else {
        &output.stdout
    };
    let text = std::str::from_utf8(bytes).map_err(|_| {
        OcrError::InvalidOutput("tesseract --list-langs output is not valid UTF-8".to_owned())
    })?;
    parse_language_list(text)
}

fn parse_language_list(text: &str) -> Result<Vec<String>, OcrError> {
    let mut languages = Vec::new();
    let mut saw_header = false;
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        if line.starts_with("List of available languages") {
            saw_header = true;
            continue;
        }
        if line.ends_with(':') || line.contains(char::is_whitespace) {
            continue;
        }
        languages.push(line.to_owned());
    }
    languages.sort();
    languages.dedup();
    if !saw_header {
        return Err(OcrError::InvalidOutput(
            "tesseract --list-langs returned no language list".to_owned(),
        ));
    }
    Ok(languages)
}

#[cfg(test)]
fn validate_language_with(
    runner: &dyn ProcessRunner,
    language: &OcrLanguage,
) -> Result<(), OcrError> {
    let available = list_languages_with(runner)?;
    validate_language_against_available(language, available)
}

fn validate_language_against_available(
    language: &OcrLanguage,
    available: Vec<String>,
) -> Result<(), OcrError> {
    let mut missing: Vec<String> = Vec::new();
    for segment in language.segments() {
        if !available.iter().any(|installed| installed == segment)
            && !missing.iter().any(|seen| seen == segment)
        {
            missing.push(segment.to_owned());
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(OcrError::MissingLanguages {
            hint: lugsnap_io::process::tesseract_language_install_hint(&missing),
            missing,
            available,
        })
    }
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

    use lugsnap_core::domain::{OcrLanguage, OcrOptions};
    use lugsnap_io::process::{CommandOutput, ProcessError};

    use super::*;

    type RecordedCall = (String, Vec<OsString>, Vec<u8>);

    struct ScriptedRunner {
        calls: RefCell<Vec<RecordedCall>>,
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
            self.calls.borrow_mut().push((
                request.program.to_owned(),
                request.args.clone(),
                request.stdin.unwrap_or(&[]).to_vec(),
            ));
            self.results.borrow_mut().pop_front().unwrap_or_else(|| {
                Err(ProcessError::Io {
                    program: request.program.to_owned(),
                    source: std::io::Error::other("no scripted result"),
                })
            })
        }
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

    fn command_output(stdout: &[u8], stderr: &[u8], success: bool) -> CommandOutput {
        CommandOutput {
            success,
            status: if success {
                "exit status: 0"
            } else {
                "exit status: 1"
            }
            .to_owned(),
            exit_code: Some(if success { 0 } else { 1 }),
            stdout: stdout.to_vec(),
            stderr: stderr.to_vec(),
        }
    }

    fn success(stdout: &str) -> Result<CommandOutput, ProcessError> {
        Ok(command_output(stdout.as_bytes(), &[], true))
    }

    fn languages(list: &[&str]) -> Result<CommandOutput, ProcessError> {
        let mut text = format!(
            "List of available languages in \"/usr/share/tessdata\" ({}):\n",
            list.len()
        );
        for language in list {
            text.push_str(language);
            text.push('\n');
        }
        success(&text)
    }

    fn hocr_with_word() -> String {
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<html><body><div class='ocr_page' title='bbox 0 0 100 100'><div class='ocr_carea' title='bbox 10 20 40 32'><span class='ocr_line' title='bbox 10 20 40 32'><span class='ocrx_word' title='bbox 10 20 40 32; x_wconf 91.5'><span class='ocrx_cinfo' title='x_bboxes 10 20 15 32; x_conf 99'>l</span><span class='ocrx_cinfo' title='x_bboxes 16 20 40 32; x_conf 98'>ugsnap</span></span></span></div></div></body></html>\n".to_owned()
    }

    #[test]
    fn recognizes_encoded_png_via_stdin_without_temp_file() {
        let stdout = hocr_with_word();
        let runner = ScriptedRunner::new(vec![languages(&["eng", "deu"]), success(&stdout)]);
        let image = EncodedImage::new(
            lugsnap_core::domain::ImageFormat::Png,
            b"png-bytes".to_vec(),
        )
        .expect("non-empty");
        let options = OcrOptions::new(OcrLanguage::new("eng").expect("language"));

        let document = recognize_encoded_with(&runner, &image, &options).expect("ocr");
        assert_eq!(document.text(), "lugsnap");
        let calls = runner.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "tesseract");
        assert_eq!(calls[0].1, vec![OsString::from("--list-langs")]);
        assert_eq!(calls[1].0, "tesseract");
        assert_eq!(
            calls[1].1,
            vec![
                OsString::from("stdin"),
                OsString::from("stdout"),
                OsString::from("-l"),
                OsString::from("eng"),
                OsString::from("-c"),
                OsString::from("hocr_char_boxes=1"),
                OsString::from("hocr"),
            ]
        );
        assert_eq!(calls[1].2, b"png-bytes");
    }

    #[test]
    fn recognizes_encoded_ppm_and_propagates_missing_engine() {
        let runner = ScriptedRunner::new(vec![Err(ProcessError::MissingProgram {
            program: "tesseract".to_owned(),
            hint: "install tesseract".to_owned(),
        })]);
        let image = EncodedImage::new(
            lugsnap_core::domain::ImageFormat::Ppm,
            b"ppm-bytes".to_vec(),
        )
        .expect("non-empty");
        let options = OcrOptions::new(OcrLanguage::new("eng").expect("language"));

        let error = recognize_encoded_with(&runner, &image, &options).expect_err("missing tool");
        assert!(matches!(
            error,
            OcrError::Tool(ToolError::MissingProgram { ref program, .. }) if program == "tesseract"
        ));
        let calls = runner.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, vec![OsString::from("--list-langs")]);
    }

    #[test]
    fn validated_encoded_ppm_passes_bytes_via_stdin() {
        let stdout = hocr_with_word();
        let runner = ScriptedRunner::new(vec![languages(&["eng"]), success(&stdout)]);
        let image = EncodedImage::new(
            lugsnap_core::domain::ImageFormat::Ppm,
            b"ppm-bytes".to_vec(),
        )
        .expect("non-empty");
        let options = OcrOptions::new(OcrLanguage::new("eng").expect("language"));

        let document = recognize_encoded_with(&runner, &image, &options).expect("ocr");
        assert_eq!(document.text(), "lugsnap");
        let calls = runner.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].1[0], OsString::from("stdin"));
        assert_eq!(calls[1].2, b"ppm-bytes");
    }

    #[test]
    fn invokes_tesseract_with_expected_arguments() {
        let (_dir, path) = temp_image();
        let runner =
            ScriptedRunner::new(vec![languages(&["eng", "deu"]), success(&hocr_with_word())]);

        let document = recognize_with(&runner, &request(path.clone(), "eng+deu"))
            .expect("recognition succeeds");

        let calls = runner.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].1, vec![OsString::from("--list-langs")]);
        assert_eq!(calls[1].0, "tesseract");
        assert_eq!(
            calls[1].1,
            vec![
                path.into_os_string(),
                OsString::from("stdout"),
                OsString::from("-l"),
                OsString::from("eng+deu"),
                OsString::from("-c"),
                OsString::from("hocr_char_boxes=1"),
                OsString::from("hocr"),
            ]
        );
        assert_eq!(document.language().as_str(), "eng+deu");
        assert_eq!(document.text(), "lugsnap");
        let word = &document.blocks()[0].lines()[0].words()[0];
        assert_eq!(word.characters().len(), 2);
        assert_eq!(word.characters()[0].text(), "l");
        assert_eq!(word.characters()[1].text(), "ugsnap");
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
        let runner = ScriptedRunner::new(vec![
            languages(&["eng"]),
            Ok(command_output(
                &[],
                b"Error opening data file eng.traineddata",
                false,
            )),
        ]);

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
        assert_eq!(runner.calls.borrow().len(), 2);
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

    #[test]
    fn missing_single_language_reports_missing_available_and_hint() {
        let (_dir, path) = temp_image();
        let runner = ScriptedRunner::new(vec![languages(&["eng", "osd"])]);

        let error = recognize_with(&runner, &request(path, "eng+deu")).expect_err("missing deu");
        match error {
            OcrError::MissingLanguages {
                missing,
                available,
                hint,
            } => {
                assert_eq!(missing, vec!["deu"]);
                assert_eq!(available, vec!["eng", "osd"]);
                assert!(hint.contains("tesseract-data-deu"));
                assert!(hint.contains("tesseract-ocr-deu"));
            }
            other => panic!("unexpected error: {other}"),
        }
        assert_eq!(runner.calls.borrow().len(), 1);
    }

    #[test]
    fn missing_multiple_languages_are_deduplicated_and_all_reported() {
        let (_dir, path) = temp_image();
        let runner = ScriptedRunner::new(vec![languages(&["eng"])]);

        let error = recognize_with(&runner, &request(path, "deu+spa+deu")).expect_err("missing");
        match error {
            OcrError::MissingLanguages {
                missing,
                available,
                hint,
            } => {
                assert_eq!(missing, vec!["deu", "spa"]);
                assert_eq!(available, vec!["eng"]);
                assert!(hint.contains("tesseract-data-deu tesseract-data-spa"));
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn zero_installed_languages_reports_none_and_valid_install_hint() {
        let (_dir, path) = temp_image();
        let runner = ScriptedRunner::new(vec![Ok(command_output(
            b"List of available languages in \"/tmp/tessdata\" (0):\n",
            &[],
            true,
        ))]);

        let error = recognize_with(&runner, &request(path, "eng")).expect_err("missing");
        match error {
            OcrError::MissingLanguages {
                missing, available, ..
            } => {
                assert_eq!(missing, vec!["eng"]);
                assert!(available.is_empty());
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn language_list_parsing_handles_bom_blank_lines_bad_output_and_failures() {
        assert_eq!(
            parse_language_list("\u{feff}List of available languages (2):\r\neng\r\ndeu\r\n")
                .expect("parsed"),
            vec!["deu", "eng"]
        );
        assert_eq!(
            parse_language_list("List of available languages (0):").expect("empty"),
            Vec::<String>::new()
        );
        assert!(parse_language_list("garbage").is_err());

        let (_dir, path) = temp_image();
        let runner = ScriptedRunner::new(vec![Ok(command_output(b"", b"boom", false))]);
        let error = recognize_with(&runner, &request(path, "eng")).expect_err("failed");
        assert!(matches!(
            error,
            OcrError::Tool(ToolError::CommandFailed { .. })
        ));
    }
}
