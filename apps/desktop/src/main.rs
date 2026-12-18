//! lugsnap desktop viewer shell.
//!
//! The UI is compiled from `ui/app.slint` at build time. This binary keeps
//! argument parsing, image loading, and Slint wiring separate so editor
//! features can be added incrementally without growing a monolithic `main`.

// `deny` rather than `forbid`: Slint's item-tree macros expand to scoped
// `#[allow(unsafe_code)]` items, which `forbid` rejects at the macro call site.
#![deny(unsafe_code)]

mod args;
mod viewer;

use std::ffi::OsString;
use std::process::ExitCode;

use args::{Launch, USAGE, parse_args};
use viewer::{load_image, window_title};

slint::include_modules!();

fn main() -> ExitCode {
    match run(std::env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(DesktopError::Usage(error)) => {
            eprintln!("error: {error}");
            ExitCode::from(2)
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run<I>(args: I) -> Result<(), DesktopError>
where
    I: IntoIterator<Item = OsString>,
{
    match parse_args(args)? {
        Launch::Help => {
            println!("{USAGE}");
            Ok(())
        }
        Launch::Version => {
            println!("lugsnap-desktop {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Launch::Empty => run_viewer(None),
        Launch::Open(path) => run_viewer(Some(&path)),
    }
}

fn run_viewer(image_path: Option<&std::path::Path>) -> Result<(), DesktopError> {
    let loaded = image_path.map(load_image).transpose()?;

    let ui = AppWindow::new().map_err(|error| DesktopError::Platform(error.to_string()))?;
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());

    if let Some(loaded) = loaded {
        let title = window_title(Some(&loaded.name));
        let status = format!("Loaded {}", loaded.name);
        ui.set_image_name(loaded.name.into());
        ui.set_screenshot(loaded.image);
        ui.set_has_image(true);
        ui.set_status_text(status.into());
        ui.set_window_title(title.into());
    }

    ui.run()
        .map_err(|error| DesktopError::Platform(error.to_string()))
}

#[derive(Debug, thiserror::Error)]
enum DesktopError {
    #[error(transparent)]
    Usage(#[from] args::ArgsError),
    #[error(transparent)]
    Viewer(#[from] viewer::ViewerError),
    #[error("desktop platform error: {0}")]
    Platform(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_and_version_do_not_start_the_ui() {
        assert!(run([OsString::from("--help")]).is_ok());
        assert!(run([OsString::from("--version")]).is_ok());
    }

    #[test]
    fn usage_errors_are_reported() {
        let result = run([OsString::from("--unknown")]);
        assert!(matches!(result, Err(DesktopError::Usage(_))));
    }
}
