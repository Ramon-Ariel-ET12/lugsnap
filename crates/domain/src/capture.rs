use thiserror::Error;

use crate::geometry::Rect;

/// A Wayland output name such as `HDMI-A-1` or `DP-1`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MonitorName(String);

impl MonitorName {
    /// Creates a monitor name, rejecting empty values and control characters.
    pub fn new(value: impl Into<String>) -> Result<Self, MonitorNameError> {
        let value = value.into();
        if value.is_empty() {
            return Err(MonitorNameError::Empty);
        }
        if value.chars().any(char::is_control) {
            return Err(MonitorNameError::ControlCharacter);
        }
        Ok(Self(value))
    }

    /// Returns the output name supplied to capture tools.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for MonitorName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Reasons a monitor name is invalid.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MonitorNameError {
    #[error("monitor name must not be empty")]
    Empty,
    #[error("monitor name must not contain control characters")]
    ControlCharacter,
}

/// What a capture request should cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureTarget {
    /// Interactively select a rectangular region.
    Region,
    /// Capture the full logical desktop.
    Fullscreen,
    /// Capture one named Wayland output.
    Monitor(MonitorName),
}

impl CaptureTarget {
    /// Short machine-friendly name for reports.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Region => "region",
            Self::Fullscreen => "fullscreen",
            Self::Monitor(_) => "monitor",
        }
    }
}

/// PNG bytes produced by a capture, plus the region selected interactively.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedScreenshot {
    png_bytes: Vec<u8>,
    selected_region: Option<Rect>,
}

impl CapturedScreenshot {
    /// Creates a captured screenshot from non-empty PNG bytes.
    pub fn new(
        png_bytes: Vec<u8>,
        selected_region: Option<Rect>,
    ) -> Result<Self, CaptureImageError> {
        if png_bytes.is_empty() {
            return Err(CaptureImageError::EmptyImage);
        }
        Ok(Self {
            png_bytes,
            selected_region,
        })
    }

    /// PNG-encoded image bytes.
    pub fn png_bytes(&self) -> &[u8] {
        &self.png_bytes
    }

    /// Region selected during an interactive capture, when applicable.
    pub fn selected_region(&self) -> Option<Rect> {
        self.selected_region
    }
}

/// Reasons captured image data was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CaptureImageError {
    #[error("capture produced no image data")]
    EmptyImage,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_monitor_names() {
        assert_eq!(MonitorName::new(""), Err(MonitorNameError::Empty));
        assert_eq!(
            MonitorName::new("DP-1\n"),
            Err(MonitorNameError::ControlCharacter)
        );
        assert_eq!(
            MonitorName::new("DP-1").map(|name| name.to_string()),
            Ok("DP-1".to_owned())
        );
    }

    #[test]
    fn rejects_empty_capture() {
        assert_eq!(
            CapturedScreenshot::new(Vec::new(), None),
            Err(CaptureImageError::EmptyImage)
        );
    }
}
