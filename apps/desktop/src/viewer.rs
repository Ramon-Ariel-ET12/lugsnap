use std::fs;
use std::path::{Path, PathBuf};

use thiserror::Error;

/// Image data ready to be assigned to the Slint UI.
#[derive(Debug, Clone)]
pub struct LoadedImage {
    /// Decoded image.
    pub image: slint::Image,
    /// Display name derived from the file name.
    pub name: String,
}

/// Reasons an image could not be loaded for display.
#[derive(Debug, Error)]
pub enum ViewerError {
    #[error("image file `{path}` does not exist")]
    NotFound { path: PathBuf },
    #[error("image path `{path}` is not a regular file")]
    NotAFile { path: PathBuf },
    #[error("failed to read image `{path}`: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to decode image `{path}`: {message}")]
    Decode { path: PathBuf, message: String },
}

/// Loads an image from disk and prepares its display name.
///
/// The image is verified as a readable file before handing the path to
/// Slint's image decoder so errors identify the offending path clearly.
pub fn load_image(path: &Path) -> Result<LoadedImage, ViewerError> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => {
            return Err(ViewerError::NotAFile {
                path: path.to_path_buf(),
            });
        }
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
            return Err(ViewerError::NotFound {
                path: path.to_path_buf(),
            });
        }
        Err(source) => {
            return Err(ViewerError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    }

    let image = slint::Image::load_from_path(path).map_err(|error| ViewerError::Decode {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;

    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());

    Ok(LoadedImage { image, name })
}

/// Computes the window title for an optional displayed image.
pub fn window_title(image_name: Option<&str>) -> String {
    match image_name {
        Some(name) if !name.is_empty() => format!("{name} — lugsnap"),
        _ => "lugsnap".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> tempfile::TempDir {
        tempfile::tempdir().expect("temp dir")
    }

    #[test]
    fn reports_missing_file_clearly() {
        let dir = temp_dir();
        let path = dir.path().join("missing.png");
        let error = load_image(&path).expect_err("missing file must fail");

        assert!(matches!(error, ViewerError::NotFound { path: p } if p == path));
    }

    #[test]
    fn rejects_directories() {
        let dir = temp_dir();
        let error = load_image(dir.path()).expect_err("directory must fail");

        assert!(matches!(error, ViewerError::NotAFile { .. }));
    }

    #[test]
    fn manifests_a_valid_png_fixture_cleanly() {
        let dir = temp_dir();
        let path = dir.path().join("one-pixel.png");
        const ONE_PIXEL_PNG: &[u8] = &[
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9c, 0x63, 0x60, 0x60, 0x60, 0x60, 0x00, 0x00, 0x00, 0x05, 0x00, 0x01, 0xa5, 0xf6,
            0x45, 0x40, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        fs::write(&path, ONE_PIXEL_PNG).expect("write png fixture");

        let loaded = load_image(&path).expect("valid png loads");

        assert_eq!(loaded.name, "one-pixel.png");
        assert!(loaded.image.size().width > 0);
        assert!(loaded.image.size().height > 0);
    }

    #[test]
    fn rejects_unreadable_image_data() {
        let dir = temp_dir();
        let path = dir.path().join("broken.png");
        fs::write(&path, b"not an image").expect("write invalid fixture");

        let error = load_image(&path).expect_err("invalid image must fail");
        assert!(matches!(error, ViewerError::Decode { .. }));
    }

    #[test]
    fn window_title_reflects_loaded_name() {
        assert_eq!(window_title(Some("shot.png")), "shot.png — lugsnap");
        assert_eq!(window_title(Some("")), "lugsnap");
        assert_eq!(window_title(None), "lugsnap");
    }
}
