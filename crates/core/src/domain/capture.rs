use thiserror::Error;

use super::image::{EncodedImage, ImageFormat};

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

    /// Returns the Wayland output name.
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
    /// Capture the whole desktop: all outputs composed in their actual layout,
    /// or the configured preferred output when multi-output capture is off.
    Desktop,
    /// Capture one named Wayland output.
    Monitor(MonitorName),
}

impl CaptureTarget {
    /// Short machine-friendly name for reports.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Monitor(_) => "monitor",
        }
    }
}

/// Encoded capture bytes produced by the native capture engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedScreenshot {
    image: EncodedImage,
}

impl CapturedScreenshot {
    /// Creates a captured screenshot from validated encoded image data.
    pub fn new(image: EncodedImage) -> Self {
        Self { image }
    }

    /// Encoded capture image.
    pub fn image(&self) -> &EncodedImage {
        &self.image
    }

    /// Encoding format of the capture image.
    pub fn format(&self) -> ImageFormat {
        self.image.format()
    }

    /// Encoded image bytes.
    pub fn bytes(&self) -> &[u8] {
        self.image.bytes()
    }

    /// Consumes the screenshot into its encoded image.
    pub fn into_image(self) -> EncodedImage {
        self.image
    }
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
    fn carries_encoded_image() {
        let image = EncodedImage::new(ImageFormat::Png, b"png".to_vec()).expect("non-empty");
        let screenshot = CapturedScreenshot::new(image);

        assert_eq!(screenshot.format(), ImageFormat::Png);
        assert_eq!(screenshot.bytes(), b"png");
    }
}
