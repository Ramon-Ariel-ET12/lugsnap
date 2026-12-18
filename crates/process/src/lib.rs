//! Small, safe-abstraction wrapper around [`std::process::Command`].
//!
//! Non-capture external tool integrations (`wl-copy`, `tesseract`) go through
//! [`ProcessRunner`]. Programs are executed directly with an argument vector;
//! no shell is involved, so user-controlled values cannot be interpreted as
//! shell syntax.

#![forbid(unsafe_code)]

use std::env;
use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use thiserror::Error;

/// Description of an external program invocation.
#[derive(Debug, Clone)]
pub struct CommandRequest<'a> {
    /// Executable name or path. Resolved by the operating system via `PATH`.
    pub program: &'a str,
    /// Arguments passed directly, without shell expansion.
    pub args: Vec<OsString>,
    /// Optional bytes written to the child's standard input.
    pub stdin: Option<&'a [u8]>,
    /// Whether to capture stdout and stderr instead of discarding them.
    pub capture_output: bool,
}

impl<'a> CommandRequest<'a> {
    /// Creates a request with captured output and no stdin.
    pub fn new(program: &'a str) -> Self {
        Self {
            program,
            args: Vec::new(),
            stdin: None,
            capture_output: true,
        }
    }

    /// Appends one argument.
    pub fn arg(mut self, argument: impl Into<OsString>) -> Self {
        self.args.push(argument.into());
        self
    }

    /// Supplies standard input bytes.
    pub fn stdin(mut self, bytes: &'a [u8]) -> Self {
        self.stdin = Some(bytes);
        self
    }

    /// Discards stdout and stderr instead of capturing them.
    ///
    /// This is important for tools such as `wl-copy` that fork a background
    /// process which may inherit open pipes.
    pub fn discard_output(mut self) -> Self {
        self.capture_output = false;
        self
    }
}

/// Result of a completed external invocation.
#[derive(Debug, Clone)]
pub struct CommandOutput {
    /// Whether the process exited successfully.
    pub success: bool,
    /// Human-readable exit status, such as `exit status: 1`.
    pub status: String,
    /// Numeric exit code, or `None` when the process was terminated by a signal.
    pub exit_code: Option<i32>,
    /// Captured standard output, empty when output was discarded.
    pub stdout: Vec<u8>,
    /// Captured standard error, empty when output was discarded.
    pub stderr: Vec<u8>,
}

impl CommandOutput {
    /// Returns stderr as trimmed lossy UTF-8, falling back to stdout.
    pub fn error_message(&self) -> String {
        let stderr = String::from_utf8_lossy(&self.stderr);
        let stderr = stderr.trim();
        if !stderr.is_empty() {
            return stderr.to_owned();
        }
        let stdout = String::from_utf8_lossy(&self.stdout);
        let stdout = stdout.trim();
        if !stdout.is_empty() {
            return stdout.to_owned();
        }
        "no error output".to_owned()
    }
}

/// Failure to spawn a process or communicate with it.
#[derive(Debug, Error)]
pub enum ProcessError {
    /// The program was not found on `PATH`.
    #[error("required program `{program}` was not found; {hint}")]
    MissingProgram { program: String, hint: String },
    /// The process could not be spawned, written to, or waited on.
    #[error("failed to run `{program}`: {source}")]
    Io {
        program: String,
        #[source]
        source: io::Error,
    },
}

/// Executes an external program without a shell.
pub trait ProcessRunner {
    /// Runs the request and waits for the direct child process to exit.
    fn run(&self, request: &CommandRequest<'_>) -> Result<CommandOutput, ProcessError>;
}

/// Real process runner backed by [`std::process::Command`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemRunner;

impl ProcessRunner for SystemRunner {
    fn run(&self, request: &CommandRequest<'_>) -> Result<CommandOutput, ProcessError> {
        let mut command = Command::new(request.program);
        command.args(&request.args);
        command.stdin(if request.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });

        if request.capture_output {
            command.stdout(Stdio::piped()).stderr(Stdio::piped());
        } else {
            command.stdout(Stdio::null()).stderr(Stdio::null());
        }

        let mut child = command
            .spawn()
            .map_err(|source| spawn_error(request.program, source))?;

        if let Some(input) = request.stdin {
            let Some(mut stdin) = child.stdin.take() else {
                let _ = child.wait_with_output();
                return Err(ProcessError::Io {
                    program: request.program.to_owned(),
                    source: io::Error::other("child stdin was not piped"),
                });
            };
            if let Err(source) = stdin.write_all(input) {
                // Drop stdin to send EOF, then reap the child so a failed write
                // cannot leave a zombie process behind.
                drop(stdin);
                let _ = child.wait_with_output();
                return Err(ProcessError::Io {
                    program: request.program.to_owned(),
                    source,
                });
            }
            // Dropping stdin sends EOF so tools that read until EOF can finish.
        }

        let output = child
            .wait_with_output()
            .map_err(|source| ProcessError::Io {
                program: request.program.to_owned(),
                source,
            })?;

        Ok(CommandOutput {
            success: output.status.success(),
            status: output.status.to_string(),
            exit_code: output.status.code(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }
}

fn spawn_error(program: &str, source: io::Error) -> ProcessError {
    if source.kind() == io::ErrorKind::NotFound {
        ProcessError::MissingProgram {
            program: program.to_owned(),
            hint: install_hint(program),
        }
    } else {
        ProcessError::Io {
            program: program.to_owned(),
            source,
        }
    }
}

/// Installation hint for missing Tesseract language data packages.
pub fn tesseract_language_install_hint(languages: &[String]) -> String {
    let arch = languages
        .iter()
        .map(|language| format!("tesseract-data-{language}"))
        .collect::<Vec<_>>()
        .join(" ");
    let debian = languages
        .iter()
        .map(|language| format!("tesseract-ocr-{language}"))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "install the matching Tesseract language packs (Arch: sudo pacman -S {arch}; Debian/Ubuntu: sudo apt install {debian})"
    )
}

/// Looks up an executable file on `PATH`.
pub fn find_program(program: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH");
    find_in_path(program, path.as_deref())
}

/// Looks up an executable file in an explicit `PATH`-formatted value.
pub fn find_in_path(program: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    let path = path?;
    env::split_paths(path)
        .map(|directory| directory.join(program))
        .find(|candidate| is_executable_file(candidate))
}

fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    let Ok(metadata) = path.metadata() else {
        return false;
    };
    metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
}

/// Returns an installation hint for a required external program.
pub fn install_hint(program: &str) -> String {
    match program {
        "wl-copy" => {
            "install wl-clipboard and ensure wl-copy is on PATH (for example: sudo pacman -S wl-clipboard)"
                .to_owned()
        }
        "tesseract" => {
            "install tesseract with the required language data (for example: sudo pacman -S tesseract tesseract-data-eng)"
                .to_owned()
        }
        other => format!("install `{other}` and ensure it is on PATH"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_install_hint_names_language_packages() {
        let hint = tesseract_language_install_hint(&["deu".to_owned(), "spa".to_owned()]);
        assert!(hint.contains("tesseract-data-deu tesseract-data-spa"));
        assert!(hint.contains("tesseract-ocr-deu tesseract-ocr-spa"));
    }

    #[test]
    fn reports_missing_programs_with_hint() {
        let runner = SystemRunner;
        let request = CommandRequest::new("lugsnap-definitely-not-a-real-program");
        let error = runner.run(&request).expect_err("program must be missing");

        match error {
            ProcessError::MissingProgram { program, hint } => {
                assert_eq!(program, "lugsnap-definitely-not-a-real-program");
                assert!(hint.contains("PATH"));
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn captures_stdout_and_status() {
        let runner = SystemRunner;
        let request = CommandRequest::new("echo").arg("hello");
        let output = runner.run(&request).expect("echo should run");

        assert!(output.success);
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hello");
    }

    #[test]
    fn pipes_stdin_and_captures_stdout() {
        let runner = SystemRunner;
        let request = CommandRequest::new("cat").stdin(b"piped bytes");
        let output = runner.run(&request).expect("cat should run");

        assert!(output.success);
        assert_eq!(output.stdout, b"piped bytes");
    }

    #[test]
    fn reports_nonzero_exit_without_failing_the_run() {
        let runner = SystemRunner;
        let request = CommandRequest::new("false");
        let output = runner.run(&request).expect("false should spawn");

        assert!(!output.success);
        assert_eq!(output.exit_code, Some(1));
        assert!(output.status.contains("exit status"));
    }

    #[test]
    fn discards_output_when_requested() {
        let runner = SystemRunner;
        let request = CommandRequest::new("cat")
            .stdin(b"ignored")
            .discard_output();
        let output = runner.run(&request).expect("cat should run");

        assert!(output.success);
        assert!(output.stdout.is_empty());
        assert!(output.stderr.is_empty());
    }

    #[test]
    fn finds_executable_programs_on_path() {
        let dir = tempfile::tempdir().expect("temp dir");
        let program = dir.path().join("lugsnap-fake-tool");
        std::fs::write(&program, b"#!/bin/sh\n").expect("write program");
        let mut permissions = std::fs::metadata(&program).expect("metadata").permissions();
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(0o755);
        }
        std::fs::set_permissions(&program, permissions).expect("chmod");

        let path = env::join_paths([dir.path()]).expect("join paths");
        assert_eq!(
            find_in_path("lugsnap-fake-tool", Some(path.as_os_str())),
            Some(program)
        );
    }

    #[test]
    fn hints_are_program_specific() {
        assert!(install_hint("wl-copy").contains("wl-clipboard"));
        assert!(install_hint("tesseract").contains("tesseract"));
        assert!(install_hint("unknown-tool").contains("unknown-tool"));
    }
}
