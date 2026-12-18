use std::ffi::OsString;
use std::path::PathBuf;

use thiserror::Error;

/// Parsed command-line arguments for the desktop viewer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// Show the window with no image loaded.
    Empty,
    /// Show the window with an image loaded from this path.
    Open(PathBuf),
    /// Print usage information.
    Help,
    /// Print the application version.
    Version,
}

/// Reasons desktop arguments were rejected.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ArgsError {
    #[error("unexpected argument `{0}`\n\n{USAGE}")]
    UnexpectedArgument(String),
    #[error("only one image path may be supplied\n\n{USAGE}")]
    TooManyArguments,
    #[error("missing image path after `--`\n\n{USAGE}")]
    MissingPath,
}

/// Usage text shown for help and argument errors.
pub const USAGE: &str = "\
Usage: lugsnap-desktop [OPTIONS] [IMAGE]

Open a screenshot in the lugsnap desktop viewer.

Arguments:
  IMAGE  Path to an image file to display

Options:
  -h, --help     Show this help message and exit
  -V, --version  Show the version and exit";

/// Parses arguments after the program name.
pub fn parse_args<I>(args: I) -> Result<Launch, ArgsError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut positional: Option<PathBuf> = None;
    let mut after_separator = false;

    for arg in args {
        if !after_separator {
            if arg == "--help" || arg == "-h" {
                return Ok(Launch::Help);
            }
            if arg == "--version" || arg == "-V" {
                return Ok(Launch::Version);
            }
            if arg == "--" {
                after_separator = true;
                continue;
            }
            if arg.to_string_lossy().starts_with('-') {
                return Err(ArgsError::UnexpectedArgument(
                    arg.to_string_lossy().into_owned(),
                ));
            }
        }

        if positional.is_some() {
            return Err(ArgsError::TooManyArguments);
        }
        positional = Some(PathBuf::from(arg));
    }

    if after_separator && positional.is_none() {
        return Err(ArgsError::MissingPath);
    }

    Ok(match positional {
        Some(path) => Launch::Open(path),
        None => Launch::Empty,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn no_arguments_opens_empty_viewer() {
        assert_eq!(parse_args(args(&[])), Ok(Launch::Empty));
    }

    #[test]
    fn open_single_path() {
        assert_eq!(
            parse_args(args(&["shot.png"])),
            Ok(Launch::Open(PathBuf::from("shot.png")))
        );
    }

    #[test]
    fn accepts_path_after_separator() {
        assert_eq!(
            parse_args(args(&["--", "-unusual-name.png"])),
            Ok(Launch::Open(PathBuf::from("-unusual-name.png")))
        );
    }

    #[test]
    fn recognizes_help_and_version() {
        assert_eq!(parse_args(args(&["--help"])), Ok(Launch::Help));
        assert_eq!(parse_args(args(&["-h"])), Ok(Launch::Help));
        assert_eq!(parse_args(args(&["--version"])), Ok(Launch::Version));
        assert_eq!(parse_args(args(&["-V"])), Ok(Launch::Version));
    }

    #[test]
    fn rejects_unknown_option_and_extra_paths() {
        assert!(matches!(
            parse_args(args(&["--nope"])),
            Err(ArgsError::UnexpectedArgument(_))
        ));
        assert_eq!(
            parse_args(args(&["a.png", "b.png"])),
            Err(ArgsError::TooManyArguments)
        );
        assert_eq!(parse_args(args(&["--"])), Err(ArgsError::MissingPath));
    }
}
