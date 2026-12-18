//! Configuration loading for lugsnap.
//!
//! The configuration file lives at `$XDG_CONFIG_HOME/lugsnap/config.toml`
//! (falling back to `$HOME/.config/lugsnap/config.toml`). Missing files are
//! valid and produce defaults; malformed files and invalid values are errors.

#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lugsnap_domain::{OcrLanguage, OcrLanguageError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Effective lugsnap configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// OCR-related settings.
    pub ocr: OcrConfig,
}

impl Config {
    /// Validates values that the domain layer constrains.
    pub fn validate(&self) -> Result<(), ConfigError> {
        OcrLanguage::new(&self.ocr.language)
            .map(|_| ())
            .map_err(|source| ConfigError::InvalidLanguage {
                value: self.ocr.language.clone(),
                source,
            })
    }
}

/// OCR settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OcrConfig {
    /// Tesseract language specification, for example `eng` or `eng+deu`.
    pub language: String,
}

impl Default for OcrConfig {
    fn default() -> Self {
        Self {
            language: "eng".to_owned(),
        }
    }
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
    /// A parsed value failed domain validation.
    #[error("invalid OCR language `{value}` in config: {source}")]
    InvalidLanguage {
        value: String,
        #[source]
        source: OcrLanguageError,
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
    fn fails_without_any_home() {
        let error = config_path_from(None, None).expect_err("must fail");
        assert!(matches!(error, ConfigError::NoConfigDirectory));
    }

    #[test]
    fn missing_file_returns_defaults() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");

        let loaded = load_from(&path).expect("defaults load");

        assert_eq!(loaded.path, path);
        assert!(!loaded.exists);
        assert_eq!(loaded.config, Config::default());
        assert_eq!(loaded.config.ocr.language, "eng");
    }

    #[test]
    fn parses_language_and_merges_defaults() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        fs::write(&path, "[ocr]\nlanguage = \"eng+deu\"\n").expect("write config");

        let loaded = load_from(&path).expect("config loads");
        assert!(loaded.exists);
        assert_eq!(loaded.config.ocr.language, "eng+deu");
    }

    #[test]
    fn empty_file_is_valid_default_config() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        fs::write(&path, "").expect("write config");

        let loaded = load_from(&path).expect("empty config loads");
        assert_eq!(loaded.config, Config::default());
    }

    #[test]
    fn rejects_unknown_fields() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        fs::write(&path, "[ocr]\nlanguage = \"eng\"\nunknown = true\n").expect("write config");

        let error = load_from(&path).expect_err("unknown field must fail");
        assert!(matches!(error, ConfigError::Parse { .. }));
    }

    #[test]
    fn rejects_invalid_language() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.toml");
        fs::write(&path, "[ocr]\nlanguage = \"eng deu\"\n").expect("write config");

        let error = load_from(&path).expect_err("invalid language must fail");
        assert!(matches!(error, ConfigError::InvalidLanguage { .. }));
    }
}
