# Error Handling

lugsnap uses typed errors at every layer and translates them once, at the CLI boundary, into human-readable messages, JSON errors, and exit codes.

## Error layers

### Domain (`lugsnap-domain`)

Validation errors for value objects:

- `RectError::{ZeroWidth, ZeroHeight}`
- `MonitorNameError::{Empty, ControlCharacter}`
- `CaptureImageError::EmptyImage`
- `OcrLanguageError::{Empty, EmptySegment, InvalidCharacter(char)}`
- `ConfidenceError::{NotFinite, OutOfRange}`

The domain contains no process hints, exit codes, or JSON shapes.

### Application (`lugsnap-application`)

Shared tool error:

```rust
pub enum ToolError {
    MissingProgram { program: String, hint: String },
    CommandFailed { program: String, status: String, message: String },
    Io { program: String, source: std::io::Error },
}
```

Port-specific errors:

- `CaptureError` — `UnsupportedSession(String)`, `Tool(ToolError)`, `Cancelled`, `InvalidOutput(String)`.
- `ClipboardError` — `UnsupportedSession(String)`, `Tool(ToolError)`.
- `ExportError` — `NoDestination(String)`, `Io { path, source }`.
- `OcrError` — `InputNotFound(PathBuf)`, `Tool(ToolError)`, `InvalidOutput(String)`.
- `ApplicationError` — wraps the above.

### Infrastructure

Adapters map low-level failures into these application errors:

- `lugsnap-process::ProcessError` distinguishes `MissingProgram { program, hint }` (spawn `NotFound`) from `Io`. It also reports non-zero exits as normal `CommandOutput { success: false, status, ... }`, letting each adapter decide whether non-zero means cancellation, failure, or data.
- Capture maps `slurp` successful exit with empty output, or exit code 1 with no stderr, to `CaptureError::Cancelled`; `slurp` exit with stderr or a signal/non-1 exit, and all `grim` non-zero exits, to `ToolError::CommandFailed`; bad geometry or missing PNG signature to `CaptureError::InvalidOutput`. Missing `slurp`/`grim` maps to `ToolError::MissingProgram` with installation hints.
- Clipboard maps missing `wl-copy` to `ToolError::MissingProgram` and non-zero exit to `CommandFailed`. A missing Wayland environment is `ClipboardError::UnsupportedSession` before spawning. Note that `wl-copy` output is discarded (stdout/stderr null) to avoid hangs from its forked clipboard owner, so failure `message` is usually `"no error output"`; the program and status remain.
- The Tesseract OCR adapter checks the input file first (`InputNotFound`), then maps missing `tesseract` / non-zero exit to `ToolError`, and malformed/empty TSV to `InvalidOutput` with row/column context. Filesystem validation stays in infrastructure, not the application layer.
- Export maps filesystem failures to `ExportError::Io { path, source }`; inability to determine a default directory to `NoDestination`.
- Config returns `ConfigError::{NoConfigDirectory, Io, Parse, InvalidLanguage}`. Presentation maps these to runtime errors (exit 1).

## CLI error presentation

The CLI (`apps/cli/src/error.rs`) classifies errors into stable kinds and exit codes.

| Exit code | Kind(s) | When |
|---|---|---|
| `0` | — | Success (including `--help`/`--version`) |
| `1` | `application_error` | Config load/parse/validation, image input missing, OCR engine/parse failure, export I/O, clipboard tool failure, `info`-independent runtime failures |
| `2` | — (clap) | Usage errors: unknown flags/subcommands, conflicting capture targets, invalid monitor name or language value, missing required arguments |
| `3` | `missing_dependency` | `ToolError::MissingProgram` from capture, clipboard, or OCR (for example missing `grim`, `slurp`, `wl-copy`, `tesseract`) |
| `3` | `unsupported_session` | `CaptureError::UnsupportedSession` or `ClipboardError::UnsupportedSession` (not a Wayland session) |
| `4` | `capture_cancelled` | Interactive `slurp` region selection was dismissed |

Notes:

- `lugsnap info` does not fail for missing Wayland session, missing tools, or config errors; it reports them in its output and exits 0. A failure to determine the config path is shown as unavailable. `lugsnap config` does fail with exit 1 on config errors.
- Clap handles `--help`/`--version` (exit 0, stdout) and usage errors (exit 2, stderr) directly; these are not wrapped in the JSON error format.
- On success with `--json`, exactly one JSON object is written to stdout (except `completion`, which always emits a shell script).
- On failure with `--json`, exactly one JSON error line is written to stderr:

```json
{"error":{"kind":"missing_dependency","message":"required program `grim` was not found; install grim and ensure it is on PATH (for example: sudo pacman -S grim)"}}
```

- On failure without `--json`, stderr receives `error: <message>`.
- No partial success JSON or human success output is printed when an error occurs. If export succeeds and clipboard copy then fails, the file remains on disk, no success lines were printed yet, and the clipboard failure is reported.

## Error message guidelines

- State what failed and which tool/path/value was involved.
- Include actionable hints for missing dependencies (`lugsnap_process::install_hint`): Arch examples are provided for `grim`, `slurp`, `wl-copy`, and `tesseract`.
- Do not include shell-quoted command lines because no shell is used.
- Keep JSON `kind` strings stable; changing them is a CLI contract change requiring docs/tests updates.
- Error messages may include stderr from external tools (for example Tesseract's missing-language message); they must not include credentials (lugsnap handles none).

## Logging

- `tracing` writes diagnostics to stderr only.
- Default level is `warn` scoped to lugsnap plus `warn` for dependencies. `-v` enables `debug`, `-vv` enables `trace`, `-q` limits to `error`. `RUST_LOG` overrides defaults (via `EnvFilter`).
- Logging never writes to stdout, so human output and JSON stay machine-readable.
- Current commands log key parameters at debug level (capture command, OCR image/language/copy). Errors are printed by the CLI error reporter, not duplicated by tracing.

## Desktop errors

`lugsnap-desktop` uses `DesktopError`:

- Argument errors (`ArgsError`) print `error: ...` plus usage and exit 2.
- Image loading errors (`ViewerError::NotFound`, `NotAFile`, `Read`, `Decode`) print a clear message and exit 1.
- Slint platform/initialization errors print `error: desktop platform error: ...` and exit 1.
- `--help` and `--version` exit 0 before any platform initialization.

Future editor features should define typed domain/application errors and map them to UI status messages rather than panicking in Slint callbacks.
