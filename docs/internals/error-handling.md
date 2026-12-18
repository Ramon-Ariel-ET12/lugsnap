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
- Config, image, export, editor-launch errors → exit 1 with message.

## Error types

- `crates/application/src/error.rs` — `ApplicationError`, `CaptureError`, `ClipboardError`, `EditorError`, `ExportError`, `ImageError`, `OcrError`, `ToolError`; config errors live in `crates/config/src/lib.rs` and process errors in `crates/process`.
- `crates/ocr` maps missing executable/process failures/invalid output/language errors.
- `crates/export` distinguishes directory creation, filename rendering, name exhaustion, invalid directory, and missing destination.
- `crates/config` returns typed field/validation errors naming the offending key and value.

## Desktop error UX

- Status strip shows transient operation/error messages (`status-error` uses danger color).
- OCR failures show both a canvas error banner with the full diagnostic (missing languages, available packs, package hints) and Retry/Dismiss controls in the bottom bar; status strip shows the error.
- Missing OCR language diagnostics are never silently downgraded; Retry reruns the same requested target.
- Save/copy errors keep the editor open and report the error instead of closing.
- Unsaved-changes dialog intercepts close when edits exist and confirmation is enabled; Save failure keeps the editor open.

## Invariants

- Errors never leave partial output files on filename exhaustion (exclusive create loops stop with `NameExhausted`).
- OCR language validation happens before running recognition, so missing packs do not produce partial/stale results.
- Stale async OCR results are discarded without overwriting newer state.
