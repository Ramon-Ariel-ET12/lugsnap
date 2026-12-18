//! Encoded image data and validated raw RGBA raster images.

use thiserror::Error;

/// Encoded image formats supported by lugsnap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    /// PNG, the lossless default output format.
    Png,
    /// Binary Portable Pixmap (P6), used internally for fast Wayland capture.
    Ppm,
}

impl ImageFormat {
    /// Short lowercase name used in diagnostics and reports.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Ppm => "ppm",
        }
    }

    /// MIME type for clipboard integrations.
    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Ppm => "image/x-portable-pixmap",
        }
    }
}

impl std::fmt::Display for ImageFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Non-empty image bytes together with their encoding format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedImage {
    format: ImageFormat,
    bytes: Vec<u8>,
}

impl EncodedImage {
    /// Creates encoded image data, rejecting empty byte buffers.
    pub fn new(format: ImageFormat, bytes: Vec<u8>) -> Result<Self, ImageDataError> {
        if bytes.is_empty() {
            return Err(ImageDataError::EmptyImage);
        }
        Ok(Self { format, bytes })
    }

    /// Encoding format of the bytes.
    pub const fn format(&self) -> ImageFormat {
        self.format
    }

    /// Encoded bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Consumes the image and returns its bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// Validated, tightly packed 8-bit RGBA pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl RasterImage {
    /// Creates a raster image, validating dimensions and buffer length.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, ImageDataError> {
        if width == 0 || height == 0 {
            return Err(ImageDataError::ZeroDimension);
        }
        let pixels = u64::from(width) * u64::from(height);
        let expected = pixels
            .checked_mul(4)
            .and_then(|len| usize::try_from(len).ok())
            .ok_or(ImageDataError::TooLarge)?;
        if rgba.len() != expected {
            return Err(ImageDataError::InvalidBufferLength {
                expected,
                actual: rgba.len(),
            });
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    /// Image width in pixels.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Image height in pixels.
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Tightly packed RGBA8 bytes (`width * height * 4`).
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Mutable access to the RGBA8 buffer.
    pub fn rgba_mut(&mut self) -> &mut [u8] {
        &mut self.rgba
    }

    /// Consumes the image and returns its RGBA8 buffer.
    pub fn into_rgba(self) -> Vec<u8> {
        self.rgba
    }
}

/// Reasons image data was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ImageDataError {
    /// Encoded image bytes were empty.
    #[error("image data is empty")]
    EmptyImage,
    /// An image dimension was zero.
    #[error("image dimensions must be non-zero")]
    ZeroDimension,
    /// Pixel data length did not match the dimensions.
    #[error("image buffer length {actual} does not match expected {expected} bytes")]
    InvalidBufferLength { expected: usize, actual: usize },
    /// Image dimensions could not be represented on this platform.
    #[error("image dimensions are too large")]
    TooLarge,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_encoded_image() {
        assert_eq!(
            EncodedImage::new(ImageFormat::Png, Vec::new()),
            Err(ImageDataError::EmptyImage)
        );
    }

    #[test]
    fn keeps_format_and_bytes() {
        let image = EncodedImage::new(ImageFormat::Ppm, b"P6\n1 1\n255\n\0\0\0".to_vec())
            .expect("non-empty image");
        assert_eq!(image.format(), ImageFormat::Ppm);
        assert_eq!(image.bytes()[0], b'P');
        assert_eq!(ImageFormat::Png.mime_type(), "image/png");
    }

    #[test]
    fn validates_raster_dimensions_and_buffer() {
        assert_eq!(
            RasterImage::new(0, 1, Vec::new()),
            Err(ImageDataError::ZeroDimension)
        );
        assert_eq!(
            RasterImage::new(2, 2, vec![0; 3]),
            Err(ImageDataError::InvalidBufferLength {
                expected: 16,
                actual: 3
            })
        );
        let image = RasterImage::new(2, 1, vec![0; 8]).expect("valid raster");
        assert_eq!(image.width(), 2);
        assert_eq!(image.height(), 1);
        assert_eq!(image.rgba().len(), 8);
    }
}
