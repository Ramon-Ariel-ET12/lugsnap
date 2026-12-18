use serde::Serialize;

use crate::error::CliError;

/// Writes a serializable value as one JSON line to stdout.
pub fn print_json<T: Serialize>(value: &T) -> Result<(), CliError> {
    let rendered = serde_json::to_string(value).map_err(|error| {
        CliError::application(format!("failed to serialize JSON output: {error}"))
    })?;
    println!("{rendered}");
    Ok(())
}
