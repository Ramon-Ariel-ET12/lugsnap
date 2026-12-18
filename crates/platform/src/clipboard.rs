//! Wayland clipboard integration using `wl-copy`.

use std::time::Duration;

use lugsnap_core::application::{Clipboard, ClipboardError, ToolError};
use lugsnap_core::domain::EncodedImage;
use lugsnap_io::process::{CommandRequest, ProcessError, ProcessRunner, SystemRunner};

use crate::wayland::WaylandSession;

/// Copies images and text with the `wl-copy` utility.
#[derive(Debug, Clone, Copy, Default)]
pub struct WlCopyClipboard;

impl WlCopyClipboard {
    /// Creates a clipboard adapter.
    pub fn new() -> Self {
        Self
    }
}

impl Clipboard for WlCopyClipboard {
    fn copy_image(&self, image: &EncodedImage) -> Result<(), ClipboardError> {
        ensure_wayland()?;
        let png = convert_to_png(image)?;
        copy(&SystemRunner, &["-t", "image/png"], &png)
    }

    fn copy_text(&self, text: &str) -> Result<(), ClipboardError> {
        ensure_wayland()?;
        copy(&SystemRunner, &[], text.as_bytes())
    }
}

fn convert_to_png(image: &EncodedImage) -> Result<Vec<u8>, ClipboardError> {
    lugsnap_io::image::encode_to_png(image)
        .map_err(|error| ClipboardError::Encode(error.to_string()))
}

fn ensure_wayland() -> Result<(), ClipboardError> {
    WaylandSession::detect()
        .map(|_| ())
        .map_err(|error| ClipboardError::UnsupportedSession(error.to_string()))
}

fn copy<R: ProcessRunner>(runner: &R, args: &[&str], bytes: &[u8]) -> Result<(), ClipboardError> {
    let mut request = CommandRequest::new("wl-copy")
        .stdin(bytes)
        .discard_output()
        .timeout(Duration::from_secs(10));
    for arg in args {
        request = request.arg(*arg);
    }

    let output = runner.run(&request).map_err(map_process_error)?;
    if !output.success {
        let message = output.error_message();
        return Err(ClipboardError::Tool(ToolError::CommandFailed {
            program: "wl-copy".to_owned(),
            status: output.status,
            message,
        }));
    }
    Ok(())
}

fn map_process_error(error: ProcessError) -> ClipboardError {
    ClipboardError::Tool(match error {
        ProcessError::MissingProgram { program, hint } => {
            ToolError::MissingProgram { program, hint }
        }
        ProcessError::Io { program, source } => ToolError::Io { program, source },
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use lugsnap_io::process::CommandOutput;

    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct RecordedCall {
        program: String,
        args: Vec<String>,
        stdin: Option<Vec<u8>>,
        capture_output: bool,
    }

    #[derive(Default)]
    struct FakeRunner {
        calls: RefCell<Vec<RecordedCall>>,
        result: RefCell<Option<Result<CommandOutput, ProcessError>>>,
    }

    impl ProcessRunner for FakeRunner {
        fn run(&self, request: &CommandRequest<'_>) -> Result<CommandOutput, ProcessError> {
            self.calls.borrow_mut().push(RecordedCall {
                program: request.program.to_owned(),
                args: request
                    .args
                    .iter()
                    .map(|arg| arg.to_string_lossy().into_owned())
                    .collect(),
                stdin: request.stdin.map(<[u8]>::to_vec),
                capture_output: request.capture_output,
            });
            self.result.borrow_mut().take().unwrap_or_else(|| {
                Ok(CommandOutput {
                    success: true,
                    status: "exit status: 0".to_owned(),
                    exit_code: Some(0),
                    stdout: Vec::new(),
                    stderr: Vec::new(),
                })
            })
        }
    }

    #[test]
    fn copies_png_with_type_and_discards_output() {
        let runner = FakeRunner::default();

        copy(&runner, &["-t", "image/png"], b"png-bytes").expect("copy succeeds");

        let calls = runner.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].program, "wl-copy");
        assert_eq!(calls[0].args, ["-t", "image/png"]);
        assert_eq!(calls[0].stdin.as_deref(), Some(b"png-bytes".as_slice()));
        assert!(
            !calls[0].capture_output,
            "wl-copy output must be discarded to avoid fork hangs"
        );
    }

    #[test]
    fn copies_text_without_type_flag() {
        let runner = FakeRunner::default();

        copy(&runner, &[], b"recognized text").expect("copy succeeds");

        let calls = runner.calls.borrow();
        assert_eq!(calls[0].args, Vec::<String>::new());
        assert_eq!(
            calls[0].stdin.as_deref(),
            Some(b"recognized text".as_slice())
        );
    }

    #[test]
    fn converts_ppm_to_png_before_copying() {
        let mut ppm = b"P6\n2 1\n255\n".to_vec();
        ppm.extend_from_slice(&[255, 0, 0, 0, 255, 0]);
        let image =
            EncodedImage::new(lugsnap_core::domain::ImageFormat::Ppm, ppm).expect("encoded");

        let png = convert_to_png(&image).expect("conversion succeeds");

        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn passes_png_through_unchanged() {
        let image = EncodedImage::new(
            lugsnap_core::domain::ImageFormat::Png,
            b"png-bytes".to_vec(),
        )
        .expect("encoded");
        assert_eq!(convert_to_png(&image).expect("conversion"), b"png-bytes");
    }

    #[test]
    fn maps_nonzero_exit_to_command_failed() {
        let runner = FakeRunner::default();
        runner.result.replace(Some(Ok(CommandOutput {
            success: false,
            status: "exit status: 1".to_owned(),
            exit_code: Some(1),
            stdout: Vec::new(),
            stderr: Vec::new(),
        })));

        let error = copy(&runner, &[], b"text").expect_err("must fail");
        match error {
            ClipboardError::Tool(ToolError::CommandFailed {
                program,
                status,
                message,
            }) => {
                assert_eq!(program, "wl-copy");
                assert_eq!(status, "exit status: 1");
                assert_eq!(message, "no error output");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn maps_missing_program_to_tool_error() {
        let runner = FakeRunner::default();
        runner
            .result
            .replace(Some(Err(ProcessError::MissingProgram {
                program: "wl-copy".to_owned(),
                hint: "install wl-clipboard".to_owned(),
            })));

        let error = copy(&runner, &[], b"text").expect_err("must fail");
        assert!(matches!(
            error,
            ClipboardError::Tool(ToolError::MissingProgram { .. })
        ));
    }
}
