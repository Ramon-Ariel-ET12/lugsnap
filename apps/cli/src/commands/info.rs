use lugsnap_platform_wayland::{WaylandSession, find_program};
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
    grim: ToolDto,
    slurp: ToolDto,
    #[serde(rename = "wl-copy")]
    wl_copy: ToolDto,
    tesseract: ToolDto,
}

#[derive(Debug, Serialize)]
struct ConfigDto {
    path: Option<String>,
    exists: bool,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct InfoOutput {
    command: &'static str,
    name: &'static str,
    version: &'static str,
    session: SessionDto,
    tools: ToolsDto,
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
        grim: ToolDto::find("grim"),
        slurp: ToolDto::find("slurp"),
        wl_copy: ToolDto::find("wl-copy"),
        tesseract: ToolDto::find("tesseract"),
    };

    let config = match lugsnap_config::load() {
        Ok(loaded) => ConfigDto {
            path: Some(loaded.path.to_string_lossy().into_owned()),
            exists: loaded.exists,
            error: None,
        },
        Err(error) => ConfigDto {
            path: None,
            exists: false,
            error: Some(error.to_string()),
        },
    };

    let output = InfoOutput {
        command: "info",
        name: "lugsnap",
        version: env!("CARGO_PKG_VERSION"),
        session,
        tools,
        config,
        default_capture: "region",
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

    println!("External tools:");
    print_tool("grim", &output.tools.grim);
    print_tool("slurp", &output.tools.slurp);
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
    println!("Default capture: interactive region");
}

fn print_tool(name: &str, tool: &ToolDto) {
    match (&tool.path, tool.available) {
        (Some(path), true) => println!("  {name}: {path}"),
        _ => println!("  {name}: not found"),
    }
}
