//! Saves captured PNG images to explicit or default destinations.

#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use lugsnap_application::{ExportError, ExportRequest, ImageExporter};

const UNIQUE_ATTEMPTS: u32 = 1000;

/// Writes screenshot images to the filesystem.
#[derive(Debug, Clone, Copy, Default)]
pub struct FileExporter;

impl FileExporter {
    /// Creates a filesystem exporter.
    pub fn new() -> Self {
        Self
    }
}

impl ImageExporter for FileExporter {
    fn export(&self, request: &ExportRequest<'_>) -> Result<PathBuf, ExportError> {
        match request.destination {
            Some(path) => {
                write_explicit(path, request.png_bytes)?;
                Ok(path.to_path_buf())
            }
            None => export_default(request.png_bytes),
        }
    }
}

fn write_explicit(path: &Path, bytes: &[u8]) -> Result<(), ExportError> {
    fs::write(path, bytes).map_err(|source| ExportError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn export_default(bytes: &[u8]) -> Result<PathBuf, ExportError> {
    let pictures = env::var_os("XDG_PICTURES_DIR");
    let home = env::var_os("HOME");
    let directory = default_directory(pictures.as_deref(), home.as_deref())?;

    fs::create_dir_all(&directory).map_err(|source| ExportError::Io {
        path: directory.clone(),
        source,
    })?;

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);

    write_unique(&directory, bytes, timestamp)
}

fn default_directory(
    pictures: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Result<PathBuf, ExportError> {
    if let Some(pictures) = pictures {
        let pictures = Path::new(pictures);
        if pictures.is_absolute() {
            return Ok(pictures.join("Screenshots"));
        }
    }

    if let Some(home) = home {
        let home = Path::new(home);
        if !home.as_os_str().is_empty() {
            return Ok(home.join("Pictures").join("Screenshots"));
        }
    }

    Err(ExportError::NoDestination(
        "set XDG_PICTURES_DIR or HOME, or pass --output".to_owned(),
    ))
}

fn write_unique(directory: &Path, bytes: &[u8], timestamp: u128) -> Result<PathBuf, ExportError> {
    for attempt in 0..UNIQUE_ATTEMPTS {
        let file_name = if attempt == 0 {
            format!("lugsnap-{timestamp}.png")
        } else {
            format!("lugsnap-{timestamp}-{attempt}.png")
        };
        let path = directory.join(file_name);

        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(source) = file.write_all(bytes) {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(ExportError::Io { path, source });
                }
                return Ok(path);
            }
            Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(source) => return Err(ExportError::Io { path, source }),
        }
    }

    Err(ExportError::NoDestination(format!(
        "could not create a unique screenshot name in `{}`",
        directory.display()
    )))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    fn os(value: &str) -> OsString {
        OsString::from(value)
    }

    #[test]
    fn explicit_destination_is_written_verbatim() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("shot.png");
        let exporter = FileExporter::new();
        let request = ExportRequest {
            png_bytes: b"png-data",
            destination: Some(&path),
        };

        let written = exporter.export(&request).expect("export succeeds");

        assert_eq!(written, path);
        assert_eq!(fs::read(&written).expect("read file"), b"png-data");
    }

    #[test]
    fn explicit_destination_overwrites_existing_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("shot.png");
        fs::write(&path, b"old").expect("write old data");
        let exporter = FileExporter::new();

        exporter
            .export(&ExportRequest {
                png_bytes: b"new",
                destination: Some(&path),
            })
            .expect("export succeeds");

        assert_eq!(fs::read(&path).expect("read file"), b"new");
    }

    #[test]
    fn explicit_destination_reports_missing_parent() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("missing").join("shot.png");
        let exporter = FileExporter::new();

        let error = exporter
            .export(&ExportRequest {
                png_bytes: b"new",
                destination: Some(&path),
            })
            .expect_err("missing parent must fail");

        assert!(matches!(error, ExportError::Io { path: p, .. } if p == path));
    }

    #[test]
    fn prefers_absolute_xdg_pictures_directory() {
        let dir = default_directory(Some(&os("/tmp/pics")), Some(&os("/home/user")))
            .expect("default dir");
        assert_eq!(dir, PathBuf::from("/tmp/pics/Screenshots"));
    }

    #[test]
    fn ignores_relative_pictures_directory_and_uses_home() {
        let dir = default_directory(Some(&os("relative/pics")), Some(&os("/home/user")))
            .expect("default dir");
        assert_eq!(dir, PathBuf::from("/home/user/Pictures/Screenshots"));
    }

    #[test]
    fn reports_missing_default_directory_environment() {
        let error = default_directory(None, None).expect_err("must fail");
        assert!(matches!(error, ExportError::NoDestination(_)));
    }

    #[test]
    fn unique_names_avoid_overwriting_existing_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let first = write_unique(dir.path(), b"one", 42).expect("first write");
        let second = write_unique(dir.path(), b"two", 42).expect("second write");

        assert_eq!(
            first.file_name().and_then(OsStr::to_str),
            Some("lugsnap-42.png")
        );
        assert_eq!(
            second.file_name().and_then(OsStr::to_str),
            Some("lugsnap-42-1.png")
        );
        assert_eq!(fs::read(&first).expect("read first"), b"one");
        assert_eq!(fs::read(&second).expect("read second"), b"two");
    }
}
