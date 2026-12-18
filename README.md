# lugsnap

Native Wayland screenshot capture and fullscreen image editor written in Rust and Slint, with OCR text selection, annotation tools, clipboard support, and configurable PNG export.

## Main features

- Native Wayland capture (`ext-image-copy-capture-v1`, `zwlr-screencopy-v1` fallback) with no `grim`/`slurp` and no temp screenshot files.
- Fullscreen editor: Select, Crop, Text, Shapes, Freehand, Blur, Pixelate, rotation, undo/redo, inline text editing, contextual options, context menu.
- OCR: automatic full-image recognition on activation, optional regional OCR, character-accurate Tesseract hOCR, read-only text selection (drag, double-click word, triple-click line, `Ctrl+A`), and clipboard copy (`Ctrl+C`, Copy All).
- Export: PNG to `<XDG Pictures>/Screenshoots` with configurable chronological filenames, collision-safe naming, or explicit `-o` paths.
- CLI: `capture`, `open`, `ocr`, `info`, `config show`, `completion`; JSON output and documented exit codes.

## Supported environment

- Linux Wayland session on a wlroots-compatible compositor (Hyprland, Sway, etc.).
- Rust stable 1.95+ / edition 2024; build dependencies per distro (`pkg-config`, Wayland, `libxkbcommon`, Fontconfig, a sans-serif font).
- Optional runtime tools: `wl-copy` (`wl-clipboard`) for clipboard, `tesseract` plus language packs for OCR.

## Installation overview

lugsnap is currently built from source; no packaged releases or AUR package exist yet.

```bash
git clone https://github.com/Ramon-Ariel-ET12/lugsnap.git
cd lugsnap
cargo build --release --workspace --locked
```

Install dependencies and bind `scripts/print.sh` to your compositor's Print key. Full instructions, including Arch Linux packages and Wayland/Hyprland fullscreen allowlist notes, are in the [public documentation](https://ramon-ariel-et12.github.io/lugsnap/).

## Quick start

```bash
./scripts/print.sh                 # capture the desktop and open the fullscreen editor
./scripts/print.sh --windowed      # development windowed mode
./target/release/lugsnap open screenshot.png --windowed
./target/release/lugsnap --json ocr screenshot.png -l eng
./target/release/lugsnap config show
./target/release/lugsnap info
```

OCR workflow: click the OCR toolbar button (or press `O`) → full image is recognized automatically → drag across recognized text (double-click selects a word, triple-click a line, `Ctrl+A` selects all) → press `Ctrl+C` or use Copy/Copy All.

Configuration defaults: `$XDG_CONFIG_HOME/lugsnap/config.toml` (fallback `~/.config/lugsnap/config.toml`); see [`config.example.toml`](config.example.toml).

## Documentation and releases

- Public user documentation: <https://ramon-ariel-et12.github.io/lugsnap/>
- Source of public docs: [`web/`](web)
- Engineering documentation: [`docs/README.md`](docs/README.md)
- Releases: <https://github.com/Ramon-Ariel-ET12/lugsnap/releases> (no tagged releases yet)
- Changelog: [`CHANGELOG.md`](CHANGELOG.md)

## Contributing

Read the engineering documentation and run the quality gates in [`docs/development/conventions.md`](docs/development/conventions.md) and [`docs/development/build-and-debug.md`](docs/development/build-and-debug.md) before submitting changes. Report issues or contribute at <https://github.com/Ramon-Ariel-ET12/lugsnap>.

## License

No license has been selected for lugsnap yet: there is no `LICENSE` file and no `license` field in `Cargo.toml`. Do not redistribute or reuse the code until the project owner chooses a license. Dependencies retain their own licenses (for example Slint and `wlr-capture`).
