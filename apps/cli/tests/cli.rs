use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nFAKEPAYLOAD";

struct Sandbox {
    _dir: tempfile::TempDir,
    root: PathBuf,
    bin_dir: PathBuf,
    home: PathBuf,
    config_home: PathBuf,
    pictures: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().to_path_buf();
        let bin_dir = root.join("bin");
        let home = root.join("home");
        let config_home = root.join("config");
        let pictures = root.join("pictures");
        for directory in [&bin_dir, &home, &config_home, &pictures] {
            fs::create_dir_all(directory).expect("create sandbox dir");
        }
        Self {
            _dir: dir,
            root,
            bin_dir,
            home,
            config_home,
            pictures,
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

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lugsnap"));
        command
            .args(args)
            .env("PATH", &self.bin_dir)
            .env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", &self.config_home)
            .env("XDG_PICTURES_DIR", &self.pictures)
            .env("WAYLAND_DISPLAY", "wayland-test")
            .env("XDG_SESSION_TYPE", "wayland")
            .env_remove("RUST_LOG");
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("run lugsnap")
    }

    fn config_path(&self) -> PathBuf {
        self.config_home.join("lugsnap").join("config.toml")
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json_stdout(output: &Output) -> Value {
    let text = stdout(output);
    serde_json::from_str(text.trim()).unwrap_or_else(|error| {
        panic!("stdout was not JSON ({error}): {text}");
    })
}

fn json_stderr(output: &Output) -> Value {
    let text = stderr(output);
    let last = text.lines().last().unwrap_or("");
    serde_json::from_str(last.trim()).unwrap_or_else(|error| {
        panic!("stderr last line was not JSON ({error}): {text}");
    })
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "command failed with {:?}\nstdout: {}\nstderr: {}",
        output.status.code(),
        stdout(output),
        stderr(output)
    );
}

fn assert_code(output: &Output, code: i32) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "unexpected exit code\nstdout: {}\nstderr: {}",
        stdout(output),
        stderr(output)
    );
}

fn fake_slurp(sandbox: &Sandbox) {
    sandbox.script("slurp", "printf '10,20 30x40\\n'");
}

fn fake_grim(sandbox: &Sandbox) {
    sandbox.script(
        "grim",
        "if [ -n \"$GRIM_ARGS_FILE\" ]; then printf '%s\\n' \"$@\" > \"$GRIM_ARGS_FILE\"; fi\n\
         printf '\\211PNG\\r\\n\\032\\nFAKEPAYLOAD'",
    );
}

fn fake_wl_copy(sandbox: &Sandbox) {
    sandbox.script("wl-copy", "/bin/cat >/dev/null");
}

fn fake_tesseract(sandbox: &Sandbox, tsv: &str) {
    let lines: Vec<String> = tsv
        .lines()
        .map(|line| format!("'{}'", line.replace('\'', "'\\''")))
        .collect();
    let body = format!(
        "if [ -n \"$TESS_ARGS_FILE\" ]; then printf '%s\\n' \"$@\" > \"$TESS_ARGS_FILE\"; fi\nprintf '%s\\n' {}",
        lines.join(" ")
    );
    sandbox.script("tesseract", &body);
}

const TSV: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
4\t1\t1\t1\t1\t0\t10\t20\t70\t13\t-1\tHello world\n\
5\t1\t1\t1\t1\t1\t10\t20\t30\t12\t90.0\tHello\n\
5\t1\t1\t1\t1\t2\t45\t21\t35\t12\t80.0\tworld";

#[test]
fn help_version_and_aliases_work() {
    let sandbox = Sandbox::new();

    let help = sandbox.run(&["--help"]);
    assert_success(&help);
    let help_text = stdout(&help);
    assert!(help_text.contains("Usage: lugsnap"));
    assert!(help_text.contains("capture"));
    assert!(help_text.contains("ocr"));
    assert!(help_text.contains("Exit codes"));

    let version = sandbox.run(&["--version"]);
    assert_success(&version);
    assert!(stdout(&version).starts_with("lugsnap "));

    let capture_help = sandbox.run(&["c", "--help"]);
    assert_success(&capture_help);
    assert!(stdout(&capture_help).contains("--region"));

    let no_args = sandbox.run(&[]);
    assert_code(&no_args, 2);
    assert!(stderr(&no_args).contains("Usage"));
}

#[test]
fn conflicting_and_invalid_options_exit_two() {
    let sandbox = Sandbox::new();

    let region_fullscreen = sandbox.run(&["capture", "-r", "-f"]);
    assert_code(&region_fullscreen, 2);

    let region_monitor = sandbox.run(&["capture", "-r", "-m", "DP-1"]);
    assert_code(&region_monitor, 2);

    let invalid_monitor = sandbox.run(&["capture", "-m", ""]);
    assert_code(&invalid_monitor, 2);

    let invalid_language = sandbox.run(&["ocr", "image.png", "-l", "eng deu"]);
    assert_code(&invalid_language, 2);
}

#[test]
fn completion_outputs_shell_script() {
    let sandbox = Sandbox::new();

    let bash = sandbox.run(&["completion", "bash"]);
    assert_success(&bash);
    let script = stdout(&bash);
    assert!(
        script.contains("_lugsnap"),
        "unexpected completion: {script}"
    );
    assert!(script.contains("capture"));

    let fish = sandbox.run(&["completion", "fish"]);
    assert_success(&fish);
    assert!(stdout(&fish).contains("lugsnap"));
}

#[test]
fn config_shows_defaults_and_persisted_values() {
    let sandbox = Sandbox::new();

    let default = sandbox.run(&["config"]);
    assert_success(&default);
    let text = stdout(&default);
    assert!(text.contains("Exists: no"));
    assert!(text.contains("OCR language: eng"));

    let json = sandbox.run(&["--json", "config"]);
    assert_success(&json);
    let value = json_stdout(&json);
    assert_eq!(value["command"], "config");
    assert_eq!(value["exists"], false);
    assert_eq!(value["config"]["ocr"]["language"], "eng");
    assert_eq!(
        value["path"].as_str().map(PathBuf::from),
        Some(sandbox.config_path())
    );

    sandbox.write_config("[ocr]\nlanguage = \"eng+deu\"\n");
    let configured = sandbox.run(&["config", "--json"]);
    assert_success(&configured);
    let value = json_stdout(&configured);
    assert_eq!(value["exists"], true);
    assert_eq!(value["config"]["ocr"]["language"], "eng+deu");
}

#[test]
fn invalid_config_exits_one_with_json_error() {
    let sandbox = Sandbox::new();
    sandbox.write_config("[ocr]\nlanguage = \"eng deu\"\n");

    let output = sandbox.run(&["--json", "config"]);
    assert_code(&output, 1);
    let error = json_stderr(&output);
    assert_eq!(error["error"]["kind"], "application_error");
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("invalid OCR language"))
    );
}

#[test]
fn region_capture_writes_png_and_reports_json() {
    let sandbox = Sandbox::new();
    fake_slurp(&sandbox);
    fake_grim(&sandbox);
    let output_path = sandbox.root.join("shot.png");

    let json = sandbox.run(&[
        "--json",
        "capture",
        "-o",
        output_path.to_str().expect("utf-8 path"),
    ]);
    assert_success(&json);
    let value = json_stdout(&json);
    assert_eq!(value["command"], "capture");
    assert_eq!(value["target"], "region");
    assert_eq!(value["selected_region"]["x"], 10);
    assert_eq!(value["selected_region"]["y"], 20);
    assert_eq!(value["selected_region"]["width"], 30);
    assert_eq!(value["selected_region"]["height"], 40);
    assert_eq!(value["output"], output_path.to_string_lossy().as_ref());
    assert_eq!(value["copied"], false);
    assert_eq!(fs::read(&output_path).expect("read shot"), PNG_BYTES);

    let human_output = sandbox.root.join("human.png");
    let human = sandbox.run(&["capture", "-o", human_output.to_str().expect("utf-8 path")]);
    assert_success(&human);
    assert!(stdout(&human).contains("Saved screenshot to"));
    assert_eq!(fs::read(&human_output).expect("read shot"), PNG_BYTES);
}

#[test]
fn fullscreen_capture_defaults_to_screenshots_directory() {
    let sandbox = Sandbox::new();
    fake_grim(&sandbox);

    let output = sandbox.run(&["capture", "--fullscreen", "--json"]);
    assert_success(&output);
    let value = json_stdout(&output);
    assert_eq!(value["target"], "fullscreen");
    assert!(value["selected_region"].is_null());

    let screenshots = sandbox.pictures.join("Screenshots");
    let entries: Vec<PathBuf> = fs::read_dir(&screenshots)
        .expect("read screenshots dir")
        .map(|entry| entry.expect("dir entry").path())
        .collect();
    assert_eq!(entries.len(), 1, "expected one default screenshot");
    let saved = entries[0].clone();
    assert_eq!(saved.extension().and_then(|ext| ext.to_str()), Some("png"));
    assert!(
        saved
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("lugsnap-"))
    );
    assert_eq!(fs::read(&saved).expect("read default shot"), PNG_BYTES);
}

#[test]
fn monitor_capture_passes_output_name_to_grim() {
    let sandbox = Sandbox::new();
    fake_grim(&sandbox);
    let args_file = sandbox.root.join("grim-args.txt");
    let shot = sandbox.root.join("monitor.png");

    let output = sandbox
        .command(&[
            "--json",
            "capture",
            "-m",
            "DP-1",
            "-o",
            shot.to_str().expect("utf-8 path"),
        ])
        .env("GRIM_ARGS_FILE", &args_file)
        .output()
        .expect("run lugsnap");
    assert_success(&output);
    let value = json_stdout(&output);
    assert_eq!(value["target"], "monitor");
    assert!(value["selected_region"].is_null());

    let args = fs::read_to_string(&args_file).expect("read grim args");
    assert_eq!(
        args.lines().collect::<Vec<_>>(),
        ["-o", "DP-1", "-t", "png", "-"]
    );
}

#[test]
fn copy_only_capture_skips_file_export() {
    let sandbox = Sandbox::new();
    fake_grim(&sandbox);
    fake_wl_copy(&sandbox);

    let output = sandbox.run(&["--json", "capture", "-f", "--copy"]);
    assert_success(&output);
    let value = json_stdout(&output);
    assert_eq!(value["copied"], true);
    assert!(value["output"].is_null());
    assert!(
        !sandbox.pictures.join("Screenshots").exists(),
        "copy-only capture must not create a screenshot file"
    );
}

#[test]
fn output_and_copy_capture_does_both() {
    let sandbox = Sandbox::new();
    fake_grim(&sandbox);
    fake_wl_copy(&sandbox);
    let shot = sandbox.root.join("both.png");

    let output = sandbox.run(&[
        "capture",
        "-f",
        "-c",
        "-o",
        shot.to_str().expect("utf-8 path"),
    ]);
    assert_success(&output);
    let text = stdout(&output);
    assert!(text.contains("Saved screenshot to"));
    assert!(text.contains("Copied screenshot to clipboard"));
    assert_eq!(fs::read(&shot).expect("read shot"), PNG_BYTES);
}

#[test]
fn missing_dependency_exits_three() {
    let sandbox = Sandbox::new();

    let output = sandbox.run(&["--json", "capture", "-f"]);
    assert_code(&output, 3);
    let error = json_stderr(&output);
    assert_eq!(error["error"]["kind"], "missing_dependency");
    let message = error["error"]["message"].as_str().unwrap_or("");
    assert!(message.contains("grim"), "unexpected message: {message}");
}

#[test]
fn unsupported_session_exits_three() {
    let sandbox = Sandbox::new();
    fake_grim(&sandbox);

    let output = sandbox
        .command(&["--json", "capture", "-f"])
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .expect("run lugsnap");
    assert_code(&output, 3);
    let error = json_stderr(&output);
    assert_eq!(error["error"]["kind"], "unsupported_session");
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("WAYLAND_DISPLAY"))
    );
}

#[test]
fn cancelled_region_selection_exits_four() {
    let sandbox = Sandbox::new();
    sandbox.script("slurp", "exit 1");
    fake_grim(&sandbox);

    let output = sandbox.run(&["--json", "capture", "-r"]);
    assert_code(&output, 4);
    let error = json_stderr(&output);
    assert_eq!(error["error"]["kind"], "capture_cancelled");
}

#[test]
fn clipboard_failure_is_an_application_error() {
    let sandbox = Sandbox::new();
    fake_grim(&sandbox);
    sandbox.script("wl-copy", "exit 1");

    let output = sandbox.run(&["--json", "capture", "-f", "-c"]);
    assert_code(&output, 1);
    let error = json_stderr(&output);
    assert_eq!(error["error"]["kind"], "application_error");
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("wl-copy"))
    );
}

#[test]
fn ocr_reads_tsv_and_outputs_text_and_json() {
    let sandbox = Sandbox::new();
    fake_tesseract(&sandbox, TSV);
    let image = sandbox.root.join("image.png");
    fs::write(&image, PNG_BYTES).expect("write image");
    let args_file = sandbox.root.join("tess-args.txt");

    let json = sandbox
        .command(&["--json", "ocr", image.to_str().expect("utf-8 path")])
        .env("TESS_ARGS_FILE", &args_file)
        .output()
        .expect("run lugsnap");
    assert_success(&json);
    let value = json_stdout(&json);
    assert_eq!(value["command"], "ocr");
    assert_eq!(value["language"], "eng");
    assert_eq!(value["text"], "Hello world");
    assert_eq!(value["copied"], false);
    assert_eq!(value["blocks"].as_array().map(Vec::len), Some(1));
    let block = &value["blocks"][0];
    assert_eq!(block["text"], "Hello world");
    assert_eq!(block["bounding_box"]["width"], 70);
    assert_eq!(block["bounding_box"]["height"], 13);
    assert_eq!(block["lines"][0]["words"][0]["text"], "Hello");
    assert_eq!(block["lines"][0]["words"][1]["text"], "world");
    assert_eq!(block["lines"][0]["words"][0]["bounding_box"]["x"], 10);
    assert_eq!(block["lines"][0]["words"][0]["confidence"], 90.0);

    let args = fs::read_to_string(&args_file).expect("read tesseract args");
    assert_eq!(
        args.lines().collect::<Vec<_>>(),
        [
            image.to_str().expect("utf-8 path"),
            "stdout",
            "-l",
            "eng",
            "tsv"
        ]
    );

    let human = sandbox.run(&["ocr", image.to_str().expect("utf-8 path")]);
    assert_success(&human);
    assert_eq!(stdout(&human), "Hello world\n");
    assert_eq!(stderr(&human), "");
}

#[test]
fn ocr_uses_config_language_and_can_copy_text() {
    let sandbox = Sandbox::new();
    fake_tesseract(&sandbox, TSV);
    fake_wl_copy(&sandbox);
    sandbox.write_config("[ocr]\nlanguage = \"fra\"\n");
    let image = sandbox.root.join("image.png");
    fs::write(&image, PNG_BYTES).expect("write image");

    let copied = sandbox.run(&["ocr", image.to_str().expect("utf-8 path"), "--copy"]);
    assert_success(&copied);
    assert_eq!(stdout(&copied), "Hello world\n");
    assert!(stderr(&copied).contains("Copied recognized text to clipboard"));

    let json = sandbox.run(&[
        "--json",
        "ocr",
        image.to_str().expect("utf-8 path"),
        "-l",
        "eng+deu",
    ]);
    assert_success(&json);
    let value = json_stdout(&json);
    assert_eq!(value["language"], "eng+deu");
    assert_eq!(value["copied"], false);
}

#[test]
fn ocr_language_override_ignores_broken_config() {
    let sandbox = Sandbox::new();
    fake_tesseract(&sandbox, TSV);
    sandbox.write_config("[ocr]\nlanguage = \"eng deu\"\n");
    let image = sandbox.root.join("image.png");
    fs::write(&image, PNG_BYTES).expect("write image");

    let overridden = sandbox.run(&[
        "--json",
        "ocr",
        image.to_str().expect("utf-8 path"),
        "-l",
        "eng",
    ]);
    assert_success(&overridden);
    assert_eq!(json_stdout(&overridden)["language"], "eng");

    let from_config = sandbox.run(&["--json", "ocr", image.to_str().expect("utf-8 path")]);
    assert_code(&from_config, 1);
    let error = json_stderr(&from_config);
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("invalid OCR language"))
    );
}

#[test]
fn ocr_missing_input_exits_one() {
    let sandbox = Sandbox::new();
    fake_tesseract(&sandbox, TSV);

    let output = sandbox.run(&["--json", "ocr", "/definitely/not/here.png"]);
    assert_code(&output, 1);
    let error = json_stderr(&output);
    assert_eq!(error["error"]["kind"], "application_error");
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("image file not found"))
    );
}

#[test]
fn ocr_missing_tesseract_exits_three() {
    let sandbox = Sandbox::new();
    let image = sandbox.root.join("image.png");
    fs::write(&image, PNG_BYTES).expect("write image");

    let output = sandbox.run(&["--json", "ocr", image.to_str().expect("utf-8 path")]);
    assert_code(&output, 3);
    let error = json_stderr(&output);
    assert_eq!(error["error"]["kind"], "missing_dependency");
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("tesseract"))
    );
}

#[test]
fn ocr_engine_failure_exits_one_with_stderr_message() {
    let sandbox = Sandbox::new();
    sandbox.script("tesseract", "echo 'Error opening data file' >&2\nexit 1");
    let image = sandbox.root.join("image.png");
    fs::write(&image, PNG_BYTES).expect("write image");

    let output = sandbox.run(&["--json", "ocr", image.to_str().expect("utf-8 path")]);
    assert_code(&output, 1);
    let error = json_stderr(&output);
    assert_eq!(error["error"]["kind"], "application_error");
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("Error opening data file"))
    );
}

#[test]
fn info_reports_session_tools_and_config() {
    let sandbox = Sandbox::new();
    fake_grim(&sandbox);
    fake_slurp(&sandbox);
    fake_wl_copy(&sandbox);

    let json = sandbox.run(&["--json", "info"]);
    assert_success(&json);
    let value = json_stdout(&json);
    assert_eq!(value["command"], "info");
    assert_eq!(value["name"], "lugsnap");
    assert_eq!(value["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(value["session"]["wayland"], true);
    assert_eq!(value["session"]["display"], "wayland-test");
    assert_eq!(value["tools"]["grim"]["available"], true);
    assert_eq!(
        value["tools"]["slurp"]["path"].as_str().map(PathBuf::from),
        Some(sandbox.bin_dir.join("slurp"))
    );
    assert_eq!(value["tools"]["wl-copy"]["available"], true);
    assert_eq!(value["tools"]["tesseract"]["available"], false);
    assert!(value["tools"]["tesseract"]["path"].is_null());
    assert_eq!(value["config"]["exists"], false);
    assert_eq!(value["default_capture"], "region");

    let human = sandbox.run(&["info"]);
    assert_success(&human);
    let text = stdout(&human);
    assert!(text.contains("Wayland session: yes (wayland-test)"));
    assert!(text.contains("grim:"));
    assert!(text.contains("tesseract: not found"));

    let alias = sandbox.run(&["i", "--json"]);
    assert_success(&alias);
    assert_eq!(json_stdout(&alias)["command"], "info");
}

#[test]
fn info_without_wayland_reports_unavailable_without_failing() {
    let sandbox = Sandbox::new();

    let output = sandbox
        .command(&["--json", "info"])
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .expect("run lugsnap");
    assert_success(&output);
    let value = json_stdout(&output);
    assert_eq!(value["session"]["wayland"], false);
    assert!(value["session"]["display"].is_null());
    assert!(
        value["session"]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("WAYLAND_DISPLAY"))
    );
}

#[test]
fn info_shows_existing_config() {
    let sandbox = Sandbox::new();
    sandbox.write_config("[ocr]\nlanguage = \"spa\"\n");

    let output = sandbox.run(&["--json", "info"]);
    assert_success(&output);
    let value = json_stdout(&output);
    assert_eq!(value["config"]["exists"], true);
    assert_eq!(
        value["config"]["path"].as_str().map(PathBuf::from),
        Some(sandbox.config_path())
    );
}

#[test]
fn json_usage_errors_remain_plain_clap_text() {
    let sandbox = Sandbox::new();

    let output = sandbox.run(&["--json", "capture", "-r", "-f"]);
    assert_code(&output, 2);
    let err = stderr(&output);
    assert!(!err.trim_start().starts_with('{'), "unexpected JSON: {err}");
    assert!(
        err.contains("cannot be used with"),
        "unexpected error: {err}"
    );
}

#[test]
fn info_tolerates_missing_home_and_config_directory() {
    let sandbox = Sandbox::new();

    let output = sandbox
        .command(&["--json", "info"])
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("run lugsnap");
    assert_success(&output);
    let value = json_stdout(&output);
    assert!(value["config"]["path"].is_null());
    assert!(
        value["config"]["error"]
            .as_str()
            .is_some_and(|error| error.contains("configuration directory"))
    );
}

#[test]
fn config_fails_without_home_or_xdg_config_home() {
    let sandbox = Sandbox::new();

    let output = sandbox
        .command(&["--json", "config"])
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("run lugsnap");
    assert_code(&output, 1);
    let error = json_stderr(&output);
    assert_eq!(error["error"]["kind"], "application_error");
    assert!(
        error["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("configuration directory"))
    );
}

#[test]
fn help_is_available_for_every_subcommand() {
    let sandbox = Sandbox::new();
    for subcommand in ["capture", "ocr", "info", "config", "completion"] {
        let output = sandbox.run(&[subcommand, "--help"]);
        assert_success(&output);
        assert!(
            stdout(&output).contains("Usage: lugsnap"),
            "missing usage for {subcommand}"
        );
    }
}
