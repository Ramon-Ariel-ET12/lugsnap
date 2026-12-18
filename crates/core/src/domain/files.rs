//! Validated filename patterns and extensions for exported screenshots.

use std::fmt;
use std::fmt::Write as _;
use std::str::FromStr;

use chrono::format::{Item, StrftimeItems};
use chrono::{DateTime, TimeZone, Utc};
use thiserror::Error;

/// Default local-time filename pattern: fixed width and chronologically sortable.
pub const DEFAULT_FILENAME_PATTERN: &str = "%Y-%m-%d-%H-%M-%S";
/// Default screenshot extension without a leading dot.
pub const DEFAULT_FILE_EXTENSION: &str = "png";
/// Maximum accepted extension length in bytes.
pub const MAX_FILE_EXTENSION_LEN: usize = 16;

/// A validated strftime-style filename pattern that renders a single safe filename stem.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FilenamePattern(String);

impl FilenamePattern {
    /// Parses and validates a pattern without reading the clock or filesystem.
    pub fn parse(pattern: &str) -> Result<Self, FilenamePatternError> {
        if pattern.trim().is_empty() {
            return Err(FilenamePatternError::Empty);
        }
        if pattern.contains('/') || pattern.contains('\\') {
            return Err(FilenamePatternError::PathSeparator {
                pattern: pattern.to_owned(),
            });
        }
        if pattern.chars().any(char::is_control) {
            return Err(FilenamePatternError::ControlCharacter {
                pattern: pattern.to_owned(),
            });
        }

        let items: Vec<Item<'_>> = StrftimeItems::new(pattern).collect();
        if items.iter().any(|item| matches!(item, Item::Error)) {
            return Err(FilenamePatternError::InvalidDirective {
                pattern: pattern.to_owned(),
            });
        }
        for item in &items {
            match item {
                Item::Literal(text) | Item::Space(text) => {
                    check_expanded_literal(pattern, text)?;
                }
                Item::OwnedLiteral(text) | Item::OwnedSpace(text) => {
                    check_expanded_literal(pattern, text)?;
                }
                _ => {}
            }
        }

        // Ensure the pattern itself can render and does not resolve to `.`/`..`.
        let reference = Utc
            .with_ymd_and_hms(2026, 1, 2, 3, 4, 5)
            .single()
            .ok_or_else(|| FilenamePatternError::InvalidDirective {
                pattern: pattern.to_owned(),
            })?;
        let parsed = Self(pattern.to_owned());
        parsed.render(&reference)?;
        Ok(parsed)
    }

    /// Returns the configured strftime pattern text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Renders the pattern using the supplied date/time and validates the resulting stem.
    pub fn render<Tz>(&self, now: &DateTime<Tz>) -> Result<String, FilenamePatternError>
    where
        Tz: TimeZone,
        Tz::Offset: fmt::Display,
    {
        let mut rendered = String::new();
        write!(&mut rendered, "{}", now.format(self.0.as_str())).map_err(|_| {
            FilenamePatternError::InvalidDirective {
                pattern: self.0.clone(),
            }
        })?;
        validate_rendered_stem(&self.0, &rendered)?;
        Ok(rendered)
    }
}

impl Default for FilenamePattern {
    fn default() -> Self {
        Self(DEFAULT_FILENAME_PATTERN.to_owned())
    }
}

impl fmt::Display for FilenamePattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for FilenamePattern {
    type Err = FilenamePatternError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

/// A validated screenshot extension without a leading dot.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileExtension(String);

impl FileExtension {
    /// Parses an extension; only non-empty ASCII alphanumerics up to 16 bytes are accepted.
    pub fn parse(value: &str) -> Result<Self, FileExtensionError> {
        if value.is_empty() {
            return Err(FileExtensionError::Empty);
        }
        if value.len() > MAX_FILE_EXTENSION_LEN {
            return Err(FileExtensionError::TooLong {
                value: value.to_owned(),
                len: value.len(),
                max: MAX_FILE_EXTENSION_LEN,
            });
        }
        if !value
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
        {
            return Err(FileExtensionError::Invalid {
                value: value.to_owned(),
            });
        }
        Ok(Self(value.to_owned()))
    }

    /// Extension text without the leading dot.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for FileExtension {
    fn default() -> Self {
        Self(DEFAULT_FILE_EXTENSION.to_owned())
    }
}

impl fmt::Display for FileExtension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for FileExtension {
    type Err = FileExtensionError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

/// Validated filename pattern and extension pair.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct FileNaming {
    /// Local-time filename pattern.
    pub pattern: FilenamePattern,
    /// Filename extension without a dot.
    pub extension: FileExtension,
}

impl FileNaming {
    /// Creates a naming rule from validated parts.
    pub fn new(pattern: FilenamePattern, extension: FileExtension) -> Self {
        Self { pattern, extension }
    }

    /// Renders the complete filename for a timestamp.
    pub fn filename_at<Tz>(&self, now: &DateTime<Tz>) -> Result<String, FilenamePatternError>
    where
        Tz: TimeZone,
        Tz::Offset: fmt::Display,
    {
        let stem = self.pattern.render(now)?;
        Ok(format!("{stem}.{}", self.extension))
    }
}

fn check_expanded_literal(pattern: &str, literal: &str) -> Result<(), FilenamePatternError> {
    if literal.contains('/') || literal.contains('\\') {
        return Err(FilenamePatternError::PathSeparator {
            pattern: pattern.to_owned(),
        });
    }
    if literal.chars().any(char::is_control) {
        return Err(FilenamePatternError::ControlCharacter {
            pattern: pattern.to_owned(),
        });
    }
    Ok(())
}

fn validate_rendered_stem(pattern: &str, rendered: &str) -> Result<(), FilenamePatternError> {
    if rendered.is_empty() {
        return Err(FilenamePatternError::UnsafeRendered {
            pattern: pattern.to_owned(),
            rendered: rendered.to_owned(),
            reason: "rendered filename is empty".to_owned(),
        });
    }
    if rendered == "." || rendered == ".." {
        return Err(FilenamePatternError::UnsafeRendered {
            pattern: pattern.to_owned(),
            rendered: rendered.to_owned(),
            reason: "rendered filename is a reserved directory entry".to_owned(),
        });
    }
    if rendered.contains('/') || rendered.contains('\\') {
        return Err(FilenamePatternError::UnsafeRendered {
            pattern: pattern.to_owned(),
            rendered: rendered.to_owned(),
            reason: "rendered filename contains a path separator".to_owned(),
        });
    }
    if rendered.chars().any(char::is_control) {
        return Err(FilenamePatternError::UnsafeRendered {
            pattern: pattern.to_owned(),
            rendered: rendered.to_owned(),
            reason: "rendered filename contains a control character".to_owned(),
        });
    }
    Ok(())
}

/// Reasons a filename pattern was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FilenamePatternError {
    /// Pattern is empty or whitespace-only.
    #[error("filename pattern must not be empty")]
    Empty,
    /// Pattern contains or expands to a path separator.
    #[error(
        "filename pattern `{pattern}` must not contain or render path separators (`/` or `\\`)"
    )]
    PathSeparator {
        /// Rejected pattern.
        pattern: String,
    },
    /// Pattern contains or expands to a control character.
    #[error("filename pattern `{pattern}` must not contain or render control characters")]
    ControlCharacter {
        /// Rejected pattern.
        pattern: String,
    },
    /// Pattern uses an invalid or unsupported chrono directive.
    #[error(
        "invalid filename pattern `{pattern}`: unsupported or incomplete directive (use directives such as `%Y-%m-%d-%H-%M-%S`; write `%%` for a literal `%`)"
    )]
    InvalidDirective {
        /// Rejected pattern.
        pattern: String,
    },
    /// Pattern rendered an unsafe output stem.
    #[error("filename pattern `{pattern}` rendered an unsafe filename `{rendered}`: {reason}")]
    UnsafeRendered {
        /// Rejected pattern.
        pattern: String,
        /// Rendered filename stem.
        rendered: String,
        /// Why it was rejected.
        reason: String,
    },
}

/// Reasons a file extension was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FileExtensionError {
    /// Extension is empty.
    #[error("file extension must not be empty")]
    Empty,
    /// Extension contains characters outside ASCII alphanumerics or has a leading dot.
    #[error(
        "file extension `{value}` may contain only ASCII letters and digits without a leading dot"
    )]
    Invalid {
        /// Rejected value.
        value: String,
    },
    /// Extension exceeds the maximum length.
    #[error("file extension `{value}` is too long ({len} bytes; maximum {max})")]
    TooLong {
        /// Rejected value.
        value: String,
        /// Observed byte length.
        len: usize,
        /// Maximum accepted byte length.
        max: usize,
    },
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, NaiveDate, TimeZone};

    use super::*;

    fn dt() -> DateTime<FixedOffset> {
        FixedOffset::east_opt(0)
            .expect("offset")
            .from_local_datetime(
                &NaiveDate::from_ymd_opt(2026, 12, 18)
                    .expect("date")
                    .and_hms_opt(9, 5, 7)
                    .expect("time"),
            )
            .single()
            .expect("datetime")
    }

    #[test]
    fn defaults_are_fixed_width_and_sortable() {
        let naming = FileNaming::default();
        assert_eq!(naming.pattern.as_str(), "%Y-%m-%d-%H-%M-%S");
        assert_eq!(naming.extension.as_str(), "png");
        assert_eq!(
            naming.filename_at(&dt()).expect("filename"),
            "2026-12-18-09-05-07.png"
        );
    }

    #[test]
    fn accepts_valid_chrono_patterns_and_literal_text() {
        for pattern in [
            "%Y-%m-%d-%H-%M-%S",
            "shot-%Y%m%d-%H%M%S",
            "literal",
            "capture %Y %b %d %%",
            "%F_%T",
            "%s",
            "%f",
            "%j",
        ] {
            assert!(
                FilenamePattern::parse(pattern).is_ok(),
                "rejected {pattern}"
            );
        }
    }

    #[test]
    fn rejects_unsafe_or_invalid_patterns() {
        assert_eq!(FilenamePattern::parse(""), Err(FilenamePatternError::Empty));
        assert_eq!(
            FilenamePattern::parse("   "),
            Err(FilenamePatternError::Empty)
        );
        for pattern in ["a/b", "a\\b", "line\nbreak", "tab\tname", "a\0b"] {
            assert!(
                FilenamePattern::parse(pattern).is_err(),
                "accepted {pattern}"
            );
        }
        for pattern in ["%Q", "trailing%", "..", ".", "%D", "%x", "%n", "%t"] {
            assert!(
                FilenamePattern::parse(pattern).is_err(),
                "accepted {pattern}"
            );
        }
    }

    #[test]
    fn renders_fixed_width_components_and_sorts_chronologically() {
        let pattern = FilenamePattern::default();
        let mut rendered = Vec::new();
        let timestamps = [
            (2026, 12, 18, 9, 59, 59),
            (2026, 12, 18, 10, 0, 0),
            (2026, 12, 18, 10, 0, 1),
            (2026, 12, 19, 0, 0, 0),
            (2027, 1, 1, 0, 0, 0),
        ];
        for (year, month, day, hour, minute, second) in timestamps {
            let date = FixedOffset::east_opt(0)
                .expect("offset")
                .from_local_datetime(
                    &NaiveDate::from_ymd_opt(year, month, day)
                        .expect("date")
                        .and_hms_opt(hour, minute, second)
                        .expect("time"),
                )
                .single()
                .expect("datetime");
            let stem = pattern.render(&date).expect("render");
            assert_eq!(stem.len(), 19);
            rendered.push(stem);
        }
        let mut sorted = rendered.clone();
        sorted.sort();
        assert_eq!(rendered, sorted);
    }

    #[test]
    fn renders_custom_patterns_and_escaped_percent() {
        let pattern = FilenamePattern::parse("shot-%Y%m%d-%H%M%S-%%").expect("pattern");
        assert_eq!(
            pattern.render(&dt()).expect("render"),
            "shot-20261218-090507-%"
        );
    }

    #[test]
    fn validates_extensions() {
        for value in ["png", "PNG", "webp", "a1"] {
            assert!(FileExtension::parse(value).is_ok(), "rejected {value}");
        }
        for value in ["", ".png", "p/ng", "png ", "pn g", "png\0", "png\n", "pñg"] {
            assert!(FileExtension::parse(value).is_err(), "accepted {value}");
        }
        assert!(matches!(
            FileExtension::parse("abcdefghijklmnopq"),
            Err(FileExtensionError::TooLong { .. })
        ));
    }
}
