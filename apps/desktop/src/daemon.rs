//! Persistent per-user desktop editor daemon and Unix-socket session handling.
//!
//! The daemon keeps one Slint window and controller warm, receives framed
//! requests from the CLI launcher, decodes images off the UI thread, and sends
//! one response per session after the editor closes (save/copy/cancel/discard).
//! It owns the socket lifecycle and exits after an idle timeout or when the
//! event loop quits.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use lugsnap_core::application::{EditorLaunchRequest, EditorOpenOptions};
use lugsnap_core::domain::RasterImage;
use lugsnap_platform::ipc::{self, IpcResponse};
use slint::ComponentHandle;

use crate::args::Args;
use crate::controller::{self, EditorController, SessionOutcome};
use crate::settings::DesktopSettings;
use crate::{AppWindow, DesktopError};

struct Incoming {
    raster: RasterImage,
    name: String,
    options: EditorOpenOptions,
    stream: UnixStream,
}

struct DaemonContext {
    ui: slint::Weak<AppWindow>,
    controller: Rc<RefCell<EditorController>>,
    active: Rc<Cell<bool>>,
    last_activity: Rc<Cell<Instant>>,
}

thread_local! {
    static CONTEXT: RefCell<Option<Rc<DaemonContext>>> = const { RefCell::new(None) };
}

fn pending() -> &'static Mutex<VecDeque<Incoming>> {
    static QUEUE: OnceLock<Mutex<VecDeque<Incoming>>> = OnceLock::new();
    QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn lock_queue() -> std::sync::MutexGuard<'static, VecDeque<Incoming>> {
    pending()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn process_pending_requests() {
    let Some(context) = CONTEXT.with(|cell| cell.borrow().clone()) else {
        return;
    };
    loop {
        let incoming = lock_queue().pop_front();
        let Some(incoming) = incoming else {
            break;
        };
        handle_incoming(&context, incoming);
    }
}

fn handle_incoming(context: &DaemonContext, incoming: Incoming) {
    if context.active.get() {
        let mut stream = incoming.stream;
        let _ = ipc::write_response(
            &mut stream,
            &IpcResponse::error(
                "an editor session is already open; close it before starting another",
            ),
        );
        return;
    }
    let Some(ui) = context.ui.upgrade() else {
        let mut stream = incoming.stream;
        let _ = ipc::write_response(
            &mut stream,
            &IpcResponse::error("editor window is no longer available"),
        );
        return;
    };
    let settings = match DesktopSettings::load() {
        Ok(settings) => settings,
        Err(error) => {
            let mut stream = incoming.stream;
            let _ = ipc::write_response(
                &mut stream,
                &IpcResponse::error(format!("configuration error: {error}")),
            );
            return;
        }
    };
    let fullscreen = incoming.options.fullscreen;
    let Incoming {
        raster,
        name,
        options,
        stream,
    } = incoming;
    context.active.set(true);
    context.last_activity.set(Instant::now());
    let active = Rc::clone(&context.active);
    let last_activity = Rc::clone(&context.last_activity);
    let session_end = Box::new(move |_outcome: SessionOutcome| {
        active.set(false);
        last_activity.set(Instant::now());
        let mut stream = stream;
        let _ = ipc::write_response(&mut stream, &IpcResponse::ok());
    });
    let mut controller = context.controller.borrow_mut();
    controller.begin_session(&ui, raster, name, options, settings, session_end);
    drop(controller);
    if let Err(error) = controller::show_editor_window(&ui, fullscreen) {
        eprintln!("error: failed to show editor window: {error}");
        context
            .controller
            .borrow_mut()
            .finish_session(&ui, SessionOutcome::Closed);
    }
}

fn accept_loop(listener: UnixListener) {
    for incoming in listener.incoming() {
        let Ok(mut stream) = incoming else {
            continue;
        };
        let request = match ipc::read_request(&mut stream) {
            Ok(request) => request,
            Err(error) => {
                let _ = ipc::write_response(
                    &mut stream,
                    &IpcResponse::error(format!("invalid editor request: {error}")),
                );
                continue;
            }
        };
        let raster = match lugsnap_io::image::decode_encoded(&request.image) {
            Ok(raster) => raster,
            Err(error) => {
                let _ = ipc::write_response(
                    &mut stream,
                    &IpcResponse::error(format!("failed to decode editor image: {error}")),
                );
                continue;
            }
        };
        let EditorLaunchRequest {
            image: _,
            name,
            options,
        } = request;
        lock_queue().push_back(Incoming {
            raster,
            name,
            options,
            stream,
        });
        let _ = slint::invoke_from_event_loop(process_pending_requests);
    }
}

struct DaemonSocketGuard {
    socket: PathBuf,
    lock: PathBuf,
    _lock_file: File,
}

impl Drop for DaemonSocketGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.socket);
        let _ = fs::remove_file(&self.lock);
    }
}

fn bind_daemon_socket(socket: &Path) -> Result<(UnixListener, DaemonSocketGuard), DesktopError> {
    ipc::prepare_socket_directory(socket).map_err(|error| {
        DesktopError::Platform(format!(
            "failed to prepare editor socket directory `{}`: {error}",
            socket.display()
        ))
    })?;
    let lock_path = socket.with_extension("lock");
    let mut attempts = 0;
    let lock_file = loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut file) => {
                let _ = write!(file, "{}", std::process::id());
                break file;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if UnixStream::connect(socket).is_ok() {
                    return Err(DesktopError::Platform(
                        "editor daemon is already running".to_owned(),
                    ));
                }
                let _ = fs::remove_file(&lock_path);
                if let Ok(metadata) = fs::symlink_metadata(socket)
                    && metadata.file_type().is_socket()
                {
                    let _ = fs::remove_file(socket);
                }
                attempts += 1;
                if attempts > 1 {
                    return Err(DesktopError::Platform(format!(
                        "could not acquire editor daemon lock `{}`",
                        lock_path.display()
                    )));
                }
            }
            Err(error) => {
                return Err(DesktopError::Platform(format!(
                    "failed to create editor daemon lock `{}`: {error}",
                    lock_path.display()
                )));
            }
        }
    };
    if let Ok(metadata) = fs::symlink_metadata(socket) {
        if metadata.file_type().is_socket() {
            fs::remove_file(socket).map_err(|error| {
                DesktopError::Platform(format!(
                    "failed to remove stale editor socket `{}`: {error}",
                    socket.display()
                ))
            })?;
        } else {
            return Err(DesktopError::Platform(format!(
                "editor socket path `{}` exists and is not a socket",
                socket.display()
            )));
        }
    }
    let listener = UnixListener::bind(socket).map_err(|error| {
        DesktopError::Platform(format!(
            "failed to bind editor socket `{}`: {error}",
            socket.display()
        ))
    })?;
    fs::set_permissions(socket, fs::Permissions::from_mode(0o600)).map_err(|error| {
        DesktopError::Platform(format!("failed to set editor socket permissions: {error}"))
    })?;
    Ok((
        listener,
        DaemonSocketGuard {
            socket: socket.to_path_buf(),
            lock: lock_path,
            _lock_file: lock_file,
        },
    ))
}

pub(crate) fn run_daemon(
    args: &Args,
    initial_settings: DesktopSettings,
) -> Result<(), DesktopError> {
    let socket = args
        .socket
        .clone()
        .or_else(ipc::default_socket_path)
        .ok_or_else(|| {
            DesktopError::Platform(
                "no editor socket path: set XDG_RUNTIME_DIR or pass --socket".to_owned(),
            )
        })?;
    let (listener, _socket_guard) = bind_daemon_socket(&socket)?;
    let ui = controller::create_editor_ui()?;
    let placeholder = RasterImage::new(1, 1, vec![0, 0, 0, 0])
        .map_err(|error| DesktopError::Platform(error.to_string()))?;
    let placeholder_options = EditorOpenOptions::default();
    let controller = Rc::new(RefCell::new(EditorController::new(
        placeholder,
        "lugsnap".to_owned(),
        &placeholder_options,
        initial_settings,
    )));
    controller::wire_ui_callbacks(&ui, Rc::clone(&controller));

    let active = Rc::new(Cell::new(false));
    let last_activity = Rc::new(Cell::new(Instant::now()));
    let context = Rc::new(DaemonContext {
        ui: ui.as_weak(),
        controller,
        active: Rc::clone(&active),
        last_activity: Rc::clone(&last_activity),
    });
    CONTEXT.with(|cell| *cell.borrow_mut() = Some(context));

    thread::spawn(move || accept_loop(listener));

    let idle_timer = slint::Timer::default();
    if args.idle_timeout > 0 {
        let timeout = Duration::from_secs(args.idle_timeout);
        let timer_active = Rc::clone(&active);
        let timer_last = Rc::clone(&last_activity);
        idle_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_secs(1),
            move || {
                if !timer_active.get() && timer_last.get().elapsed() >= timeout {
                    let _ = slint::quit_event_loop();
                }
            },
        );
    }
    // Drain requests accepted before the event loop provider became active.
    slint::Timer::single_shot(Duration::ZERO, process_pending_requests);

    let result = slint::run_event_loop_until_quit()
        .map_err(|error| DesktopError::Platform(error.to_string()));
    CONTEXT.with(|cell| *cell.borrow_mut() = None);
    drop(idle_timer);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_bind_sets_permissions_and_removes_files_on_drop() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("editor.sock");
        let (listener, guard) = bind_daemon_socket(&socket).expect("bind");
        let mode = fs::metadata(&socket)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        assert!(socket.exists());
        assert!(socket.with_extension("lock").exists());
        let second = bind_daemon_socket(&socket);
        assert!(
            second.is_err(),
            "second daemon must be rejected while running"
        );
        drop(listener);
        drop(guard);
        assert!(!socket.exists());
        assert!(!socket.with_extension("lock").exists());
    }

    #[test]
    fn stale_socket_and_lock_are_recovered() {
        let dir = tempfile::tempdir().expect("temp dir");
        let socket = dir.path().join("editor.sock");
        fs::write(socket.with_extension("lock"), "stale").expect("seed lock");
        fs::write(&socket, "not a socket").expect("seed stale path");
        // A regular file at the socket path is not silently deleted.
        assert!(bind_daemon_socket(&socket).is_err());

        let real_socket = dir.path().join("real.sock");
        {
            let listener = UnixListener::bind(&real_socket).expect("seed socket");
            drop(listener);
        }
        fs::write(real_socket.with_extension("lock"), "stale").expect("seed stale lock");
        let (listener, guard) =
            bind_daemon_socket(&real_socket).expect("stale socket must be recovered");
        assert!(real_socket.exists());
        drop(listener);
        drop(guard);
        assert!(!real_socket.exists());
    }
}
