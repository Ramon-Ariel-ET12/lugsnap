use lugsnap_config::Config;
use serde::Serialize;

use crate::error::CliError;
use crate::output::print_json;

#[derive(Debug, Serialize)]
struct ConfigOutput {
    command: &'static str,
    path: String,
    exists: bool,
    config: Config,
}

/// Executes `lugsnap config`.
pub fn run(json: bool) -> Result<(), CliError> {
    let loaded = lugsnap_config::load().map_err(CliError::from_config)?;

    if json {
        let output = ConfigOutput {
            command: "config",
            path: loaded.path.to_string_lossy().into_owned(),
            exists: loaded.exists,
            config: loaded.config,
        };
        return print_json(&output);
    }

    println!("Path: {}", loaded.path.display());
    println!("Exists: {}", if loaded.exists { "yes" } else { "no" });
    println!("OCR language: {}", loaded.config.ocr.language);
    Ok(())
}
