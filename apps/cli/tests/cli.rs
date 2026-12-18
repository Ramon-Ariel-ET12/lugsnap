use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

const ONE_PIXEL_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x60, 0x60, 0x60,
    0x00, 0x00, 0x00, 0x05, 0x00, 0x01, 0xa5, 0xf6, 0x45, 0x40, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn ppm_2x1() -> Vec<u8> {
    let mut bytes = b"P6\n2 1\n255\n".to_vec();
    bytes.extend_from_slice(&[255, 0, 0, 0, 255, 0]);
    bytes
}

struct Sandbox {
    _dir: tempfile::TempDir,
    root: PathBuf,
    bin_dir: PathBuf,
    home: PathBuf,
    config_home: PathBuf,
    system_config_home: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().to_path_buf();
        let bin_dir = root.join("bin");
        let home = root.join("home");
        let config_home = root.join("config");
        let system_config_home = root.join("system-config");
        let pictures = root.join("pictures");
        for directory in [
            &bin_dir,
            &home,
            &config_home,
            &system_config_home,
            &pictures,
        ] {
            fs::create_dir_all(directory).expect("create sandbox dir");
        }
        fs::write(
            config_home.join("user-dirs.dirs"),
            format!("XDG_PICTURES_DIR=\"{}\"\n", pictures.display()),
        )
        .expect("write user-dirs.dirs");
        Self {
            _dir: dir,
            root,
            bin_dir,
            home,
            config_home,
            system_config_home,
        }
    }

    fn script(&self, name: &str, body: &str) -> PathBuf {
        let path = self.bin_dir.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write fake script");
        let mut permissions = fs::metadata(&path).expect("metadata").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&path, permissions).expect("chmod fake script");
        path
    }

    fn write_config(&self, contents: &str) -> PathBuf {
        let directory = self.config_home.join("lugsnap");
        fs::create_dir_all(&directory).expect("create config dir");
        let path = directory.join("config.toml");
        fs::write(&path, contents).expect("write config");
        path
    }

    fn write_system_config(&self, contents: &str) -> PathBuf {
        let directory = self.system_config_home.join("lugsnap");
        fs::create_dir_all(&directory).expect("create system config dir");
        let path = directory.join("config.toml");
        fs::write(&path, contents).expect("write system config");
        path
    }

    fn write_file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&path, bytes).expect("write fixture");
        path
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lugsnap"));
        command
            .args(args)
            .env("PATH", &self.bin_dir)
            .env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", &self.config_home)
            .env("XDG_CONFIG_DIRS", &self.system_config_home)
            .env("WAYLAND_DISPLAY", "wayland-test")
            .env("XDG_SESSION_TYPE", "wayland")
            .env("LUGSNAP_NO_DAEMON", "1")
            .env_remove("RUST_LOG");
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("run lugsnap")
    }

    fn run_with_stdin(&self, args: &[&str], stdin: &[u8]) -> Output {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn lugsnap");
        child
            .stdin
            .take()
            .expect("stdin piped")
            .write_all(stdin)
            .expect("write stdin");
        child.wait_with_output().expect("wait lugsnap")
    }

    fn fake_desktop(&self) -> DesktopRecorder {
        let args_path = self.root.join("desktop-args.txt");
        let stdin_path = self.root.join("desktop-stdin.bin");
        let body = format!(
            "printf '%s\\n' \"$@\" > '{}'\n/bin/cat > '{}'",
            args_path.display(),
            stdin_path.display()
        );
        self.script("lugsnap-desktop", &body);
        DesktopRecorder {
            args_path,
            stdin_path,
        }
    }

    fn fake_tesseract(&self, tsv: &str) {
        self.fake_tesseract_with_languages(&["eng", "deu", "spa", "osd"], tsv);
    }

    fn fake_tesseract_with_languages(&self, languages: &[&str], tsv: &str) {
        let args_path = self.root.join("tess-args.txt");
        let lines: Vec<String> = tsv
            .lines()
            .map(|line| format!("'{}'", line.replace('\'', "'\\''")))
            .collect();
        let mut language_lines = format!(
            "List of available languages in \\\"/tmp/tessdata\\\" ({}):",
            languages.len()
        );
        for language in languages {
            language_lines.push('\n');
            language_lines.push_str(language);
        }
        let body = format!(
            "if [ \"$1\" = \"--list-langs\" ]; then\n  printf '%s\\n' \"{}\"\n  exit 0\nfi\nprintf '%s\\n' \"$@\" > '{}'\nprintf '%s\\n' {}",
            language_lines,
            args_path.display(),
            lines.join(" ")
        );
        self.script("tesseract", &body);
    }
}

fn hocr_fixture() -> &'static str {
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<html><body><div class='ocr_page' title='bbox 0 0 100 50'><div class='ocr_carea' title='bbox 0 0 100 50'><span class='ocr_line' title='bbox 0 0 100 50'><span class='ocrx_word' title='bbox 0 0 50 10; x_wconf 90'><span class='ocrx_cinfo' title='x_bboxes 0 0 5 10; x_conf 99'>H</span><span class='ocrx_cinfo' title='x_bboxes 6 0 50 10; x_conf 98'>ello</span></span></span></div></div></body></html>"
}

struct DesktopRecorder {
    args_path: PathBuf,
    stdin_path: PathBuf,
}

impl DesktopRecorder {
    fn args(&self) -> Vec<String> {
        fs::read_to_string(&self.args_path)
            .expect("desktop args recorded")
            .lines()
            .map(ToOwned::to_owned)
            .collect()
    }

    fn stdin(&self) -> Vec<u8> {
        fs::read(&self.stdin_path).expect("desktop stdin recorded")
    }
}

fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json_stdout(output: &Output) -> Value {
    serde_json::from_str(&stdout_text(output)).expect("json stdout")
}

#[test]
fn root_no_args_shows_help_and_primary_examples_without_grim_or_slurp() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&[]);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout_text(&output);
    assert!(text.contains("lugsnap capture"));
    assert!(text.contains("lugsnap open screenshot.png"));
    assert!(text.contains("lugsnap capture --no-edit"));
    assert!(text.contains("lugsnap capture --monitor DP-1"));
    assert!(text.contains("lugsnap config show"));
    assert!(!text.contains("grim"));
    assert!(!text.contains("slurp"));
    assert!(!text.contains("--region"));
}

#[test]
fn capture_help_describes_native_workflow_and_rejects_removed_flags() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["capture", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout_text(&output);
    assert!(text.contains("--monitor"));
    assert!(text.contains("--no-edit"));
    assert!(!text.contains("grim"));
    assert!(!text.contains("slurp"));
    assert!(!text.contains("--region"));
    assert!(!text.contains("--screen"));

    for args in [
        vec!["capture", "--region"],
        vec!["capture", "-r"],
        vec!["capture", "--screen"],
        vec!["capture", "-s"],
        vec!["capture", "--no-edit", "--windowed"],
        vec!["capture", "--fullscreen", "--windowed"],
        vec!["-i", "screenshot.png"],
    ] {
        let output = sandbox.run(&args);
        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
    }
}

#[test]
fn capture_without_wayland_fails_with_exit_three_and_json_error() {
    let sandbox = Sandbox::new();
    let output = sandbox
        .command(&["--json", "capture"])
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(3));
    let stderr = stderr_text(&output);
    let value: Value = serde_json::from_str(&stderr).expect("json error");
    assert_eq!(value["error"]["kind"], "unsupported_session");
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("WAYLAND_DISPLAY")
    );
}

#[test]
fn json_usage_errors_remain_plain_clap_text() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["--json", "capture", "--windowed", "--fullscreen"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stdout_text(&output).is_empty());
    let stderr = stderr_text(&output);
    assert!(stderr.contains("error:"));
    assert!(!stderr.trim_start().starts_with('{'));
}

#[test]
fn open_file_launches_desktop_with_default_fullscreen_and_output() {
    let sandbox = Sandbox::new();
    let recorder = sandbox.fake_desktop();
    let image = sandbox.write_file("shot.png", ONE_PIXEL_PNG);

    let output = sandbox.run(&[
        "--json",
        "open",
        image.to_str().expect("utf8"),
        "-o",
        "/tmp/edited.png",
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let value = json_stdout(&output);
    assert_eq!(value["command"], "open");
    assert_eq!(value["source"], "file");
    assert_eq!(value["fullscreen"], true);
    assert_eq!(value["initial_tool"], "select");
    assert_eq!(value["output"], "/tmp/edited.png");
    assert_eq!(value.get("enter_action"), None);

    let args = recorder.args();
    assert!(args.windows(2).any(|pair| pair == ["--input", "-"]));
    assert!(args.contains(&"--fullscreen".to_owned()));
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--initial-tool", "select"])
    );
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--output", "/tmp/edited.png"])
    );
    assert_eq!(recorder.stdin(), ONE_PIXEL_PNG);
}

#[test]
fn json_open_desktop_stderr_is_captured_into_structured_error() {
    let sandbox = Sandbox::new();
    sandbox.script("lugsnap-desktop", "echo 'desktop boom' >&2\nexit 1");
    let image = sandbox.write_file("shot.png", ONE_PIXEL_PNG);

    let output = sandbox.run(&["--json", "open", image.to_str().expect("utf8")]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stdout_text(&output).is_empty());
    let stderr = stderr_text(&output);
    let value: Value = serde_json::from_str(&stderr).expect("stderr must be pure JSON");
    let message = value["error"]["message"].as_str().unwrap_or("");
    assert!(message.contains("desktop boom"), "{message}");
    assert_eq!(value["error"]["kind"], "application_error");
}

#[test]
fn open_windowed_overrides_config_fullscreen_and_initial_tool() {
    let sandbox = Sandbox::new();
    let recorder = sandbox.fake_desktop();
    sandbox.write_config(
        r#"
version = 1
[desktop]
start_fullscreen = true
[editor]
default_tool = "arrow"
"#,
    );
    let image = sandbox.write_file("shot.png", ONE_PIXEL_PNG);

    let output = sandbox.run(&[
        "--json",
        "open",
        image.to_str().expect("utf8"),
        "--windowed",
        "--initial-tool",
        "crop",
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let value = json_stdout(&output);
    assert_eq!(value["fullscreen"], false);
    assert_eq!(value["initial_tool"], "crop");
    let args = recorder.args();
    assert!(args.contains(&"--windowed".to_owned()));
    assert!(!args.contains(&"--fullscreen".to_owned()));
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--initial-tool", "crop"])
    );
}

#[test]
fn open_uses_config_defaults_for_window_mode_and_tool() {
    let sandbox = Sandbox::new();
    let recorder = sandbox.fake_desktop();
    sandbox.write_config(
        r#"
version = 1
[desktop]
start_fullscreen = false
[editor]
default_tool = "blur"
"#,
    );
    let image = sandbox.write_file("shot.png", ONE_PIXEL_PNG);

    let output = sandbox.run(&["--json", "open", image.to_str().expect("utf8")]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let value = json_stdout(&output);
    assert_eq!(value["fullscreen"], false);
    assert_eq!(value["initial_tool"], "blur");
    let args = recorder.args();
    assert!(args.contains(&"--windowed".to_owned()));
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--initial-tool", "blur"])
    );
}

#[test]
fn open_stdin_supports_png_and_ppm_without_temporary_files() {
    let sandbox = Sandbox::new();
    let recorder = sandbox.fake_desktop();

    let png = ONE_PIXEL_PNG.to_vec();
    let output = sandbox.run_with_stdin(&["--json", "open", "-"], &png);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let value = json_stdout(&output);
    assert_eq!(value["source"], "stdin");
    assert_eq!(value["name"], "stdin");
    assert_eq!(recorder.stdin(), png);
    let args = recorder.args();
    assert!(args.windows(2).any(|pair| pair == ["--name", "stdin"]));

    let ppm = ppm_2x1();
    let output = sandbox.run_with_stdin(&["open", "-"], &ppm);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    assert_eq!(recorder.stdin(), ppm);
}

#[test]
fn open_rejects_missing_empty_and_invalid_inputs() {
    let sandbox = Sandbox::new();
    sandbox.fake_desktop();
    let missing = sandbox.root.join("missing.png");
    let output = sandbox.run(&["open", missing.to_str().expect("utf8")]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr_text(&output).contains("does not exist"));

    let output = sandbox.run_with_stdin(&["--json", "open", "-"], b"");
    assert_eq!(output.status.code(), Some(1));
    let error: Value = serde_json::from_str(&stderr_text(&output)).expect("json error");
    assert_eq!(error["error"]["kind"], "application_error");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("no image data")
    );

    let output = sandbox.run_with_stdin(&["open", "-"], b"not an image");
    assert_eq!(output.status.code(), Some(1));
    let stderr = stderr_text(&output);
    assert!(stderr.contains("failed to decode") || stderr.contains("unsupported image format"));
}

#[test]
fn open_reports_broken_config_with_clear_error() {
    let sandbox = Sandbox::new();
    sandbox.fake_desktop();
    sandbox.write_config("version = 1\n[editor]\ndefault_tool = \"laser\"\n");
    let image = sandbox.write_file("shot.png", ONE_PIXEL_PNG);
    let output = sandbox.run(&["open", image.to_str().expect("utf8")]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr_text(&output).contains("default_tool"));
}

#[test]
fn config_show_reflects_defaults_and_custom_values() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["--json", "config", "show"]);
    assert_eq!(output.status.code(), Some(0));
    let value = json_stdout(&output);
    assert_eq!(value["config"]["version"], 1);
    assert_eq!(value["config"]["capture"]["include_cursor"], true);
    assert_eq!(value["config"]["capture"]["capture_all_outputs"], true);
    assert_eq!(value["config"]["editor"]["default_tool"], "select");
    assert_eq!(
        value["config"]["files"]["filename_pattern"],
        "%Y-%m-%d-%H-%M-%S"
    );
    assert_eq!(value["config"]["files"]["extension"], "png");
    assert_eq!(value["config"]["ocr"]["languages"][0], "eng");
    assert_eq!(value["config"]["ui"]["theme"], "system");
    assert_eq!(value["config"]["editor"]["shortcuts"]["detect_text"], "O");

    sandbox.write_config(
        r#"
version = 1
[desktop]
start_fullscreen = false
[capture]
include_cursor = false
capture_all_outputs = false
preferred_output = "HDMI-A-1"
[paths]
output_dir = "/tmp/lugsnap-out"
[files]
filename_pattern = "shot-%Y%m%d-%H%M%S"
extension = "PNG"
[editor]
default_tool = "pixelate"
show_toolbar = false
fit_image_on_open = false
confirm_before_discarding = false
[editor.shortcuts]
crop = "X"
select = "V"
detect_text = "G"
text = "T"
rectangle = "R"
ellipse = "C"
arrow = "A"
line = "L"
freehand = "D"
blur = "B"
pixelate = "P"
undo = "Ctrl+Z"
redo = "Ctrl+Shift+Z"
save = "Ctrl+S"
copy = "Ctrl+C"
delete = "Delete"
escape = "Escape"
zoom_in = "+"
zoom_out = "-"
fit = "0"
[ocr]
enabled = false
engine = "tesseract"
languages = ["eng", "spa"]
[ui]
theme = "light"
"#,
    );
    let output = sandbox.run(&["config", "show"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let text = stdout_text(&output);
    assert!(text.contains("Desktop fullscreen: no"));
    assert!(text.contains("Capture cursor: no"));
    assert!(text.contains("Preferred output: HDMI-A-1"));
    assert!(text.contains("Output directory: /tmp/lugsnap-out"));
    assert!(text.contains("Filename pattern: shot-%Y%m%d-%H%M%S"));
    assert!(text.contains("File extension: PNG"));
    assert!(text.contains("Editor default tool: pixelate"));
    assert!(text.contains("OCR languages: eng+spa"));
    assert!(text.contains("UI theme: light"));
    assert!(text.contains("detect_text = G"));
}

#[test]
fn config_show_merges_system_and_user_layers_and_falls_back_after_user_deletion() {
    let sandbox = Sandbox::new();
    let system = sandbox.write_system_config(
        r#"
version = 1
[desktop]
start_fullscreen = false
[editor]
default_tool = "crop"
[ocr]
languages = ["eng", "spa"]
[ui]
theme = "dark"
[paths]
output_dir = "/system/shots"
"#,
    );
    let user = sandbox.write_config(
        r#"
version = 1
[desktop]
start_fullscreen = true
[paths]
output_dir = ""
"#,
    );

    let output = sandbox.run(&["--json", "config", "show"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let value = json_stdout(&output);
    assert_eq!(value["path"], user.to_string_lossy().as_ref());
    assert_eq!(value["exists"], true);
    assert_eq!(value["system_path"], system.to_string_lossy().as_ref());
    assert_eq!(value["system_exists"], true);
    assert_eq!(value["config"]["desktop"]["start_fullscreen"], true);
    assert_eq!(value["config"]["editor"]["default_tool"], "crop");
    assert_eq!(
        value["config"]["ocr"]["languages"],
        serde_json::json!(["eng", "spa"])
    );
    assert_eq!(value["config"]["ui"]["theme"], "dark");
    assert_eq!(value["config"]["paths"]["output_dir"], Value::Null);

    fs::remove_file(&user).expect("delete user config");
    let output = sandbox.run(&["config", "show"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let text = stdout_text(&output);
    assert!(text.contains("Exists: no"), "{text}");
    assert!(text.contains("System exists: yes"), "{text}");
    assert!(text.contains("Desktop fullscreen: no"), "{text}");
    assert!(text.contains("Editor default tool: crop"), "{text}");
    assert!(text.contains("Output directory: /system/shots"), "{text}");
}

#[test]
fn config_show_respects_xdg_config_home_and_xdg_config_dirs_search() {
    let sandbox = Sandbox::new();
    let first = sandbox.root.join("xdg-first");
    let second = sandbox.root.join("xdg-second");
    for dir in [&first, &second] {
        fs::create_dir_all(dir.join("lugsnap")).expect("create xdg dir");
    }
    fs::write(
        first.join("lugsnap/config.toml"),
        "version = 1\n[ui]\ntheme = \"dark\"\n",
    )
    .expect("first config");
    fs::write(
        second.join("lugsnap/config.toml"),
        "version = 1\n[ui]\ntheme = \"light\"\n",
    )
    .expect("second config");

    let dirs = format!("relative:{}", first.display());
    let home_config = sandbox.home.join(".config/lugsnap/config.toml");
    fs::create_dir_all(home_config.parent().expect("parent")).expect("home config dir");
    fs::write(&home_config, "version = 1\n[ui]\ntheme = \"light\"\n").expect("home config");
    let output = sandbox
        .command(&["--json", "config", "show"])
        .env_remove("XDG_CONFIG_HOME")
        .env("XDG_CONFIG_DIRS", &dirs)
        .output()
        .expect("run config show");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let value = json_stdout(&output);
    assert_eq!(value["path"], home_config.to_string_lossy().as_ref());
    assert_eq!(
        value["config"]["ui"]["theme"], "light",
        "user overrides system"
    );
    fs::remove_file(&home_config).expect("remove home config");

    let output = sandbox
        .command(&["--json", "config", "show"])
        .env_remove("XDG_CONFIG_HOME")
        .env("XDG_CONFIG_DIRS", &dirs)
        .output()
        .expect("run config show without user config");
    assert_eq!(output.status.code(), Some(0));
    let value = json_stdout(&output);
    assert_eq!(
        value["system_path"],
        first.join("lugsnap/config.toml").to_string_lossy().as_ref()
    );
    assert_eq!(value["config"]["ui"]["theme"], "dark");

    let second_only = format!("{}:{}", second.display(), first.display());
    let output = sandbox
        .command(&["--json", "config", "show"])
        .env_remove("XDG_CONFIG_HOME")
        .env("XDG_CONFIG_DIRS", &second_only)
        .output()
        .expect("run config show second");
    assert_eq!(output.status.code(), Some(0));
    let value = json_stdout(&output);
    assert_eq!(value["config"]["ui"]["theme"], "light");
}

#[test]
fn config_show_rejects_shortcut_conflicts() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        r#"
version = 1
[editor.shortcuts]
select = "V"
crop = "v"
"#,
    );
    let output = sandbox.run(&["config", "show"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr_text(&output).contains("conflict"));
}

#[test]
fn ocr_uses_config_languages_and_cli_override_without_loading_config_for_override() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        r#"
version = 1
[ocr]
languages = ["eng", "deu"]
"#,
    );
    let image = sandbox.write_file("note.png", b"fixture");
    sandbox.fake_tesseract(hocr_fixture());

    let output = sandbox.run(&["--json", "ocr", image.to_str().expect("utf8")]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let value = json_stdout(&output);
    assert_eq!(value["language"], "eng+deu");
    assert_eq!(value["text"], "Hello");

    sandbox.write_config("version = 99\n");
    let output = sandbox.run(&[
        "--json",
        "ocr",
        image.to_str().expect("utf8"),
        "--language",
        "spa",
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let value = json_stdout(&output);
    assert_eq!(value["language"], "spa");
}

#[test]
fn ocr_missing_input_and_missing_tesseract_have_documented_exit_codes() {
    let sandbox = Sandbox::new();
    let missing = sandbox.root.join("missing.png");
    let output = sandbox.run(&["ocr", missing.to_str().expect("utf8"), "-l", "eng"]);
    assert_eq!(output.status.code(), Some(1));

    let image = sandbox.write_file("note.png", b"fixture");
    let output = sandbox.run(&["ocr", image.to_str().expect("utf8"), "-l", "eng"]);
    assert_eq!(output.status.code(), Some(3));
    assert!(stderr_text(&output).contains("tesseract"));
}

#[test]
fn ocr_reports_missing_language_data_with_available_languages_and_exit_three() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        r#"
version = 1
[ocr]
languages = ["eng", "spa"]
"#,
    );
    let image = sandbox.write_file("note.png", b"fixture");
    sandbox.fake_tesseract_with_languages(&["eng"], hocr_fixture());

    let output = sandbox.run(&["--json", "ocr", image.to_str().expect("utf8")]);
    assert_eq!(output.status.code(), Some(3));
    let stderr = stderr_text(&output);
    let value: Value = serde_json::from_str(&stderr).expect("json error");
    assert_eq!(value["error"]["kind"], "missing_dependency");
    let message = value["error"]["message"].as_str().expect("message");
    assert!(message.contains("spa"), "{message}");
    assert!(message.contains("available languages: eng"), "{message}");
    assert!(message.contains("tesseract-data-spa"), "{message}");
    assert!(!sandbox.root.join("tess-args.txt").exists());
}

#[test]
fn config_show_reports_default_screenshoots_directory_and_rejects_bad_files_section() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["config", "show"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let text = stdout_text(&output);
    assert!(text.contains("Screenshoots (default)"), "{text}");
    assert!(text.contains("Filename pattern: %Y-%m-%d-%H-%M-%S"));
    assert!(text.contains("File extension: png"));

    sandbox.write_config(
        r#"
version = 1
[files]
filename_pattern = "../escape"
"#,
    );
    let output = sandbox.run(&["--json", "config", "show"]);
    assert_eq!(output.status.code(), Some(1));
    let value: Value = serde_json::from_str(&stderr_text(&output)).expect("json error");
    assert_eq!(value["error"]["kind"], "application_error");
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("filename_pattern")
    );

    sandbox.write_config(
        r#"
version = 1
[files]
extension = ".png"
"#,
    );
    let output = sandbox.run(&["config", "show"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr_text(&output).contains("files.extension"));
}

#[test]
fn info_reports_native_capture_state_without_grim_or_slurp() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["--json", "info"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let value = json_stdout(&output);
    assert_eq!(value["name"], "lugsnap");
    assert_eq!(value["session"]["wayland"], true);
    assert!(value["tools"].get("grim").is_none());
    assert!(value["tools"].get("slurp").is_none());
    assert!(value["tools"].get("wl-copy").is_some());
    assert!(value["tools"].get("tesseract").is_some());
    assert!(value["native_capture"].is_object());
    assert_eq!(value["default_capture"], "desktop");
}

#[test]
fn print_script_forwards_capture_and_arguments_via_binary_override() {
    let sandbox = Sandbox::new();
    let args_path = sandbox.root.join("print-args.txt");
    let fake = sandbox.script(
        "fake-lugsnap",
        &format!("printf '%s\\n' \"$@\" > '{}'", args_path.display()),
    );
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("scripts")
        .join("print.sh");
    let output = Command::new(&script)
        .args(["--windowed", "--monitor", "DP-1"])
        .env("LUGSNAP_BIN", &fake)
        .output()
        .expect("run print script");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_text(&output)
    );
    let args: Vec<String> = fs::read_to_string(args_path)
        .expect("args recorded")
        .lines()
        .map(ToOwned::to_owned)
        .collect();
    assert_eq!(args, ["capture", "--windowed", "--monitor", "DP-1"]);
}

#[test]
fn completion_generates_shell_script() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["completion", "bash"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout_text(&output).contains("_lugsnap"));
}
