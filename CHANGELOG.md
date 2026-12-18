# Changelog

All notable user-visible changes to lugsnap are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The workspace is at version `0.0.1`; the initial release is prepared but no tagged release has been published yet because no license has been selected.

## [0.0.1]

Initial release with the following user-visible changes.

### Added

- Native Wayland screenshot capture using `ext-image-copy-capture-v1` with `zwlr-screencopy-v1` fallback, cursor painting, and logical-layout multi-output composition.
- Fullscreen Slint editor with Select, Crop, Text, Rectangle, Ellipse, Arrow, Line, Freehand, Blur, and Pixelate tools.
- Immediate non-destructive crop with dim mask, handles, aspect presets (Free, 16:9, 4:3, 1:1), and Reset crop.
- Real-time annotation move, resize, and rotation previews with a circular rotation handle, oriented selection box, and rotated resize handles.
- Filled rectangle/ellipse rendering, explicit Fill checkbox/Fill color in the contextual bottom toolbar, and Shapes menu limited to shape types.
- Inline multiline text editing with color, font size, bold, italic, and alignment controls.
- OCR text detection through system Tesseract with language validation, missing-language diagnostics, install hints, and asynchronous processing feedback.
- Automatic full-image OCR when activating the OCR tool, with optional regional OCR as a secondary action.
- Character-level OCR geometry from Tesseract hOCR (`hocr_char_boxes=1`), preserving blocks, lines, words, and characters.
- Read-only text-editor selection for OCR text: unfilled rectangular scan outlines, click caret, drag ranges, multi-line/multi-paragraph selection, double-click word, triple-click line, Select all (`Ctrl+A`), Copy (`Ctrl+C`), Copy All.
- OCR cache keyed by source revision and region, with stale async result protection; zoom/pan/ordinary annotations do not invalidate results.
- Default export directory `<XDG Pictures>/Screenshoots` with localized XDG resolution, configurable chronological filename pattern/extension, and collision-safe naming.
- Strict versioned TOML configuration with 20 configurable editor shortcuts and validated example config (version aligned to `0.0.1`).
- System-wide configuration at `/etc/xdg/lugsnap/config.toml` (or first existing `$XDG_CONFIG_DIRS` entry) merged with user overrides field by field, with automatic fallback to system/defaults when user settings are absent or deleted.
- Arch Linux packages `lugsnap-git` (default, latest upstream `main` branch source build) and `lugsnap-bin` (versioned prebuilt x86_64 release archive with SHA-256 verification), `scripts/setup.sh` installation helper, and installed system default config via pacman backup mechanism.
- Manual-only release infrastructure (`workflow_dispatch` with explicit version, default dry run, license guard, archive checksum verification) prepared for initial version `0.0.1`.
- CLI commands `capture`, `open`, `ocr`, `info`, `config show`, `completion` with JSON output, structured errors, and exit codes 0/1/2/3.
- `scripts/print.sh` Print binding helper and Astro/Starlight public documentation site with GitHub Pages deployment.
- Canonical root changelog synchronized into the documentation site at build time.

### Changed

- Consolidated the workspace into four cohesive libraries (`lugsnap-core`, `lugsnap-io`, `lugsnap-platform`, `lugsnap-editor`) plus the CLI/desktop binaries while preserving pure domain/application and isolated editor boundaries; removed the CLI's Slint/editor dependency and merged micro-crates.
- Added a lazy per-user persistent editor daemon (`lugsnap-desktop --daemon`) with versioned bounded Unix-socket IPC, 0700/0600 socket security, lock/stale-socket recovery, idle exit, and direct-spawn fallback; capture-to-editor transport now uses fast P6 PPM and converts to PNG once for export/clipboard.
- Improved responsiveness: removed `imageproc` in favor of direct `ab_glyph` text rendering, replaced naive blur with an exact O(area) separable implementation, bounded rotated-privacy work, cached the drag base canvas, moved save/copy/OCR rendering-text-copy to worker threads, cached Tesseract language lists, shortened fullscreen-after-show delay to 50 ms with ~110/170 ms retries, and defaulted to the FemtoVG renderer with an opt-in software feature build.
- Hardened reliability: external tools (OCR, clipboard, XDG lookup) have explicit timeouts that kill/reap children, explicit `-o` export writes atomically via temp+rename, capture rejects layouts/frames beyond editor pixel limits before allocation, and the direct launcher captures desktop stderr so `--json` errors stay structured.
- Trimmed Arch package runtime dependencies to direct NEEDED libraries and added ignores for makepkg artifacts; `setup.sh --bin` now validates `curl`; added `scripts/build-release.sh` with path remapping for reproducible release binaries/archives.
- OCR activation now scans the entire current screenshot immediately instead of requiring a drawn region first.
- OCR selection now behaves like selecting text in a read-only editor instead of selecting independent graphic shapes.
- `Ctrl+C` copies OCR text while OCR interaction is active; image copy remains available outside OCR.
- Toolbar and bottom options use centralized design tokens and a stable three-zone layout.
- Crop commits on release and preserves the crop when switching tools; returning to Crop restores the overlay.
- Escape consistently cancels the highest-priority active interaction (dialogs, popups, inline text, drags, OCR selection, crop session, tool state) without saving or copying.

### Fixed

- Escape now cancels a released crop change while still in the Crop tool, restoring the Crop-entry crop and returning to Select.
- Escape cancels active OCR region/text drags and discards stale OCR results when processing is cancelled.
- Rotation handles remain clickable near image edges, and rotated privacy effects mask pixels correctly.
- Middle-button panning and wheel zoom direction/anchor work consistently with zoomed OCR overlays.
- Localized XDG Pictures paths and screenshot subdirectory naming resolve correctly without shell execution.

### Removed

- `grim`/`slurp` capture dependencies and temporary OCR files.
- Mandatory region-selection-first OCR workflow and graphic-object OCR selection overlays/handles.
