use std::path::PathBuf;

use clap::{ArgAction, Args, Parser, Subcommand};
use lugsnap_domain::{MonitorName, OcrLanguage};

/// Command-line interface definition.
#[derive(Debug, Parser)]
#[command(
    name = "lugsnap",
    version,
    about = "Wayland screenshot capture and OCR",
    long_about = "lugsnap captures screenshots on wlroots-compatible Wayland sessions with grim and slurp, \
saves or copies them, and recognizes text from existing images with Tesseract.\n\n\
With --json, successful output and application errors (stderr) are JSON; command-line usage errors \
(exit code 2) are printed by clap in plain text.\n\n\
Exit codes:\n  0  success\n  1  application or runtime error\n  2  command-line usage error\n  \
3  missing external dependency or unsupported session\n  4  region selection cancelled",
    arg_required_else_help = true,
    propagate_version = true
)]
pub struct Cli {
    /// Emit machine-readable JSON on stdout (application errors become JSON on stderr).
    #[arg(long, global = true)]
    pub json: bool,

    /// Increase diagnostic logging on stderr (repeat for trace logging).
    #[arg(short = 'v', long, global = true, action = ArgAction::Count, conflicts_with = "quiet")]
    pub verbose: u8,

    /// Suppress diagnostic logging below errors.
    #[arg(short = 'q', long, global = true)]
    pub quiet: bool,

    /// Subcommand to run.
    #[command(subcommand)]
    pub command: Command,
}

/// Available subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Capture a screenshot (alias: c)
    #[command(
        alias = "c",
        long_about = "Capture a screenshot.\n\n\
The default target is an interactive region selection. Pass --fullscreen or --monitor to change \
the target. If neither --output nor --copy is supplied, the image is saved to \
$XDG_PICTURES_DIR/Screenshots (falling back to $HOME/Pictures/Screenshots)."
    )]
    Capture(CaptureArgs),

    /// Recognize text in an existing image using Tesseract
    Ocr(OcrArgs),

    /// Show environment, tool availability, and configuration information (alias: i)
    #[command(alias = "i")]
    Info,

    /// Show the configuration path and effective settings
    Config,

    /// Generate a shell completion script
    Completion(CompletionArgs),
}

/// Arguments for `lugsnap capture`.
#[derive(Debug, Args)]
pub struct CaptureArgs {
    /// Interactively select a region (default)
    #[arg(
        short = 'r',
        long,
        conflicts_with_all = ["fullscreen", "monitor"],
        help = "Interactively select a region (default)"
    )]
    pub region: bool,

    /// Capture the entire logical desktop
    #[arg(
        short = 'f',
        long,
        conflicts_with_all = ["region", "monitor"],
        help = "Capture the entire logical desktop"
    )]
    pub fullscreen: bool,

    /// Capture one named Wayland output
    #[arg(
        short = 'm',
        long,
        value_name = "OUTPUT",
        value_parser = parse_monitor_name,
        conflicts_with_all = ["region", "fullscreen"]
    )]
    pub monitor: Option<MonitorName>,

    /// Write the PNG to this path instead of the default screenshot directory
    #[arg(short = 'o', long, value_name = "FILE")]
    pub output: Option<PathBuf>,

    /// Copy the captured image to the Wayland clipboard
    #[arg(short = 'c', long)]
    pub copy: bool,
}

impl CaptureArgs {
    /// Resolves the target, defaulting to interactive region selection.
    pub fn target(&self) -> lugsnap_domain::CaptureTarget {
        if let Some(monitor) = &self.monitor {
            lugsnap_domain::CaptureTarget::Monitor(monitor.clone())
        } else if self.fullscreen {
            lugsnap_domain::CaptureTarget::Fullscreen
        } else {
            lugsnap_domain::CaptureTarget::Region
        }
    }
}

/// Arguments for `lugsnap ocr`.
#[derive(Debug, Args)]
pub struct OcrArgs {
    /// Image file to recognize
    #[arg(value_name = "IMAGE")]
    pub image: PathBuf,

    /// Tesseract language selection such as `eng` or `eng+deu` (defaults to config)
    #[arg(short = 'l', long, value_name = "LANG", value_parser = parse_language)]
    pub language: Option<OcrLanguage>,

    /// Copy recognized text to the Wayland clipboard
    #[arg(short = 'c', long)]
    pub copy: bool,
}

/// Arguments for `lugsnap completion`.
#[derive(Debug, Args)]
pub struct CompletionArgs {
    /// Shell to generate completions for
    #[arg(value_name = "SHELL")]
    pub shell: clap_complete::Shell,
}

fn parse_monitor_name(value: &str) -> Result<MonitorName, String> {
    MonitorName::new(value).map_err(|error| error.to_string())
}

fn parse_language(value: &str) -> Result<OcrLanguage, String> {
    OcrLanguage::new(value).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[test]
    fn capture_defaults_to_region() {
        let cli = Cli::try_parse_from(["lugsnap", "capture"]).expect("valid args");
        let Command::Capture(args) = cli.command else {
            panic!("expected capture");
        };
        assert_eq!(args.target(), lugsnap_domain::CaptureTarget::Region);
    }

    #[test]
    fn capture_alias_and_target_parsing() {
        let cli = Cli::try_parse_from(["lugsnap", "c", "-f"]).expect("valid args");
        let Command::Capture(args) = cli.command else {
            panic!("expected capture");
        };
        assert_eq!(args.target(), lugsnap_domain::CaptureTarget::Fullscreen);

        let cli = Cli::try_parse_from(["lugsnap", "capture", "-m", "DP-1", "-o", "out.png", "-c"])
            .expect("valid args");
        let Command::Capture(args) = cli.command else {
            panic!("expected capture");
        };
        assert!(
            matches!(args.target(), lugsnap_domain::CaptureTarget::Monitor(name) if name.as_str() == "DP-1")
        );
        assert_eq!(args.output, Some(PathBuf::from("out.png")));
        assert!(args.copy);
    }

    #[test]
    fn conflicting_capture_targets_are_rejected() {
        assert!(Cli::try_parse_from(["lugsnap", "capture", "-r", "-f"]).is_err());
        assert!(Cli::try_parse_from(["lugsnap", "capture", "-r", "-m", "DP-1"]).is_err());
        assert!(Cli::try_parse_from(["lugsnap", "capture", "-f", "-m", "DP-1"]).is_err());
    }

    #[test]
    fn monitor_and_language_are_validated() {
        assert!(Cli::try_parse_from(["lugsnap", "capture", "-m", ""]).is_err());
        assert!(Cli::try_parse_from(["lugsnap", "ocr", "img.png", "-l", "eng deu"]).is_err());
    }

    #[test]
    fn aliases_and_global_flags_parse() {
        assert!(Cli::try_parse_from(["lugsnap", "i"]).is_ok());
        let cli = Cli::try_parse_from(["lugsnap", "--json", "config"]).expect("valid args");
        assert!(cli.json);
        assert!(matches!(cli.command, Command::Config));
    }
}
