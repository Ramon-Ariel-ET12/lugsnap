# Building and debugging

## Environment

- Linux Wayland session with a wlroots-compatible compositor (Hyprland, Sway, or another compositor implementing `ext-image-copy-capture-v1` or `zwlr-screencopy-v1` v3+).
- Rust stable toolchain (`rust-toolchain.toml`); workspace requires Rust 1.95 / edition 2024.
- Linux build dependencies: `pkg-config`, `wayland`/`libwayland-dev`, `libxkbcommon`/`libxkbcommon-dev`, `fontconfig`/`libfontconfig1-dev`, and a sans-serif system font (for example DejaVu Sans).
- Runtime optional tools: `wl-copy` from `wl-clipboard` (image/text clipboard), `tesseract` + language data (`tesseract-data-eng`, optionally `tesseract-data-spa`, etc.).
- No `grim` or `slurp` dependency.

## Commands

```bash
cargo build --release --workspace --locked
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-targets --locked
cargo fmt --all -- --check
bash -n scripts/print.sh
```

Binaries: `target/release/lugsnap` and `target/release/lugsnap-desktop`. `scripts/print.sh` resolves `$LUGSNAP_BIN`, release/debug build, then `PATH`.

Run the app:

```bash
./scripts/print.sh                 # capture desktop and open fullscreen editor
./scripts/print.sh --windowed      # development windowed mode
./target/debug/lugsnap open /tmp/fixture.png --windowed
./target/debug/lugsnap-desktop /tmp/fixture.png --windowed --initial-tool select
./target/debug/lugsnap --json ocr /tmp/fixture.png -l eng
```

Use `RUST_LOG=debug` (via tracing-subscriber env filter) for CLI diagnostics. `lugsnap info --json` reports session, protocols/outputs, and tools.

## Working with Slint

- UI sources: `apps/desktop/ui/app.slint` and `tokens.slint`; `apps/desktop/build.rs` compiles them with `slint-build`.
- Generated Rust properties/callbacks are wired in `apps/desktop/src/controller.rs` (`wire_ui!`); keep callback names aligned between Slint and controller.
- Imports of new Rust modules go in `apps/desktop/src/main.rs`.
- For overlay debugging, controller methods build SVG path command strings (`apps/desktop/src/preview.rs`); verify coordinates through `CanvasMapping` and `ViewportState`.

## Working with OCR

- System `tesseract --version`; language packs visible via `tesseract --list-langs`. `[ocr] languages = ["eng", "spa"]` joins with `+`.
- OCR input is encoded in memory to PNG; Tesseract runs with `-c hocr_char_boxes=1 hocr`. Inspect raw parser output with `tesseract image.png stdout -l eng -c hocr_char_boxes=1 hocr`.
- Layout/selection logic is pure Rust in `apps/desktop/src/ocr_selection.rs`; test with `cargo test -p lugsnap-desktop ocr_selection`.
- Gated live OCR test: `cargo test -p lugsnap-ocr --test live_tesseract` (skips when no Tesseract/`eng` data).

## Documentation site

```bash
cd web
npm ci
npm run dev
npm run build
npm run preview
npm run check-links
```

Changelog page is generated from root `CHANGELOG.md` by `web/scripts/sync-changelog.mjs` on `predev`/`prebuild`.

## Debugging Wayland capture

- `WAYLAND_DEBUG=client` traces protocol requests.
- `WLR_FORCE_SCREENCOPY=1` forces the `zwlr-screencopy-v1` fallback.
- `lugsnap info` reports available outputs and native capture capability.
