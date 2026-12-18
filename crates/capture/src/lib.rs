//! Wayland screenshot capture through `slurp` and `grim`.
//!
//! Programs are executed directly with explicit arguments through
//! [`lugsnap_process`]; no shell is involved. The internal runner abstraction
//! keeps the capture flow testable without a running compositor.

#![forbid(unsafe_code)]

mod geometry;

use lugsnap_application::{CaptureError, ScreenCapture, ToolError};
use lugsnap_domain::{CaptureTarget, CapturedScreenshot, Rect};
use lugsnap_platform_wayland::WaylandSession;
use lugsnap_process::{CommandRequest, ProcessError, ProcessRunner, SystemRunner};

use crate::geometry::parse_region_geometry;

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Captures screenshots on a wlroots-compatible Wayland session.
#[derive(Debug, Clone, Copy, Default)]
pub struct WaylandCapture;

impl WaylandCapture {
    /// Creates a capture adapter backed by the system `slurp` and `grim`.
    pub fn new() -> Self {
        Self
    }
}

impl ScreenCapture for WaylandCapture {
    fn capture(&self, target: &CaptureTarget) -> Result<CapturedScreenshot, CaptureError> {
        WaylandSession::detect()
            .map_err(|error| CaptureError::UnsupportedSession(error.to_string()))?;
        capture_with(&SystemRunner, target)
    }
}

fn capture_with(
    runner: &dyn ProcessRunner,
    target: &CaptureTarget,
) -> Result<CapturedScreenshot, CaptureError> {
    match target {
        CaptureTarget::Region => {
            let region = select_region(runner)?;
            run_grim(runner, Some(&region), None, Some(region))
        }
        CaptureTarget::Fullscreen => run_grim(runner, None, None, None),
        CaptureTarget::Monitor(monitor) => run_grim(runner, None, Some(monitor.as_str()), None),
    }
}

fn select_region(runner: &dyn ProcessRunner) -> Result<Rect, CaptureError> {
    let output = runner
        .run(&CommandRequest::new("slurp"))
        .map_err(map_process_error)?;

    if output.success {
        let geometry = String::from_utf8_lossy(&output.stdout);
        let geometry = geometry.trim();
        if geometry.is_empty() {
            return Err(CaptureError::Cancelled);
        }
        return parse_region_geometry(geometry).map_err(|reason| {
            CaptureError::InvalidOutput(format!(
                "could not parse slurp geometry `{geometry}`: {reason}"
            ))
        });
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.exit_code == Some(1) && stderr.trim().is_empty() {
        // slurp exits with code 1 and no diagnostic when the selection is dismissed.
        return Err(CaptureError::Cancelled);
    }

    let message = output.error_message();
    Err(CaptureError::Tool(ToolError::CommandFailed {
        program: "slurp".to_owned(),
        status: output.status,
        message,
    }))
}

fn run_grim(
    runner: &dyn ProcessRunner,
    region: Option<&Rect>,
    monitor: Option<&str>,
    selected_region: Option<Rect>,
) -> Result<CapturedScreenshot, CaptureError> {
    let mut request = CommandRequest::new("grim");
    if let Some(region) = region {
        request = request.arg("-g").arg(region.to_string());
    }
    if let Some(monitor) = monitor {
        request = request.arg("-o").arg(monitor);
    }
    request = request.arg("-t").arg("png").arg("-");

    let output = runner.run(&request).map_err(map_process_error)?;
    if !output.success {
        let message = output.error_message();
        return Err(CaptureError::Tool(ToolError::CommandFailed {
            program: "grim".to_owned(),
            status: output.status,
            message,
        }));
    }

    if !output.stdout.starts_with(PNG_SIGNATURE) {
        return Err(CaptureError::InvalidOutput(
            "grim did not return PNG data".to_owned(),
        ));
    }

    CapturedScreenshot::new(output.stdout, selected_region)
        .map_err(|error| CaptureError::InvalidOutput(error.to_string()))
}

fn map_process_error(error: ProcessError) -> CaptureError {
    CaptureError::Tool(match error {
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

    use super::*;
    use lugsnap_domain::MonitorName;
    use lugsnap_process::{CommandOutput, ProcessError};

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Invocation {
        program: String,
        args: Vec<String>,
    }

    struct ScriptedRunner {
        invocations: RefCell<Vec<Invocation>>,
        results: RefCell<VecDeque<Result<CommandOutput, ProcessError>>>,
    }

    impl ScriptedRunner {
        fn new(results: Vec<Result<CommandOutput, ProcessError>>) -> Self {
            Self {
                invocations: RefCell::new(Vec::new()),
                results: RefCell::new(VecDeque::from(results)),
            }
        }

        fn invocations(&self) -> Vec<Invocation> {
            self.invocations.borrow().clone()
        }
    }

    impl ProcessRunner for ScriptedRunner {
        fn run(&self, request: &CommandRequest<'_>) -> Result<CommandOutput, ProcessError> {
            self.invocations.borrow_mut().push(Invocation {
                program: request.program.to_owned(),
                args: request
                    .args
                    .iter()
                    .map(|arg| arg.to_string_lossy().into_owned())
                    .collect(),
            });
            self.results.borrow_mut().pop_front().unwrap_or_else(|| {
                Err(ProcessError::Io {
                    program: request.program.to_owned(),
                    source: std::io::Error::other("no scripted result"),
                })
            })
        }
    }

    fn success(stdout: &[u8]) -> Result<CommandOutput, ProcessError> {
        Ok(CommandOutput {
            success: true,
            status: "exit status: 0".to_owned(),
            exit_code: Some(0),
            stdout: stdout.to_vec(),
            stderr: Vec::new(),
        })
    }

    fn failure(
        status: &str,
        exit_code: Option<i32>,
        stdout: &[u8],
        stderr: &[u8],
    ) -> Result<CommandOutput, ProcessError> {
        Ok(CommandOutput {
            success: false,
            status: status.to_owned(),
            exit_code,
            stdout: stdout.to_vec(),
            stderr: stderr.to_vec(),
        })
    }

    fn png() -> Vec<u8> {
        let mut bytes = PNG_SIGNATURE.to_vec();
        bytes.extend_from_slice(b"payload");
        bytes
    }

    #[test]
    fn region_capture_uses_slurp_then_grim() {
        let runner = ScriptedRunner::new(vec![success(b"-12,-34 640x480\n"), success(&png())]);

        let result = capture_with(&runner, &CaptureTarget::Region).expect("capture succeeds");

        let invocations = runner.invocations();
        assert_eq!(invocations.len(), 2);
        assert_eq!(invocations[0].program, "slurp");
        assert!(invocations[0].args.is_empty());
        assert_eq!(invocations[1].program, "grim");
        assert_eq!(
            invocations[1].args,
            ["-g", "-12,-34 640x480", "-t", "png", "-"]
        );
        assert_eq!(result.png_bytes(), png().as_slice());
        assert_eq!(
            result.selected_region(),
            Some(Rect::new(-12, -34, 640, 480).expect("valid rect"))
        );
    }

    #[test]
    fn fullscreen_capture_has_no_region() {
        let runner = ScriptedRunner::new(vec![success(&png())]);

        let result = capture_with(&runner, &CaptureTarget::Fullscreen).expect("capture succeeds");

        let invocations = runner.invocations();
        assert_eq!(invocations.len(), 1);
        assert_eq!(invocations[0].program, "grim");
        assert_eq!(invocations[0].args, ["-t", "png", "-"]);
        assert_eq!(result.selected_region(), None);
        assert_eq!(result.png_bytes(), png().as_slice());
    }

    #[test]
    fn monitor_capture_passes_output_name() {
        let runner = ScriptedRunner::new(vec![success(&png())]);
        let monitor = MonitorName::new("DP-1").expect("valid monitor");

        let result =
            capture_with(&runner, &CaptureTarget::Monitor(monitor)).expect("capture succeeds");

        let invocations = runner.invocations();
        assert_eq!(invocations.len(), 1);
        assert_eq!(invocations[0].program, "grim");
        assert_eq!(invocations[0].args, ["-o", "DP-1", "-t", "png", "-"]);
        assert_eq!(result.selected_region(), None);
    }

    #[test]
    fn empty_slurp_output_is_cancelled() {
        let runner = ScriptedRunner::new(vec![success(b"  \n")]);
        let error = capture_with(&runner, &CaptureTarget::Region).expect_err("must cancel");
        assert!(matches!(error, CaptureError::Cancelled));
        assert_eq!(runner.invocations().len(), 1);
    }

    #[test]
    fn exit_one_slurp_without_diagnostic_is_cancelled() {
        let runner = ScriptedRunner::new(vec![failure("exit status: 1", Some(1), b"", b"")]);
        let error = capture_with(&runner, &CaptureTarget::Region).expect_err("must cancel");
        assert!(matches!(error, CaptureError::Cancelled));
    }

    #[test]
    fn signaled_slurp_is_command_failed_even_without_diagnostic() {
        let runner = ScriptedRunner::new(vec![failure("signal: 9 (SIGKILL)", None, b"", b"")]);
        let error = capture_with(&runner, &CaptureTarget::Region).expect_err("must fail");
        assert!(matches!(
            error,
            CaptureError::Tool(ToolError::CommandFailed { ref program, .. }) if program == "slurp"
        ));
    }

    #[test]
    fn nonzero_slurp_with_diagnostic_is_command_failed() {
        let runner = ScriptedRunner::new(vec![failure(
            "exit status: 1",
            Some(1),
            b"",
            b"compositor unavailable",
        )]);
        let error = capture_with(&runner, &CaptureTarget::Region).expect_err("must fail");

        assert!(matches!(
            error,
            CaptureError::Tool(ToolError::CommandFailed { ref program, ref message, .. })
                if program == "slurp" && message == "compositor unavailable"
        ));
    }

    #[test]
    fn malformed_slurp_geometry_is_invalid_output() {
        let runner = ScriptedRunner::new(vec![success(b"not geometry\n")]);
        let error = capture_with(&runner, &CaptureTarget::Region).expect_err("must fail");
        assert!(matches!(error, CaptureError::InvalidOutput(_)));
        assert_eq!(runner.invocations().len(), 1);
    }

    #[test]
    fn missing_slurp_program_is_reported() {
        let runner = ScriptedRunner::new(vec![Err(ProcessError::MissingProgram {
            program: "slurp".to_owned(),
            hint: "install slurp".to_owned(),
        })]);
        let error = capture_with(&runner, &CaptureTarget::Region).expect_err("must fail");
        assert!(matches!(
            error,
            CaptureError::Tool(ToolError::MissingProgram { ref program, .. }) if program == "slurp"
        ));
    }

    #[test]
    fn failed_grim_is_command_failed_with_stderr() {
        let runner = ScriptedRunner::new(vec![
            success(b"10,20 30x40\n"),
            failure("exit status: 2", Some(2), b"", b"failed to capture output"),
        ]);
        let error = capture_with(&runner, &CaptureTarget::Region).expect_err("must fail");

        assert!(matches!(
            error,
            CaptureError::Tool(ToolError::CommandFailed { ref program, ref message, .. })
                if program == "grim" && message == "failed to capture output"
        ));
    }

    #[test]
    fn missing_grim_program_is_reported() {
        let runner = ScriptedRunner::new(vec![Err(ProcessError::MissingProgram {
            program: "grim".to_owned(),
            hint: "install grim".to_owned(),
        })]);
        let error = capture_with(&runner, &CaptureTarget::Fullscreen).expect_err("must fail");
        assert!(matches!(
            error,
            CaptureError::Tool(ToolError::MissingProgram { ref program, .. }) if program == "grim"
        ));
    }

    #[test]
    fn non_png_grim_output_is_rejected() {
        for bytes in [b"".as_slice(), b"not a png", b"\x89PNG\r\n"] {
            let runner = ScriptedRunner::new(vec![success(bytes)]);
            let error = capture_with(&runner, &CaptureTarget::Fullscreen).expect_err("must fail");
            assert!(matches!(error, CaptureError::InvalidOutput(_)));
        }
    }
}
