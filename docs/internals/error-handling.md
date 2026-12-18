# Error handling

## Exit codes (`apps/cli`)

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | Application/runtime error (config, I/O, validation, export, image, clipboard, OCR output failure, etc.) |
| `2` | Command-line usage error (handled by clap; plain text, not JSON) |
| `3` | Unsupported Wayland session, missing native capture protocol, or missing external dependency (`tesseract`/`wl-copy`) |

With `--json`, application errors are printed to stderr as `{"error":{"kind":"...","message":"..."}}`. Successful command output uses JSON on stdout. Usage errors remain clap plain text.

## CLI error mapping

`apps/cli/src/error.rs` maps errors to kinds/messages:

- `CaptureError::{UnsupportedSession, MissingProtocol}` → exit 3; `NoOutputs`, `OutputNotFound`, `MultipleOutputs`, `Timeout`, `Failed`, `InvalidOutput` → exit 1.
- `OcrError::MissingLanguages { missing, available, hint }` → exit 3 `missing_dependency` with all missing segments, installed languages, and install hint.
- `ToolError::MissingProgram` → exit 3; `CommandFailed`/`Io` → exit 1.
- Config, image, export, editor-launch errors (including daemon `EditorError::Remote`) → exit 1 with message. Timed-out external tools map to `ProcessError::Io` with `TimedOut` and exit 1; missing programs remain exit 3.

## Error types

- `crates/core/src/application/error.rs` — `ApplicationError`, `CaptureError`, `ClipboardError`, `EditorError` (including `Remote` daemon rejection), `ExportError`, `ImageError`, `OcrError`, `ToolError`; config errors live in `crates/io/src/config.rs` and process errors in `crates/io/src/process.rs`.
- `crates/platform/src/ocr` maps missing executable/process failures/timeouts/invalid output/language errors.
- `crates/io/src/export` distinguishes directory creation, filename rendering, name exhaustion, invalid directory, encode, and missing destination; explicit writes are atomic temp+rename and leave no temporary file on failure.
- `crates/io/src/config.rs` returns typed field/validation errors naming the offending key and value.

## Desktop error UX

- Status strip shows transient operation/error messages (`status-error` uses danger color).
- OCR failures show both a canvas error banner with the full diagnostic (missing languages, available packs, package hints) and Retry/Dismiss controls in the bottom bar; status strip shows the error.
- Missing OCR language diagnostics are never silently downgraded; Retry reruns the same requested target.
- Save/copy run on a worker thread with the window hidden for immediate feedback; failures restore the editor window (fullscreen state re-applied) and report the error instead of losing edits.
- The direct launcher captures desktop stderr and folds it into the structured editor error, so CLI `--json` output never mixes with plain desktop diagnostics; daemon busy/rejected responses return a clear error.
- Unsaved-changes dialog intercepts close when edits exist and confirmation is enabled; Save failure keeps the editor open.

## Invariants

- Errors never leave partial output files on filename exhaustion (exclusive create loops stop with `NameExhausted`) or failed explicit writes (temp files are removed).
- External process invocations used for OCR, clipboard, and XDG lookup have explicit timeouts; timed-out children are killed and reaped.
- Capture rejects layouts/frames beyond the editor pixel/dimension limits before allocating the composed image.
- OCR language validation happens before running recognition, so missing packs do not produce partial/stale results.
- Stale async OCR results are discarded without overwriting newer state.
