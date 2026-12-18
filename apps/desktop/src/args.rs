use std::path::PathBuf;

use clap::{ArgGroup, Parser};
use lugsnap_core::domain::EditorTool;

/// Parsed command-line options for the desktop editor.
#[derive(Debug, Parser, PartialEq, Eq)]
#[command(
    name = "lugsnap-desktop",
    version,
    about = "Native Slint screenshot editor for lugsnap",
    group(
        ArgGroup::new("image_source")
            .required(true)
            .args(["input", "image", "daemon"])
    )
)]
pub struct Args {
    /// Image file to edit, or `-` to read PNG/PPM image data from stdin
    #[arg(short = 'i', long, value_name = "PATH", allow_hyphen_values = true)]
    pub input: Option<PathBuf>,

    /// Image file to edit (positional alternative to --input)
    #[arg(value_name = "IMAGE")]
    pub image: Option<PathBuf>,

    /// Display name for the editor window (overrides the file name)
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,

    /// Output destination for saved edits
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,

    /// Open the editor fullscreen (default)
    #[arg(long, conflicts_with = "windowed")]
    pub fullscreen: bool,

    /// Open the editor in windowed mode
    #[arg(long, conflicts_with = "fullscreen")]
    pub windowed: bool,

    /// Initial editing tool (overrides editor.default_tool)
    #[arg(long, value_name = "TOOL", value_parser = parse_tool)]
    pub initial_tool: Option<EditorTool>,

    /// Run as a persistent per-user editor daemon on a Unix socket
    #[arg(long, conflicts_with_all = ["name", "output", "fullscreen", "windowed", "initial_tool"])]
    pub daemon: bool,

    /// Override the daemon Unix socket path
    #[arg(long, value_name = "PATH", requires = "daemon")]
    pub socket: Option<PathBuf>,

    /// Exit daemon after this many idle seconds (0 disables idle exit)
    #[arg(
        long,
        value_name = "SECONDS",
        default_value_t = 300,
        requires = "daemon"
    )]
    pub idle_timeout: u64,
}

impl Args {
    /// Effective input path; `-` means standard input.
    pub fn input_path(&self) -> Option<&PathBuf> {
        self.input.as_ref().or(self.image.as_ref())
    }

    /// Effective fullscreen mode given the configured default.
    pub fn fullscreen(&self, configured_default: bool) -> bool {
        if self.windowed {
            false
        } else if self.fullscreen {
            true
        } else {
            configured_default
        }
    }
}

fn parse_tool(value: &str) -> Result<EditorTool, String> {
    value
        .parse()
        .map_err(|error: lugsnap_core::domain::EditorOptionError| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(values: &[&str]) -> Args {
        Args::try_parse_from(values).expect("valid desktop args")
    }

    #[test]
    fn fullscreen_uses_configured_default_and_windowed_overrides() {
        let args = parse(&["lugsnap-desktop", "shot.png"]);
        assert!(args.fullscreen(true));
        assert!(!args.fullscreen(false));

        let args = parse(&["lugsnap-desktop", "shot.png", "--windowed"]);
        assert!(!args.fullscreen(true));
        assert!(args.windowed);

        let args = parse(&["lugsnap-desktop", "shot.png", "--fullscreen"]);
        assert!(args.fullscreen(false));
    }

    #[test]
    fn accepts_stdin_input_and_launch_options() {
        let args = parse(&[
            "lugsnap-desktop",
            "--input",
            "-",
            "--name",
            "Screenshot",
            "--output",
            "/tmp/edit.png",
            "--initial-tool",
            "arrow",
            "--windowed",
        ]);
        assert_eq!(args.input_path(), Some(&PathBuf::from("-")));
        assert_eq!(args.name.as_deref(), Some("Screenshot"));
        assert_eq!(args.output, Some(PathBuf::from("/tmp/edit.png")));
        assert_eq!(args.initial_tool, Some(EditorTool::Arrow));
        assert!(!args.fullscreen(true));
    }

    #[test]
    fn requires_exactly_one_image_source() {
        assert!(Args::try_parse_from(["lugsnap-desktop"]).is_err());
        assert!(Args::try_parse_from(["lugsnap-desktop", "a.png", "--input", "b.png"]).is_err());
        assert!(Args::try_parse_from(["lugsnap-desktop", "a.png", "--daemon"]).is_err());
        let daemon = parse(&["lugsnap-desktop", "--daemon"]);
        assert!(daemon.daemon);
        assert_eq!(daemon.idle_timeout, 300);
    }

    #[test]
    fn rejects_conflicting_window_modes_and_invalid_tools() {
        assert!(
            Args::try_parse_from(["lugsnap-desktop", "a.png", "--fullscreen", "--windowed"])
                .is_err()
        );
        assert!(
            Args::try_parse_from(["lugsnap-desktop", "a.png", "--initial-tool", "explode"])
                .is_err()
        );
        assert!(
            Args::try_parse_from(["lugsnap-desktop", "a.png", "--enter-action", "save"]).is_err()
        );
    }
}
