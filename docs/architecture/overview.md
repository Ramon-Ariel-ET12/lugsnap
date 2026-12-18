# Architecture overview

lugsnap is a native Rust/Wayland screenshot capture and fullscreen Slint editor. The workspace is organized into four cohesive library crates plus two thin binaries. Logical boundaries are kept through modules and dependency direction rather than many micro-crates. There is no Electron or webview, no shell-based capture pipeline, and no intermediate screenshot files in the normal capture-to-editor path.

## Workspace layout

```text
apps/
  cli/                 lugsnap CLI binary (no Slint/editor dependency)
  desktop/             lugsnap-desktop Slint binary, controller, and editor daemon
crates/
  core/                pure core (no UI/Linux/process/filesystem/serde dependencies)
    src/domain/        domain vocabulary, geometry, files, OCR, shortcuts
    src/application/   use cases, port traits, application errors
  io/                  I/O adapters
    src/config.rs      strict layered TOML configuration (system + user)
    src/image.rs       bounded PNG/PPM codecs, PPM transport, image inputs
    src/export/        PNG exporter, XDG Pictures resolution, collision-safe names
    src/process.rs     shell-free process runner with timeouts and child reaping
  platform/            Linux/Wayland infrastructure adapters
    src/capture.rs     native Wayland capture and logical-layout composition
    src/wayland.rs     Wayland session detection and executable lookup
    src/clipboard.rs   wl-copy clipboard adapter
    src/ocr/           Tesseract hOCR adapter and parser
    src/launcher.rs    daemon client with direct-spawn fallback
    src/ipc.rs         versioned Unix-socket framing for editor requests/responses
  editor/              isolated editor engine (no Slint/process/filesystem deps)
    src/document.rs    document state, crop, annotations, undo/redo, render cache
    src/raster.rs      shapes, direct ab_glyph text, privacy effects, rotation
    src/viewport.rs    zoom/pan viewport model
```

Dependency direction:

```mermaid
flowchart TD
    CLI[apps/cli] --> CORE[crates/core]
    CLI --> IO[crates/io]
    CLI --> PLATFORM[crates/platform]
    DESKTOP[apps/desktop] --> CORE
    DESKTOP --> IO
    DESKTOP --> PLATFORM
    DESKTOP --> EDITOR[crates/editor]
    PLATFORM --> CORE
    PLATFORM --> IO
    IO --> CORE
    EDITOR --> CORE
```

- `crates/core` is a leaf apart from `chrono`/`thiserror`; it has no Slint, filesystem, process, Wayland, or serialization dependency.
- `crates/editor` depends only on the pure core domain plus image/font rasterization libraries; it does not depend on Slint, process execution, or platform code.
- `crates/io` contains reusable file/codec/process/config adapters and has no UI or editor dependency.
- `crates/platform` isolates Wayland capture, external tools (`wl-copy`, `tesseract`), editor launch/IPC, and platform session checks.
- `apps/cli` does not compile Slint or the editor engine.
- `apps/desktop` is the composition root for Slint UI, editor engine, and output/OCR services.

The full rationale is recorded in [ADR 0013](../adr/0013-cohesive-workspace-performance-and-editor-daemon.md).

## Process entry points

### `lugsnap` (CLI)

1. Parses arguments with `clap` (`apps/cli/src/cli.rs`).
2. Resolves layered configuration through `lugsnap_io::config` unless an explicit `ocr --language` bypasses config loading.
3. Dispatches commands: `capture`, `open`, `ocr`, `info`, `config show`, `completion`.
4. Formats human or JSON output (`--json`) and maps errors to exit codes `0`, `1`, `2`, or `3`.

Capture lifecycle (`capture`):

```mermaid
sequenceDiagram
    participant U as User / Print binding
    participant CLI as lugsnap CLI
    participant CAP as lugsnap-platform capture
    participant COMP as Wayland compositor
    participant LAUNCH as launcher/IPC
    participant ED as lugsnap-desktop
    U->>CLI: lugsnap capture
    CLI->>CAP: capture selected target
    CAP->>COMP: ext-image-copy-capture-v1 or zwlr-screencopy-v1
    COMP-->>CAP: shm frame(s) + output metadata
    CAP->>CAP: compose layout + validate limits + PPM transport
    CAP-->>CLI: CapturedScreenshot (P6 PPM)
    alt --no-edit
        CLI->>CLI: export PNG or copy PNG to clipboard
    else edit
        CLI->>LAUNCH: send request (image + options)
        LAUNCH->>ED: warm daemon over Unix socket, or direct spawn fallback
        ED->>ED: decode raster off UI thread, show Slint window
        ED-->>LAUNCH: response when session closes
    end
```

Capture finishes completely before the editor window is shown, so the editor never captures its own window. Internal edit transport uses uncompressed P6 PPM bytes (fast encode and decode) instead of PNG-encoding in capture only to decode again in the editor. Export and clipboard paths convert the screenshot to PNG exactly once. No temporary screenshot file is required.

### `lugsnap-desktop` (Slint editor and daemon)

`apps/desktop/src/main.rs` supports either a direct one-shot session (`--input`/positional image or stdin) or a persistent daemon (`--daemon`). The Slint UI (`apps/desktop/ui/app.slint`, `tokens.slint`) is declarative; Rust owns document state, coordinate mapping, OCR execution, popups, clipboard, export, and session/daemon lifecycle.

## Editor daemon and IPC

To avoid paying process startup, dynamic loading, Slint/winit initialization, and font/config setup on every screenshot, the CLI launcher prefers a per-user persistent editor process:

- Socket path: `$LUGSNAP_EDITOR_SOCKET` when set, otherwise `$XDG_RUNTIME_DIR/lugsnap/editor.sock`.
- The runtime directory is mode `0700`; the socket is mode `0600`. A lock file and stale-socket recovery prevent duplicate daemons and recover after crashes. Custom socket locations inherit the security of their parent directory.
- `lugsnap-desktop --daemon [--socket PATH] [--idle-timeout SECONDS]` binds the socket, keeps one hidden Slint window/controller warm, and accepts one editor session at a time.
- The `lugsnap_platform::ipc` protocol uses explicit bounds-checked binary frames: magic + protocol version, format/fullscreen flags, bounded name/output/tool fields, and a length-prefixed image payload (maximum 256 MiB, matching the codec input limit). Responses are a small framed status/message.
- The listener reads and decodes image payloads on a background thread, then wakes the Slint event loop. A busy daemon rejects a concurrent request with a clear error instead of corrupting the active session.
- The CLI blocks per request until the editor session closes (save, copy, cancel, close, or discard), preserving synchronous capture/print-helper semantics. If the daemon cannot start or connect, the launcher falls back to spawning `lugsnap-desktop` directly with PPM on stdin.
- Idle daemons exit after 300 seconds by default (`--idle-timeout 0` disables idle exit) and remove their socket and lock on normal exit; abrupt termination leaves a stale socket that the next start recovers safely.
- `LUGSNAP_NO_DAEMON=1` disables daemon use for debugging/tests. Environment overrides are documented for advanced use; normal users do not need to configure anything.

A daemon session ends when the controller hides the window: successful save/copy, cancel, discard, or close. Save/copy encode+write+`wl-copy` run on a worker thread while the window hides for immediate feedback; a failure restores the window and reports the error. The controller exposes a session-end callback that either quits a one-shot event loop or sends the daemon response.

## State and event flow

```mermaid
flowchart LR
    SLINT[Slint UI events] --> CTRL[EditorController]
    CTRL --> DOC[EditorDocument + render cache]
    CTRL --> VIEW[ViewportState]
    CTRL --> POPUP[PopupState]
    CTRL --> TEXT[TextEditingState]
    CTRL --> OCRS[OCR interaction state + OcrTextLayout]
    CTRL --> CACHE[OcrCache]
    DOC --> RASTER[Rasterizer]
    RASTER --> SLINT
    OCRS --> SLINT
    POPUP --> SLINT
    CTRL --> OUT[Worker save/copy/OCR threads]
    OUT --> EXP[FileExporter]
    OUT --> CLIP[WlCopyClipboard]
    OUT --> SLINT
```

- `EditorDocument` is the single source of truth for image edits; Slint stores only presentation properties and vector path command strings.
- Annotation geometry remains in source-image coordinates. Crop changes the exported/view composition but never mutates source pixels or annotation coordinates.
- Viewport zoom/pan transforms only the view; editor overlays and OCR overlays are recomputed from the same transform.
- Pointer input is routed through one controller, with transient drag state separated from committed state.
- During selection move/resize/rotate drags, `EditorDocument` caches the composed base without the live annotation, so each move only redraws the live annotation instead of replaying all committed effects.
- OCR runs on a background worker thread; rendering the OCR snapshot, region crop, PNG encoding, and Tesseract execution happen off the UI thread. Only the latest operation id and source revision may update UI state.
- `TesseractEngine` caches the installed language list once per process, avoiding a `--list-langs` spawn for every recognition while still rejecting missing language packs explicitly.
- External tools (`tesseract`, `wl-copy`, `xdg-user-dir`) run through the shell-free runner with explicit timeouts; timed-out children are killed and reaped. OCR copy/show/save are non-blocking UI paths.

## Rendering and performance design

- Text is rasterized directly with `ab_glyph` (no `imageproc` dependency), preserving the previous glyph layout/kerning/alignment behavior.
- Box blur uses an exact separable sliding-window implementation (`O(area)` instead of `O(area × radius)`); tests compare its pixels against a naive reference for radii 1–64.
- Rotated annotations and rotated privacy effects no longer clone the whole canvas; rotated privacy copies only its bounded AABB region.
- A drag base cache is invalidated on state mutation/cancel/commit/undo/crop, and tests assert cached and uncached pixels match.
- Slint compiles the FemtoVG renderer by default (GPU-accelerated Wayland rendering). A software-only compatibility build is available explicitly with `cargo build -p lugsnap-desktop --no-default-features --features renderer-software`; it is not linked into distributed packages, keeping the default binary dependency graph smaller.
- Fullscreen is requested 50 ms after `show()` with automatic retries at ~110 ms and ~170 ms; this preserves reliable Wayland fullscreen application without always paying the old fixed 200 ms delay (8/8 release trials reached `fullscreen=2` at ~95–104 ms on the 1920×1080 Hyprland host).
- Release profile: `lto = "thin"`, `strip = "symbols"` (default parallel codegen; measured against the baseline in the final report).

## Application layer

- `CaptureService` coordinates target selection and capture.
- `EditorOpenService` validates and launches the desktop editor via the `EditorLauncher` port.
- `EditorOutputService` renders PNG, exports to a file, or copies to the clipboard.
- `OcrService` invokes an `OcrEngine` (file or in-memory encoded image) and optionally copies recognized text.
- Config, image, export, and process ports/errors live in the same cohesive crates as their implementations, while domain/application ports remain pure.

## UI architecture

`apps/desktop/ui/tokens.slint` centralizes colors, spacing, control sizes, typography, radii, strokes, popup geometry, and OCR colors. `app.slint` composes:

1. Top toolbar: brand, image name/dimensions, centered tools (Select, Crop, OCR, Shapes, Text, Blur, Pixelate, Undo, Redo), and right-side Copy/Save/More/Close.
2. Clipped canvas: image, crop overlay, OCR region overlay, OCR text selection highlight/caret, live annotation preview, annotation selection/handles/rotation handle, inline text editor, and OCR busy/error feedback.
3. Bottom contextual options bar: equal side zones around tool/selection-specific controls, zoom controls on the right.
4. Status strip: status message and app version.

Modal unsaved changes dialog, popovers (`PopupState`), and tooltips complete the shell. See [Editor internals](../internals/editor.md) and [ADR 0004](../adr/0004-slint-desktop-ui.md), [ADR 0009](../adr/0009-editor-ux-popup-architecture.md).

## OCR pipeline (summary)

1. Activating OCR or pressing `O` immediately runs full-image OCR on an `EditorDocument::ocr_snapshot()` (active crop plus privacy effects; ordinary annotations excluded).
2. Optional regional OCR extracts a selected in-memory raster region and uses the same pipeline.
3. A worker thread renders the snapshot, crops the region, encodes PNG, and runs Tesseract via `lugsnap_platform::ocr` (`hocr` with character boxes).
4. Results are decoded into the `OcrDocument` hierarchy (blocks → lines → words → characters) and flattened into an `OcrTextLayout` for read-only text selection.
5. Selection is an anchor/focus boundary range; copying rebuilds natural text in reading order and copies asynchronously.
6. Cache entries are keyed by source revision and region; zoom/pan/ordinary annotations do not invalidate them.

See [OCR internals](../internals/ocr.md).
