//! PNG and PPM codec plus bounded file/stdin image-input adapters.
//!
//! Image input is bounded before decoding, validates dimensions before
//! allocating pixels, and isolates stdin from the UI layer.

use std::fs::{self, File};
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};

use image::{
    ExtendedColorType, ImageEncoder, ImageFormat as CrateImageFormat, ImageReader, Limits,
};
use lugsnap_core::application::{ImageError, ImageInput, InputImage};
use lugsnap_core::domain::{EncodedImage, ImageFormat, RasterImage};

/// Maximum accepted encoded input size (256 MiB).
///
/// This accommodates raw P6 PPM transport of screenshots up to the 40 MP and
/// 16,384 px dimension limits while remaining an explicit allocation bound.
pub const MAX_ENCODED_BYTES: usize = 256 * 1024 * 1024;
/// Maximum accepted image width or height in pixels.
pub const MAX_IMAGE_DIMENSION: u32 = 16_384;
/// Maximum accepted pixel count (40 million, ~160 MiB RGBA8).
pub const MAX_IMAGE_PIXELS: u64 = 40_000_000;
const MAX_DECODER_ALLOC: u64 = 256 * 1024 * 1024;

/// Decodes PNG or binary PPM bytes into validated RGBA8 pixels.
pub fn decode(bytes: &[u8]) -> Result<RasterImage, ImageError> {
    if bytes.is_empty() {
        return Err(ImageError::EmptyInput);
    }
    if bytes.len() > MAX_ENCODED_BYTES {
        return Err(ImageError::TooLarge {
            limit_bytes: MAX_ENCODED_BYTES,
        });
    }

    let format = detect_format(bytes)?;
    let crate_format = match format {
        ImageFormat::Png => CrateImageFormat::Png,
        ImageFormat::Ppm => CrateImageFormat::Pnm,
    };

    let dimensions_reader = configured_reader(bytes, crate_format);
    let (width, height) = dimensions_reader
        .into_dimensions()
        .map_err(|error| ImageError::Decode(error.to_string()))?;
    validate_dimensions(width, height)?;

    let dynamic = configured_reader(bytes, crate_format)
        .decode()
        .map_err(|error| ImageError::Decode(error.to_string()))?;
    let rgba = dynamic.to_rgba8();
    if rgba.width() != width || rgba.height() != height {
        return Err(ImageError::InvalidImage(
            "decoded dimensions differ from header dimensions".to_owned(),
        ));
    }
    RasterImage::new(width, height, rgba.into_raw())
        .map_err(|error| ImageError::InvalidImage(error.to_string()))
}

/// Decodes an encoded image value.
pub fn decode_encoded(image: &EncodedImage) -> Result<RasterImage, ImageError> {
    decode(image.bytes())
}

/// Reads and decodes an image file within the encoded-byte limit.
pub fn decode_file(path: &Path) -> Result<RasterImage, ImageError> {
    let bytes = read_file_limited(path, MAX_ENCODED_BYTES)?;
    decode(&bytes)
}

/// Reads bounded encoded bytes from standard input and decodes them.
pub fn read_stdin_raster() -> Result<RasterImage, ImageError> {
    let stdin = io::stdin();
    let mut lock = stdin.lock();
    let bytes = read_bounded(&mut lock, MAX_ENCODED_BYTES).map_err(|error| match error {
        LimitReadError::Empty => ImageError::EmptyInput,
        LimitReadError::TooLarge => ImageError::TooLarge {
            limit_bytes: MAX_ENCODED_BYTES,
        },
        LimitReadError::Io { source } => ImageError::StdinIo { source },
    })?;
    decode(&bytes)
}

/// Encodes RGBA8 pixels as lossless PNG.
pub fn encode_png(image: &RasterImage) -> Result<Vec<u8>, ImageError> {
    let mut bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut bytes);
    encoder
        .write_image(
            image.rgba(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|error| ImageError::Encode(error.to_string()))?;
    Ok(bytes)
}

/// Encodes RGBA8 pixels as binary PPM (P6), dropping the alpha channel.
///
/// Internal capture-to-editor transport uses this fast uncompressed format so
/// screenshots are not PNG-encoded only to be immediately decoded again.
/// Exported and clipboard images are converted to PNG by their adapters.
pub fn encode_ppm(image: &RasterImage) -> Result<Vec<u8>, ImageError> {
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 {
        return Err(ImageError::Encode(
            "cannot encode an empty image as PPM".to_owned(),
        ));
    }
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| ImageError::Encode("PPM dimensions overflow".to_owned()))?;
    let rgb_len = pixel_count
        .checked_mul(3)
        .ok_or_else(|| ImageError::Encode("PPM payload size overflow".to_owned()))?;
    if image.rgba().len() < pixel_count * 4 {
        return Err(ImageError::Encode(
            "RGBA buffer does not cover the image dimensions".to_owned(),
        ));
    }
    let header = format!("P6\n{width} {height}\n255\n");
    let mut bytes = Vec::with_capacity(header.len() + rgb_len);
    bytes.extend_from_slice(header.as_bytes());
    for pixel in image.rgba().as_chunks::<4>().0 {
        bytes.extend_from_slice(&pixel[..3]);
    }
    Ok(bytes)
}

/// Converts encoded image data to PNG, passing PNG bytes through unchanged.
pub fn encode_to_png(image: &EncodedImage) -> Result<Vec<u8>, ImageError> {
    match image.format() {
        ImageFormat::Png => Ok(image.bytes().to_vec()),
        ImageFormat::Ppm => {
            let raster = decode_encoded(image)?;
            encode_png(&raster)
        }
    }
}

/// Detects a supported image encoding from its magic bytes.
pub fn detect_format(bytes: &[u8]) -> Result<ImageFormat, ImageError> {
    if bytes.is_empty() {
        return Err(ImageError::EmptyInput);
    }
    match image::guess_format(bytes) {
        Ok(CrateImageFormat::Png) => Ok(ImageFormat::Png),
        Ok(CrateImageFormat::Pnm) => {
            if matches!(bytes.get(0..2), Some(b"P3" | b"P6")) {
                Ok(ImageFormat::Ppm)
            } else {
                Err(ImageError::UnsupportedFormat(
                    "only binary PPM (P6) and ASCII PPM (P3) are supported".to_owned(),
                ))
            }
        }
        Ok(other) => Err(ImageError::UnsupportedFormat(format!("{other:?}"))),
        Err(error) => Err(ImageError::Decode(error.to_string())),
    }
}

/// File-backed [`ImageInput`] adapter.
#[derive(Debug, Clone)]
pub struct FileImageInput {
    path: PathBuf,
}

impl FileImageInput {
    /// Creates a file input for `path`.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

impl ImageInput for FileImageInput {
    fn read(&self) -> Result<InputImage, ImageError> {
        let bytes = read_file_limited(&self.path, MAX_ENCODED_BYTES)?;
        let format = detect_format(&bytes)?;
        // Validate by decoding once before handing the encoded bytes to the editor.
        decode(&bytes).map_err(|error| match error {
            ImageError::Decode(message) | ImageError::InvalidImage(message) => {
                ImageError::Decode(format!("`{}`: {message}", self.path.display()))
            }
            other => other,
        })?;
        let image = EncodedImage::new(format, bytes)
            .map_err(|error| ImageError::InvalidImage(error.to_string()))?;
        let name = self
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.display().to_string());
        Ok(InputImage { image, name })
    }
}

/// Standard-input-backed [`ImageInput`] adapter.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdinImageInput;

impl StdinImageInput {
    /// Creates a stdin image input.
    pub fn new() -> Self {
        Self
    }
}

impl ImageInput for StdinImageInput {
    fn read(&self) -> Result<InputImage, ImageError> {
        let stdin = io::stdin();
        let mut lock = stdin.lock();
        let bytes = read_bounded(&mut lock, MAX_ENCODED_BYTES).map_err(|error| match error {
            LimitReadError::Empty => ImageError::EmptyInput,
            LimitReadError::TooLarge => ImageError::TooLarge {
                limit_bytes: MAX_ENCODED_BYTES,
            },
            LimitReadError::Io { source } => ImageError::StdinIo { source },
        })?;
        let format = detect_format(&bytes)?;
        decode(&bytes).map_err(|error| match error {
            ImageError::Decode(message) | ImageError::InvalidImage(message) => {
                ImageError::Decode(format!("stdin: {message}"))
            }
            other => other,
        })?;
        let image = EncodedImage::new(format, bytes)
            .map_err(|error| ImageError::InvalidImage(error.to_string()))?;
        Ok(InputImage {
            image,
            name: "stdin".to_owned(),
        })
    }
}

fn configured_reader(bytes: &[u8], format: CrateImageFormat) -> ImageReader<Cursor<&[u8]>> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODER_ALLOC);
    reader.limits(limits);
    reader
}

fn validate_dimensions(width: u32, height: u32) -> Result<(), ImageError> {
    if width == 0 || height == 0 {
        return Err(ImageError::InvalidImage(
            "image dimensions must be non-zero".to_owned(),
        ));
    }
    if width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION {
        return Err(ImageError::Decode(format!(
            "image dimensions {width}x{height} exceed the {MAX_IMAGE_DIMENSION}px limit"
        )));
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_IMAGE_PIXELS {
        return Err(ImageError::Decode(format!(
            "image pixel count {pixels} exceeds the {MAX_IMAGE_PIXELS} pixel limit"
        )));
    }
    Ok(())
}

fn read_file_limited(path: &Path, limit: usize) -> Result<Vec<u8>, ImageError> {
    let metadata = fs::metadata(path).map_err(|source| match source.kind() {
        io::ErrorKind::NotFound => ImageError::NotFound {
            path: path.to_path_buf(),
        },
        _ => ImageError::Io {
            path: path.to_path_buf(),
            source,
        },
    })?;
    if !metadata.is_file() {
        return Err(ImageError::NotAFile {
            path: path.to_path_buf(),
        });
    }
    if metadata.len() > limit as u64 {
        return Err(ImageError::TooLarge { limit_bytes: limit });
    }
    let mut file = File::open(path).map_err(|source| ImageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    read_bounded(&mut file, limit).map_err(|error| match error {
        LimitReadError::Empty => ImageError::EmptyInput,
        LimitReadError::TooLarge => ImageError::TooLarge { limit_bytes: limit },
        LimitReadError::Io { source } => ImageError::Io {
            path: path.to_path_buf(),
            source,
        },
    })
}

#[derive(Debug)]
enum LimitReadError {
    Empty,
    TooLarge,
    Io { source: io::Error },
}

fn read_bounded<R: Read>(reader: &mut R, limit: usize) -> Result<Vec<u8>, LimitReadError> {
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|source| LimitReadError::Io { source })?;
        if read == 0 {
            break;
        }
        if bytes.len().saturating_add(read) > limit {
            return Err(LimitReadError::TooLarge);
        }
        bytes.extend_from_slice(&buffer[..read]);
    }
    if bytes.is_empty() {
        return Err(LimitReadError::Empty);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE_PIXEL_PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60,
        0x60, 0x60, 0x60, 0x00, 0x00, 0x00, 0x05, 0x00, 0x01, 0xa5, 0xf6, 0x45, 0x40, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    fn ppm_2x1() -> Vec<u8> {
        let mut bytes = b"P6\n2 1\n255\n".to_vec();
        bytes.extend_from_slice(&[255, 0, 0, 0, 255, 0]);
        bytes
    }

    #[test]
    fn detects_supported_formats() {
        assert!(matches!(detect_format(ONE_PIXEL_PNG), Ok(ImageFormat::Png)));
        assert!(matches!(detect_format(&ppm_2x1()), Ok(ImageFormat::Ppm)));
        assert!(matches!(
            detect_format(b"GIF89a"),
            Err(ImageError::UnsupportedFormat(_)) | Err(ImageError::Decode(_))
        ));
    }

    #[test]
    fn decodes_png_and_ppm_to_rgba() {
        let png = decode(ONE_PIXEL_PNG).expect("png decodes");
        assert_eq!((png.width(), png.height()), (1, 1));
        assert_eq!(png.rgba().len(), 4);

        let ppm = decode(&ppm_2x1()).expect("ppm decodes");
        assert_eq!((ppm.width(), ppm.height()), (2, 1));
        assert_eq!(ppm.rgba(), &[255, 0, 0, 255, 0, 255, 0, 255]);
    }

    #[test]
    fn rejects_empty_and_invalid_inputs() {
        assert!(matches!(decode(&[]), Err(ImageError::EmptyInput)));
        assert!(matches!(
            decode(b"not an image"),
            Err(ImageError::UnsupportedFormat(_)) | Err(ImageError::Decode(_))
        ));
        assert!(matches!(
            decode(b"P6\n2 1\n255\n\xff"),
            Err(ImageError::Decode(_)) | Err(ImageError::InvalidImage(_))
        ));
    }

    #[test]
    fn rejects_oversized_dimensions_before_decoding() {
        let huge = b"P6\n20000 20000\n255\n";
        let error = decode(huge).expect_err("oversized dimensions rejected");
        assert!(matches!(error, ImageError::Decode(_)));
    }

    #[test]
    fn encodes_png_that_round_trips() {
        let raster = decode(&ppm_2x1()).expect("ppm decodes");
        let png_bytes = encode_png(&raster).expect("png encode");
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let roundtrip = decode(&png_bytes).expect("png decodes");
        assert_eq!(roundtrip.rgba(), raster.rgba());
    }

    #[test]
    fn encodes_ppm_round_trip_and_header() {
        let raster =
            RasterImage::new(2, 1, vec![255, 0, 0, 255, 0, 128, 255, 255]).expect("raster");
        let ppm = encode_ppm(&raster).expect("encode ppm");
        assert_eq!(&ppm[..11], b"P6\n2 1\n255\n");
        assert_eq!(&ppm[11..], &[255, 0, 0, 0, 128, 255]);
        let decoded = decode(&ppm).expect("decode ppm");
        assert_eq!(decoded.width(), 2);
        assert_eq!(decoded.height(), 1);
        assert_eq!(decoded.rgba(), &[255, 0, 0, 255, 0, 128, 255, 255]);
    }

    #[test]
    fn converts_ppm_to_png_and_passes_png_through() {
        let ppm = EncodedImage::new(ImageFormat::Ppm, ppm_2x1()).expect("encoded");
        let converted = encode_to_png(&ppm).expect("convert");
        assert!(converted.starts_with(b"\x89PNG\r\n\x1a\n"));

        let png = EncodedImage::new(ImageFormat::Png, ONE_PIXEL_PNG.to_vec()).expect("encoded");
        assert_eq!(encode_to_png(&png).expect("pass through"), ONE_PIXEL_PNG);
    }

    #[test]
    fn bounded_reader_enforces_empty_and_size_limit() {
        let mut empty = Cursor::new(Vec::<u8>::new());
        assert!(matches!(
            read_bounded(&mut empty, 10),
            Err(LimitReadError::Empty)
        ));

        let mut data = Cursor::new(vec![1_u8; 11]);
        assert!(matches!(
            read_bounded(&mut data, 10),
            Err(LimitReadError::TooLarge)
        ));

        let mut exact = Cursor::new(vec![1_u8; 10]);
        assert_eq!(read_bounded(&mut exact, 10).expect("exact fits").len(), 10);
    }

    #[test]
    fn file_input_validates_and_returns_encoded_bytes() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("shot.ppm");
        fs::write(&path, ppm_2x1()).expect("write ppm");

        let input = FileImageInput::new(&path).read().expect("file input");

        assert_eq!(input.name, "shot.ppm");
        assert_eq!(input.image.format(), ImageFormat::Ppm);
        assert_eq!(input.image.bytes(), ppm_2x1().as_slice());

        let missing = FileImageInput::new(dir.path().join("missing.png"))
            .read()
            .expect_err("missing file rejected");
        assert!(matches!(missing, ImageError::NotFound { .. }));

        let directory = FileImageInput::new(dir.path())
            .read()
            .expect_err("directory rejected");
        assert!(matches!(directory, ImageError::NotAFile { .. }));
    }

    #[test]
    fn file_input_rejects_invalid_image_data() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("broken.png");
        fs::write(&path, b"\x89PNG\r\n\x1a\nnot really").expect("write broken png");

        let error = FileImageInput::new(&path)
            .read()
            .expect_err("broken png rejected");
        assert!(matches!(error, ImageError::Decode(_)));
    }
}
