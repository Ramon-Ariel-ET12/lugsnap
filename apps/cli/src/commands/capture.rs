use lugsnap_application::{CaptureCommand, CaptureResult, CaptureService};
use lugsnap_capture::WaylandCapture;
use lugsnap_clipboard::WlCopyClipboard;
use lugsnap_domain::Rect;
use lugsnap_export::FileExporter;
use serde::Serialize;
use tracing::debug;

use crate::cli::CaptureArgs;
use crate::error::CliError;
use crate::output::print_json;

#[derive(Debug, Serialize)]
struct RectDto {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl From<Rect> for RectDto {
    fn from(rect: Rect) -> Self {
        Self {
            x: rect.x(),
            y: rect.y(),
            width: rect.width(),
            height: rect.height(),
        }
    }
}

#[derive(Debug, Serialize)]
struct CaptureOutput {
    command: &'static str,
    target: &'static str,
    selected_region: Option<RectDto>,
    output: Option<String>,
    copied: bool,
}

/// Executes `lugsnap capture`.
pub fn run(args: CaptureArgs, json: bool) -> Result<(), CliError> {
    let target = args.target();
    let command = CaptureCommand {
        target,
        output: args.output,
        copy: args.copy,
    };
    debug!(?command, "running capture command");

    let service = CaptureService::new(
        WaylandCapture::new(),
        FileExporter::new(),
        WlCopyClipboard::new(),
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
            selected_region: result.selected_region.map(RectDto::from),
            output: result
                .exported_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            copied: result.copied,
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
