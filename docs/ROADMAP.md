# Roadmap

The roadmap is incremental: each milestone should leave a usable, tested application and should not require major refactoring of earlier layers. Status descriptions are honest about what exists today.

## M0 — Foundation and vertical slice (delivered)

Goal: establish a coherent Rust workspace and prove the architecture with small, real features.

Delivered:

- Cargo workspace with domain, application, infrastructure, and presentation crates.
- Domain types and validation for geometry, capture targets/screenshots, and structured OCR results.
- Application ports and use cases for capture and OCR.
- Wayland capture adapter using `slurp` and `grim` (region, fullscreen, monitor) through a shared shell-free process runner.
- PNG export adapter with explicit paths and default XDG Pictures screenshot directory.
- `wl-copy` clipboard adapter for images and text.
- Tesseract 5 TSV OCR adapter and TSV parser with confidence/box aggregation.
- XDG TOML configuration foundation.
- Clap CLI with aliases, completion generation, JSON output, exit codes, diagnostics, and error classification.
- Slint desktop viewer shell with theme foundation and image loading (display only).
- Unit and CLI integration tests, including fake external executables.
- Documentation, ADRs, feature tracker, and CI workflow.

Known M0 gaps:

- Live OCR end-to-end was validated with fake Tesseract output because Tesseract was not installed in the development environment; CI integration tests cover the same path with fake executables.
- Desktop UI is display-only; no editing or annotation infrastructure exists yet.
- Capture depends on wlroots-compatible `grim`/`slurp`, not portals.

## M1 — Editor core

Goal: make the desktop app a genuine screenshot editor.

Planned work:

- Introduce an editor document model (image + annotations + selection) in domain/application layers.
- Slint canvas rendering with image display plus annotation layers and zoom/pan/fit behavior.
- First annotation tools: rectangle, ellipse/circle, arrow, text, highlighter.
- Undo/redo history with bounded memory behavior.
- Save and Save As via shared export use case; clipboard copy of the rendered image.
- Implement the central keymap/action architecture from `docs/EDITOR_KEYBOARD.md` and register only working actions.
- Wire `lugsnap-desktop` to shared application use cases.
- Tests: domain history invariants, application use cases with mock ports, headless UI/logic tests, CLI parity where applicable.

Exit criteria: a screenshot can be opened, annotated, undone/redone, saved, and copied entirely from the desktop app; shortcuts match the documented defaults.

## M2 — OCR overlay

Goal: interactive text extraction in the desktop app.

Planned work:

- OCR worker execution off the Slint UI thread with result delivery via `slint::invoke_from_event_loop`.
- OCR selection overlay displaying word/line boxes on the image.
- Text selection and copy selected text; copy all recognized text from the editor.
- Language picker/configuration from the editor; clear error states for missing Tesseract/language data.
- Optional page segmentation/document options exposed through `OcrOptions`.
- Tests for overlay geometry mapping (image coordinates vs scaled display) and selection/copy behavior.

Exit criteria: open an image, run OCR, select recognized text visually, copy it, and switch languages without blocking the UI.

## M3 — Productivity

Goal: daily-driver polish.

Planned work:

- Blur and pixelation annotation tools (still layered behind annotation abstractions).
- Screenshot history with thumbnails/metadata; OCR text search over history.
- Advanced export (format/quality/filename patterns, clipboard/file combinations).
- User-configurable editor shortcuts with conflict validation and reload.
- Light/dark and user-selectable themes.
- Screenshot filename calendar timestamps and richer XDG user-dirs support.

Exit criteria: configurable workflow, persistent history, and advanced export without architectural churn.

## M4 — Extensions

Goal: extensibility after core workflows are stable.

Candidate work (not yet approved for implementation):

- Alternative OCR engines implementing `OcrEngine` (for example a native library engine) without changing use cases.
- QR/barcode detection, translation, code extraction as separate application services behind explicit ports.
- Batch processing (CLI and/or desktop).
- AI integrations behind replaceable network/provider ports with explicit opt-in and privacy boundaries.
- Plugin system only after a concrete requirement justifies discovery, isolation, and protocol design.
- Portal-based capture and/or native wlr-screencopy adapter as alternative `ScreenCapture` implementations.

## Open architectural questions

- **Rendering backend**: Slint software vs FemtoVG defaults on real desktops; possible backend selection policy and fallback behavior for GPU-less systems.
- **Image pixel pipeline**: whether annotations rasterize in a dedicated crate, via a library (for example `image`/`tiny-skia`), or through Slint primitives; must keep UI and domain decoupled.
- **Editor input routing**: how Slint focus/keyboard events map to the documented keymap scopes, especially text annotation editing vs tool letter shortcuts.
- **Capture portability**: whether to add xdg-desktop-portal support for compositors that do not support wlr-screencopy (GNOME/KDE), and how region selection works there.
- **Packaging**: distro packages, desktop entry, icons, and an explicit project license decision. Slint's license terms must be resolved before distributing binaries.

## Definition of done for each milestone

- All workspace quality checks pass (`fmt`, `check`, `test`, `clippy -D warnings`, desktop build).
- New behavior has unit and/or integration tests with fakes; no test requires a live compositor or external Tesseract.
- `docs/FEATURES.md` and this roadmap are updated to reflect reality.
- Significant decisions have an ADR; planned features are not described as implemented.
- Security review of new external execution, file handling, and dependency changes is completed.
