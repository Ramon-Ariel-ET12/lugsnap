//! XDG Pictures directory resolution for default screenshot exports.
//!
//! Resolution order:
//! 1. `xdg-user-dir PICTURES` when available and valid;
//! 2. the `XDG_PICTURES_DIR` entry in `user-dirs.dirs`, parsed safely without
//!    executing shell code;
//! 3. `$HOME/Pictures` fallback.
//!
//! The configured screenshot subdirectory is always `Screenshoots`.

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use lugsnap_core::application::ExportError;

use crate::process::{CommandRequest, ProcessRunner, SystemRunner};

/// Exact default subdirectory name inside the user's Pictures directory.
pub const DEFAULT_SCREENSHOTS_SUBDIR: &str = "Screenshoots";

/// Where the Pictures directory was resolved from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PicturesDirSource {
    /// `xdg-user-dir PICTURES` command.
    XdgUserDirCommand,
    /// `$XDG_CONFIG_HOME/user-dirs.dirs` or `$HOME/.config/user-dirs.dirs`.
    UserDirsFile,
    /// `$HOME/Pictures` fallback.
    HomePicturesFallback,
}

/// Resolved default output directory and the source of its Pictures root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedOutputDir {
    /// Final directory `<Pictures>/Screenshoots`.
    pub path: PathBuf,
    /// How the Pictures directory was located.
    pub pictures_source: PicturesDirSource,
}

/// Probe for the system `xdg-user-dir PICTURES` value.
pub trait PicturesDirProbe {
    /// Returns the raw command output path, or `None` when unavailable/invalid.
    fn query(&self) -> Option<OsString>;
}

/// Probe backed by the `xdg-user-dir` executable when it is installed.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemPicturesDirProbe;

impl PicturesDirProbe for SystemPicturesDirProbe {
    fn query(&self) -> Option<OsString> {
        let request = CommandRequest::new("xdg-user-dir")
            .arg("PICTURES")
            .timeout(std::time::Duration::from_secs(5));
        let output = SystemRunner.run(&request).ok()?;
        if !output.success {
            return None;
        }
        parse_probe_stdout(&output.stdout)
    }
}

/// Resolves `<XDG Pictures>/Screenshoots` using the current environment.
pub fn resolve_default_output_dir() -> Result<ResolvedOutputDir, ExportError> {
    let probe = SystemPicturesDirProbe;
    let xdg_config_home = env::var_os("XDG_CONFIG_HOME");
    let home = env::var_os("HOME");
    let contents = user_dirs_path(xdg_config_home.as_deref(), home.as_deref())
        .and_then(|path| fs::read_to_string(path).ok());
    resolve_with_probe(
        &probe,
        xdg_config_home.as_deref(),
        home.as_deref(),
        contents.as_deref(),
    )
}

fn resolve_with_probe<P: PicturesDirProbe>(
    probe: &P,
    xdg_config_home: Option<&OsStr>,
    home: Option<&OsStr>,
    user_dirs_contents: Option<&str>,
) -> Result<ResolvedOutputDir, ExportError> {
    let probed = probe.query();
    let read_contents = if user_dirs_contents.is_none() {
        user_dirs_path(xdg_config_home, home).and_then(|path| fs::read_to_string(path).ok())
    } else {
        None
    };
    let file_contents = user_dirs_contents.or(read_contents.as_deref());
    resolve_from_parts(probed.as_deref(), file_contents, home)
}

fn resolve_from_parts(
    probed: Option<&OsStr>,
    user_dirs_contents: Option<&str>,
    home: Option<&OsStr>,
) -> Result<ResolvedOutputDir, ExportError> {
    if let Some(path) = probed.and_then(validated_os_path) {
        return Ok(ResolvedOutputDir {
            path: path.join(DEFAULT_SCREENSHOTS_SUBDIR),
            pictures_source: PicturesDirSource::XdgUserDirCommand,
        });
    }

    let home_path = home.and_then(validated_os_path);
    if let Some(contents) = user_dirs_contents
        && let Some(pictures) = parse_user_dirs_contents(contents, home_path.as_deref())
    {
        return Ok(ResolvedOutputDir {
            path: pictures.join(DEFAULT_SCREENSHOTS_SUBDIR),
            pictures_source: PicturesDirSource::UserDirsFile,
        });
    }

    if let Some(home_path) = home_path {
        return Ok(ResolvedOutputDir {
            path: home_path.join("Pictures").join(DEFAULT_SCREENSHOTS_SUBDIR),
            pictures_source: PicturesDirSource::HomePicturesFallback,
        });
    }

    Err(ExportError::NoDestination(
        "could not determine the XDG Pictures directory; set HOME, configure [paths] output_dir, or pass --output".to_owned(),
    ))
}

fn validated_os_path(value: &OsStr) -> Option<PathBuf> {
    if value.is_empty() {
        return None;
    }
    let text = value.to_str()?;
    let path = Path::new(text);
    if !path.is_absolute() || text.chars().any(char::is_control) {
        return None;
    }
    Some(path.to_path_buf())
}

fn user_dirs_path(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(config_home) = xdg_config_home
        && let Some(path) = validated_os_path(config_home)
    {
        return Some(path.join("user-dirs.dirs"));
    }
    if let Some(home_path) = home.and_then(validated_os_path) {
        return Some(home_path.join(".config").join("user-dirs.dirs"));
    }
    None
}

fn parse_probe_stdout(stdout: &[u8]) -> Option<OsString> {
    let text = std::str::from_utf8(stdout).ok()?;
    let text = text.trim_end_matches(['\r', '\n']);
    if text.is_empty() || text.chars().any(char::is_control) {
        return None;
    }
    let path = Path::new(text);
    if !path.is_absolute() {
        return None;
    }
    Some(OsString::from(text))
}

fn parse_user_dirs_contents(contents: &str, home: Option<&Path>) -> Option<PathBuf> {
    let mut seen = false;
    let mut result = None;
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line
            .strip_prefix("export ")
            .map(str::trim_start)
            .unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "XDG_PICTURES_DIR" {
            continue;
        }
        seen = true;
        result = parse_user_dirs_value(value.trim(), home);
    }
    if seen { result } else { None }
}

fn parse_user_dirs_value(raw: &str, home: Option<&Path>) -> Option<PathBuf> {
    let expanded = parse_shell_like_value(raw, home)?;
    if expanded.is_empty() || expanded.chars().any(char::is_control) {
        return None;
    }
    let path = Path::new(&expanded);
    path.is_absolute().then(|| path.to_path_buf())
}

fn parse_shell_like_value(raw: &str, home: Option<&Path>) -> Option<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut index = 0;
    skip_spaces(&chars, &mut index);
    if index >= chars.len() {
        return None;
    }
    let quote = chars[index];
    let quoted = quote == '"' || quote == '\'';
    if quoted {
        index += 1;
    }

    let mut out = String::new();
    let mut closed = !quoted;
    while index < chars.len() {
        let character = chars[index];
        if quoted {
            if character == quote {
                closed = true;
                index += 1;
                break;
            }
            if quote == '"' && character == '\\' {
                index += 1;
                let escaped = *chars.get(index)?;
                out.push(escaped);
                index += 1;
                continue;
            }
            if quote == '"' && character == '$' {
                let consumed = expand_variable(&chars, index, home, &mut out)?;
                index = consumed;
                continue;
            }
            out.push(character);
            index += 1;
        } else {
            if character.is_whitespace() || character == '#' {
                break;
            }
            if character == '\\' {
                index += 1;
                let escaped = *chars.get(index)?;
                out.push(escaped);
                index += 1;
                continue;
            }
            if character == '$' {
                let consumed = expand_variable(&chars, index, home, &mut out)?;
                index = consumed;
                continue;
            }
            out.push(character);
            index += 1;
        }
    }
    if !closed {
        return None;
    }
    let rest: String = chars[index..].iter().collect();
    let rest = rest.trim();
    if !rest.is_empty() && !rest.starts_with('#') {
        return None;
    }
    Some(out)
}

fn expand_variable(
    chars: &[char],
    dollar_index: usize,
    home: Option<&Path>,
    out: &mut String,
) -> Option<usize> {
    let next = *chars.get(dollar_index + 1)?;
    if next == '{' {
        let mut index = dollar_index + 2;
        let mut name = String::new();
        while index < chars.len() && chars[index] != '}' {
            name.push(chars[index]);
            index += 1;
        }
        if index >= chars.len() || chars[index] != '}' || name != "HOME" {
            return None;
        }
        out.push_str(home?.to_str()?);
        return Some(index + 1);
    }
    if next != 'H' || !chars[dollar_index..].starts_with(&['$', 'H', 'O', 'M', 'E']) {
        return None;
    }
    let after = dollar_index + 5;
    if let Some(character) = chars.get(after)
        && (character.is_ascii_alphanumeric() || *character == '_')
    {
        return None;
    }
    out.push_str(home?.to_str()?);
    Some(after)
}

fn skip_spaces(chars: &[char], index: &mut usize) {
    while chars
        .get(*index)
        .is_some_and(|character| character.is_whitespace())
    {
        *index += 1;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    struct FixedProbe(Option<OsString>);

    impl PicturesDirProbe for FixedProbe {
        fn query(&self) -> Option<OsString> {
            self.0.clone()
        }
    }

    fn dir(name: &str) -> PathBuf {
        PathBuf::from("/home/user").join(name).join("Screenshoots")
    }

    #[test]
    fn probe_takes_precedence_over_user_dirs_and_home() {
        let probe = FixedProbe(Some(OsString::from("/mnt/pictures")));
        let resolved = resolve_from_parts(
            probe.0.as_deref(),
            Some("XDG_PICTURES_DIR=\"$HOME/Bilder\"\n"),
            Some(OsStr::new("/home/user")),
        )
        .expect("resolved");
        assert_eq!(
            resolved.pictures_source,
            PicturesDirSource::XdgUserDirCommand
        );
        assert_eq!(resolved.path, PathBuf::from("/mnt/pictures/Screenshoots"));
    }

    #[test]
    fn invalid_probe_falls_back_to_user_dirs_file() {
        for invalid in ["relative/pics", "", "/tmp/bad\npath"] {
            let probe = FixedProbe(Some(OsString::from(invalid)));
            let resolved = resolve_from_parts(
                probe.0.as_deref(),
                Some("XDG_PICTURES_DIR=\"$HOME/Bilder\"\n"),
                Some(OsStr::new("/home/user")),
            )
            .expect("resolved");
            assert_eq!(resolved.pictures_source, PicturesDirSource::UserDirsFile);
            assert_eq!(
                resolved.path,
                PathBuf::from("/home/user/Bilder/Screenshoots")
            );
        }
    }

    #[test]
    fn probe_accepts_utf8_and_trims_only_trailing_newlines() {
        assert_eq!(
            parse_probe_stdout("/home/user/Imágenes\n".as_bytes()),
            Some(OsString::from("/home/user/Imágenes"))
        );
        assert_eq!(
            parse_probe_stdout("/home/user/图片\r\n".as_bytes()),
            Some(OsString::from("/home/user/图片"))
        );
        assert_eq!(parse_probe_stdout(b"relative\n"), None);
        assert_eq!(parse_probe_stdout(b"\n"), None);
        assert_eq!(parse_probe_stdout(&[0xff, 0xfe]), None);
    }

    #[test]
    fn parses_localized_user_dirs_values_safely() {
        let contents = r#"
# comment
XDG_DESKTOP_DIR="$HOME/Desktop"
export XDG_PICTURES_DIR="$HOME/Imágenes"
XDG_MUSIC_DIR="$HOME/Música"
"#;
        let home = Path::new("/home/user");
        assert_eq!(
            parse_user_dirs_contents(contents, Some(home)),
            Some(PathBuf::from("/home/user/Imágenes"))
        );
        assert_eq!(
            parse_user_dirs_contents("XDG_PICTURES_DIR=\"${HOME}/图片\"\n", Some(home)),
            Some(PathBuf::from("/home/user/图片"))
        );
        assert_eq!(
            parse_user_dirs_contents("XDG_PICTURES_DIR=\"/srv/shots\"\n", Some(home)),
            Some(PathBuf::from("/srv/shots"))
        );
        assert_eq!(
            parse_user_dirs_contents(
                "XDG_PICTURES_DIR=\"/first\"\nXDG_PICTURES_DIR=\"/last\"\n",
                Some(home)
            ),
            Some(PathBuf::from("/last"))
        );
        assert_eq!(
            parse_user_dirs_contents("XDG_PICTURES_DIR=\"/path with spaces\"\n", Some(home)),
            Some(PathBuf::from("/path with spaces"))
        );
    }

    #[test]
    fn rejects_unsafe_or_relative_user_dirs_entries() {
        let home = Path::new("/home/user");
        for contents in [
            "XDG_PICTURES_DIR=\"Pictures\"\n",
            "XDG_PICTURES_DIR=\"~/Pictures\"\n",
            "XDG_PICTURES_DIR=\"$UNKNOWN/Pictures\"\n",
            "XDG_PICTURES_DIR=\"$HOMEfoo/Pictures\"\n",
            "XDG_PICTURES_DIR=\"$HOME/Unterminated\n",
            "XDG_PICTURES_DIR=\"$HOME/bad\nname\"\n",
            "XDG_PICTURES_DIR=\"$HOME/Pictures\" trailing\n",
        ] {
            assert_eq!(
                parse_user_dirs_contents(contents, Some(home)),
                None,
                "accepted {contents:?}"
            );
        }
        assert_eq!(
            parse_user_dirs_contents("XDG_PICTURES_DIR=\"$HOME/Pictures\"\n", None),
            None
        );
    }

    #[test]
    fn falls_back_to_home_pictures_then_errors_without_home() {
        let resolved =
            resolve_from_parts(None, None, Some(OsStr::new("/home/user"))).expect("fallback");
        assert_eq!(
            resolved.pictures_source,
            PicturesDirSource::HomePicturesFallback
        );
        assert_eq!(
            resolved.path,
            PathBuf::from("/home/user/Pictures/Screenshoots")
        );

        let error = resolve_from_parts(None, None, None).expect_err("no home");
        assert!(matches!(error, ExportError::NoDestination(_)));

        let error = resolve_from_parts(None, None, Some(OsStr::new("relative")))
            .expect_err("relative home");
        assert!(matches!(error, ExportError::NoDestination(_)));
    }

    #[test]
    fn config_home_only_locates_user_dirs_file() {
        assert_eq!(
            user_dirs_path(
                Some(OsStr::new("/tmp/config")),
                Some(OsStr::new("/home/user"))
            ),
            Some(PathBuf::from("/tmp/config/user-dirs.dirs"))
        );
        assert_eq!(
            user_dirs_path(Some(OsStr::new("relative")), Some(OsStr::new("/home/user"))),
            Some(PathBuf::from("/home/user/.config/user-dirs.dirs"))
        );
        assert_eq!(
            user_dirs_path(None, Some(OsStr::new("/home/user"))),
            Some(PathBuf::from("/home/user/.config/user-dirs.dirs"))
        );
        assert_eq!(user_dirs_path(None, None), None);
    }

    #[test]
    fn uses_supplied_user_dirs_contents() {
        let probe = FixedProbe(None);
        let resolved = resolve_with_probe(
            &probe,
            None,
            Some(OsStr::new("/home/user")),
            Some("XDG_PICTURES_DIR=\"$HOME/Pictures\"\n"),
        )
        .expect("resolved");
        assert_eq!(resolved.pictures_source, PicturesDirSource::UserDirsFile);
        assert_eq!(resolved.path, dir("Pictures"));
    }

    #[test]
    fn exact_screenshoots_spelling_is_used() {
        let resolved =
            resolve_from_parts(None, None, Some(OsStr::new("/home/user"))).expect("fallback");
        assert!(resolved.path.ends_with("Screenshoots"));
        assert!(!resolved.path.ends_with("Screenshots"));
    }

    // Keep the Cell import used in cfg(test) builds when tests evolve.
    #[test]
    fn probe_is_not_called_twice() {
        struct CountingProbe(Cell<u32>);
        impl PicturesDirProbe for CountingProbe {
            fn query(&self) -> Option<OsString> {
                self.0.set(self.0.get() + 1);
                None
            }
        }
        let probe = CountingProbe(Cell::new(0));
        let _ = resolve_with_probe(&probe, None, Some(OsStr::new("/home/user")), None);
        assert_eq!(probe.0.get(), 1);
    }
}
