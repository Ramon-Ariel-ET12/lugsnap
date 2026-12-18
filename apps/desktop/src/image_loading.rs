//! Loads desktop editor input from an image path or standard input.

use std::path::Path;

use lugsnap_core::application::ImageError;
use lugsnap_core::domain::RasterImage;

use crate::args::Args;

/// Loads and decodes the requested image, returning pixels and display name.
pub fn load_input(args: &Args) -> Result<(RasterImage, String), ImageError> {
    let Some(path) = args.input_path() else {
        return Err(ImageError::EmptyInput);
    };
    if path == Path::new("-") {
        let raster = lugsnap_io::image::read_stdin_raster()?;
        let name = args.name.clone().unwrap_or_else(|| "stdin".to_owned());
        Ok((raster, name))
    } else {
        let raster = lugsnap_io::image::decode_file(path)?;
        let name = args.name.clone().unwrap_or_else(|| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string())
        });
        Ok((raster, name))
    }
}
