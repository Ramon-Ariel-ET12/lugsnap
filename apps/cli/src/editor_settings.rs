use lugsnap_core::application::EditorOpenOptions;
use lugsnap_core::domain::EditorTool;

use crate::error::CliError;

/// CLI overrides for editor launch settings.
#[derive(Debug, Clone, Copy, Default)]
pub struct EditorOverrides<'a> {
    /// Explicit `--fullscreen`.
    pub fullscreen: bool,
    /// Explicit `--windowed`.
    pub windowed: bool,
    /// Explicit `--initial-tool`.
    pub initial_tool: Option<EditorTool>,
    /// Explicit output file path.
    pub output: Option<&'a std::path::Path>,
}

/// Loads editor settings from config and applies CLI overrides.
pub fn resolve_editor_options(
    config: &lugsnap_io::config::Config,
    overrides: EditorOverrides<'_>,
) -> Result<EditorOpenOptions, CliError> {
    let editor = &config.editor;
    let initial_tool = match overrides.initial_tool {
        Some(tool) => tool,
        None => editor.default_tool.parse::<EditorTool>().map_err(|error| {
            CliError::application(format!("invalid editor.default_tool in config: {error}"))
        })?,
    };
    let fullscreen = if overrides.windowed {
        false
    } else if overrides.fullscreen {
        true
    } else {
        config.desktop.start_fullscreen
    };
    Ok(EditorOpenOptions {
        output: overrides.output.map(std::path::Path::to_path_buf),
        fullscreen,
        initial_tool,
    })
}
