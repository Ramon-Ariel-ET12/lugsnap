//! lugsnap desktop editor.
//!
//! The UI is compiled from `ui/app.slint` at build time. This binary keeps
//! argument parsing, image loading, editor logic, OCR orchestration, and Slint
//! wiring separate so capture and protocol concerns stay out of the UI.

// `deny` rather than `forbid`: Slint's item-tree macros expand to scoped
// `#[allow(unsafe_code)]` items, which `forbid` rejects at the macro call site.
#![deny(unsafe_code)]

mod args;
mod controller;
mod daemon;
mod image_loading;
mod ocr_cache;
mod ocr_payload;
mod ocr_region;
mod ocr_selection;
mod popup;
mod preview;
mod settings;
mod text_editing;

use std::process::ExitCode;

use clap::Parser;
use lugsnap_core::application::EditorOpenOptions;

use crate::args::Args;
use crate::image_loading::load_input;
use crate::settings::DesktopSettings;

slint::include_modules!();

fn main() -> ExitCode {
    let args = Args::parse();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> Result<(), DesktopError> {
    let settings = DesktopSettings::load().map_err(DesktopError::Config)?;
    if args.daemon {
        return daemon::run_daemon(args, settings);
    }
    let (raster, name) = load_input(args)?;
    let options = EditorOpenOptions {
        output: args.output.clone(),
        fullscreen: args.fullscreen(settings.start_fullscreen),
        initial_tool: args.initial_tool.unwrap_or(settings.default_tool),
    };
    controller::run_editor(raster, name, &options, settings)
}

#[derive(Debug, thiserror::Error)]
enum DesktopError {
    #[error(transparent)]
    Image(#[from] lugsnap_core::application::ImageError),
    #[error("configuration error: {0}")]
    Config(String),
    #[error("desktop platform error: {0}")]
    Platform(String),
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn write_ppm(dir: &TempDir, name: &str) -> std::path::PathBuf {
        let path = dir.path().join(name);
        let mut bytes = b"P6\n2 1\n255\n".to_vec();
        bytes.extend_from_slice(&[255, 0, 0, 0, 255, 0]);
        std::fs::write(&path, bytes).expect("write ppm fixture");
        path
    }

    #[test]
    fn run_loads_a_file_with_options() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = write_ppm(&dir, "shot.ppm");
        let args = Args::parse_from([
            "lugsnap-desktop",
            path.to_str().expect("utf8 path"),
            "--windowed",
            "--initial-tool",
            "crop",
        ]);
        let (raster, name) = load_input(&args).expect("load succeeds");
        assert_eq!((raster.width(), raster.height()), (2, 1));
        assert_eq!(name, "shot.ppm");
        assert!(!args.fullscreen(true));
        assert_eq!(
            args.initial_tool,
            Some(lugsnap_core::domain::EditorTool::Crop)
        );
    }

    #[test]
    fn missing_input_file_is_reported_as_image_error() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("missing.png");
        let args = Args::parse_from(["lugsnap-desktop", path.to_str().expect("utf8 path")]);
        let error = load_input(&args).expect_err("missing file must fail");
        assert!(matches!(
            error,
            lugsnap_core::application::ImageError::NotFound { .. }
        ));
    }

    #[test]
    fn invalid_ppm_is_rejected() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("broken.ppm");
        std::fs::write(&path, b"P6\n2 1\n255\n\xff").expect("write broken ppm");
        let args = Args::parse_from(["lugsnap-desktop", path.to_str().expect("utf8 path")]);
        assert!(load_input(&args).is_err());
    }
}
