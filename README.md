# lugsnap

Native Wayland screenshot capture and fullscreen image editor written in Rust and Slint, with OCR text selection, annotation tools, clipboard support, and configurable PNG export.

## Main features

- Native Wayland capture (`ext-image-copy-capture-v1`, `zwlr-screencopy-v1` fallback) with no `grim`/`slurp` and no temp screenshot files.
- Fullscreen editor: Select, Crop, Text, Shapes, Freehand, Blur, Pixelate, rotation, undo/redo, inline text editing, contextual options, context menu.
- OCR: automatic full-image recognition on activation, optional regional OCR, character-accurate Tesseract hOCR, unfilled scan outlines, read-only text selection (drag, double-click word, triple-click line, `Ctrl+A`), and clipboard copy (`Ctrl+C`, Copy All).
- Export: PNG to `<XDG Pictures>/Screenshoots` with configurable chronological filenames, collision-safe naming, or explicit `-o` paths.
- CLI: `capture`, `open`, `ocr`, `info`, `config show`, `completion`; JSON output and documented exit codes.
- Layered configuration: built-in defaults → system `/etc/xdg/lugsnap/config.toml` (or `$XDG_CONFIG_DIRS`) → user `$XDG_CONFIG_HOME/lugsnap/config.toml` (fallback `~/.config/lugsnap/config.toml`), merged field by field.

## Supported environment

- Linux Wayland session on a wlroots-compatible compositor (Hyprland, Sway, etc.).
- Rust stable 1.95+ / edition 2024 for source builds; build dependencies per distro (`pkg-config`/`pkgconf`, Wayland, `libxkbcommon`, Fontconfig, a sans-serif font).
- Runtime libraries: `fontconfig`, `freetype2`, `expat`, `libpng`, `brotli`, `bzip2`, `zlib`, `gcc-libs`, `wayland`, `libxkbcommon`, and a sans-serif font such as `ttf-dejavu`.
- Optional runtime tools: `wl-copy` (`wl-clipboard`) for clipboard, `tesseract` plus language packs for OCR.

## Installation

### Arch Linux packages (recommended)

The repository ships two independent PKGBUILDs under [`packaging/arch`](packaging/arch/README.md):

- **`lugsnap-git`** — **default/recommended**: fetches and builds the latest upstream `main` branch; version format `RELEASE.rREVISION` (for example `0.0.1.r123`).
- **`lugsnap-bin`** — prebuilt x86_64 archive from the exact official GitHub Release version (`v<pkgver>`), verified with a real SHA-256 checksum; never builds from source.

Use the installation helper (defaults to `lugsnap-git`, refuses root, uses the PKGBUILDs directly):

```bash
git clone https://github.com/Ramon-Ariel-ET12/lugsnap.git
cd lugsnap
./scripts/setup.sh              # install lugsnap-git (default)
./scripts/setup.sh --git        # explicitly lugsnap-git
./scripts/setup.sh --bin        # explicitly lugsnap-bin (requires published release)
./scripts/setup.sh --help
```

Both packages install `/usr/bin/lugsnap`, `/usr/bin/lugsnap-desktop`, the system defaults at `/etc/xdg/lugsnap/config.toml` (pacman backup file / `.pacnew` on admin edits), the upstream Print helper at `/usr/share/lugsnap/scripts/print.sh`, and docs. They provide/conflict with `lugsnap` and with each other, so only one can be installed. Neither package creates or overwrites user configuration.

`lugsnap-bin` currently cannot be installed from a release because **no GitHub Release has been published yet**; publication of the prepared `v0.0.1` release is blocked on the license decision below.

### Build from source

On other Wayland distributions, build from source:

```bash
git clone https://github.com/Ramon-Ariel-ET12/lugsnap.git
cd lugsnap
cargo build --release --workspace --locked
```

Install dependencies and bind `scripts/print.sh` to your compositor's Print key. Full instructions, including Arch package details, Wayland/Hyprland fullscreen allowlist notes, and system/user configuration behavior, are in the [public documentation](https://ramon-ariel-et12.github.io/lugsnap/).

## System-wide and user configuration

- System defaults: `/etc/xdg/lugsnap/config.toml` (the first existing `/lugsnap/config.toml` under `$XDG_CONFIG_DIRS`; `/etc/xdg` is the default when unset). Installed by both Arch packages.
- User overrides: `$XDG_CONFIG_HOME/lugsnap/config.toml`, fallback `~/.config/lugsnap/config.toml`.
- Precedence: built-in defaults → system → user, merged field by field. Missing user fields inherit system settings; deleting the user file falls back to system; deleting both uses built-in defaults.
- Strict validation applies to both files (unknown fields, wrong `version`, invalid values, shortcut conflicts); malformed files are reported with clear errors and never silently ignored. lugsnap never writes system config and requires no root privileges.

See [`config.example.toml`](config.example.toml) and the [Configuration reference](https://ramon-ariel-et12.github.io/lugsnap/configuration/).

## Quick start

```bash
./scripts/print.sh                 # capture desktop and open the fullscreen editor
./scripts/print.sh --windowed      # development windowed mode
./target/release/lugsnap open screenshot.png --windowed
./target/release/lugsnap --json ocr screenshot.png -l eng
./target/release/lugsnap config show
./target/release/lugsnap info
```

OCR workflow: click the OCR toolbar button (or press `O`) → full image is recognized automatically → drag across recognized text (double-click selects a word, triple-click a line, `Ctrl+A` selects all) → press `Ctrl+C` or use Copy/Copy All.

## Releases and license

- Public documentation: <https://ramon-ariel-et12.github.io/lugsnap/>
- Engineering documentation: [`docs/README.md`](docs/README.md)
- Arch packaging details: [`packaging/arch/README.md`](packaging/arch/README.md)
- Releases: <https://github.com/Ramon-Ariel-ET12/lugsnap/releases> — no tagged releases yet; initial release `v0.0.1` is prepared but publication is blocked until a license is selected.
- Changelog: [`CHANGELOG.md`](CHANGELOG.md)

Releases are manual-only (`.github/workflows/release.yml` via `workflow_dispatch`, with an explicit version, a default non-publishing dry run, and a license guard). Merges or CI success never publish a release automatically.

### License

No license has been selected for lugsnap yet: there is no `LICENSE` file and no `license` field in `Cargo.toml`. Do not redistribute or reuse the code or build/publish binary packages until the project owner chooses a license. Dependencies retain their own licenses (for example Slint and `wlr-capture`). This is the remaining blocker for the initial `v0.0.1` release and for distributing `lugsnap-git`/`lugsnap-bin` packages.

## Contributing

Read the engineering documentation and run the quality gates in [`docs/development/conventions.md`](docs/development/conventions.md) and [`docs/development/build-and-debug.md`](docs/development/build-and-debug.md) before submitting changes. Report issues or contribute at <https://github.com/Ramon-Ariel-ET12/lugsnap>.
