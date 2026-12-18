# Architecture

## Purpose

`lugsnap` is a wayland-first screenshot and OCR application with a CLI and a native Slint desktop shell. The architecture is deliberately layered so that capture, OCR, export, clipboard, and UI concerns can evolve independently. The initial milestone implements a thin vertical slice (capture → export/copy, image → OCR, and image display) without introducing speculative infrastructure such as an event bus, plugin runtime, dependency-injection framework, or async runtime.

## Workspace structure

```text
lugsnap/
├── Cargo.toml                  Workspace manifest and shared dependency versions
├── Cargo.lock                  Reproducible dependency lockfile
├── rust-toolchain.toml         Stable toolchain with rustfmt and clippy
├── .editorconfig
├── .gitignore
├── README.md
├── .github/workflows/ci.yml
├── apps/
│   ├── cli/                    `lugsnap` binary: clap CLI, output, exit codes
│   └── desktop/                `lugsnap-desktop` binary: Slint viewer shell
├── crates/
│   ├── domain/                 Pure domain entities, value objects, validation
│   ├── application/            Use cases and port traits
│   ├── capture/                Wayland screenshot adapter (slurp + grim)
│   ├── platform-wayland/       Wayland session detection, executable lookup
│   ├── process/                Shell-free external process runner
│   ├── clipboard/              wl-copy adapter
│   ├── ocr/                    Tesseract 5 TSV adapter
│   ├── export/                 PNG file export and default destination
│   └── config/                 XDG configuration path/loading/validation
├── docs/
│   └── decisions/              Architecture Decision Records
└── assets/                     Reserved for future icons/screenshots (empty now)
```

Crates are created only where there is a real responsibility or dependency boundary. There is intentionally no `image` crate yet: no image decoding/encoding code is reused beyond Slint's loader and capture/OCR byte handling. A future annotation engine that needs pixel operations should add a focused crate then.

## Layers and responsibilities

### Domain — `lugsnap-domain`

The domain layer contains business vocabulary and invariants only:

- `geometry::Rect` — a non-empty integer rectangle (negative origins allowed).
- `capture::{CaptureTarget, MonitorName, CapturedScreenshot}` — what to capture and the resulting PNG bytes plus optional selected region.
- `ocr::{OcrLanguage, OcrOptions, Confidence, OcrWord, OcrLine, OcrBlock, OcrDocument}` — structured recognition model with validation and aggregate text.
- Domain-specific validation errors.

It has no dependency on Slint, CLI frameworks, process execution, filesystems, Wayland, or serialization. It depends only on `thiserror` for structured error traits.

### Application — `lugsnap-application`

The application layer coordinates use cases and defines contracts that infrastructure implements.

Ports (all in `ports.rs`):

| Port | Contract | Typical adapter |
|---|---|---|
| `ScreenCapture` | `capture(&CaptureTarget) -> Result<CapturedScreenshot, CaptureError>` | `lugsnap-capture` |
| `ImageExporter` | `export(&ExportRequest) -> Result<PathBuf, ExportError>` | `lugsnap-export` |
| `Clipboard` | `copy_image_png(&[u8])`, `copy_text(&str)` | `lugsnap-clipboard` |
| `OcrEngine` | `recognize(&OcrRequest) -> Result<OcrDocument, OcrError>` | `lugsnap-ocr` |

Use cases:

- `CaptureService<C, E, B>::execute(CaptureCommand) -> Result<CaptureResult, ApplicationError>`
  1. Captures the target.
  2. Exports when an explicit `output` is supplied **or** when `copy` is false (the default-save case). Export runs before clipboard copy so a failed write does not produce a misleading clipboard state.
  3. Copies when requested.
  4. Returns target details, selected region, exported path, and copy status.
- `OcrService<O, C>::execute(OcrCommand) -> Result<OcrResult, ApplicationError>`
  1. Calls the OCR engine (the adapter validates that the input path exists).
  2. Optionally copies the recognized text.
  3. Returns the structured document and copy status.

The application layer depends only on the domain crate plus `thiserror`. It knows nothing about `grim`, `slurp`, `wl-copy`, `tesseract`, Slint, or clap.

### Infrastructure adapters

- `lugsnap-process` — `ProcessRunner` trait and `SystemRunner` built on `std::process::Command`. Executes programs directly with argument vectors (never through a shell), handles stdin piping, optional output capture/discard, missing-program detection with installation hints, and status/error reporting. `CommandRequest`/`CommandOutput` are the shared command vocabulary.
- `lugsnap-platform-wayland` — `WaylandSession::detect()` validates `WAYLAND_DISPLAY` and `XDG_SESSION_TYPE`; `find_program()` locates executable files on `PATH` for diagnostics and error messages.
- `lugsnap-capture` — `WaylandCapture` implements `ScreenCapture`. It validates the Wayland session, runs `slurp` for interactive regions, parses slurp geometry (`x,y wxh`), then runs `grim -t png -` with `-g <geometry>` or `-o <output>`. It validates the PNG signature and maps cancellations and tool failures to application errors.
- `lugsnap-clipboard` — `WlCopyClipboard` implements `Clipboard`. It checks the Wayland session and runs `wl-copy` with stdin bytes, discarding stdout/stderr to avoid hanging on the forked clipboard owner.
- `lugsnap-ocr` — `TesseractEngine` implements `OcrEngine`. It invokes `tesseract <image> stdout -l <language> tsv`, parses Tesseract 5 TSV output, and builds blocks/lines/words with union bounding boxes and mean confidences.
- `lugsnap-export` — `FileExporter` implements `ImageExporter`. It writes explicit destinations verbatim or creates a unique `lugsnap-<timestamp>.png` under `$XDG_PICTURES_DIR/Screenshots` / `$HOME/Pictures/Screenshots`.
- `lugsnap-config` — XDG path resolution and TOML loading (`Config` with `[ocr] language`) using `serde` and `toml`, domain validation, and unknown-field rejection. Configuration is not hidden inside infrastructure adapters; presentation loads it and passes values into use cases.

Infrastructure crates may depend on `lugsnap-application` (for port traits and shared error types) and `lugsnap-domain`; they do not depend on presentation crates.

### Presentation

- `apps/cli` (`lugsnap` package) — clap derive definitions, command handlers, logging setup, JSON/human rendering, error classification and exit codes. It is the composition root for the CLI: it constructs concrete adapters (`WaylandCapture`, `FileExporter`, `WlCopyClipboard`, `TesseractEngine`) and invokes application services. It also gathers `info` diagnostics from `lugsnap-platform-wayland` and `lugsnap-config`; `info` is a presentation diagnostic, not a business use case.
- `apps/desktop` (`lugsnap-desktop` package) — Slint UI compiled at build time from `ui/app.slint`. `main.rs` parses arguments, calls the `viewer` module to validate/load an image path, and binds it to the generated `AppWindow`. The UI contains a theme foundation and a viewer shell. It currently has no editing actions, callbacks, or fake shortcuts. Slint's item-tree macros expand to scoped `#[allow(unsafe_code)]` items, which is incompatible with a crate-level `forbid`; the desktop binary therefore uses `#![deny(unsafe_code)]` so hand-written code remains unsafe-free while the generated macro code compiles. All other hand-written crates use `#![forbid(unsafe_code)]`.

Presentation depends on application and infrastructure to wire implementations. Presentation must not contain duplicated business rules; future desktop features (OCR action, save/export, copy) should call application services or new use cases, not reimplement CLI handlers.

## Dependency rules

```text
lugsnap-domain
    ↑
lugsnap-application ───────────────┐
    ↑                              │
    ├── lugsnap-capture            │  implements ports
    ├── lugsnap-clipboard          │
    ├── lugsnap-ocr                │
    ├── lugsnap-export             │
    │                              │
lugsnap-process (independent)      │
lugsnap-platform-wayland (independent)
lugsnap-config → lugsnap-domain    │
                                   │
apps/cli ──────────────────────────┘  constructs adapters, invokes use cases
apps/desktop → slint (viewer only; future features must use application use cases)
```

Rules enforced by review and crate manifests:

1. Domain stays independent of UI, process, Wayland, CLI, filesystem, and serialization.
2. Application depends only on domain contracts.
3. Infrastructure implements application ports and is replaceable.
4. Presentation invokes application use cases and composes adapters.
5. No cycles. `lugsnap-process` and `lugsnap-platform-wayland` are leaf helpers with no dependency on other workspace crates.
6. No global mutable state.
7. No async runtime is used yet. All current operations are synchronous and short-lived; the desktop UI is single-threaded and any future long-running work (OCR on large images, decoding, export) must run on a worker thread and deliver results back through `slint::invoke_from_event_loop`.
8. No event bus, plugin runtime, or DI framework exists; generics over port traits and explicit composition are sufficient for the current scope.

## Main flows

### Capture flow

```text
lugsnap capture
  → clap parses target (-r default / -f / -m), output, copy
  → CaptureService::execute
      → WaylandCapture::capture
          → WaylandSession::detect (WAYLAND_DISPLAY / XDG_SESSION_TYPE)
          → slurp (region only) → parse Rect
          → grim -g/-o ... -t png - → validate PNG signature
      → FileExporter::export (if output given or not copy-only)
          → explicit path, or unique default in Pictures/Screenshots
      → WlCopyClipboard::copy_image_png (if --copy)
          → wl-copy -t image/png with stdin bytes, discarded output
  → human or JSON success output
```

Failure mapping:

- Missing `slurp`/`grim` → `CaptureError::Tool(ToolError::MissingProgram)` → CLI exit 3, `missing_dependency`.
- No Wayland session → `CaptureError::UnsupportedSession` → exit 3, `unsupported_session`.
- Dismissed region selection → `CaptureError::Cancelled` → exit 4, `capture_cancelled`.
- Non-zero grim/slurp with diagnostics, invalid geometry/PNG, export I/O, clipboard failure → exit 1, `application_error`.

### OCR flow

```text
lugsnap ocr IMAGE
  → load config (default eng) + optional --language override
  → OcrService::execute
      → TesseractEngine::recognize
          → verify IMAGE is an existing file (InputNotFound)
          → tesseract IMAGE stdout -l LANG tsv
          → parse TSV header/rows
          → group/re-sort words into lines/blocks
          → union bounding boxes, mean confidences
      → WlCopyClipboard::copy_text (if --copy)
  → human text or JSON document
```

### Desktop viewer flow

`lugsnap-desktop [IMAGE]` parses arguments (`args.rs`), validates/decodes an image with `slint::Image::load_from_path` (`viewer.rs`), instantiates `AppWindow`, sets generated properties (`screenshot`, `has_image`, `image_name`, `status_text`, `window_title`, `app_version`), and runs the Slint event loop. `--help` and `--version` exit before initializing the UI.

## Configuration

- Path: `$XDG_CONFIG_HOME/lugsnap/config.toml` if `XDG_CONFIG_HOME` is absolute; otherwise `$HOME/.config/lugsnap/config.toml`. A relative `XDG_CONFIG_HOME` is ignored per the XDG base directory specification.
- Missing file → defaults (`ocr.language = "eng"`).
- Schema:
  ```toml
  [ocr]
  language = "eng"
  ```
- Unknown fields and invalid languages are errors. `lugsnap config` and `lugsnap info` report path/existence; `lugsnap ocr` uses the configured language when `--language` is not given.

## Security and process execution

- Every external program goes through `lugsnap-process` `CommandRequest`/`ProcessRunner`.
- Programs receive explicit argument vectors; no shell is invoked, no `sh -c`, and no user-controlled string is concatenated into a command line.
- User-controlled values (monitor names, languages, image paths, output paths) are passed as individual `OsString` arguments or validated domain values.
- Missing executables produce an error with an install hint instead of a panic.
- `wl-copy` output is discarded because its forked clipboard owner can inherit pipes and cause hangs; stdin is written and closed before waiting on the parent process.
- No production path uses `unwrap`/`expect` for fallible operations; tests may use them for fixtures.
- No credentials or user secrets are stored by lugsnap.

## How to add a new feature

Example: add a rectangle annotation.

1. **Domain**: add annotation types (for example `Annotation::Rectangle { rect, style }`) and validation rules in `lugsnap-domain` if they are business concepts independent of UI.
2. **Application**: add ports/use cases as needed. For an in-memory editor document this may be an editor use case handling undo/redo stacks; file save/export should go through `ImageExporter` (or a new port) rather than filesystem code in the UI.
3. **Infrastructure**: add a pixel-rendering crate or extend the export adapter if rasterization is infrastructure; keep it replaceable behind a port.
4. **Presentation**: implement Slint components in `apps/desktop/ui/` and bind them to application use cases in small modules. Do not put business rules in Slint callbacks. Register only real actions in the keyboard map.
5. **Tests**: domain unit tests for invariants, application tests with mock ports, adapter tests for external tools, CLI integration tests when CLI behavior changes.
6. **Docs**: update `docs/FEATURES.md`, `docs/ROADMAP.md`, and ADRs/architecture docs; add an ADR for significant architectural choices.

## How to replace an infrastructure implementation

1. Implement the relevant port trait from `lugsnap_application::ports` in a new or existing infrastructure crate.
2. Map adapter-specific failures into the shared `ToolError` / `CaptureError` / `OcrError` / `ClipboardError` / `ExportError` variants (or add a new variant and update the CLI mapping).
3. Keep the port trait and domain types unchanged.
4. Wire the new adapter in the presentation composition root (`apps/cli/src/commands/...`; future desktop composition).
5. Add adapter tests using fakes/scripted process runners and keep CLI integration tests passing.

For example, a future native wlr-screencopy adapter would implement `ScreenCapture` and replace `WaylandCapture` in CLI composition without touching `CaptureService`, export, or clipboard code. A new OCR engine implements `OcrEngine`; `OcrService` and the CLI JSON serializer do not need changes.

## Extension points reserved for later milestones

- Editor input/keymap architecture (ADR 0006, `docs/EDITOR_KEYBOARD.md`) — designed independently of widget components; not implemented yet.
- Pixel/annotation crate — deferred until annotations require shared pixel operations.
- Portal-based capture and X11 — out of scope for the initial architecture; would be additional `ScreenCapture` implementations if requirements justify them.
- Plugin runtime and alternative OCR engines (P3) — require a concrete requirement before introducing process isolation, discovery, or messaging infrastructure.

## Known limitations in this milestone

- Capture uses external `grim`/`slurp`; it requires a wlroots-compatible compositor and does not capture via xdg-desktop-portal.
- Slurp geometry is logical layout space; `grim` output pixels may differ under fractional scaling. The adapter does not attempt to scale or re-map coordinates.
- Tesseract integration uses default page segmentation (no `--psm` option exposed yet) and a single language selection per call; no hOCR/PDF output or live progress.
- The desktop viewer is display-only; it has no editing, annotation, OCR overlay, export, or shortcut handling.
- Default screenshot naming uses Unix epoch milliseconds plus a collision suffix; it is unique but not human-formatted as a calendar date.
- The CLI loads configuration synchronously and errors on malformed files; there is no `config init` command. When `lugsnap ocr --language` is supplied, the config file is not read at all, so a broken config does not block an explicit language override.
- External command execution has no per-command timeout or output-size cap in this milestone. `slurp` is intentionally interactive and waits for the user; `grim`, `wl-copy`, and `tesseract` output is buffered in memory. Hardening limits/timeouts are a future improvement.
- Slint features include both software and FemtoVG renderers; headless CI compiles the desktop crate but cannot open a window. Runtime renderer selection can be controlled with `SLINT_BACKEND` (for example `SLINT_BACKEND=winit-software`).
