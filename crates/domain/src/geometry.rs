use std::fmt;

use thiserror::Error;

/// A non-empty rectangle in integer screen or image coordinates.
///
/// Coordinates may be negative because a Wayland output layout can extend left
/// of or above the logical origin. Width and height must be positive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rect {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl Rect {
    /// Creates a rectangle with positive dimensions.
    pub fn new(x: i32, y: i32, width: u32, height: u32) -> Result<Self, RectError> {
        if width == 0 {
            return Err(RectError::ZeroWidth);
        }
        if height == 0 {
            return Err(RectError::ZeroHeight);
        }
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }

    /// Horizontal origin.
    pub const fn x(&self) -> i32 {
        self.x
    }

    /// Vertical origin.
    pub const fn y(&self) -> i32 {
        self.y
    }

    /// Rectangle width in pixels.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Rectangle height in pixels.
    pub const fn height(&self) -> u32 {
        self.height
    }
}

impl fmt::Display for Rect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{} {}x{}", self.x, self.y, self.width, self.height)
    }
}

/// Reasons a rectangle could not be constructed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RectError {
    #[error("rectangle width must be greater than zero")]
    ZeroWidth,
    #[error("rectangle height must be greater than zero")]
    ZeroHeight,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_negative_origins() {
        let rect = Rect::new(-1920, -120, 800, 600);
        assert!(rect.is_ok());
    }

    #[test]
    fn rejects_zero_width_and_height() {
        assert_eq!(Rect::new(0, 0, 0, 10), Err(RectError::ZeroWidth));
        assert_eq!(Rect::new(0, 0, 10, 0), Err(RectError::ZeroHeight));
    }

    #[test]
    fn displays_in_geometry_style() {
        let rect = Rect::new(10, 20, 300, 400).expect("valid rectangle");
        assert_eq!(rect.to_string(), "10,20 300x400");
    }
}
