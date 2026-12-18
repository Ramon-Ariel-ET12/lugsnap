//! Editor tools and configurable editor actions.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;

/// Operational tools available in the lugsnap editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EditorTool {
    /// Select, move, resize, and delete existing annotations.
    #[default]
    Select,
    /// Draw and adjust a non-destructive crop region.
    Crop,
    /// Place a text annotation.
    Text,
    /// Draw a rectangle annotation.
    Rectangle,
    /// Draw an ellipse annotation.
    Ellipse,
    /// Draw an arrow annotation.
    Arrow,
    /// Draw a straight line annotation.
    Line,
    /// Draw freehand strokes.
    Freehand,
    /// Draw a real blur privacy effect.
    Blur,
    /// Draw a real pixelation privacy effect.
    Pixelate,
}

impl EditorTool {
    /// All tools, in toolbar order.
    pub const ALL: [Self; 10] = [
        Self::Select,
        Self::Crop,
        Self::Text,
        Self::Rectangle,
        Self::Ellipse,
        Self::Arrow,
        Self::Line,
        Self::Freehand,
        Self::Blur,
        Self::Pixelate,
    ];

    /// Shape-group tools shown in the grouped toolbar control.
    pub const SHAPES: [Self; 5] = [
        Self::Rectangle,
        Self::Ellipse,
        Self::Arrow,
        Self::Line,
        Self::Freehand,
    ];

    /// Lowercase stable identifier used in CLI, config, and UI state.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Crop => "crop",
            Self::Text => "text",
            Self::Rectangle => "rectangle",
            Self::Ellipse => "ellipse",
            Self::Arrow => "arrow",
            Self::Line => "line",
            Self::Freehand => "freehand",
            Self::Blur => "blur",
            Self::Pixelate => "pixelate",
        }
    }

    /// Human-readable label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Crop => "Crop",
            Self::Text => "Text",
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Arrow => "Arrow",
            Self::Line => "Line",
            Self::Freehand => "Freehand",
            Self::Blur => "Blur",
            Self::Pixelate => "Pixelate",
        }
    }

    /// Whether this tool belongs to the shapes group.
    pub const fn is_shape(self) -> bool {
        matches!(
            self,
            Self::Rectangle | Self::Ellipse | Self::Arrow | Self::Line | Self::Freehand
        )
    }

    /// Whether this tool creates a privacy effect annotation.
    pub const fn is_privacy(self) -> bool {
        matches!(self, Self::Blur | Self::Pixelate)
    }
}

impl fmt::Display for EditorTool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for EditorTool {
    type Err = EditorOptionError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "select" => Ok(Self::Select),
            "crop" => Ok(Self::Crop),
            "text" => Ok(Self::Text),
            "rectangle" => Ok(Self::Rectangle),
            "ellipse" => Ok(Self::Ellipse),
            "arrow" => Ok(Self::Arrow),
            "line" => Ok(Self::Line),
            "freehand" => Ok(Self::Freehand),
            "blur" => Ok(Self::Blur),
            "pixelate" => Ok(Self::Pixelate),
            other => Err(EditorOptionError::UnknownTool(other.to_owned())),
        }
    }
}

/// Reasons an editor tool or action value could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EditorOptionError {
    #[error(
        "unknown editor tool `{0}` (expected one of: select, crop, text, rectangle, ellipse, arrow, line, freehand, blur, pixelate)"
    )]
    UnknownTool(String),
    #[error("unknown text alignment `{0}` (expected left, center, or right)")]
    UnknownTextAlign(String),
    #[error("unknown theme `{0}` (expected system, dark, or light)")]
    UnknownTheme(String),
}

/// Horizontal alignment used when rendering multi-line text annotations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextAlign {
    /// Align lines to the left edge of the text box.
    #[default]
    Left,
    /// Center lines within the text box.
    Center,
    /// Align lines to the right edge of the text box.
    Right,
}

impl TextAlign {
    /// Stable identifier used in config and UI state.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }
}

impl fmt::Display for TextAlign {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TextAlign {
    type Err = EditorOptionError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "left" => Ok(Self::Left),
            "center" => Ok(Self::Center),
            "right" => Ok(Self::Right),
            other => Err(EditorOptionError::UnknownTextAlign(other.to_owned())),
        }
    }
}

/// UI theme preference from configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ThemePreference {
    /// Follow the platform color scheme reported by Slint.
    #[default]
    System,
    /// Force the dark theme.
    Dark,
    /// Force the light theme.
    Light,
}

impl ThemePreference {
    /// Stable identifier used in config and UI state.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

impl fmt::Display for ThemePreference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ThemePreference {
    type Err = EditorOptionError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "system" => Ok(Self::System),
            "dark" => Ok(Self::Dark),
            "light" => Ok(Self::Light),
            other => Err(EditorOptionError::UnknownTheme(other.to_owned())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_round_trip_through_strings() {
        for tool in EditorTool::ALL {
            assert_eq!(tool.as_str().parse::<EditorTool>(), Ok(tool));
            assert!(!tool.label().is_empty());
        }
        assert_eq!(
            "draw".parse::<EditorTool>(),
            Err(EditorOptionError::UnknownTool("draw".to_owned()))
        );
        assert_eq!(EditorTool::from_str("line"), Ok(EditorTool::Line));
        assert_eq!(EditorTool::from_str("blur"), Ok(EditorTool::Blur));
        assert_eq!(EditorTool::from_str("pixelate"), Ok(EditorTool::Pixelate));
        assert_eq!(EditorTool::default(), EditorTool::Select);
    }

    #[test]
    fn alignments_and_themes_round_trip() {
        for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
            assert_eq!(align.as_str().parse::<TextAlign>(), Ok(align));
        }
        for theme in [
            ThemePreference::System,
            ThemePreference::Dark,
            ThemePreference::Light,
        ] {
            assert_eq!(theme.as_str().parse::<ThemePreference>(), Ok(theme));
        }
        assert!("bogus".parse::<TextAlign>().is_err());
        assert!("bogus".parse::<ThemePreference>().is_err());
    }
}
