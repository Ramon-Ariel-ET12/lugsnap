use std::path::Path;

use lugsnap_core::application::{EditorOpenResult, EditorOpenService};
use lugsnap_io::image::{FileImageInput, StdinImageInput};
use lugsnap_platform::launcher::DesktopEditorLauncher;
use serde::Serialize;
use tracing::debug;

use crate::cli::OpenArgs;
use crate::editor_settings::{EditorOverrides, resolve_editor_options};
use crate::error::CliError;
use crate::output::print_json;

#[derive(Debug, Serialize)]
struct OpenOutput {
    command: &'static str,
    source: &'static str,
    name: String,
    output: Option<String>,
    fullscreen: bool,
    initial_tool: &'static str,
}

/// Executes `lugsnap open IMAGE`.
pub fn run(args: OpenArgs, json: bool) -> Result<(), CliError> {
    let loaded = lugsnap_io::config::load().map_err(CliError::from_config)?;
    let options = resolve_editor_options(
        &loaded.config,
        EditorOverrides {
            fullscreen: args.fullscreen,
            windowed: args.windowed,
            initial_tool: args.initial_tool,
            output: args.output.as_deref(),
        },
    )?;
    let from_stdin = args.image == Path::new("-");

    debug!(
        input = %args.image.display(),
        ?options,
        "opening editor workflow"
    );

    let service = EditorOpenService::new(DesktopEditorLauncher::new());
    let result = if from_stdin {
        service
            .open(&StdinImageInput::new(), options)
            .map_err(CliError::from_application)?
    } else {
        service
            .open(&FileImageInput::new(&args.image), options)
            .map_err(CliError::from_application)?
    };

    if json {
        return render_json(&result, from_stdin);
    }
    Ok(())
}

fn render_json(result: &EditorOpenResult, from_stdin: bool) -> Result<(), CliError> {
    let output = OpenOutput {
        command: "open",
        source: if from_stdin { "stdin" } else { "file" },
        name: result.name.clone(),
        output: result
            .options
            .output
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned()),
        fullscreen: result.options.fullscreen,
        initial_tool: result.options.initial_tool.as_str(),
    };
    print_json(&output)
}
