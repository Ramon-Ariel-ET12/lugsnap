//! Desktop editor launcher adapter.
//!
//! By default the launcher talks to a lazy persistent `lugsnap-desktop
//! --daemon` process over a per-user Unix socket, preserving blocking session
//! semantics (the CLI waits until the editor session closes). If the daemon
//! cannot be started or used, it falls back to spawning `lugsnap-desktop`
//! directly and streaming encoded image bytes to stdin. No shell or temporary
//! screenshot file is involved in either path.

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use lugsnap_core::application::{EditorError, EditorLaunchRequest, EditorLauncher};
use lugsnap_io::process::find_program;

use crate::ipc::{self, DISABLE_ENV};

const DESKTOP_PROGRAM: &str = "lugsnap-desktop";
const DAEMON_START_TIMEOUT: Duration = Duration::from_millis(1500);

/// Launches the real desktop editor binary.
#[derive(Debug, Clone, Default)]
pub struct DesktopEditorLauncher {
    program: Option<PathBuf>,
}

enum DaemonAttemptError {
    Unavailable,
    Rejected(String),
}

impl DesktopEditorLauncher {
    /// Creates a launcher that resolves `lugsnap-desktop` from `PATH` or
    /// beside the current executable.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a launcher using an explicit desktop executable (mainly for tests).
    /// Explicit programs always use the direct stdin transport.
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

    fn daemon_available(&self) -> bool {
        if self.program.is_some() {
            return false;
        }
        if env::var_os(DISABLE_ENV).is_some_and(|value| !value.is_empty() && value != "0") {
            return false;
        }
        ipc::default_socket_path().is_some()
    }

    fn launch_via_daemon(
        &self,
        program: &Path,
        request: &EditorLaunchRequest,
    ) -> Result<Result<(), EditorError>, DaemonAttemptError> {
        let Some(socket) = ipc::default_socket_path() else {
            return Err(DaemonAttemptError::Unavailable);
        };
        match self.try_daemon_session(&socket, request) {
            Ok(()) => return Ok(Ok(())),
            Err(DaemonAttemptError::Rejected(message)) => {
                return Ok(Err(EditorError::Remote(message)));
            }
            Err(DaemonAttemptError::Unavailable) => {}
        }

        let mut child = match spawn_daemon(program, &socket) {
            Ok(child) => child,
            Err(_) => return Err(DaemonAttemptError::Unavailable),
        };
        if !wait_until_socket_ready(&socket, &mut child, DAEMON_START_TIMEOUT) {
            terminate_child(&mut child);
            return Err(DaemonAttemptError::Unavailable);
        }
        match self.try_daemon_session(&socket, request) {
            Ok(()) => Ok(Ok(())),
            Err(DaemonAttemptError::Rejected(message)) => Ok(Err(EditorError::Remote(message))),
            Err(DaemonAttemptError::Unavailable) => {
                // The spawned daemon may have lost a startup race; allow the
                // direct path to handle the request instead of failing.
                let _ = child.try_wait();
                Err(DaemonAttemptError::Unavailable)
            }
        }
    }

    fn try_daemon_session(
        &self,
        socket: &Path,
        request: &EditorLaunchRequest,
    ) -> Result<(), DaemonAttemptError> {
        let mut stream =
            UnixStream::connect(socket).map_err(|_| DaemonAttemptError::Unavailable)?;
        ipc::write_request(&mut stream, request).map_err(|_| DaemonAttemptError::Unavailable)?;
        match ipc::read_response(&mut stream) {
            Ok(response) if response.ok => Ok(()),
            Ok(response) => Err(DaemonAttemptError::Rejected(response.message)),
            Err(_) => Err(DaemonAttemptError::Unavailable),
        }
    }

    fn launch_direct(
        &self,
        program: &Path,
        request: &EditorLaunchRequest,
    ) -> Result<(), EditorError> {
        let mut command = Command::new(program);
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
            .stderr(Stdio::piped());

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

        let stderr_reader = child.stderr.take().map(|mut stderr| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = stderr.read_to_string(&mut text);
                text
            })
        });
        let write_result = match child.stdin.take() {
            Some(mut stdin) => {
                let result = stdin.write_all(request.image.bytes());
                drop(stdin);
                result
            }
            None => Err(io::Error::other("editor stdin was not piped")),
        };
        let status = child.wait().map_err(|source| EditorError::Io { source })?;
        let stderr = stderr_reader
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default();
        if !status.success() {
            let detail = stderr.trim();
            let message = if detail.is_empty() {
                "the editor exited before completing the request".to_owned()
            } else {
                format!("the editor exited before completing the request: {detail}")
            };
            return Err(EditorError::Exited {
                status: status.to_string(),
                message,
            });
        }
        if let Err(source) = write_result {
            return Err(EditorError::Io { source });
        }
        Ok(())
    }
}

impl EditorLauncher for DesktopEditorLauncher {
    fn launch(&self, request: &EditorLaunchRequest) -> Result<(), EditorError> {
        let program = self.resolve_program()?;
        if self.daemon_available() {
            match self.launch_via_daemon(&program, request) {
                Ok(result) => return result,
                Err(DaemonAttemptError::Rejected(message)) => {
                    return Err(EditorError::Remote(message));
                }
                Err(DaemonAttemptError::Unavailable) => {}
            }
        }
        self.launch_direct(&program, request)
    }
}

fn spawn_daemon(program: &Path, socket: &Path) -> io::Result<Child> {
    let mut command = Command::new(program);
    command
        .arg("--daemon")
        .arg("--socket")
        .arg(socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Detach from the foreground process group so terminal Ctrl-C does not
    // terminate a warm editor daemon that subsequent captures reuse.
    command.process_group(0);
    command.spawn()
}

fn wait_until_socket_ready(socket: &Path, child: &mut Child, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return false;
        }
        if UnixStream::connect(socket).is_ok() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn terminate_child(child: &mut Child) {
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
        let _ = child.wait();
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

    use lugsnap_core::application::EditorOpenOptions;
    use lugsnap_core::domain::{EditorTool, EncodedImage, ImageFormat};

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
