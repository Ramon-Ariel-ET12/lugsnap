# Building and debugging

## Environment

- Linux Wayland session with a wlroots-compatible compositor (Hyprland, Sway, or another compositor implementing `ext-image-copy-capture-v1` or `zwlr-screencopy-v1` v3+).
- Rust stable toolchain (`rust-toolchain.toml`); workspace requires Rust 1.95 / edition 2024 (workspace version `0.0.1`).
- Linux build dependencies: `pkg-config`/`pkgconf`, `wayland`/`libwayland-dev`, `libxkbcommon`/`libxkbcommon-dev`, `fontconfig`/`libfontconfig1-dev`, and a sans-serif system font (for example DejaVu Sans).
- Workspace crates: `lugsnap-core` (domain/application), `lugsnap-io` (config/image/export/process), `lugsnap-platform` (capture/clipboard/ocr/launcher/ipc), `lugsnap-editor` (document/raster), plus `lugsnap` and `lugsnap-desktop` binaries.
- Arch packaging uses `packaging/arch/lugsnap-git/PKGBUILD` and `lugsnap-bin/PKGBUILD`; install with `./scripts/setup.sh` (default `lugsnap-git`). Release publication is manual-only and currently blocked pending a license.
- Runtime optional tools: `wl-copy` from `wl-clipboard` (image/text clipboard), `tesseract` + language data (`tesseract-data-eng`, optionally `tesseract-data-spa`, etc.).
- No `grim` or `slurp` dependency.

## Commands

```bash
./scripts/build-release.sh
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-targets --locked
cargo fmt --all -- --check
# Optional software-renderer compatibility build (not packaged):
cargo check -p lugsnap-desktop --no-default-features --features renderer-software --locked
bash -n scripts/print.sh scripts/setup.sh scripts/package-release.sh scripts/build-release.sh
shellcheck scripts/print.sh scripts/setup.sh scripts/package-release.sh scripts/build-release.sh
```

Binaries: `target/release/lugsnap` and `target/release/lugsnap-desktop`. `scripts/print.sh` resolves `$LUGSNAP_BIN`, release/debug build, then `PATH`.

Run the app:

```bash
./scripts/print.sh                 # capture desktop and open fullscreen editor
./scripts/print.sh --windowed      # development windowed mode
./target/debug/lugsnap open /tmp/fixture.png --windowed
./target/debug/lugsnap-desktop /tmp/fixture.png --windowed --initial-tool select
./target/debug/lugsnap --json ocr /tmp/fixture.png -l eng
# Persistent editor daemon debugging (normally auto-started by the CLI):
./target/debug/lugsnap-desktop --daemon --socket /tmp/lugsnap-editor.sock --idle-timeout 60
LUGSNAP_EDITOR_SOCKET=/tmp/lugsnap-editor.sock ./target/debug/lugsnap capture --windowed
LUGSNAP_NO_DAEMON=1 ./target/debug/lugsnap open /tmp/fixture.png --windowed
```

Use `RUST_LOG=debug` (via tracing-subscriber env filter) for CLI diagnostics. `lugsnap info --json` reports session, protocols/outputs, and tools.

## Working with Slint

- UI sources: `apps/desktop/ui/app.slint` and `tokens.slint`; `apps/desktop/build.rs` compiles them with `slint-build`.
- Generated Rust properties/callbacks are wired in `apps/desktop/src/controller.rs` (`wire_ui!`) and reused by the daemon (`apps/desktop/src/daemon.rs`); keep callback names aligned between Slint and controller.
- Default renderer is FemtoVG (`renderer-femtovg` desktop feature). A software-only compatibility build uses `--no-default-features --features renderer-software`; do not enable both in normal builds.
- Fullscreen is requested 50 ms after `show()` and retried at ~110 ms/~170 ms; requests before the Wayland surface maps are ignored, so the retries are intentional.
- Imports of new Rust modules go in `apps/desktop/src/main.rs`.
- For overlay debugging, controller methods build SVG path command strings (`apps/desktop/src/preview.rs`); verify coordinates through `CanvasMapping` and `ViewportState`.

## Working with OCR

- System `tesseract --version`; language packs visible via `tesseract --list-langs`. `[ocr] languages = ["eng", "spa"]` joins with `+`.
- OCR input is rendered from an `EditorDocument::ocr_snapshot()` on a worker thread, encoded in memory to PNG, and passed to Tesseract with `-c hocr_char_boxes=1 hocr`. Inspect raw parser output with `tesseract image.png stdout -l eng -c hocr_char_boxes=1 hocr`.
- Layout/selection logic is pure Rust in `apps/desktop/src/ocr_selection.rs`; test with `cargo test -p lugsnap-desktop ocr_selection`.
- Gated live OCR test: `cargo test -p lugsnap-platform --test live_tesseract` (skips when no Tesseract/`eng` data).

## Documentation site

The web toolchain uses **Bun** (`web/bun.lock`):

```bash
cd web
bun install --frozen-lockfile
bun run dev
bun run build
bun run preview
bun run check
bun run check-links
bun run check-repo-links
```

Changelog page is generated from root `CHANGELOG.md` by `web/scripts/sync-changelog.mjs` on `predev`/`prebuild`.

## Packages and releases

- Validate Arch package metadata with `makepkg --printsrcinfo` in each `packaging/arch/*` directory; build/test `lugsnap-git` with `makepkg -s --cleanbuild` and inspect with `namcap`.
- Build reproducible release binaries with `./scripts/build-release.sh` (remaps checkout and Cargo registry paths to fixed prefixes) and package them with `scripts/package-release.sh 0.0.1 /tmp/lugsnap-release`; the archive checksum must match `packaging/arch/lugsnap-bin/PKGBUILD`.
- `lugsnap-bin` runtime dependencies are the direct `NEEDED` libraries only (`bash`, `fontconfig`, `gcc-libs`, `libxkbcommon`, `ttf-dejavu`, `wayland`); regenerate `.SRCINFO` after any PKGBUILD change.
- `.github/workflows/release.yml` is manual-only (`workflow_dispatch`, explicit version, default dry run) and refuses publication without a selected license.

## Debugging Wayland capture

- `WAYLAND_DEBUG=client` traces protocol requests.
- `WLR_FORCE_SCREENCOPY=1` forces the `zwlr-screencopy-v1` fallback.
- `lugsnap info` reports available outputs and native capture capability.
