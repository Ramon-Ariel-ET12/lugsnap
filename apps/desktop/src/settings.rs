//! Resolves desktop editor settings from the shared XDG TOML configuration.

use std::path::PathBuf;

use lugsnap_core::domain::{
    EditorTool, FileNaming, OcrLanguage, ThemePreference, shortcuts::ShortcutMap,
};
use lugsnap_io::config::{Config, ConfigError};

/// Runtime editor settings loaded from config.
#[derive(Debug, Clone)]
pub struct DesktopSettings {
    /// Validated keyboard shortcut map.
    pub shortcuts: ShortcutMap,
    /// Configured default tool when no CLI override is passed.
    pub default_tool: EditorTool,
    /// Configured default fullscreen mode.
    pub start_fullscreen: bool,
    /// UI theme preference.
    pub theme: ThemePreference,
    /// Whether to render the top toolbar.
    pub show_toolbar: bool,
    /// Whether the viewport starts fitted to the canvas.
    pub fit_image_on_open: bool,
    /// Whether closing with unsaved changes asks for confirmation.
    pub confirm_before_discarding: bool,
    /// Configured default output directory, when set.
    pub output_dir: Option<PathBuf>,
    /// Validated default filename pattern and extension.
    pub file_naming: FileNaming,
    /// Whether OCR controls are enabled.
    pub ocr_enabled: bool,
    /// Configured OCR language expression.
    pub ocr_language: OcrLanguage,
}

impl DesktopSettings {
    /// Loads and validates settings from the default XDG config path.
    pub fn load() -> Result<Self, String> {
        let config = match lugsnap_io::config::load() {
            Ok(loaded) => loaded.config,
            Err(ConfigError::NoConfigDirectory) => Config::default(),
            Err(error) => return Err(error.to_string()),
        };
        Self::from_config(&config)
    }

    fn from_config(config: &Config) -> Result<Self, String> {
        let shortcuts = config.shortcut_map().map_err(|error| error.to_string())?;
        let theme = config
            .ui
            .theme
            .parse::<ThemePreference>()
            .map_err(|error| error.to_string())?;
        let default_tool = config
            .editor
            .default_tool
            .parse::<EditorTool>()
            .map_err(|error| error.to_string())?;
        let ocr_language = OcrLanguage::new(config.ocr_language_string())
            .map_err(|error| format!("invalid OCR language in config: {error}"))?;
        let file_naming = config.file_naming().map_err(|error| error.to_string())?;
        Ok(Self {
            shortcuts,
            default_tool,
            start_fullscreen: config.desktop.start_fullscreen,
            theme,
            show_toolbar: config.editor.show_toolbar,
            fit_image_on_open: config.editor.fit_image_on_open,
            confirm_before_discarding: config.editor.confirm_before_discarding,
            output_dir: config.paths.output_dir.clone(),
            file_naming,
            ocr_enabled: config.ocr.enabled,
            ocr_language,
        })
    }
}
