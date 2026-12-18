//! Configurable editor keyboard shortcuts and conflict validation.
//!
//! Shortcut bindings are parsed into normalized [`KeyChord`] values and
//! resolved through a [`ShortcutMap`]. Both the desktop controller and config
//! validation use this single model so there is no second keymap.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use thiserror::Error;

/// Semantic editor action that can be bound to a keyboard chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ShortcutAction {
    /// Select tool.
    Select,
    /// Crop tool.
    Crop,
    /// Run OCR text detection.
    DetectText,
    /// Text tool.
    Text,
    /// Rectangle tool.
    Rectangle,
    /// Ellipse tool.
    Ellipse,
    /// Arrow tool.
    Arrow,
    /// Line tool.
    Line,
    /// Freehand tool.
    Freehand,
    /// Blur privacy tool.
    Blur,
    /// Pixelate privacy tool.
    Pixelate,
    /// Undo last operation.
    Undo,
    /// Redo last undone operation.
    Redo,
    /// Save edited image and exit.
    Save,
    /// Copy edited image to clipboard.
    Copy,
    /// Delete selected annotation.
    Delete,
    /// Cancel current operation, selection, tool, or close clean editor.
    Escape,
    /// Zoom in.
    ZoomIn,
    /// Zoom out.
    ZoomOut,
    /// Fit image to canvas.
    Fit,
}

impl ShortcutAction {
    /// Every configurable action in stable config order.
    pub const ALL: [Self; 20] = [
        Self::Select,
        Self::Crop,
        Self::DetectText,
        Self::Text,
        Self::Rectangle,
        Self::Ellipse,
        Self::Arrow,
        Self::Line,
        Self::Freehand,
        Self::Blur,
        Self::Pixelate,
        Self::Undo,
        Self::Redo,
        Self::Save,
        Self::Copy,
        Self::Delete,
        Self::Escape,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::Fit,
    ];

    /// Stable config key (snake_case).
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Crop => "crop",
            Self::DetectText => "detect_text",
            Self::Text => "text",
            Self::Rectangle => "rectangle",
            Self::Ellipse => "ellipse",
            Self::Arrow => "arrow",
            Self::Line => "line",
            Self::Freehand => "freehand",
            Self::Blur => "blur",
            Self::Pixelate => "pixelate",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Save => "save",
            Self::Copy => "copy",
            Self::Delete => "delete",
            Self::Escape => "escape",
            Self::ZoomIn => "zoom_in",
            Self::ZoomOut => "zoom_out",
            Self::Fit => "fit",
        }
    }

    /// Default chord from the product keyboard map.
    pub const fn default_binding(self) -> &'static str {
        match self {
            Self::Select => "V",
            Self::Crop => "X",
            Self::DetectText => "O",
            Self::Text => "T",
            Self::Rectangle => "R",
            Self::Ellipse => "C",
            Self::Arrow => "A",
            Self::Line => "L",
            Self::Freehand => "D",
            Self::Blur => "B",
            Self::Pixelate => "P",
            Self::Undo => "Ctrl+Z",
            Self::Redo => "Ctrl+Shift+Z",
            Self::Save => "Ctrl+S",
            Self::Copy => "Ctrl+C",
            Self::Delete => "Delete",
            Self::Escape => "Escape",
            Self::ZoomIn => "+",
            Self::ZoomOut => "-",
            Self::Fit => "0",
        }
    }

    /// Returns all default `(action, chord)` pairs.
    pub fn defaults() -> Vec<(Self, &'static str)> {
        Self::ALL
            .into_iter()
            .map(|action| (action, action.default_binding()))
            .collect()
    }
}

/// Normalized key chord with exact modifier matching.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyChord {
    /// Control modifier.
    pub ctrl: bool,
    /// Shift modifier.
    pub shift: bool,
    /// Alt modifier.
    pub alt: bool,
    /// Normalized logical key (`a`, `z`, `+`, `-`, `0`, `delete`, `escape`, ...).
    pub key: String,
}

impl KeyChord {
    /// Parses a user-facing chord such as `V`, `Ctrl+Z`, `Ctrl+Shift+Z`, or `+`.
    pub fn parse(input: &str) -> Result<Self, ShortcutError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(ShortcutError::EmptyChord);
        }
        if trimmed == "+" {
            return Ok(Self {
                ctrl: false,
                shift: false,
                alt: false,
                key: "+".to_owned(),
            });
        }
        let parts: Vec<&str> = trimmed.split('+').collect();
        if parts.iter().any(|part| part.is_empty()) {
            return Err(ShortcutError::InvalidChord(input.to_owned()));
        }
        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;
        let (key_part, modifiers) = parts.split_last().ok_or(ShortcutError::EmptyChord)?;
        for modifier in modifiers {
            match modifier.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "shift" => shift = true,
                "alt" | "option" => alt = true,
                _ => return Err(ShortcutError::UnknownModifier((*modifier).to_owned())),
            }
        }
        let key = normalize_key(key_part)?;
        Ok(Self {
            ctrl,
            shift,
            alt,
            key,
        })
    }

    /// Whether a Slint key event matches this chord.
    ///
    /// Symbol keys such as `+` commonly require Shift on a physical keyboard,
    /// so Shift is ignored for non-alphanumeric symbol keys.
    pub fn matches_event(&self, text: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        if self.ctrl != ctrl || self.alt != alt {
            return false;
        }
        let Some(event_key) = normalize_key_for_match(text, ctrl) else {
            return false;
        };
        let symbol = !self
            .key
            .chars()
            .all(|character| character.is_ascii_alphanumeric());
        if self.shift != shift && !symbol {
            return false;
        }
        self.key == event_key
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        f.write_str(&self.key)
    }
}

impl FromStr for KeyChord {
    type Err = ShortcutError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

fn normalize_key(raw: &str) -> Result<String, ShortcutError> {
    let lowered = raw.trim().to_ascii_lowercase();
    if lowered.is_empty() {
        return Err(ShortcutError::EmptyChord);
    }
    let named = match lowered.as_str() {
        "delete" | "del" => Some("delete"),
        "backspace" => Some("backspace"),
        "escape" | "esc" => Some("escape"),
        "enter" | "return" => Some("enter"),
        "tab" => Some("tab"),
        "space" => Some(" "),
        "plus" => Some("+"),
        "minus" => Some("-"),
        "up" => Some("arrowup"),
        "down" => Some("arrowdown"),
        "left" => Some("arrowleft"),
        "right" => Some("arrowright"),
        _ => None,
    };
    if let Some(key) = named {
        return Ok(key.to_owned());
    }
    let mut chars = raw.trim().chars();
    let first = chars.next().ok_or(ShortcutError::EmptyChord)?;
    if chars.next().is_some() {
        return Err(ShortcutError::UnknownKey(raw.to_owned()));
    }
    Ok(first.to_ascii_lowercase().to_string())
}

fn normalize_key_for_match(text: &str, ctrl: bool) -> Option<String> {
    match text {
        "\u{1b}" => Some("escape".to_owned()),
        "\n" | "\r" => Some("enter".to_owned()),
        "\u{8}" => Some("backspace".to_owned()),
        "\u{7f}" => Some("delete".to_owned()),
        "\t" => Some("tab".to_owned()),
        " " => Some(" ".to_owned()),
        other => {
            let mut chars = other.chars();
            let first = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            // Some backends deliver Ctrl+letter as the C0 control code
            // (Ctrl+S -> 0x13) instead of the logical letter.
            if ctrl && first.is_control() {
                let code = first as u32;
                if (1..=26).contains(&code) {
                    let letter = char::from_u32(u32::from(b'a') + code - 1)?;
                    return Some(letter.to_string());
                }
            }
            Some(first.to_ascii_lowercase().to_string())
        }
    }
}

/// Validated map of unique chords to actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutMap {
    bindings: BTreeMap<KeyChord, ShortcutAction>,
}

impl ShortcutMap {
    /// Builds a shortcut map from configured bindings, rejecting invalid chords
    /// and duplicate assignments.
    pub fn from_bindings(bindings: &[(ShortcutAction, &str)]) -> Result<Self, ShortcutError> {
        let mut map = BTreeMap::new();
        for (action, text) in bindings {
            let chord = KeyChord::parse(text).map_err(|source| ShortcutError::InvalidAction {
                action: action.config_key(),
                value: (*text).to_owned(),
                source: Box::new(source),
            })?;
            if let Some(previous) = map.insert(chord.clone(), *action) {
                return Err(ShortcutError::Conflict {
                    chord: chord.to_string(),
                    first: previous.config_key(),
                    second: action.config_key(),
                });
            }
        }
        Ok(Self { bindings: map })
    }

    /// Resolves a key event to an action.
    pub fn resolve(
        &self,
        text: &str,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> Option<ShortcutAction> {
        self.bindings
            .iter()
            .find(|(chord, _)| chord.matches_event(text, ctrl, shift, alt))
            .map(|(_, action)| *action)
    }

    /// Returns the chord bound to an action.
    pub fn chord_for(&self, action: ShortcutAction) -> Option<&KeyChord> {
        self.bindings
            .iter()
            .find(|(_, bound)| **bound == action)
            .map(|(chord, _)| chord)
    }

    /// Number of configured bindings.
    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    /// Whether no bindings are present.
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }
}

/// Errors while parsing or validating shortcut configuration.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ShortcutError {
    /// Empty shortcut string.
    #[error("shortcut must not be empty")]
    EmptyChord,
    /// Malformed chord syntax.
    #[error("invalid shortcut `{0}`")]
    InvalidChord(String),
    /// Modifier token was not recognized.
    #[error("unknown shortcut modifier `{0}`")]
    UnknownModifier(String),
    /// Key token was not recognized.
    #[error("unknown shortcut key `{0}`")]
    UnknownKey(String),
    /// A configured action has an invalid chord.
    #[error("invalid shortcut for `{action}` (`{value}`): {source}")]
    InvalidAction {
        action: &'static str,
        value: String,
        #[source]
        source: Box<ShortcutError>,
    },
    /// Two actions were assigned the same chord.
    #[error("shortcut conflict: `{chord}` is bound to both `{first}` and `{second}`")]
    Conflict {
        chord: String,
        first: &'static str,
        second: &'static str,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_normalizes_chords() {
        assert_eq!(
            KeyChord::parse("Ctrl+Shift+Z").expect("chord").to_string(),
            "Ctrl+Shift+z"
        );
        assert_eq!(KeyChord::parse("+").expect("plus").key, "+".to_owned());
        assert_eq!(KeyChord::parse("esc").expect("esc").key, "escape");
        assert_eq!(KeyChord::parse("Del").expect("del").key, "delete");
        assert!(KeyChord::parse("").is_err());
        assert!(KeyChord::parse("Hyper+V").is_err());
        assert!(KeyChord::parse("Ctrl+").is_err());
    }

    #[test]
    fn matches_events_with_exact_modifiers_and_symbol_shift() {
        let select = KeyChord::parse("V").expect("chord");
        assert!(select.matches_event("v", false, false, false));
        assert!(!select.matches_event("v", true, false, false));
        assert!(!select.matches_event("v", false, true, false));

        let undo = KeyChord::parse("Ctrl+Z").expect("chord");
        assert!(undo.matches_event("z", true, false, false));
        assert!(undo.matches_event("\u{1a}", true, false, false));
        assert!(!undo.matches_event("Z", true, true, false));

        let zoom_in = KeyChord::parse("+").expect("chord");
        assert!(zoom_in.matches_event("+", false, true, false));
        assert!(!zoom_in.matches_event("+", true, true, false));

        let escape = KeyChord::parse("Escape").expect("chord");
        assert!(escape.matches_event("\u{1b}", false, false, false));
    }

    #[test]
    fn default_bindings_are_valid_and_conflict_free() {
        let defaults = ShortcutAction::defaults();
        let map = ShortcutMap::from_bindings(&defaults).expect("defaults valid");
        assert_eq!(map.len(), ShortcutAction::ALL.len());
        assert_eq!(
            map.resolve("x", false, false, false),
            Some(ShortcutAction::Crop)
        );
        assert_eq!(
            map.resolve("z", true, true, false),
            Some(ShortcutAction::Redo)
        );
        assert_eq!(
            map.resolve("0", false, false, false),
            Some(ShortcutAction::Fit)
        );
    }

    #[test]
    fn duplicate_bindings_are_rejected_with_both_actions() {
        let error = ShortcutMap::from_bindings(&[
            (ShortcutAction::Select, "V"),
            (ShortcutAction::Crop, "v"),
        ])
        .expect_err("duplicate");
        match error {
            ShortcutError::Conflict {
                chord,
                first,
                second,
            } => {
                assert_eq!(chord, "v");
                assert_eq!(first, "select");
                assert_eq!(second, "crop");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn invalid_binding_reports_action() {
        let error =
            ShortcutMap::from_bindings(&[(ShortcutAction::Undo, "Ctrl+")]).expect_err("invalid");
        assert!(matches!(
            error,
            ShortcutError::InvalidAction { action: "undo", .. }
        ));
    }
}
