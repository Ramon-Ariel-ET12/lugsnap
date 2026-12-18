//! Desktop editor launcher adapter.
//!
//! The launcher starts the `lugsnap-desktop` executable directly with an
//! argument vector and streams encoded image bytes to its standard input. No
//! temporary file and no shell are involved.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use lugsnap_application::{EditorError, EditorLaunchRequest, EditorLauncher};
use lugsnap_process::find_program;

const DESKTOP_PROGRAM: &str = "lugsnap-desktop";

/// Launches the real desktop editor binary.
#[derive(Debug, Clone, Default)]
pub struct DesktopEditorLauncher {
    program: Option<PathBuf>,
}

impl DesktopEditorLauncher {
    /// Creates a launcher that resolves `lugsnap-desktop` from `PATH` or
    /// beside the current executable.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a launcher using an explicit desktop executable (mainly for tests).
    pub fn with_program(program: impl Into<PathBuf>) -> Self {
        Self {
            program: Some(program.into()),
        }
    }

    fn resolve_program(&self) -> Result<PathBuf, EditorError> {
        if let Some(program) = &self.program {
            return Ok(program.clone());
        }
        if let Some(program) = find_program(DESKTOP_PROGRAM) {
            return Ok(program);
        }
        if let Some(sibling) = sibling_desktop_binary() {
            return Ok(sibling);
        }
        Err(EditorError::MissingProgram {
            program: DESKTOP_PROGRAM.to_owned(),
            hint: "build or install `lugsnap-desktop` beside `lugsnap` or on PATH (for example: cargo build --release --workspace)".to_owned(),
        })
    }
}

impl EditorLauncher for DesktopEditorLauncher {
    fn launch(&self, request: &EditorLaunchRequest) -> Result<(), EditorError> {
        let program = self.resolve_program()?;
        let mut command = Command::new(&program);
        command
            .arg("--input")
            .arg("-")
            .arg("--name")
            .arg(&request.name)
            .arg(if request.options.fullscreen {
                "--fullscreen"
            } else {
                "--windowed"
            })
            .arg("--initial-tool")
            .arg(request.options.initial_tool.as_str());
        if let Some(output) = &request.options.output {
            command.arg("--output").arg(output);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());

        let mut child = command.spawn().map_err(|source| {
            if source.kind() == io::ErrorKind::NotFound {
                EditorError::MissingProgram {
                    program: program.display().to_string(),
                    hint: "build or install `lugsnap-desktop` beside `lugsnap` or on PATH (for example: cargo build --release --workspace)".to_owned(),
                }
            } else {
                EditorError::Io { source }
            }
        })?;

        let write_result = match child.stdin.take() {
            Some(mut stdin) => {
                let result = stdin.write_all(request.image.bytes());
                drop(stdin);
                result
            }
            None => Err(io::Error::other("editor stdin was not piped")),
        };
        let status = child.wait().map_err(|source| EditorError::Io { source })?;
        if !status.success() {
            return Err(EditorError::Exited {
                status: status.to_string(),
                message: "the editor exited before completing the request".to_owned(),
            });
        }
        if let Err(source) = write_result {
            return Err(EditorError::Io { source });
        }
        Ok(())
    }
}

fn sibling_desktop_binary() -> Option<PathBuf> {
    let executable = env::current_exe().ok()?;
    let directory = executable.parent()?;
    let candidate = directory.join(DESKTOP_PROGRAM);
    if is_executable_file(&candidate) {
        return Some(candidate);
    }
    let windows_candidate = directory.join(format!("{DESKTOP_PROGRAM}.exe"));
    is_executable_file(&windows_candidate).then_some(windows_candidate)
}

fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Mutex;

    // Creating an executable script and forking/executing in parallel tests can
    // hit ETXTBSY because another forked child transiently inherits the write fd.
    static SPAWN_LOCK: Mutex<()> = Mutex::new(());

    use lugsnap_application::EditorOpenOptions;
    use lugsnap_domain::{EditorTool, EncodedImage, ImageFormat};

    use super::*;

    fn script(dir: &Path, status: i32) -> PathBuf {
        let args_path = dir.join("args.txt");
        let stdin_path = dir.join("stdin.bin");
        let script_path = dir.join("lugsnap-desktop");
        let content = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\ncat > '{}'\nexit {}\n",
            args_path.display(),
            stdin_path.display(),
            status
        );
        fs::write(&script_path, content).expect("write fake desktop");
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(&script_path).expect("metadata").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&script_path, permissions).expect("chmod");
        script_path
    }

    fn request(fullscreen: bool) -> EditorLaunchRequest {
        EditorLaunchRequest {
            image: EncodedImage::new(ImageFormat::Ppm, b"P6\n1 1\n255\n\0\0\0".to_vec())
                .expect("image"),
            name: "Screenshot".to_owned(),
            options: EditorOpenOptions {
                output: Some(PathBuf::from("/tmp/edited.png")),
                fullscreen,
                initial_tool: EditorTool::Arrow,
            },
        }
    }

    #[test]
    fn launches_desktop_with_image_on_stdin_and_all_options() {
        let _guard = SPAWN_LOCK.lock().expect("spawn lock");
        let dir = tempfile::tempdir().expect("temp dir");
        let program = script(dir.path(), 0);
        let launcher = DesktopEditorLauncher::with_program(&program);
        let request = request(true);

        launcher.launch(&request).expect("launch succeeds");

        let args = fs::read_to_string(dir.path().join("args.txt")).expect("args");
        let lines: Vec<&str> = args.lines().collect();
        assert_eq!(
            lines,
            [
                "--input",
                "-",
                "--name",
                "Screenshot",
                "--fullscreen",
                "--initial-tool",
                "arrow",
                "--output",
                "/tmp/edited.png"
            ]
        );
        assert_eq!(
            fs::read(dir.path().join("stdin.bin")).expect("stdin"),
            request.image.bytes()
        );
    }

    #[test]
    fn windowed_mode_passes_windowed_flag() {
        let _guard = SPAWN_LOCK.lock().expect("spawn lock");
        let dir = tempfile::tempdir().expect("temp dir");
        let program = script(dir.path(), 0);
        let launcher = DesktopEditorLauncher::with_program(&program);

        launcher.launch(&request(false)).expect("launch succeeds");

        let args = fs::read_to_string(dir.path().join("args.txt")).expect("args");
        assert!(args.lines().any(|line| line == "--windowed"));
        assert!(!args.lines().any(|line| line == "--fullscreen"));
    }

    #[test]
    fn nonzero_desktop_exit_is_reported() {
        let _guard = SPAWN_LOCK.lock().expect("spawn lock");
        let dir = tempfile::tempdir().expect("temp dir");
        let program = script(dir.path(), 7);
        let launcher = DesktopEditorLauncher::with_program(&program);

        let error = launcher
            .launch(&request(true))
            .expect_err("editor failure must be reported");
        assert!(matches!(error, EditorError::Exited { .. }));
    }

    #[test]
    fn missing_desktop_executable_maps_to_missing_program() {
        let _guard = SPAWN_LOCK.lock().expect("spawn lock");
        let launcher = DesktopEditorLauncher::with_program("/nonexistent/lugsnap-desktop");
        let error = launcher.launch(&request(true)).expect_err("missing editor");
        assert!(matches!(error, EditorError::MissingProgram { .. }));
    }
}
