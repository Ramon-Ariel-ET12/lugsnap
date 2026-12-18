# Architecture overview

lugsnap is a native Rust/Wayland screenshot capture and fullscreen Slint editor. A Cargo workspace separates domain rules, application use cases, infrastructure adapters, and presentation binaries. It has no Electron or webview, no shell-based capture pipeline, and no intermediate screenshot files in the normal capture-to-editor path.

## Workspace layout

```text
apps/
  cli/                 lugsnap CLI binary
  desktop/             lugsnap-desktop Slint binary and controller
crates/
  domain/              pure vocabulary and invariants
  application/         use cases, ports, and application errors
  capture/             native Wayland capture adapter
  platform-wayland/    session detection and executable lookup
  process/             shell-free process runner
  clipboard/           wl-copy adapter
  image/               bounded PNG/PPM decoding and PNG encoding
  export/              PNG exporter and XDG path resolution
  config/              TOML configuration and validation
  ocr/                 Tesseract hOCR adapter
  editor/              EditorDocument, rasterization, viewport
  editor-launcher/     spawns lugsnap-desktop with PNG on stdin
```

Dependency direction:

```mermaid
flowchart TD
    CLI[apps/cli] --> APP[crates/application]
    DESKTOP[apps/desktop] --> APP
    DESKTOP --> DOMAIN[crates/domain]
    DESKTOP --> OCRA[crates/ocr]
    DESKTOP --> EDITOR[crates/editor]
    DESKTOP --> IMAGE[crates/image]
    DESKTOP --> EXPORT[crates/export]
    DESKTOP --> CONFIG[crates/config]
    DESKTOP --> CLIPBOARD[crates/clipboard]
    DESKTOP --> OCR_SELECT[OCR text layout in apps/desktop]
    CLI --> CAPTURE[crates/capture]
    CLI --> LAUNCHER[crates/editor-launcher]
    CLI --> EXPROC[crates/export]
    CLI --> CONFIG
    CLI --> OCRA
    APP --> DOMAIN
    APP --> PORTS[Ports defined in application]
    CAPTURE --> PLATFORM[crates/platform-wayland]
    OCRA --> PROCESS[crates/process]
    CLIPBOARD --> PROCESS
    EDITOR --> DOMAIN
    EXPROC --> DOMAIN
    CONFIG --> DOMAIN
```

`crates/domain` has no UI, filesystem, process, or serialization dependencies. `crates/application` owns use cases and port traits: `ScreenCapture`, `ImageInput`, `ImageExporter`, `Clipboard`, `OcrEngine`, and `EditorLauncher`. Adapters implement those ports; CLI and desktop share application services.

## Process entry points

### `lugsnap` (CLI)

1. Parses arguments with `clap` (`apps/cli/src/cli.rs`).
2. Resolves configuration (`crates/config`) unless an explicit `ocr --language` bypasses config loading.
3. Dispatches commands: `capture`, `open`, `ocr`, `info`, `config show`, `completion`.
4. Formats human or JSON output (`--json`) and maps errors to exit codes `0`, `1`, `2`, or `3`.

Capture lifecycle (`capture`):

```mermaid
sequenceDiagram
    participant U as User / Print binding
    participant CLI as lugsnap CLI
    participant CAP as lugsnap-capture
    participant COMP as Wayland compositor
    participant LAUNCH as editor-launcher
    participant ED as lugsnap-desktop
    U->>CLI: lugsnap capture
    CLI->>CAP: capture selected target
    CAP->>COMP: ext-image-copy-capture-v1 or zwlr-screencopy-v1
    COMP-->>CAP: shm frame(s) + output metadata
    CAP->>CAP: compose logical desktop / encode PNG
    CAP-->>CLI: CapturedScreenshot (encoded PNG)
    alt --no-edit
        CLI->>CLI: export PNG or copy to clipboard
    else edit
        CLI->>LAUNCH: launch desktop with image bytes on stdin
        LAUNCH->>ED: spawn lugsnap-desktop, pipe PNG
        ED->>ED: decode raster, open Slint window
    end
```

Capture finishes completely before the desktop process starts, so the editor never captures its own window. The editor receives encoded image bytes over stdin; no temporary screenshot file is required.

### `lugsnap-desktop` (Slint editor)

`apps/desktop/src/main.rs` loads the input file or stdin into a validated `RasterImage`, resolves `DesktopSettings`, and runs `controller::run_editor`. The Slint UI (`apps/desktop/ui/app.slint`, `tokens.slint`) is declarative; Rust owns document state, coordinate mapping, OCR execution, popups, clipboard, and export.

## State and event flow

```mermaid
flowchart LR
    SLINT[Slint UI events] --> CTRL[EditorController]
    CTRL --> DOC[EditorDocument]
    CTRL --> VIEW[ViewportState]
    CTRL --> POPUP[PopupState]
    CTRL --> TEXT[TextEditingState]
    CTRL --> OCRS[OCR interaction state + OcrTextLayout]
    CTRL --> CACHE[OcrCache]
    DOC --> RASTER[Raster renderer]
    RASTER --> SLINT
    OCRS --> SLINT
    POPUP --> SLINT
    CTRL --> OUT[EditorOutputService]
    OUT --> EXP[FileExporter]
    OUT --> CLIP[WlCopyClipboard]
```

- `EditorDocument` is the single source of truth for image edits; Slint stores only presentation properties and vector path command strings.
- Annotation geometry remains in source-image coordinates. Crop changes the exported/view composition but never mutates source pixels or annotation coordinates.
- Viewport zoom/pan transforms only the view; editor overlays and OCR overlays are recomputed from the same transform.
- Pointer input is routed through one controller, with transient drag state separated from committed state.
- OCR runs on a background worker thread; only the latest operation id and source revision may update UI state.

## Application layer

- `CaptureService` coordinates target selection and capture.
- `EditorOpenService` validates and launches the desktop editor via the `EditorLauncher` port.
- `EditorOutputService` renders PNG, exports to a file, or copies to the clipboard.
- `OcrService` invokes an `OcrEngine` (file or in-memory encoded image) and optionally copies recognized text.

## UI architecture

`apps/desktop/ui/tokens.slint` centralizes colors, spacing, control sizes, typography, radii, strokes, popup geometry, and OCR colors. `app.slint` composes:

1. Top toolbar: brand, image name/dimensions, centered tools (Select, Crop, OCR, Shapes, Text, Blur, Pixelate, Undo, Redo), and right-side Copy/Save/More/Close.
2. Clipped canvas: image, crop overlay, OCR region overlay, OCR text selection highlight/caret, live annotation preview, annotation selection/handles/rotation handle, inline text editor, and OCR busy/error feedback.
3. Bottom contextual options bar: equal side zones around tool/selection-specific controls, zoom controls on the right.
4. Status strip: status message and app version.

Modal unsaved changes dialog, popovers (`PopupState`), and tooltips complete the shell. See [Editor internals](../internals/editor.md) and [ADR 0004](../adr/0004-slint-desktop-ui.md), [ADR 0009](../adr/0009-editor-ux-popup-architecture.md).

## OCR pipeline (summary)

1. Activating OCR or pressing `O` immediately runs full-image OCR on `EditorDocument::render_for_ocr()` (active crop plus privacy effects; ordinary annotations excluded).
2. Optional regional OCR extracts a selected in-memory raster region and uses the same pipeline.
3. Tesseract runs asynchronously via `crates/ocr` (`hocr` with character boxes), encoding PNG bytes over stdin.
4. Results are decoded into the `OcrDocument` hierarchy (blocks → lines → words → characters) and flattened into an `OcrTextLayout` for read-only text selection.
5. Selection is an anchor/focus boundary range; copying rebuilds natural text in reading order using the existing clipboard abstraction.
6. Cache entries are keyed by source revision and region; zoom/pan/ordinary annotations do not invalidate them.

See [OCR internals](../internals/ocr.md).
