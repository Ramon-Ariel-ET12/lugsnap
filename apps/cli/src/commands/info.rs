use lugsnap_platform::capture::{CaptureProbe, OutputSummary, WaylandCapture};
use lugsnap_platform::wayland::{WaylandSession, find_program};
use serde::Serialize;

use crate::error::CliError;
use crate::output::print_json;

#[derive(Debug, Serialize)]
struct SessionDto {
    wayland: bool,
    display: Option<String>,
    reason: Option<String>,
}

#[derive(Debug, Serialize)]
struct ToolDto {
    available: bool,
    path: Option<String>,
}

impl ToolDto {
    fn find(program: &str) -> Self {
        match find_program(program) {
            Some(path) => Self {
                available: true,
                path: Some(path.to_string_lossy().into_owned()),
            },
            None => Self {
                available: false,
                path: None,
            },
        }
    }
}

#[derive(Debug, Serialize)]
struct ToolsDto {
    #[serde(rename = "wl-copy")]
    wl_copy: ToolDto,
    tesseract: ToolDto,
}

#[derive(Debug, Serialize)]
struct OutputDto {
    name: String,
    logical_x: i32,
    logical_y: i32,
    logical_width: i32,
    logical_height: i32,
    capture_width: u32,
    capture_height: u32,
    scale: i32,
    transform: String,
}

impl From<OutputSummary> for OutputDto {
    fn from(output: OutputSummary) -> Self {
        Self {
            name: output.name,
            logical_x: output.logical_x,
            logical_y: output.logical_y,
            logical_width: output.logical_width,
            logical_height: output.logical_height,
            capture_width: output.capture_width,
            capture_height: output.capture_height,
            scale: output.scale,
            transform: output.transform,
        }
    }
}

#[derive(Debug, Serialize)]
struct NativeCaptureDto {
    available: bool,
    protocol: Option<String>,
    outputs: Vec<OutputDto>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct ConfigDto {
    path: Option<String>,
    exists: bool,
    system_path: Option<String>,
    system_exists: bool,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct InfoOutput {
    command: &'static str,
    name: &'static str,
    version: &'static str,
    session: SessionDto,
    tools: ToolsDto,
    native_capture: NativeCaptureDto,
    config: ConfigDto,
    default_capture: &'static str,
}

/// Executes `lugsnap info`.
pub fn run(json: bool) -> Result<(), CliError> {
    let session = match WaylandSession::detect() {
        Ok(session) => SessionDto {
            wayland: true,
            display: Some(session.display().to_owned()),
            reason: None,
        },
        Err(error) => SessionDto {
            wayland: false,
            display: None,
            reason: Some(error.to_string()),
        },
    };

    let tools = ToolsDto {
        wl_copy: ToolDto::find("wl-copy"),
        tesseract: ToolDto::find("tesseract"),
    };

    let native_capture = if session.wayland {
        match WaylandCapture::probe() {
            Ok(CaptureProbe { protocol, outputs }) => NativeCaptureDto {
                available: true,
                protocol: Some(protocol),
                outputs: outputs.into_iter().map(OutputDto::from).collect(),
                error: None,
            },
            Err(error) => NativeCaptureDto {
                available: false,
                protocol: None,
                outputs: Vec::new(),
                error: Some(error.to_string()),
            },
        }
    } else {
        NativeCaptureDto {
            available: false,
            protocol: None,
            outputs: Vec::new(),
            error: Some("not running in a Wayland session".to_owned()),
        }
    };

    let config = match lugsnap_io::config::load() {
        Ok(loaded) => ConfigDto {
            path: Some(loaded.path.to_string_lossy().into_owned()),
            exists: loaded.exists,
            system_path: loaded
                .system_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            system_exists: loaded.system_exists,
            error: None,
        },
        Err(error) => ConfigDto {
            path: None,
            exists: false,
            system_path: None,
            system_exists: false,
            error: Some(error.to_string()),
        },
    };

    let output = InfoOutput {
        command: "info",
        name: "lugsnap",
        version: env!("CARGO_PKG_VERSION"),
        session,
        tools,
        native_capture,
        config,
        default_capture: "desktop",
    };

    if json {
        return print_json(&output);
    }

    render_human(&output);
    Ok(())
}

fn render_human(output: &InfoOutput) {
    println!("{} {}", output.name, output.version);

    match output.session.wayland {
        true => println!(
            "Wayland session: yes ({})",
            output.session.display.as_deref().unwrap_or("unknown")
        ),
        false => println!(
            "Wayland session: unavailable ({})",
            output.session.reason.as_deref().unwrap_or("unknown reason")
        ),
    }

    match output.native_capture.available {
        true => {
            println!(
                "Native capture: available ({})",
                output
                    .native_capture
                    .protocol
                    .as_deref()
                    .unwrap_or("unknown")
            );
            println!("Outputs: {}", output.native_capture.outputs.len());
            for output in &output.native_capture.outputs {
                println!(
                    "  {}: logical {},{} {}x{} ({}x{} px, scale {}, transform {})",
                    output.name,
                    output.logical_x,
                    output.logical_y,
                    output.logical_width,
                    output.logical_height,
                    output.capture_width,
                    output.capture_height,
                    output.scale,
                    output.transform
                );
            }
        }
        false => println!(
            "Native capture: unavailable ({})",
            output
                .native_capture
                .error
                .as_deref()
                .unwrap_or("unknown reason")
        ),
    }

    println!("External tools:");
    print_tool("wl-copy", &output.tools.wl_copy);
    print_tool("tesseract", &output.tools.tesseract);

    match &output.config.path {
        Some(path) => println!(
            "Config: {path} ({})",
            if output.config.exists {
                "exists"
            } else {
                "not found; defaults apply"
            }
        ),
        None => println!(
            "Config: unavailable ({})",
            output.config.error.as_deref().unwrap_or("unknown reason")
        ),
    }
    if let Some(path) = &output.config.system_path {
        println!(
            "System config: {path} ({})",
            if output.config.system_exists {
                "exists"
            } else {
                "not found"
            }
        );
    }
    println!("Default capture: whole desktop (all outputs composed in layout)");
}

fn print_tool(name: &str, tool: &ToolDto) {
    match (&tool.path, tool.available) {
        (Some(path), true) => println!("  {name}: {path}"),
        _ => println!("  {name}: not found"),
    }
}
