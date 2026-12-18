# Feature Tracker

Status labels used below:

- **Implemented** — exists in this repository and is covered by tests.
- **Partial** — a useful subset exists; the rest is listed separately.
- **Planned** — specified for a future milestone; not implemented.
- **Experimental** — exists but is not yet stable. None are exposed in this milestone.

Nothing marked Planned should be treated as working. The initial milestone deliberately implements only the foundation and a thin functional slice.

## P0 — Core

| Feature | Status | Notes |
|---|---|---|
| Screenshot capture | **Implemented** | `lugsnap capture` / `c` uses `grim` via a shell-free process runner. |
| Region selection | **Implemented** | Interactive selection with `slurp`; default target for `lugsnap capture`. Cancellation exits with code 4. |
| Fullscreen capture | **Implemented** | `--fullscreen` / `-f` runs `grim -t png -`. |
| Monitor capture | **Implemented** | `--monitor <OUTPUT>` / `-m` runs `grim -o <OUTPUT> -t png -`; monitor names are validated. |
| Image display | **Partial** | `lugsnap-desktop [IMAGE]` validates and displays an image in a Slint viewer shell. No canonicalized editor document model or zoom/pan/annotation surface yet. |
| Image annotations | **Planned** | Rectangle, circle, arrow, text, highlighter are roadmap items; no domain types or UI tools exist yet. |
| Undo and redo | **Planned** | Requires the editor document/history model. Not registered as shortcuts. |
| Clipboard | **Partial** | `lugsnap capture --copy` copies the PNG as `image/png` through `wl-copy`; `lugsnap ocr --copy` copies all recognized text. Selection-scoped copy and editor clipboard actions are planned. |
| Image export | **Partial** | PNG export to an explicit path or default `$XDG_PICTURES_DIR/Screenshots` (fallback `$HOME/Pictures/Screenshots`). Only PNG output; no format/quality options, overwrite confirmation, or editor export UI. |
| Editor keyboard shortcuts | **Planned** | Architecture and precedence are documented in `docs/EDITOR_KEYBOARD.md`; **no shortcut actions are registered** in the current viewer shell. |
| CLI | **Implemented** | `capture`/`c`, `ocr`, `info`/`i`, `config`, `completion`; global `--json`, verbosity flags, documented exit codes, JSON errors, shell completion generation. |

## P1 — OCR

| Feature | Status | Notes |
|---|---|---|
| Tesseract integration | **Implemented** | `TesseractEngine` implements `OcrEngine` by invoking `tesseract 5` and parsing TSV output. The domain/application layers do not depend on Tesseract. |
| Word recognition | **Implemented** | TSV level-5 words are exposed in the domain model and in `lugsnap --json ocr` output. |
| Bounding boxes | **Implemented** | Word boxes come from TSV `left/top/width/height`; line/block boxes are unions. Included in JSON output. |
| Recognition confidence | **Implemented** | Word confidences from TSV are clamped to 0–100 and validated as domain `Confidence`; line/block confidences are means. |
| Language configuration | **Implemented** | `[ocr] language` in `config.toml`; `--language/-l` overrides per invocation; validated Tesseract language syntax. |
| Copy all recognized text | **Implemented** | `lugsnap ocr <IMAGE> --copy` copies the recognized text through `wl-copy` (CLI). |
| Text selection overlay | **Planned** | Interactive box selection over an image in the desktop editor. |
| Copy selected text | **Planned** | Requires text selection overlay and editor clipboard actions. |
| Interactive OCR selection | **Planned** | Region/box OCR from the desktop UI; current OCR only reads existing image files from CLI. |

## P2 — Productivity

| Feature | Status | Notes |
|---|---|---|
| Blur and pixelation | **Planned** | Tools exist only in the planned shortcut table; no annotation or pixel pipeline yet. |
| Screenshot history | **Planned** | No history storage or UI. |
| Search through OCR text | **Planned** | No indexed history or search UI. |
| Advanced export options | **Planned** | Format selection, quality, filename patterns, clipboard/file combinations beyond current flags. |
| Configurable editor shortcuts | **Planned** | Keyboard architecture supports future user overrides; no keymap file parser or action registry yet. |
| Themes | **Partial** | The Slint viewer has an internal `Theme` global (dark palette, spacing, radii) as a foundation. User-selectable themes and light mode are planned. |

## P3 — Extensions

| Feature | Status | Notes |
|---|---|---|
| Alternative OCR engines | **Planned** | `OcrEngine` port is ready for another implementation; none is included. |
| QR and barcode detection | **Planned** | No detector dependency or use case. |
| Translation | **Planned** | No translation provider integration. |
| Code extraction | **Planned** | Future OCR post-processing use case. |
| AI integrations | **Planned** | No network or provider integration. |
| Plugin system | **Planned** | No plugin runtime, discovery, or IPC protocol. Requires a concrete requirement before design. |
| Batch processing | **Planned** | CLI processes one capture or one OCR image per invocation; no batch command. |

## Non-goals for the initial milestone

- X11 support or cross-platform abstractions.
- Electron, browser UI, or web technologies.
- Interactive annotations, OCR overlays, or editor shortcuts without real backing actions.
- Native wlr-screencopy or portal capture (external `grim`/`slurp` is the initial integration).
- Event bus, plugin runtime, dependency-injection framework, or async runtime.
- Licensing decisions on behalf of the project owner.

## Experimental

None. No feature is shipped behind an experimental flag or claimed as experimental in this milestone.
