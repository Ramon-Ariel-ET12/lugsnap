use lugsnap_io::config::Config;
use serde::Serialize;

use crate::cli::{ConfigAction, ConfigArgs};
use crate::error::CliError;
use crate::output::print_json;

#[derive(Debug, Serialize)]
struct ConfigOutput {
    command: &'static str,
    path: String,
    exists: bool,
    system_path: Option<String>,
    system_exists: bool,
    config: Config,
}

/// Executes `lugsnap config show`.
pub fn run(args: ConfigArgs, json: bool) -> Result<(), CliError> {
    match args.action {
        ConfigAction::Show => show(json),
    }
}

fn show(json: bool) -> Result<(), CliError> {
    let loaded = lugsnap_io::config::load().map_err(CliError::from_config)?;

    if json {
        let output = ConfigOutput {
            command: "config",
            path: loaded.path.to_string_lossy().into_owned(),
            exists: loaded.exists,
            system_path: loaded
                .system_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            system_exists: loaded.system_exists,
            config: loaded.config,
        };
        return print_json(&output);
    }

    let config = &loaded.config;
    println!("Path: {}", loaded.path.display());
    println!("Exists: {}", if loaded.exists { "yes" } else { "no" });
    match &loaded.system_path {
        Some(path) => println!("System path: {}", path.display()),
        None => println!("System path: (none)"),
    }
    println!(
        "System exists: {}",
        if loaded.system_exists { "yes" } else { "no" }
    );
    println!("Version: {}", config.version);
    println!(
        "Desktop fullscreen: {}",
        if config.desktop.start_fullscreen {
            "yes"
        } else {
            "no"
        }
    );
    println!(
        "Capture cursor: {}",
        if config.capture.include_cursor {
            "yes"
        } else {
            "no"
        }
    );
    println!(
        "Capture all outputs: {}",
        if config.capture.capture_all_outputs {
            "yes"
        } else {
            "no"
        }
    );
    println!(
        "Preferred output: {}",
        config
            .capture
            .preferred_output
            .as_deref()
            .unwrap_or("(none)")
    );
    println!(
        "Output directory: {}",
        match &config.paths.output_dir {
            Some(path) => path.display().to_string(),
            None => lugsnap_io::export::resolve_default_output_dir()
                .map(|resolved| format!("{} (default)", resolved.path.display()))
                .unwrap_or_else(|_| "(default screenshot directory)".to_owned()),
        }
    );
    println!("Filename pattern: {}", config.files.filename_pattern);
    println!("File extension: {}", config.files.extension);
    println!("Editor default tool: {}", config.editor.default_tool);
    println!(
        "Editor toolbar: {}",
        if config.editor.show_toolbar {
            "shown"
        } else {
            "hidden"
        }
    );
    println!(
        "Editor fit on open: {}",
        if config.editor.fit_image_on_open {
            "yes"
        } else {
            "no"
        }
    );
    println!(
        "Editor confirm before discarding: {}",
        if config.editor.confirm_before_discarding {
            "yes"
        } else {
            "no"
        }
    );
    println!(
        "OCR enabled: {}",
        if config.ocr.enabled { "yes" } else { "no" }
    );
    println!("OCR engine: {}", config.ocr.engine);
    println!("OCR languages: {}", config.ocr_language_string());
    println!("UI theme: {}", config.ui.theme);
    println!("Shortcuts:");
    for (action, chord) in config.shortcut_bindings() {
        println!("  {} = {}", action.config_key(), chord);
    }
    Ok(())
}
