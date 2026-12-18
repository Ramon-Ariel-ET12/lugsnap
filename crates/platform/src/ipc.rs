//! Versioned Unix-socket protocol between the CLI launcher and the persistent
//! desktop editor process.
//!
//! Framing is explicit and bounded; the daemon socket lives in a per-user
//! directory (`$XDG_RUNTIME_DIR/lugsnap/`, mode 0700) with socket mode 0600.
//! No shell, temporary file, or JSON parser is required for image transfer.

use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use lugsnap_core::application::{EditorLaunchRequest, EditorOpenOptions};
use lugsnap_core::domain::{EditorTool, EncodedImage, ImageFormat};
use lugsnap_io::image::MAX_ENCODED_BYTES;

/// Environment variable overriding the editor daemon socket path.
pub const SOCKET_ENV: &str = "LUGSNAP_EDITOR_SOCKET";
/// Environment variable that disables daemon use (direct spawn fallback).
pub const DISABLE_ENV: &str = "LUGSNAP_NO_DAEMON";

const REQUEST_MAGIC: [u8; 8] = *b"LUGSNRQ1";
const RESPONSE_MAGIC: [u8; 8] = *b"LUGSNRS1";
const PROTOCOL_VERSION: u16 = 1;
const HEADER_LEN: usize = 28;
const RESPONSE_HEADER_LEN: usize = 16;
const MAX_NAME_BYTES: usize = 4096;
const MAX_OUTPUT_BYTES: usize = 65_536;
const MAX_TOOL_BYTES: usize = 32;
const MAX_RESPONSE_BYTES: usize = 65_536;

/// Default per-user socket path, if a usable runtime directory is configured.
pub fn default_socket_path() -> Option<PathBuf> {
    if let Some(override_path) = std::env::var_os(SOCKET_ENV) {
        let path = PathBuf::from(override_path);
        return path.is_absolute().then_some(path);
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    let runtime = PathBuf::from(runtime);
    if !runtime.is_absolute() {
        return None;
    }
    Some(runtime.join("lugsnap").join("editor.sock"))
}

/// Encodes a frame format byte for the wire protocol.
fn format_byte(format: ImageFormat) -> u8 {
    match format {
        ImageFormat::Png => 1,
        ImageFormat::Ppm => 2,
    }
}

fn parse_format(byte: u8) -> io::Result<ImageFormat> {
    match byte {
        1 => Ok(ImageFormat::Png),
        2 => Ok(ImageFormat::Ppm),
        other => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported IPC image format tag {other}"),
        )),
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn write_request_to<W: Write>(writer: &mut W, request: &EditorLaunchRequest) -> io::Result<()> {
    let name = request.name.as_bytes();
    let output = request
        .options
        .output
        .as_deref()
        .map(|path| path.as_os_str().as_bytes());
    let tool = request.options.initial_tool.as_str().as_bytes();
    let image = request.image.bytes();
    if name.len() > MAX_NAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "IPC name too long",
        ));
    }
    if output.is_some_and(|value| value.len() > MAX_OUTPUT_BYTES) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "IPC output path too long",
        ));
    }
    if tool.len() > MAX_TOOL_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "IPC tool name too long",
        ));
    }
    if image.is_empty() || image.len() > MAX_ENCODED_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "IPC image payload is empty or too large",
        ));
    }
    let mut header = [0u8; HEADER_LEN];
    header[..8].copy_from_slice(&REQUEST_MAGIC);
    header[8..10].copy_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    header[10] = format_byte(request.image.format());
    header[11] = u8::from(request.options.fullscreen);
    let name_len = u32::try_from(name.len()).map_err(|_| invalid("name length overflow"))?;
    let output_len = output
        .map(|value| u32::try_from(value.len()).map_err(|_| invalid("output path length overflow")))
        .transpose()?
        .unwrap_or(u32::MAX);
    let tool_len = u32::try_from(tool.len()).map_err(|_| invalid("tool length overflow"))?;
    let image_len = u32::try_from(image.len()).map_err(|_| invalid("image length overflow"))?;
    header[12..16].copy_from_slice(&name_len.to_le_bytes());
    header[16..20].copy_from_slice(&output_len.to_le_bytes());
    header[20..24].copy_from_slice(&tool_len.to_le_bytes());
    header[24..28].copy_from_slice(&image_len.to_le_bytes());
    writer.write_all(&header)?;
    writer.write_all(name)?;
    if let Some(output) = output {
        writer.write_all(output)?;
    }
    writer.write_all(tool)?;
    writer.write_all(image)?;
    writer.flush()
}

/// Writes one complete launch request to a connected stream.
pub fn write_request<W: Write>(writer: &mut W, request: &EditorLaunchRequest) -> io::Result<()> {
    write_request_to(writer, request)
}

fn read_exact_bounded<R: Read>(reader: &mut R, len: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0u8; len];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Reads and validates one launch request from a connected stream.
pub fn read_request<R: Read>(reader: &mut R) -> io::Result<EditorLaunchRequest> {
    let mut header = [0u8; HEADER_LEN];
    reader.read_exact(&mut header)?;
    if header[..8] != REQUEST_MAGIC {
        return Err(invalid("invalid editor IPC request magic"));
    }
    let version = u16::from_le_bytes([header[8], header[9]]);
    if version != PROTOCOL_VERSION {
        return Err(invalid(format!(
            "unsupported editor IPC protocol version {version} (expected {PROTOCOL_VERSION})"
        )));
    }
    let format = parse_format(header[10])?;
    let fullscreen = match header[11] {
        0 => false,
        1 => true,
        other => return Err(invalid(format!("invalid fullscreen flag {other}"))),
    };
    let name_len = u32::from_le_bytes([header[12], header[13], header[14], header[15]]) as usize;
    let output_len = u32::from_le_bytes([header[16], header[17], header[18], header[19]]);
    let tool_len = u32::from_le_bytes([header[20], header[21], header[22], header[23]]) as usize;
    let image_len = u32::from_le_bytes([header[24], header[25], header[26], header[27]]) as usize;
    if name_len > MAX_NAME_BYTES {
        return Err(invalid("editor IPC name exceeds limit"));
    }
    let output_bytes = if output_len == u32::MAX {
        None
    } else {
        let len = output_len as usize;
        if len > MAX_OUTPUT_BYTES {
            return Err(invalid("editor IPC output path exceeds limit"));
        }
        Some(len)
    };
    if tool_len == 0 || tool_len > MAX_TOOL_BYTES {
        return Err(invalid("editor IPC tool name has invalid length"));
    }
    if image_len == 0 || image_len > MAX_ENCODED_BYTES {
        return Err(invalid("editor IPC image payload is empty or too large"));
    }
    let name_bytes = read_exact_bounded(reader, name_len)?;
    let output = match output_bytes {
        Some(len) => Some(PathBuf::from(std::ffi::OsString::from_vec(
            read_exact_bounded(reader, len)?,
        ))),
        None => None,
    };
    let tool_bytes = read_exact_bounded(reader, tool_len)?;
    let image_bytes = read_exact_bounded(reader, image_len)?;
    let name =
        String::from_utf8(name_bytes).map_err(|_| invalid("editor IPC name is not valid UTF-8"))?;
    let tool_text = std::str::from_utf8(&tool_bytes)
        .map_err(|_| invalid("editor IPC tool name is not valid UTF-8"))?;
    let initial_tool = tool_text
        .parse::<EditorTool>()
        .map_err(|error| invalid(format!("invalid editor IPC tool `{tool_text}`: {error}")))?;
    let image = EncodedImage::new(format, image_bytes)
        .map_err(|error| invalid(format!("invalid editor IPC image: {error}")))?;
    Ok(EditorLaunchRequest {
        image,
        name,
        options: EditorOpenOptions {
            output,
            fullscreen,
            initial_tool,
        },
    })
}

/// One response from daemon to launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpcResponse {
    /// Whether the editor session completed without transport/setup error.
    pub ok: bool,
    /// Human-readable diagnostic or status message.
    pub message: String,
}

impl IpcResponse {
    /// Successful completion.
    pub fn ok() -> Self {
        Self {
            ok: true,
            message: String::new(),
        }
    }

    /// Error response.
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: message.into(),
        }
    }
}

/// Writes one response frame.
pub fn write_response<W: Write>(writer: &mut W, response: &IpcResponse) -> io::Result<()> {
    let message = response.message.as_bytes();
    if message.len() > MAX_RESPONSE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "IPC response message too long",
        ));
    }
    let mut header = [0u8; RESPONSE_HEADER_LEN];
    header[..8].copy_from_slice(&RESPONSE_MAGIC);
    header[8] = u8::from(!response.ok);
    header[9..12].fill(0);
    header[12..16].copy_from_slice(
        &u32::try_from(message.len())
            .map_err(|_| invalid("response length overflow"))?
            .to_le_bytes(),
    );
    writer.write_all(&header)?;
    writer.write_all(message)?;
    writer.flush()
}

/// Reads and validates one response frame.
pub fn read_response<R: Read>(reader: &mut R) -> io::Result<IpcResponse> {
    let mut header = [0u8; RESPONSE_HEADER_LEN];
    reader.read_exact(&mut header)?;
    if header[..8] != RESPONSE_MAGIC {
        return Err(invalid("invalid editor IPC response magic"));
    }
    let ok = match header[8] {
        0 => true,
        1 => false,
        other => {
            return Err(invalid(format!(
                "invalid editor IPC response status {other}"
            )));
        }
    };
    let len = u32::from_le_bytes([header[12], header[13], header[14], header[15]]) as usize;
    if len > MAX_RESPONSE_BYTES {
        return Err(invalid("editor IPC response exceeds limit"));
    }
    let message = String::from_utf8(read_exact_bounded(reader, len)?)
        .map_err(|_| invalid("editor IPC response message is not valid UTF-8"))?;
    Ok(IpcResponse { ok, message })
}

/// Ensures the parent directory for `socket` exists with user-only access.
pub fn prepare_socket_directory(socket: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let Some(parent) = socket.parent() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "socket path has no parent directory",
        ));
    };
    let existed = parent.exists();
    std::fs::create_dir_all(parent)?;
    let is_runtime_lugsnap_dir = parent
        .file_name()
        .is_some_and(|name| name == std::ffi::OsStr::new("lugsnap"));
    if !existed || is_runtime_lugsnap_dir {
        std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(image_format: ImageFormat, output: Option<&str>) -> EditorLaunchRequest {
        EditorLaunchRequest {
            image: EncodedImage::new(image_format, b"image-payload".to_vec()).expect("image"),
            name: "Screenshot".to_owned(),
            options: EditorOpenOptions {
                output: output.map(PathBuf::from),
                fullscreen: true,
                initial_tool: EditorTool::Crop,
            },
        }
    }

    #[test]
    fn request_roundtrip_preserves_all_fields() {
        for (format, output) in [
            (ImageFormat::Png, Some("/tmp/out.png")),
            (ImageFormat::Ppm, None),
        ] {
            let original = request(format, output);
            let mut bytes = Vec::new();
            write_request(&mut bytes, &original).expect("write request");
            let decoded = read_request(&mut bytes.as_slice()).expect("read request");
            assert_eq!(decoded, original);
        }
    }

    #[test]
    fn response_roundtrip_supports_ok_and_error() {
        for response in [IpcResponse::ok(), IpcResponse::error("editor busy")] {
            let mut bytes = Vec::new();
            write_response(&mut bytes, &response).expect("write response");
            assert_eq!(
                read_response(&mut bytes.as_slice()).expect("read response"),
                response
            );
        }
    }

    #[test]
    fn malformed_magic_version_and_oversized_frames_are_rejected() {
        let mut bytes = Vec::new();
        write_request_to(&mut bytes, &request(ImageFormat::Png, None)).expect("write");
        let mut bad_magic = bytes.clone();
        bad_magic[0] ^= 0xff;
        assert_eq!(
            read_request(&mut bad_magic.as_slice())
                .expect_err("magic must fail")
                .kind(),
            io::ErrorKind::InvalidData
        );
        let mut bad_version = bytes.clone();
        bad_version[8..10].copy_from_slice(&99u16.to_le_bytes());
        assert_eq!(
            read_request(&mut bad_version.as_slice())
                .expect_err("version must fail")
                .kind(),
            io::ErrorKind::InvalidData
        );
        let mut huge_image = bytes.clone();
        huge_image[24..28].copy_from_slice(&(u32::MAX).to_le_bytes());
        assert_eq!(
            read_request(&mut huge_image.as_slice())
                .expect_err("oversized image must fail")
                .kind(),
            io::ErrorKind::InvalidData
        );
        let mut trailing_response = Vec::new();
        write_response(&mut trailing_response, &IpcResponse::ok()).expect("write");
        trailing_response[12..16].copy_from_slice(&(u32::MAX).to_le_bytes());
        assert_eq!(
            read_response(&mut trailing_response.as_slice())
                .expect_err("oversized response must fail")
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn output_paths_may_be_non_utf8() {
        let mut request = request(ImageFormat::Png, None);
        request.options.output = Some(PathBuf::from(std::ffi::OsString::from_vec(
            b"/tmp/\xffshot.png".to_vec(),
        )));
        let mut bytes = Vec::new();
        write_request(&mut bytes, &request).expect("write");
        let decoded = read_request(&mut bytes.as_slice()).expect("read");
        assert_eq!(decoded.options.output, request.options.output);
    }

    #[test]
    fn empty_tool_name_is_rejected() {
        let original = request(ImageFormat::Png, None);
        let mut bytes = Vec::new();
        write_request(&mut bytes, &original).expect("write");
        // Rewrite tool_len to zero.
        bytes[20..24].copy_from_slice(&0u32.to_le_bytes());
        assert!(read_request(&mut bytes.as_slice()).is_err());
    }
}
