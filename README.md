# lugsnap

`lugsnap` is a native Linux screenshot and OCR application written in Rust, targeting Wayland desktops with wlroots-compatible screenshot tooling. It aims to be a lightweight, keyboard-first alternative to annotation tools such as Satty, with a clean architecture that can grow from CLI screenshot capture and OCR into a full interactive editor.

This repository contains the initial foundation and a working vertical slice: screenshot capture through `grim`/`slurp`, PNG saving, `wl-copy` clipboard integration, Tesseract OCR for existing images, a typed CLI, and a minimal Slint desktop viewer shell. Annotation and editing features are not implemented yet.

## Goals

- Native, lightweight Linux desktop integration with no Electron or web UI.
- Wayland-first capture with safe, shell-free external tool invocation.
- Keyboard-driven workflows and configurable shortcuts (architecture documented, not yet implemented).
- A modular workspace with clear domain, application, infrastructure, and presentation boundaries.
- An OCR abstraction that keeps Tesseract replaceable.
- Incremental delivery: every milestone is useful on its own and does not pretend planned features already work.

## Current implementation status

### Implemented

- Cargo workspace with layered crates and enforced dependency direction.
- CLI (`lugsnap`) built with `clap` derive:
  - `lugsnap capture` / `lugsnap c` with interactive region (default), fullscreen, or named monitor capture.
  - Explicit `-o/--output` PNG path, `-c/--copy` clipboard copy, or default save to `$XDG_PICTURES_DIR/Screenshots` (falling back to `$HOME/Pictures/Screenshots`).
  - `lugsnap ocr <IMAGE>` with `-l/--language`, `-c/--copy`, and structured JSON output including blocks, lines, words, bounding boxes, and confidence values.
  - `lugsnap info` / `lugsnap i`, `lugsnap config`, and `lugsnap completion <SHELL>`.
  - Global `--json`, `--verbose`, and `--quiet` flags; diagnostics go to stderr only.
- Wayland capture adapter using `slurp` and `grim` through `std::process::Command` with argument vectors and no shell.
- Clipboard adapter using `wl-copy`.
- OCR abstraction with a Tesseract 5 TSV adapter.
- Configuration loading from `$XDG_CONFIG_HOME/lugsnap/config.toml` (fallback `$HOME/.config/lugsnap/config.toml`) with validation and unknown-field rejection.
- Slint desktop viewer shell (`lugsnap-desktop`) that opens an image from the command line and displays it with a theme foundation. It has no editing controls yet.
- Unit and CLI integration tests using fake executables; no test requires a running compositor or installed Tesseract.
- Architecture docs, ADRs, roadmap, feature tracker, conventions, error-handling guide, editor keyboard contract, and CI workflow.

### Not implemented yet

- Annotations (rectangle, circle, arrow, text, highlighter).
- Blur and pixelation.
- Undo/redo history.
- Interactive OCR selection overlay or in-editor text selection.
- Editor keyboard shortcut registration.
- Screenshot history, OCR text search, themes UI, alternative OCR engines, plugins, or batch processing.
- Native wlr-screencopy or xdg-desktop-portal capture (the current adapter calls external `grim`/`slurp`).
- X11 or non-Linux support.

See [`docs/FEATURES.md`](docs/FEATURES.md) for the full prioritized tracker and [`docs/ROADMAP.md`](docs/ROADMAP.md) for milestones.

## Screenshots

No screenshots are included in this repository yet. The desktop viewer is an early shell, and no UI screenshots have been captured for documentation.

## Requirements

### Build and development

- Linux with a stable Rust toolchain. The workspace declares `rust-version = "1.95"` (Slint 1.19.1's MSRV) and is tested with Rust 1.100.1.
- Cargo and `rustfmt`/`clippy` components.
- For the Slint desktop target: `pkg-config`, Fontconfig, `libxkbcommon`, and Wayland client libraries (on Arch Linux: `pkg-config`, `fontconfig`, `libxkbcommon`, `wayland`; on Debian/Ubuntu: `pkg-config`, `libfontconfig1-dev`, `libxkbcommon-dev`, `libwayland-dev`).
- No Node.js, Python, or web toolchain is required.

### Runtime tools

Capture and OCR invoke system utilities directly. Their presence is checked at call time and reported as clear errors with installation hints.

| Tool | Used by | Purpose |
|---|---|---|
| `grim` | `lugsnap capture` | PNG screenshot capture |
| `slurp` | `lugsnap capture -r` (default) | Interactive region selection |
| `wl-copy` (wl-clipboard) | `lugsnap capture --copy`, `lugsnap ocr --copy` | Wayland clipboard |
| `tesseract` 5 + language data | `lugsnap ocr` | Text recognition |

On Arch Linux, for example:

```bash
sudo pacman -S grim slurp wl-clipboard tesseract tesseract-data-eng
```

The capture workflow requires a wlroots-compatible Wayland compositor (for example Hyprland or Sway) that supports `wlr-screencopy` and `wlr-layer-shell`. GNOME Shell and other compositors without those protocols are not supported by this capture path.

The OCR adapter is implemented and tested against scripted Tesseract TSV output, but live end-to-end OCR requires installing Tesseract and the language data for the configured language.

## Installation and development

No packaged release or installer exists yet. Build from source:

```bash
git clone https://github.com/Ramon-Ariel-ET12/lugsnap.git
cd lugsnap
cargo build --workspace
```

Run the binary from the build directory or through Cargo:

```bash
cargo run -p lugsnap -- --help
cargo run -p lugsnap-desktop -- path/to/screenshot.png
```

The workspace binaries are also available at `target/debug/lugsnap` and `target/debug/lugsnap-desktop` after a build.

### Quality checks

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace
```

The desktop crate compiles Slint markup at build time and links Fontconfig and Wayland/xkbcommon libraries. It cannot open a window in a headless environment, but compilation and unit tests work without a display. During development, the desktop viewer was also started under a Wayland session with `SLINT_BACKEND=winit-software` to verify startup; fullscreen capture was verified live with the installed `grim` and `slurp`; Tesseract was not installed in that environment, so OCR end-to-end tests use a fake `tesseract` executable.

## Usage

### Capture screenshots

```bash
# Interactive region selection (default target), save to an explicit file
lugsnap capture --region --output screenshot.png

# Short alias and default region target
lugsnap c -o screenshot.png

# Capture the full desktop and copy it to the clipboard
lugsnap capture --fullscreen --copy

# Capture one named Wayland output
lugsnap capture --monitor DP-1 --output monitor.png

# Save to $XDG_PICTURES_DIR/Screenshots (or $HOME/Pictures/Screenshots)
lugsnap capture --fullscreen
```

Target flags `--region`, `--fullscreen`, and `--monitor` are mutually exclusive. When none is supplied, interactive region selection is used. When neither `--output` nor `--copy` is supplied, the image is saved to the default screenshots directory with a unique `lugsnap-<timestamp>.png` name. Copy-only captures (`--copy` without `--output`) do not write a file.

Capture results can be machine-readable:

```bash
lugsnap --json capture --fullscreen --output /tmp/shot.png
```

```json
{"command":"capture","target":"fullscreen","selected_region":null,"output":"/tmp/shot.png","copied":false}
```

### Recognize text

```bash
# Print recognized text to stdout
lugsnap ocr screenshot.png

# Use specific language data and copy recognized text
lugsnap ocr screenshot.png --language eng+deu --copy

# Structured output with blocks, lines, words, boxes, and confidences
lugsnap --json ocr screenshot.png
```

Human-readable OCR output prints only the recognized text to stdout. With `--copy`, the confirmation goes to stderr so stdout stays clean for pipelines. JSON output includes the configured language, full text, and nested blocks/lines/words with bounding boxes and confidence percentages. When `--language` is omitted, the language from the configuration file is used (default `eng`).

### Environment and configuration

```bash
lugsnap info
lugsnap --json info
lugsnap config
lugsnap --json config
```

`info` reports the version, Wayland session status, availability and paths of `grim`, `slurp`, `wl-copy`, and `tesseract`, and the resolved configuration path. It does not require external tools to be installed and still succeeds when the session is not Wayland or the configuration is unavailable; those are reported in the output.

Configuration lives at `$XDG_CONFIG_HOME/lugsnap/config.toml` (falling back to `$HOME/.config/lugsnap/config.toml`). Missing files are valid and use defaults. Unknown fields and invalid values are errors.

```toml
[ocr]
language = "eng"
```

Language values follow Tesseract syntax: one or more `+`-separated segments containing ASCII letters, digits, `_`, `-`, or `/` (for example `eng`, `eng+deu`, `chi_sim`, `script/Latin`).

### Shell completion

```bash
lugsnap completion bash > ~/.local/share/bash-completion/completions/lugsnap
lugsnap completion zsh > "${fpath[1]}/_lugsnap"
lugsnap completion fish > ~/.config/fish/completions/lugsnap.fish
```

The `completion` command prints the script to stdout; it does not modify shell startup files. Supported shells: bash, zsh, fish, elvish, PowerShell.

### Desktop viewer

```bash
lugsnap-desktop                 # empty viewer shell
lugsnap-desktop shot.png        # open an image in the viewer
```

The desktop window currently displays an image with a status header and an information sidebar. It explicitly labels annotation, OCR selection, and export controls as not implemented. There are no fake editor buttons or registered editor shortcuts in this milestone. See [`docs/EDITOR_KEYBOARD.md`](docs/EDITOR_KEYBOARD.md) for the planned keyboard architecture.

### Exit codes and errors

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | Application or runtime error (config, input file, export, clipboard, OCR engine failure) |
| `2` | Command-line usage error (clap) |
| `3` | Missing external dependency or unsupported Wayland session |
| `4` | Interactive region selection cancelled |

With `--json`, application errors are emitted as one JSON line on stderr (clap usage errors, exit 2, remain plain text), for example:

```json
{"error":{"kind":"missing_dependency","message":"required program `grim` was not found; install grim and ensure it is on PATH (for example: sudo pacman -S grim)"}}
```

Error kinds are stable strings: `application_error`, `missing_dependency`, `unsupported_session`, `capture_cancelled`. See [`docs/ERROR_HANDLING.md`](docs/ERROR_HANDLING.md).

## Architecture overview

```text
apps/
  cli/                  lugsnap CLI (clap), wiring, output, exit codes
  desktop/              Slint desktop viewer shell (image display only)
crates/
  domain/               Rect, capture targets, OCR entities, validation errors
  application/          Use cases and port traits (ScreenCapture, ImageExporter,
                        Clipboard, OcrEngine), structured application errors
  capture/              Wayland capture adapter (slurp + grim)
  platform-wayland/     Wayland session detection and executable lookup
  process/              Shared shell-free external process runner
  clipboard/            wl-copy adapter
  ocr/                  Tesseract 5 TSV adapter
  export/               Explicit/default PNG file export
  config/               XDG config loading and validation
docs/                   Architecture, features, roadmap, conventions, ADRs
```

Dependency direction:

- `lugsnap-domain` has no UI, process, filesystem, CLI, or Wayland dependencies.
- `lugsnap-application` depends only on the domain and declares infrastructure ports and use cases.
- Infrastructure crates implement application ports and depend on the domain/application contracts; `lugsnap-process` and `lugsnap-platform-wayland` are low-level helpers.
- Presentation crates construct concrete adapters and invoke application use cases. The CLI does this for capture and OCR. The desktop shell currently only decodes and displays an image; future editor features must invoke shared application use cases rather than duplicating CLI logic.

The full explanation, including how to add features and replace adapters, is in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md). Domain concepts are described in [`docs/DOMAIN.md`](docs/DOMAIN.md).

## Documentation

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — layers, contracts, dependency rules, extension points.
- [`docs/DOMAIN.md`](docs/DOMAIN.md) — entities, value objects, invariants, errors.
- [`docs/FEATURES.md`](docs/FEATURES.md) — prioritized implemented/planned feature tracker.
- [`docs/ROADMAP.md`](docs/ROADMAP.md) — incremental milestones.
- [`docs/CONVENTIONS.md`](docs/CONVENTIONS.md) — code, testing, documentation, and commit conventions.
- [`docs/ERROR_HANDLING.md`](docs/ERROR_HANDLING.md) — error layers, exit codes, JSON errors.
- [`docs/EDITOR_KEYBOARD.md`](docs/EDITOR_KEYBOARD.md) — planned editor keyboard architecture and shortcut precedence.
- [`docs/decisions/`](docs/decisions/) — Architecture Decision Records.

## Contributing

Issues and pull requests are welcome. Please:

1. Keep changes within the existing layered architecture and dependency rules.
2. Add or update tests for behavior changes. External tools should be faked through the `ProcessRunner` trait or fake executables on `PATH`; tests must not require a live compositor or installed Tesseract.
3. Run the full quality checks listed above, including the Slint desktop build (`cargo check -p lugsnap-desktop` or `cargo build --workspace`).
4. Update `docs/FEATURES.md`, `docs/ROADMAP.md`, and relevant ADRs when behavior or architectural decisions change. Never describe planned features as implemented.
5. Use conventional commit messages (for example `feat: ...`, `fix: ...`, `docs: ...`, `test: ...`).

No code of conduct or security reporting process has been established yet.

## License

No license file has been added to this repository, and no license is granted for reuse or redistribution at this time. The project owner must choose a license before distributing releases; do not assume permissions that are not explicitly stated.

Third-party dependencies keep their own licenses. In particular, the Slint UI toolkit used by `lugsnap-desktop` is available under GPL-3.0-only, the Slint Royalty-free 2.0 license, or a commercial license. Because `lugsnap` itself has no license yet, anyone redistributing a build that includes Slint must account for Slint's licensing terms separately. This section is not legal advice.
