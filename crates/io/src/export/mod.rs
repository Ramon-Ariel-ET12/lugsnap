//! Saves encoded images as PNG to explicit or default destinations.

pub mod paths;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use lugsnap_core::application::{ExportError, ExportRequest, ImageExporter};
use lugsnap_core::domain::{FileNaming, ImageFormat};

pub use paths::{
    DEFAULT_SCREENSHOTS_SUBDIR, PicturesDirProbe, PicturesDirSource, ResolvedOutputDir,
    SystemPicturesDirProbe, resolve_default_output_dir,
};

const MAX_COLLISION_SUFFIX: u32 = 999;

/// Options controlling default screenshot destinations and naming.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExportOptions {
    /// Configured `[paths] output_dir`; `None` resolves XDG Pictures/Screenshoots.
    pub output_dir: Option<PathBuf>,
    /// Filename pattern and extension applied to default exports.
    pub naming: FileNaming,
}

/// Writes screenshot images to the filesystem.
#[derive(Debug, Clone, Default)]
pub struct FileExporter {
    options: ExportOptions,
}

impl FileExporter {
    /// Creates a filesystem exporter using the XDG Pictures/Screenshoots default
    /// and the default chronological filename format.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an exporter with explicit destination and naming options.
    pub fn with_options(options: ExportOptions) -> Self {
        Self { options }
    }

    /// Creates an exporter whose default destination is `output_dir` instead of
    /// the XDG screenshot directory. `None` keeps the standard default.
    pub fn with_output_dir(output_dir: Option<PathBuf>) -> Self {
        Self::with_options(ExportOptions {
            output_dir,
            ..ExportOptions::default()
        })
    }
}

impl ImageExporter for FileExporter {
    fn export(&self, request: &ExportRequest<'_>) -> Result<PathBuf, ExportError> {
        let png = encode_png(request)?;
        match request.destination {
            Some(path) => {
                write_explicit(path, &png)?;
                Ok(path.to_path_buf())
            }
            None => export_default(&self.options, &png),
        }
    }
}

fn encode_png(request: &ExportRequest<'_>) -> Result<Vec<u8>, ExportError> {
    match request.image.format() {
        ImageFormat::Png => Ok(request.image.bytes().to_vec()),
        ImageFormat::Ppm => crate::image::decode_encoded(request.image)
            .and_then(|raster| crate::image::encode_png(&raster))
            .map_err(|error| ExportError::Encode(error.to_string())),
    }
}

fn write_explicit(path: &Path, bytes: &[u8]) -> Result<(), ExportError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path.file_name().ok_or_else(|| ExportError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "output path has no file name",
        ),
    })?;
    let mut temp_path = None;
    let mut temp_file = None;
    for attempt in 0..100u32 {
        let mut name = std::ffi::OsString::from(".");
        name.push(file_name);
        name.push(format!(".tmp-{}-{attempt}", std::process::id()));
        let candidate = parent.join(name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                temp_path = Some(candidate);
                temp_file = Some(file);
                break;
            }
            Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(ExportError::Io {
                    path: path.to_path_buf(),
                    source,
                });
            }
        }
    }
    let (Some(temp_path), Some(mut file)) = (temp_path, temp_file) else {
        return Err(ExportError::Io {
            path: path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "could not create a temporary output file",
            ),
        });
    };
    let result = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| {
            drop(file);
            fs::rename(&temp_path, path)
        });
    if let Err(source) = result {
        let _ = fs::remove_file(&temp_path);
        return Err(ExportError::Io {
            path: path.to_path_buf(),
            source,
        });
    }
    Ok(())
}

fn export_default(options: &ExportOptions, bytes: &[u8]) -> Result<PathBuf, ExportError> {
    let configured = options.output_dir.is_some();
    let directory = match &options.output_dir {
        Some(directory) => directory.clone(),
        None => resolve_default_output_dir()?.path,
    };
    ensure_directory(&directory, configured)?;

    let now = chrono::Local::now();
    let stem =
        options
            .naming
            .pattern
            .render(&now)
            .map_err(|error| ExportError::InvalidFilename {
                pattern: options.naming.pattern.as_str().to_owned(),
                reason: error.to_string(),
            })?;
    write_unique(&directory, &stem, options.naming.extension.as_str(), bytes)
}

fn ensure_directory(directory: &Path, configured: bool) -> Result<(), ExportError> {
    if let Ok(metadata) = fs::metadata(directory)
        && !metadata.is_dir()
    {
        return Err(ExportError::InvalidDirectory {
            path: directory.to_path_buf(),
            reason: "path exists and is not a directory".to_owned(),
        });
    }
    fs::create_dir_all(directory).map_err(|source| {
        if configured {
            ExportError::InvalidDirectory {
                path: directory.to_path_buf(),
                reason: source.to_string(),
            }
        } else {
            ExportError::CreateDirectory {
                path: directory.to_path_buf(),
                source,
            }
        }
    })
}

fn candidate_filename(stem: &str, extension: &str, attempt: u32) -> String {
    if attempt == 0 {
        format!("{stem}.{extension}")
    } else {
        format!("{stem}-{attempt:03}.{extension}")
    }
}

fn write_unique(
    directory: &Path,
    stem: &str,
    extension: &str,
    bytes: &[u8],
) -> Result<PathBuf, ExportError> {
    for attempt in 0..=MAX_COLLISION_SUFFIX {
        let path = directory.join(candidate_filename(stem, extension, attempt));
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

    Err(ExportError::NameExhausted {
        directory: directory.to_path_buf(),
        stem: stem.to_owned(),
        extension: extension.to_owned(),
        max: MAX_COLLISION_SUFFIX,
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use chrono::{FixedOffset, NaiveDate, TimeZone};
    use lugsnap_core::domain::{EncodedImage, FileExtension, FilenamePattern};

    use super::*;

    fn encoded(format: ImageFormat, bytes: &[u8]) -> EncodedImage {
        EncodedImage::new(format, bytes.to_vec()).expect("non-empty image")
    }

    fn ppm_2x1() -> EncodedImage {
        let mut bytes = b"P6\n2 1\n255\n".to_vec();
        bytes.extend_from_slice(&[255, 0, 0, 0, 255, 0]);
        encoded(ImageFormat::Ppm, &bytes)
    }

    fn fixed_naming(pattern: &str, extension: &str) -> FileNaming {
        FileNaming::new(
            FilenamePattern::parse(pattern).expect("pattern"),
            FileExtension::parse(extension).expect("extension"),
        )
    }

    fn exporter(directory: &Path, naming: FileNaming) -> FileExporter {
        FileExporter::with_options(ExportOptions {
            output_dir: Some(directory.to_path_buf()),
            naming,
        })
    }

    #[test]
    fn explicit_destination_is_written_verbatim_for_png() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("shot.png");
        let exporter = FileExporter::new();
        let image = encoded(ImageFormat::Png, b"png-data");
        let request = ExportRequest {
            image: &image,
            destination: Some(&path),
        };

        let written = exporter.export(&request).expect("export succeeds");

        assert_eq!(written, path);
        assert_eq!(fs::read(&written).expect("read file"), b"png-data");
    }

    #[test]
    fn ppm_input_is_converted_to_png_on_export() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("shot.png");
        let exporter = FileExporter::new();
        let image = ppm_2x1();

        exporter
            .export(&ExportRequest {
                image: &image,
                destination: Some(&path),
            })
            .expect("export succeeds");

        let written = fs::read(&path).expect("read png");
        assert!(written.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = crate::image::decode(&written).expect("valid png");
        assert_eq!(decoded.rgba(), &[255, 0, 0, 255, 0, 255, 0, 255]);
    }

    #[test]
    fn explicit_destination_overwrites_existing_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("shot.png");
        fs::write(&path, b"old").expect("write old data");
        let exporter = FileExporter::new();
        let image = encoded(ImageFormat::Png, b"new");

        exporter
            .export(&ExportRequest {
                image: &image,
                destination: Some(&path),
            })
            .expect("export succeeds");

        assert_eq!(fs::read(&path).expect("read"), b"new");
    }

    #[test]
    fn explicit_destination_reports_missing_parent() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("missing").join("shot.png");
        let exporter = FileExporter::new();
        let image = encoded(ImageFormat::Png, b"new");

        let error = exporter
            .export(&ExportRequest {
                image: &image,
                destination: Some(&path),
            })
            .expect_err("missing parent must fail");

        assert!(matches!(error, ExportError::Io { path: p, .. } if p == path));
    }

    #[test]
    fn configured_output_directory_is_created_and_used() {
        let dir = tempfile::tempdir().expect("temp dir");
        let output_dir = dir.path().join("nested").join("shots");
        let exporter = exporter(&output_dir, fixed_naming("shot", "png"));
        let image = encoded(ImageFormat::Png, b"png-data");

        let written = exporter
            .export(&ExportRequest {
                image: &image,
                destination: None,
            })
            .expect("export succeeds");
        assert_eq!(written.parent(), Some(output_dir.as_path()));
        assert_eq!(
            written.file_name().and_then(OsStr::to_str),
            Some("shot.png")
        );
        assert_eq!(fs::read(written).expect("read"), b"png-data");
    }

    #[test]
    fn configured_output_directory_rejects_non_directory_path() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"not a dir").expect("write");
        let exporter = FileExporter::with_output_dir(Some(path.clone()));
        let image = encoded(ImageFormat::Png, b"png-data");

        let error = exporter
            .export(&ExportRequest {
                image: &image,
                destination: None,
            })
            .expect_err("must fail");
        assert!(matches!(error, ExportError::InvalidDirectory { path: p, .. } if p == path));
    }

    #[test]
    fn default_filenames_use_chronological_pattern_and_collision_suffixes() {
        let dir = tempfile::tempdir().expect("temp dir");
        let exporter = exporter(dir.path(), fixed_naming("2026-12-18-03-22-45", "png"));
        let image = encoded(ImageFormat::Png, b"one");

        let first = exporter
            .export(&ExportRequest {
                image: &image,
                destination: None,
            })
            .expect("first");
        let second = exporter
            .export(&ExportRequest {
                image: &image,
                destination: None,
            })
            .expect("second");
        let third = exporter
            .export(&ExportRequest {
                image: &image,
                destination: None,
            })
            .expect("third");

        assert_eq!(
            first.file_name().and_then(OsStr::to_str),
            Some("2026-12-18-03-22-45.png")
        );
        assert_eq!(
            second.file_name().and_then(OsStr::to_str),
            Some("2026-12-18-03-22-45-001.png")
        );
        assert_eq!(
            third.file_name().and_then(OsStr::to_str),
            Some("2026-12-18-03-22-45-002.png")
        );
        assert_eq!(fs::read(&first).expect("first bytes"), b"one");
        assert_eq!(fs::read(&second).expect("second bytes"), b"one");
    }

    #[test]
    fn existing_target_is_never_overwritten_for_default_exports() {
        let dir = tempfile::tempdir().expect("temp dir");
        let existing = dir.path().join("fixed.png");
        fs::write(&existing, b"existing").expect("preexisting");
        let exporter = exporter(dir.path(), fixed_naming("fixed", "png"));
        let image = encoded(ImageFormat::Png, b"new");

        let written = exporter
            .export(&ExportRequest {
                image: &image,
                destination: None,
            })
            .expect("export");
        assert_eq!(
            written.file_name().and_then(OsStr::to_str),
            Some("fixed-001.png")
        );
        assert_eq!(
            fs::read(&existing).expect("existing unchanged"),
            b"existing"
        );
        assert_eq!(fs::read(&written).expect("new bytes"), b"new");
    }

    #[test]
    fn custom_pattern_and_extension_are_applied() {
        let dir = tempfile::tempdir().expect("temp dir");
        let exporter = exporter(dir.path(), fixed_naming("shot-%Y%m%d-%H%M%S", "PNG"));
        let image = encoded(ImageFormat::Png, b"data");

        let written = exporter
            .export(&ExportRequest {
                image: &image,
                destination: None,
            })
            .expect("export");
        let name = written
            .file_name()
            .and_then(OsStr::to_str)
            .expect("utf8 filename");
        assert!(name.starts_with("shot-"));
        assert!(name.ends_with(".PNG"));
        assert_eq!(name.len(), "shot-20261218-123456.PNG".len());
    }

    #[test]
    fn rendered_pattern_from_fixed_offset_matches_expected_order() {
        let naming = fixed_naming("%Y-%m-%d-%H-%M-%S", "png");
        let offset = FixedOffset::east_opt(0).expect("offset");
        let date = |hour: u32, minute: u32, second: u32| {
            offset
                .from_local_datetime(
                    &NaiveDate::from_ymd_opt(2026, 12, 18)
                        .expect("date")
                        .and_hms_opt(hour, minute, second)
                        .expect("time"),
                )
                .single()
                .expect("datetime")
        };
        let earlier = naming.filename_at(&date(3, 22, 45)).expect("filename");
        let later = naming.filename_at(&date(4, 1, 8)).expect("filename");
        assert_eq!(earlier, "2026-12-18-03-22-45.png");
        assert_eq!(later, "2026-12-18-04-01-08.png");
        assert!(earlier < later);
    }

    #[test]
    fn explicit_write_replaces_atomically_and_leaves_no_temp_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("edited.png");
        fs::write(&path, b"old").expect("seed existing");
        write_explicit(&path, b"new contents").expect("explicit write");
        assert_eq!(fs::read(&path).expect("read"), b"new contents");
        let entries: Vec<_> = fs::read_dir(dir.path())
            .expect("read dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(entries, [std::ffi::OsString::from("edited.png")]);
    }

    #[test]
    fn failed_explicit_write_cleans_up_temp_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let target = dir.path().join("target-dir");
        fs::create_dir(&target).expect("create target dir");
        let error = write_explicit(&target, b"bytes").expect_err("renaming over a dir fails");
        assert!(matches!(error, ExportError::Io { .. }));
        let entries: Vec<_> = fs::read_dir(dir.path())
            .expect("read dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(entries, [std::ffi::OsString::from("target-dir")]);
    }

    #[test]
    fn name_exhaustion_reports_error() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(dir.path().join("full.png"), b"x").expect("base");
        for attempt in 1..=MAX_COLLISION_SUFFIX {
            fs::write(dir.path().join(format!("full-{attempt:03}.png")), b"x").expect("suffix");
        }
        let error = write_unique(dir.path(), "full", "png", b"new").expect_err("exhausted");
        assert!(
            matches!(error, ExportError::NameExhausted { max, .. } if max == MAX_COLLISION_SUFFIX)
        );
    }
}
