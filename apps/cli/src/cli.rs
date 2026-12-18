use std::path::PathBuf;

use clap::{ArgAction, Args, Parser, Subcommand};
use lugsnap_core::domain::{EditorTool, MonitorName, OcrLanguage};

/// Copy-pasteable usage examples shown at the bottom of root help.
pub const EXAMPLES: &str = "\
Examples:
  lugsnap capture                          Capture the full desktop and open the fullscreen editor
  lugsnap capture --no-edit                Capture the desktop without opening the editor
  lugsnap capture --monitor DP-1           Capture one named Wayland output
  lugsnap capture --windowed               Capture and open the editor windowed
  lugsnap capture -o shot.png --no-edit    Save a capture to an explicit file
  lugsnap open screenshot.png              Open an existing image in the editor
  lugsnap open screenshot.png --windowed   Open an existing image windowed
  lugsnap open - < screenshot.png          Open PNG/PPM image data from stdin
  lugsnap ocr screenshot.png               Recognize text with Tesseract
  lugsnap config show                      Show effective configuration";

/// Command-line interface definition.
#[derive(Debug, Parser)]
#[command(
    name = "lugsnap",
    version,
    about = "Native Wayland screenshot capture and editing",
    long_about = "lugsnap captures the Wayland desktop directly through native compositor protocols \
(ext-image-copy-capture-v1 when available, with zwlr-screencopy-v1 as compatibility fallback) and \
opens the result in its built-in fullscreen Slint editor. Capture finishes before the editor is \
shown, so no lugsnap window appears in the screenshot. No external screenshot utilities are used.\n\n\
By default `lugsnap capture` captures all outputs composed in their real layout and opens the \
editor fullscreen. Use `--monitor`, `--windowed`, `--initial-tool`, and `-o/--output` to override \
configuration defaults, or `--no-edit` to capture only.\n\n\
With --json, successful output and application errors (stderr) are JSON; command-line usage errors \
(exit code 2) are printed by clap in plain text.\n\n\
Exit codes:\n  0  success\n  1  application or runtime error\n  2  command-line usage error\n  \
3  unsupported Wayland session/capture protocol or missing external dependency",
    after_help = EXAMPLES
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
    pub command: Option<Command>,
}

/// Available subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Capture the desktop and open the editor (alias: c)
    #[command(
        alias = "c",
        long_about = "Capture the Wayland desktop through native compositor protocols and open the \
result in the fullscreen editor.\n\n\
By default all outputs are captured and composed according to the compositor's logical layout. \
Use --monitor to capture one output, --no-edit to save/copy without opening the editor, or \
--windowed/--initial-tool/-o to override editor configuration. Capture completes before the \
editor window becomes visible."
    )]
    Capture(CaptureArgs),

    /// Open an existing image in the editor
    Open(OpenArgs),

    /// Recognize text in an existing image using Tesseract
    Ocr(OcrArgs),

    /// Show environment, capture protocols, tool availability, and configuration
    #[command(alias = "i")]
    Info,

    /// Manage configuration
    Config(ConfigArgs),

    /// Generate a shell completion script
    Completion(CompletionArgs),
}

/// Arguments for `lugsnap capture`.
#[derive(Debug, Args)]
pub struct CaptureArgs {
    /// Capture one named Wayland output instead of the whole desktop
    #[arg(short = 'm', long, value_name = "OUTPUT", value_parser = parse_monitor_name)]
    pub monitor: Option<MonitorName>,

    /// Output destination for the capture (with --no-edit) or edited image
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,

    /// Copy the captured image to the Wayland clipboard
    #[arg(short = 'c', long)]
    pub copy: bool,

    /// Capture without opening the editor
    #[arg(long, conflicts_with_all = ["fullscreen", "windowed", "initial_tool"])]
    pub no_edit: bool,

    /// Open the editor fullscreen (the default)
    #[arg(long, conflicts_with_all = ["windowed", "no_edit"])]
    pub fullscreen: bool,

    /// Open the editor in windowed mode (overrides config)
    #[arg(long, conflicts_with_all = ["fullscreen", "no_edit"])]
    pub windowed: bool,

    /// Initial editor tool (overrides editor.default_tool)
    #[arg(
        long,
        value_name = "TOOL",
        value_parser = parse_editor_tool,
        conflicts_with = "no_edit"
    )]
    pub initial_tool: Option<EditorTool>,
}

impl CaptureArgs {
    /// Resolves the capture target, defaulting to the whole desktop.
    pub fn target(&self) -> lugsnap_core::domain::CaptureTarget {
        match &self.monitor {
            Some(monitor) => lugsnap_core::domain::CaptureTarget::Monitor(monitor.clone()),
            None => lugsnap_core::domain::CaptureTarget::Desktop,
        }
    }
}

/// Arguments for `lugsnap open`.
#[derive(Debug, Args)]
pub struct OpenArgs {
    /// Image file to open, or `-` to read PNG/PPM image data from stdin
    #[arg(value_name = "IMAGE", allow_hyphen_values = true)]
    pub image: PathBuf,

    /// Output destination for the edited image
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,

    /// Open the editor fullscreen (the default)
    #[arg(long, conflicts_with = "windowed")]
    pub fullscreen: bool,

    /// Open the editor in windowed mode (overrides config)
    #[arg(long, conflicts_with = "fullscreen")]
    pub windowed: bool,

    /// Initial editor tool (overrides editor.default_tool)
    #[arg(long, value_name = "TOOL", value_parser = parse_editor_tool)]
    pub initial_tool: Option<EditorTool>,
}

/// Arguments for `lugsnap config`.
#[derive(Debug, Args)]
pub struct ConfigArgs {
    /// Configuration action
    #[command(subcommand)]
    pub action: ConfigAction,
}

/// Configuration subcommands.
#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    /// Show the configuration path and effective settings
    Show,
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

fn parse_editor_tool(value: &str) -> Result<EditorTool, String> {
    value
        .parse::<EditorTool>()
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[test]
    fn capture_defaults_to_desktop_and_edit_mode() {
        let cli = Cli::try_parse_from(["lugsnap", "capture"]).expect("valid args");
        let Some(Command::Capture(args)) = cli.command else {
            panic!("expected capture");
        };
        assert_eq!(args.target(), lugsnap_core::domain::CaptureTarget::Desktop);
        assert!(!args.no_edit);
        assert!(args.initial_tool.is_none());
    }

    #[test]
    fn capture_alias_monitor_and_editor_overrides_parse() {
        let cli = Cli::try_parse_from(["lugsnap", "c", "-m", "DP-1"]).expect("valid args");
        let Some(Command::Capture(args)) = cli.command else {
            panic!("expected capture");
        };
        assert_eq!(args.target().kind(), "monitor");
        assert_eq!(args.monitor.expect("monitor").as_str(), "DP-1");

        let cli = Cli::try_parse_from([
            "lugsnap",
            "capture",
            "-o",
            "out.png",
            "--windowed",
            "--initial-tool",
            "line",
        ])
        .expect("valid args");
        let Some(Command::Capture(args)) = cli.command else {
            panic!("expected capture");
        };
        assert_eq!(args.output, Some(PathBuf::from("out.png")));
        assert!(args.windowed);
        assert_eq!(args.initial_tool, Some(EditorTool::Line));
    }

    #[test]
    fn capture_rejects_removed_region_screen_and_bad_combinations() {
        assert!(Cli::try_parse_from(["lugsnap", "capture", "-r"]).is_err());
        assert!(Cli::try_parse_from(["lugsnap", "capture", "-s"]).is_err());
        assert!(Cli::try_parse_from(["lugsnap", "capture", "--region"]).is_err());
        assert!(Cli::try_parse_from(["lugsnap", "capture", "--fullscreen", "--windowed"]).is_err());
        assert!(Cli::try_parse_from(["lugsnap", "capture", "--no-edit", "--windowed"]).is_err());
        assert!(
            Cli::try_parse_from(["lugsnap", "capture", "--no-edit", "--initial-tool", "text"])
                .is_err()
        );
    }

    #[test]
    fn open_parses_image_stdin_and_overrides() {
        let cli = Cli::try_parse_from([
            "lugsnap",
            "open",
            "shot.png",
            "-o",
            "out.png",
            "--windowed",
            "--initial-tool",
            "blur",
        ])
        .expect("valid args");
        let Some(Command::Open(args)) = cli.command else {
            panic!("expected open");
        };
        assert_eq!(args.image, PathBuf::from("shot.png"));
        assert_eq!(args.output, Some(PathBuf::from("out.png")));
        assert!(args.windowed);
        assert_eq!(args.initial_tool, Some(EditorTool::Blur));

        let cli = Cli::try_parse_from(["lugsnap", "open", "-"]).expect("stdin open");
        let Some(Command::Open(args)) = cli.command else {
            panic!("expected open");
        };
        assert_eq!(args.image, PathBuf::from("-"));
    }

    #[test]
    fn removed_root_input_options_and_unknown_tools_are_rejected() {
        assert!(Cli::try_parse_from(["lugsnap", "-i", "a.png"]).is_err());
        assert!(
            Cli::try_parse_from(["lugsnap", "open", "a.png", "--initial-tool", "laser"]).is_err()
        );
        assert!(Cli::try_parse_from(["lugsnap", "capture", "-m", ""]).is_err());
        assert!(Cli::try_parse_from(["lugsnap", "ocr", "img.png", "-l", "eng deu"]).is_err());
    }

    #[test]
    fn config_info_and_completion_parse() {
        assert!(Cli::try_parse_from(["lugsnap", "i"]).is_ok());
        let cli = Cli::try_parse_from(["lugsnap", "config", "show"]).expect("valid args");
        assert!(matches!(cli.command, Some(Command::Config(_))));
        assert!(Cli::try_parse_from(["lugsnap", "config"]).is_err());
        assert!(
            Cli::try_parse_from(["lugsnap", "completion", "bash"])
                .expect("completion")
                .command
                .is_some()
        );
    }

    #[test]
    fn global_flags_work_before_subcommands() {
        let cli = Cli::try_parse_from(["lugsnap", "--json", "config", "show"]).expect("valid args");
        assert!(cli.json);
        assert!(matches!(cli.command, Some(Command::Config(_))));
    }
}
