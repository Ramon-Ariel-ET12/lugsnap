use lugsnap_core::application::{CaptureCommand, CaptureResult, CaptureService};
use lugsnap_io::export::{ExportOptions, FileExporter};
use lugsnap_platform::capture::WaylandCapture;
use lugsnap_platform::clipboard::WlCopyClipboard;
use lugsnap_platform::launcher::DesktopEditorLauncher;
use serde::Serialize;
use tracing::debug;

use crate::cli::CaptureArgs;
use crate::editor_settings::{EditorOverrides, resolve_editor_options};
use crate::error::CliError;
use crate::output::print_json;

#[derive(Debug, Serialize)]
struct CaptureOutput {
    command: &'static str,
    target: &'static str,
    output: Option<String>,
    copied: bool,
    editor_launched: bool,
}

/// Executes `lugsnap capture`.
pub fn run(args: CaptureArgs, json: bool) -> Result<(), CliError> {
    let target = args.target();
    let loaded = lugsnap_io::config::load().map_err(CliError::from_config)?;
    let config = loaded.config;
    let edit = if args.no_edit {
        None
    } else {
        Some(resolve_editor_options(
            &config,
            EditorOverrides {
                fullscreen: args.fullscreen,
                windowed: args.windowed,
                initial_tool: args.initial_tool,
                output: args.output.as_deref(),
            },
        )?)
    };
    let command = CaptureCommand {
        target,
        output: if args.no_edit {
            args.output.clone()
        } else {
            None
        },
        copy: args.copy,
        edit,
    };
    debug!(?command, "running capture command");

    let capture = WaylandCapture::new()
        .with_include_cursor(config.capture.include_cursor)
        .with_capture_all_outputs(config.capture.capture_all_outputs)
        .with_preferred_output(config.capture.preferred_output.clone());
    let naming = config.file_naming().map_err(CliError::from_config)?;
    let exporter = FileExporter::with_options(ExportOptions {
        output_dir: config.paths.output_dir.clone(),
        naming,
    });
    let service = CaptureService::new(
        capture,
        exporter,
        WlCopyClipboard::new(),
        DesktopEditorLauncher::new(),
    );
    let result = service
        .execute(command)
        .map_err(CliError::from_application)?;

    render(&result, json)
}

fn render(result: &CaptureResult, json: bool) -> Result<(), CliError> {
    if json {
        let output = CaptureOutput {
            command: "capture",
            target: result.target.kind(),
            output: result
                .exported_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            copied: result.copied,
            editor_launched: result.editor_launched,
        };
        return print_json(&output);
    }

    if let Some(path) = &result.exported_path {
        println!("Saved screenshot to {}", path.display());
    }
    if result.copied {
        println!("Copied screenshot to clipboard");
    }
    Ok(())
}
