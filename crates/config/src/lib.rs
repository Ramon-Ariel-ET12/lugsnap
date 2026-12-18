//! Configuration loading for lugsnap.
//!
//! The configuration file lives at `$XDG_CONFIG_HOME/lugsnap/config.toml`
//! (falling back to `$HOME/.config/lugsnap/config.toml`). Missing files are
//! valid and produce defaults; malformed files, unsupported versions, invalid
//! values, and conflicting shortcuts are errors.

#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lugsnap_domain::shortcuts::{ShortcutAction, ShortcutError, ShortcutMap};
use lugsnap_domain::{
    EditorTool, FileExtension, FileNaming, FilenamePattern, OcrLanguage, OcrLanguageError,
    ThemePreference,
};
use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

/// Current configuration schema version.
pub const CONFIG_VERSION: u32 = 1;

/// Effective lugsnap configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Configuration schema version; must be `1`.
    pub version: u32,
    /// Desktop window behavior.
    pub desktop: DesktopConfig,
    /// Native capture settings.
    pub capture: CaptureConfig,
    /// Output path settings.
    pub paths: PathsConfig,
    /// Default screenshot filename settings.
    pub files: FilesConfig,
    /// Editor behavior and keyboard shortcuts.
    pub editor: EditorConfig,
    /// OCR settings.
    pub ocr: OcrConfig,
    /// Interface theme settings.
    pub ui: UiConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            desktop: DesktopConfig::default(),
            capture: CaptureConfig::default(),
            paths: PathsConfig::default(),
            files: FilesConfig::default(),
            editor: EditorConfig::default(),
            ocr: OcrConfig::default(),
            ui: UiConfig::default(),
        }
    }
}

impl Config {
    /// Validates the loaded configuration, including shortcut conflicts.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.version != CONFIG_VERSION {
            return Err(ConfigError::UnsupportedVersion {
                found: self.version,
            });
        }
        self.files.naming()?;
        validate_editor_setting(
            "editor.default_tool",
            &self.editor.default_tool,
            self.editor.default_tool.parse::<EditorTool>().map(|_| ()),
        )?;
        validate_editor_setting(
            "ui.theme",
            &self.ui.theme,
            self.ui.theme.parse::<ThemePreference>().map(|_| ()),
        )?;
        if self.ocr.engine != "tesseract" {
            return Err(ConfigError::InvalidOcrEngine {
                value: self.ocr.engine.clone(),
            });
        }
        if self.ocr.languages.is_empty() {
            return Err(ConfigError::InvalidOcrLanguages);
        }
        for language in &self.ocr.languages {
            OcrLanguage::new(language).map_err(|source| ConfigError::InvalidLanguage {
                value: language.clone(),
                source,
            })?;
        }
        if let Some(output) = &self.capture.preferred_output
            && output.chars().any(char::is_control)
        {
            return Err(ConfigError::InvalidCaptureSetting(
                "capture.preferred_output must not contain control characters".to_owned(),
            ));
        }
        self.shortcut_map()?;
        Ok(())
    }

    /// Returns configured (action, chord) pairs.
    pub fn shortcut_bindings(&self) -> Vec<(ShortcutAction, &str)> {
        let shortcuts = &self.editor.shortcuts;
        vec![
            (ShortcutAction::Select, shortcuts.select.as_str()),
            (ShortcutAction::Crop, shortcuts.crop.as_str()),
            (ShortcutAction::DetectText, shortcuts.detect_text.as_str()),
            (ShortcutAction::Text, shortcuts.text.as_str()),
            (ShortcutAction::Rectangle, shortcuts.rectangle.as_str()),
            (ShortcutAction::Ellipse, shortcuts.ellipse.as_str()),
            (ShortcutAction::Arrow, shortcuts.arrow.as_str()),
            (ShortcutAction::Line, shortcuts.line.as_str()),
            (ShortcutAction::Freehand, shortcuts.freehand.as_str()),
            (ShortcutAction::Blur, shortcuts.blur.as_str()),
            (ShortcutAction::Pixelate, shortcuts.pixelate.as_str()),
            (ShortcutAction::Undo, shortcuts.undo.as_str()),
            (ShortcutAction::Redo, shortcuts.redo.as_str()),
            (ShortcutAction::Save, shortcuts.save.as_str()),
            (ShortcutAction::Copy, shortcuts.copy.as_str()),
            (ShortcutAction::Delete, shortcuts.delete.as_str()),
            (ShortcutAction::Escape, shortcuts.escape.as_str()),
            (ShortcutAction::ZoomIn, shortcuts.zoom_in.as_str()),
            (ShortcutAction::ZoomOut, shortcuts.zoom_out.as_str()),
            (ShortcutAction::Fit, shortcuts.fit.as_str()),
        ]
    }

    /// Parses and validates the complete shortcut map.
    pub fn shortcut_map(&self) -> Result<ShortcutMap, ConfigError> {
        ShortcutMap::from_bindings(&self.shortcut_bindings())
            .map_err(|source| ConfigError::InvalidShortcuts { source })
    }

    /// Tesseract language expression built from `[ocr] languages` (`eng+deu`).
    pub fn ocr_language_string(&self) -> String {
        self.ocr.languages.join("+")
    }

    /// Validated filename pattern and extension from `[files]`.
    pub fn file_naming(&self) -> Result<FileNaming, ConfigError> {
        self.files.naming()
    }
}

fn validate_editor_setting(
    field: &'static str,
    value: &str,
    result: Result<(), lugsnap_domain::EditorOptionError>,
) -> Result<(), ConfigError> {
    result.map_err(|source| ConfigError::InvalidEditorSetting {
        field,
        value: value.to_owned(),
        source,
    })
}

/// Desktop window settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DesktopConfig {
    /// Open the editor fullscreen by default.
    pub start_fullscreen: bool,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            start_fullscreen: true,
        }
    }
}

/// Native capture settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CaptureConfig {
    /// Ask the compositor to include the cursor in captured frames.
    pub include_cursor: bool,
    /// Compose every output for desktop capture; when false, capture only
    /// `preferred_output` (or the sole output).
    pub capture_all_outputs: bool,
    /// Output connector name used when `capture_all_outputs` is false.
    #[serde(default, deserialize_with = "empty_string_as_none")]
    pub preferred_output: Option<String>,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            include_cursor: true,
            capture_all_outputs: true,
            preferred_output: None,
        }
    }
}

/// Output path settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PathsConfig {
    /// Default output directory; an empty/absent value resolves to
    /// `<XDG Pictures user dir>/Screenshoots` (via `xdg-user-dir PICTURES`,
    /// then `user-dirs.dirs`, then `$HOME/Pictures/Screenshoots`).
    #[serde(default, deserialize_with = "empty_path_as_none")]
    pub output_dir: Option<PathBuf>,
}

/// Default screenshot filename settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FilesConfig {
    /// Local-time chrono filename pattern for default exports.
    pub filename_pattern: String,
    /// Filename extension without a leading dot.
    pub extension: String,
}

impl Default for FilesConfig {
    fn default() -> Self {
        Self {
            filename_pattern: lugsnap_domain::DEFAULT_FILENAME_PATTERN.to_owned(),
            extension: lugsnap_domain::DEFAULT_FILE_EXTENSION.to_owned(),
        }
    }
}

impl FilesConfig {
    /// Parses and validates the configured filename pattern and extension.
    pub fn naming(&self) -> Result<FileNaming, ConfigError> {
        let pattern = FilenamePattern::parse(&self.filename_pattern).map_err(|source| {
            ConfigError::InvalidFilenamePattern {
                value: self.filename_pattern.clone(),
                source,
            }
        })?;
        let extension = FileExtension::parse(&self.extension).map_err(|source| {
            ConfigError::InvalidFileExtension {
                value: self.extension.clone(),
                source,
            }
        })?;
        Ok(FileNaming::new(pattern, extension))
    }
}

/// Editor defaults and shortcut overrides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EditorConfig {
    /// Tool selected when the editor opens.
    pub default_tool: String,
    /// Show the top toolbar.
    pub show_toolbar: bool,
    /// Fit the image to the canvas when the editor opens; false starts at 100%.
    pub fit_image_on_open: bool,
    /// Ask before discarding unsaved edits when closing.
    pub confirm_before_discarding: bool,
    /// Keyboard shortcuts.
    pub shortcuts: EditorShortcutsConfig,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            default_tool: "select".to_owned(),
            show_toolbar: true,
            fit_image_on_open: true,
            confirm_before_discarding: true,
            shortcuts: EditorShortcutsConfig::default(),
        }
    }
}

/// Configurable keyboard shortcuts. Every action has a default chord; invalid
/// chords and conflicts are rejected by validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EditorShortcutsConfig {
    /// Select tool.
    pub select: String,
    /// Crop tool.
    pub crop: String,
    /// Run OCR text detection.
    pub detect_text: String,
    /// Text tool.
    pub text: String,
    /// Rectangle tool.
    pub rectangle: String,
    /// Ellipse tool.
    pub ellipse: String,
    /// Arrow tool.
    pub arrow: String,
    /// Line tool.
    pub line: String,
    /// Freehand tool.
    pub freehand: String,
    /// Blur tool.
    pub blur: String,
    /// Pixelate tool.
    pub pixelate: String,
    /// Undo.
    pub undo: String,
    /// Redo.
    pub redo: String,
    /// Save edited image and exit.
    pub save: String,
    /// Copy edited image to clipboard.
    pub copy: String,
    /// Delete selected annotation.
    pub delete: String,
    /// Cancel active operation / close clean editor.
    pub escape: String,
    /// Zoom in.
    pub zoom_in: String,
    /// Zoom out.
    pub zoom_out: String,
    /// Fit image.
    pub fit: String,
}

impl Default for EditorShortcutsConfig {
    fn default() -> Self {
        Self {
            select: ShortcutAction::Select.default_binding().to_owned(),
            crop: ShortcutAction::Crop.default_binding().to_owned(),
            detect_text: ShortcutAction::DetectText.default_binding().to_owned(),
            text: ShortcutAction::Text.default_binding().to_owned(),
            rectangle: ShortcutAction::Rectangle.default_binding().to_owned(),
            ellipse: ShortcutAction::Ellipse.default_binding().to_owned(),
            arrow: ShortcutAction::Arrow.default_binding().to_owned(),
            line: ShortcutAction::Line.default_binding().to_owned(),
            freehand: ShortcutAction::Freehand.default_binding().to_owned(),
            blur: ShortcutAction::Blur.default_binding().to_owned(),
            pixelate: ShortcutAction::Pixelate.default_binding().to_owned(),
            undo: ShortcutAction::Undo.default_binding().to_owned(),
            redo: ShortcutAction::Redo.default_binding().to_owned(),
            save: ShortcutAction::Save.default_binding().to_owned(),
            copy: ShortcutAction::Copy.default_binding().to_owned(),
            delete: ShortcutAction::Delete.default_binding().to_owned(),
            escape: ShortcutAction::Escape.default_binding().to_owned(),
            zoom_in: ShortcutAction::ZoomIn.default_binding().to_owned(),
            zoom_out: ShortcutAction::ZoomOut.default_binding().to_owned(),
            fit: ShortcutAction::Fit.default_binding().to_owned(),
        }
    }
}

/// OCR settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OcrConfig {
    /// Enable OCR controls in the editor.
    pub enabled: bool,
    /// OCR engine adapter; only `tesseract` is supported.
    pub engine: String,
    /// Tesseract language codes, combined with `+` (for example `["eng","deu"]`).
    pub languages: Vec<String>,
}

impl Default for OcrConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            engine: "tesseract".to_owned(),
            languages: vec!["eng".to_owned()],
        }
    }
}

/// Interface theme settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiConfig {
    /// `system` (follow Slint/Palette), `dark`, or `light`.
    pub theme: String,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: "system".to_owned(),
        }
    }
}

fn empty_string_as_none<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    Ok(value.and_then(|text| {
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }))
}

fn empty_path_as_none<'de, D>(deserializer: D) -> Result<Option<PathBuf>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    Ok(value.and_then(|text| {
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
    }))
}

/// Configuration together with the path it was loaded from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LoadedConfig {
    /// Resolved configuration file path.
    pub path: PathBuf,
    /// Whether the file existed on disk.
    pub exists: bool,
    /// Effective configuration (defaults merged with the file).
    pub config: Config,
}

/// Errors while resolving or loading configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Neither `XDG_CONFIG_HOME` nor `HOME` identifies a config directory.
    #[error("could not determine the configuration directory; set XDG_CONFIG_HOME or HOME")]
    NoConfigDirectory,
    /// Reading the file failed.
    #[error("failed to read config file `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The file is not valid TOML for the configuration schema.
    #[error("failed to parse config file `{path}`: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    /// The top-level `version` is not supported.
    #[error("unsupported config version {found} (expected {CONFIG_VERSION})")]
    UnsupportedVersion { found: u32 },
    /// An OCR language value failed validation.
    #[error("invalid OCR language `{value}` in config: {source}")]
    InvalidLanguage {
        value: String,
        #[source]
        source: OcrLanguageError,
    },
    /// `[ocr] languages` was empty.
    #[error("config [ocr] languages must contain at least one language")]
    InvalidOcrLanguages,
    /// An unsupported OCR engine was configured.
    #[error("unsupported OCR engine `{value}` in config (expected `tesseract`)")]
    InvalidOcrEngine { value: String },
    /// An editor or UI setting failed domain validation.
    #[error("invalid config setting `{field} = \"{value}\"`: {source}")]
    InvalidEditorSetting {
        field: &'static str,
        value: String,
        #[source]
        source: lugsnap_domain::EditorOptionError,
    },
    /// Keyboard shortcuts failed parsing or conflict validation.
    #[error("invalid keyboard shortcut configuration: {source}")]
    InvalidShortcuts {
        #[source]
        source: ShortcutError,
    },
    /// A capture setting was invalid.
    #[error("invalid capture configuration: {0}")]
    InvalidCaptureSetting(String),
    /// `[files] filename_pattern` failed validation.
    #[error("invalid config setting `files.filename_pattern = \"{value}\"`: {source}")]
    InvalidFilenamePattern {
        /// Rejected value.
        value: String,
        /// Validation error.
        #[source]
        source: lugsnap_domain::FilenamePatternError,
    },
    /// `[files] extension` failed validation.
    #[error("invalid config setting `files.extension = \"{value}\"`: {source}")]
    InvalidFileExtension {
        /// Rejected value.
        value: String,
        /// Validation error.
        #[source]
        source: lugsnap_domain::FileExtensionError,
    },
}

/// Returns the default configuration path derived from the environment.
pub fn default_config_path() -> Result<PathBuf, ConfigError> {
    let xdg_config_home = env::var_os("XDG_CONFIG_HOME");
    let home = env::var_os("HOME");
    config_path_from(xdg_config_home.as_deref(), home.as_deref())
}

/// Computes the configuration path from explicit XDG/HOME values.
///
/// A relative `XDG_CONFIG_HOME` is ignored, as required by the XDG base
/// directory specification.
pub fn config_path_from(
    xdg_config_home: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Result<PathBuf, ConfigError> {
    if let Some(xdg) = xdg_config_home {
        let xdg = Path::new(xdg);
        if xdg.is_absolute() {
            return Ok(xdg.join("lugsnap").join("config.toml"));
        }
    }

    if let Some(home) = home {
        let home = Path::new(home);
        if !home.as_os_str().is_empty() {
            return Ok(home.join(".config").join("lugsnap").join("config.toml"));
        }
    }

    Err(ConfigError::NoConfigDirectory)
}

/// Loads configuration from the default path.
pub fn load() -> Result<LoadedConfig, ConfigError> {
    let path = default_config_path()?;
    load_from(&path)
}

/// Loads configuration from an explicit path, returning defaults when absent.
pub fn load_from(path: &Path) -> Result<LoadedConfig, ConfigError> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => Some(contents),
        Err(source) if source.kind() == io::ErrorKind::NotFound => None,
        Err(source) => {
            return Err(ConfigError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };

    let exists = contents.is_some();
    let config = match contents {
        Some(contents) => {
            toml::from_str::<Config>(&contents).map_err(|source| ConfigError::Parse {
                path: path.to_path_buf(),
                source,
            })?
        }
        None => Config::default(),
    };
    config.validate()?;

    Ok(LoadedConfig {
        path: path.to_path_buf(),
        exists,
        config,
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    fn os(value: &str) -> OsString {
        OsString::from(value)
    }

    fn parse(text: &str) -> Result<Config, ConfigError> {
        let config: Config = toml::from_str(text).map_err(|source| ConfigError::Parse {
            path: PathBuf::from("test.toml"),
            source,
        })?;
        config.validate()?;
        Ok(config)
    }

    #[test]
    fn prefers_absolute_xdg_config_home() {
        let path = config_path_from(Some(&os("/tmp/config")), Some(&os("/home/user")))
            .expect("config path");
        assert_eq!(path, PathBuf::from("/tmp/config/lugsnap/config.toml"));
    }

    #[test]
    fn ignores_relative_xdg_config_home() {
        let path =
            config_path_from(Some(&os("relative")), Some(&os("/home/user"))).expect("config path");
        assert_eq!(
            path,
            PathBuf::from("/home/user/.config/lugsnap/config.toml")
        );
    }

    #[test]
    fn falls_back_to_home_and_errors_without_either() {
        assert_eq!(
            config_path_from(None, Some(&os("/home/user"))).expect("home path"),
            PathBuf::from("/home/user/.config/lugsnap/config.toml")
        );
        assert!(matches!(
            config_path_from(Some(&os("relative")), None),
            Err(ConfigError::NoConfigDirectory)
        ));
        assert!(matches!(
            config_path_from(None, None),
            Err(ConfigError::NoConfigDirectory)
        ));
    }

    #[test]
    fn defaults_are_valid_and_match_documented_values() {
        let config = Config::default();
        config.validate().expect("defaults valid");
        assert_eq!(config.version, 1);
        assert!(config.desktop.start_fullscreen);
        assert!(config.capture.include_cursor);
        assert!(config.capture.capture_all_outputs);
        assert_eq!(config.capture.preferred_output, None);
        assert_eq!(config.paths.output_dir, None);
        assert_eq!(config.files.filename_pattern, "%Y-%m-%d-%H-%M-%S");
        assert_eq!(config.files.extension, "png");
        assert_eq!(config.editor.default_tool, "select");
        assert!(config.editor.show_toolbar);
        assert!(config.editor.fit_image_on_open);
        assert!(config.editor.confirm_before_discarding);
        assert_eq!(config.ocr.engine, "tesseract");
        assert_eq!(config.ocr.languages, ["eng"]);
        assert_eq!(config.ui.theme, "system");
        assert_eq!(
            config.shortcut_map().expect("shortcuts").len(),
            ShortcutAction::ALL.len()
        );
        assert_eq!(config.ocr_language_string(), "eng");
    }

    #[test]
    fn parses_complete_documented_schema() {
        let config = parse(
            r#"
version = 1

[desktop]
start_fullscreen = false

[capture]
include_cursor = false
capture_all_outputs = false
preferred_output = "DP-1"

[paths]
output_dir = "/tmp/lugsnap-shots"

[files]
filename_pattern = "shot-%Y%m%d-%H%M%S"
extension = "png"

[editor]
default_tool = "arrow"
show_toolbar = false
fit_image_on_open = false
confirm_before_discarding = false

[editor.shortcuts]
select = "V"
crop = "X"
detect_text = "O"
text = "T"
rectangle = "R"
ellipse = "C"
arrow = "A"
line = "L"
freehand = "D"
blur = "B"
pixelate = "P"
undo = "Ctrl+Z"
redo = "Ctrl+Shift+Z"
save = "Ctrl+S"
copy = "Ctrl+C"
delete = "Delete"
escape = "Escape"
zoom_in = "+"
zoom_out = "-"
fit = "0"

[ocr]
enabled = false
engine = "tesseract"
languages = ["eng", "deu"]

[ui]
theme = "light"
"#,
        )
        .expect("config parses");
        assert!(!config.desktop.start_fullscreen);
        assert!(!config.capture.include_cursor);
        assert!(!config.capture.capture_all_outputs);
        assert_eq!(config.capture.preferred_output.as_deref(), Some("DP-1"));
        assert_eq!(
            config.paths.output_dir,
            Some(PathBuf::from("/tmp/lugsnap-shots"))
        );
        assert_eq!(config.files.filename_pattern, "shot-%Y%m%d-%H%M%S");
        assert_eq!(config.files.extension, "png");
        assert_eq!(config.editor.default_tool, "arrow");
        assert_eq!(config.ocr_language_string(), "eng+deu");
        assert_eq!(config.ui.theme, "light");
    }

    #[test]
    fn empty_optional_strings_become_none() {
        let config = parse(
            r#"
version = 1
[capture]
preferred_output = ""
[paths]
output_dir = ""
"#,
        )
        .expect("config");
        assert_eq!(config.capture.preferred_output, None);
        assert_eq!(config.paths.output_dir, None);
    }

    #[test]
    fn rejects_unknown_fields_invalid_values_and_versions() {
        assert!(parse("unknown = true\n").is_err());
        assert!(parse("version = 2\n").is_err());
        assert!(parse("[desktop]\nstart_fullscreen = \"yes\"\n").is_err());
        assert!(parse("[editor]\ndefault_tool = \"laser\"\n").is_err());
        assert!(parse("[ui]\ntheme = \"neon\"\n").is_err());
        assert!(parse("[ocr]\nengine = \"magic\"\n").is_err());
        assert!(parse("[ocr]\nlanguages = []\n").is_err());
        assert!(parse("[ocr]\nlanguages = [\"eng\", \"bad lang\"]\n").is_err());
        assert!(parse("[files]\nunknown = true\n").is_err());
        assert!(parse("[files]\nfilename_pattern = \"a/b\"\n").is_err());
        assert!(parse("[files]\nextension = \".png\"\n").is_err());
    }

    #[test]
    fn files_section_is_optional_and_validated() {
        let defaulted = parse("version = 1\n").expect("missing files uses defaults");
        assert_eq!(defaulted, Config::default());

        let partial = parse("[files]\nextension = \"PNG\"\n").expect("partial files");
        assert_eq!(partial.files.filename_pattern, "%Y-%m-%d-%H-%M-%S");
        assert_eq!(partial.files.extension, "PNG");
        assert_eq!(
            partial.file_naming().expect("naming").extension.as_str(),
            "PNG"
        );

        let pattern = parse("[files]\nfilename_pattern = \"%Q\"\n").expect_err("invalid directive");
        assert!(matches!(
            pattern,
            ConfigError::InvalidFilenamePattern { .. }
        ));
        let extension = parse("[files]\nextension = \"\"\n").expect_err("empty extension");
        assert!(matches!(
            extension,
            ConfigError::InvalidFileExtension { .. }
        ));
    }

    #[test]
    fn shortcut_conflicts_and_invalid_chords_are_rejected() {
        let conflict = parse(
            r#"
version = 1
[editor.shortcuts]
select = "V"
crop = "v"
"#,
        )
        .expect_err("conflict");
        assert!(matches!(conflict, ConfigError::InvalidShortcuts { .. }));

        let invalid = parse(
            r#"
version = 1
[editor.shortcuts]
undo = "Hyper+Z"
"#,
        )
        .expect_err("invalid chord");
        assert!(matches!(invalid, ConfigError::InvalidShortcuts { .. }));
    }

    #[test]
    fn load_from_missing_file_returns_defaults() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        let loaded = load_from(&path).expect("missing config is valid");
        assert!(!loaded.exists);
        assert_eq!(loaded.config, Config::default());
        assert_eq!(loaded.path, path);
    }

    #[test]
    fn load_from_reports_parse_and_validation_errors() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        fs::write(&path, "version = 1\n[editor]\ndefault_tool = \"laser\"\n").expect("write");
        let error = load_from(&path).expect_err("invalid value");
        assert!(matches!(
            error,
            ConfigError::InvalidEditorSetting {
                field: "editor.default_tool",
                ..
            }
        ));

        fs::write(&path, "not toml = [").expect("write");
        assert!(matches!(
            load_from(&path).expect_err("parse error"),
            ConfigError::Parse { .. }
        ));

        fs::write(&path, "version = 10\n").expect("write");
        assert!(matches!(
            load_from(&path).expect_err("version error"),
            ConfigError::UnsupportedVersion { found: 10 }
        ));
    }

    #[test]
    fn example_config_is_valid() {
        let config =
            parse(include_str!("../../../config.example.toml")).expect("example config valid");
        assert_eq!(config, Config::default());
    }

    #[test]
    fn preferred_output_control_characters_are_rejected() {
        let error = parse(
            r#"
version = 1
[capture]
preferred_output = "DP-1\u0007"
"#,
        )
        .expect_err("control characters");
        assert!(matches!(error, ConfigError::InvalidCaptureSetting(_)));
    }
}
