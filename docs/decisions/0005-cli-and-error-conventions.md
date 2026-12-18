# ADR 0005: CLI Structure, Output, Logging, and Exit Codes

- Status: Accepted
- Date: 2026-12-17

## Context

lugsnap needs a scriptable CLI with subcommands, short/long options, aliases, contextual help, shell completion, JSON output, consistent exit codes, and clear error handling. It must not include commands that silently do nothing, and it must avoid ambiguous aliases.

## Decision

- Use `clap` 4 derive with `clap_complete` for completion generation.
- Command tree:
  - `capture` (alias `c`): `-r/--region`, `-f/--fullscreen`, `-m/--monitor <OUTPUT>`, `-o/--output <FILE>`, `-c/--copy`. Target flags are mutually exclusive; default is interactive region. Monitor names validate via domain `MonitorName` at parse time (usage error exit 2).
  - `ocr <IMAGE>`: `-l/--language <LANG>` (validated via domain `OcrLanguage` at parse time; defaults to config), `-c/--copy`.
  - `info` (alias `i`): reports session, tool availability/paths, config path/existence, default capture; never fails merely because Wayland/tools/config are unavailable.
  - `config`: shows config path, existence, and effective `[ocr] language`.
  - `completion <SHELL>`: prints completion script to stdout for bash, zsh, fish, elvish, PowerShell.
  - No subcommand prints contextual help and exits 2 (`arg_required_else_help`).
- Global flags: `--json`, `-v/--verbose` (count), `-q/--quiet` (conflicts with verbose). Logging uses `tracing`/`tracing-subscriber` to **stderr only**, with `RUST_LOG` override; stdout remains clean for human/JSON output.
- Output:
  - Human capture prints `Saved screenshot to <path>` and/or `Copied screenshot to clipboard`.
  - Human OCR prints recognized text only to stdout; copy confirmation goes to stderr.
  - JSON success output is one line on stdout with stable field names; OCR JSON includes nested blocks/lines/words with bounding boxes and numeric confidences. Paths are lossy UTF-8 strings in JSON.
- Exit codes:
  - `0` success
  - `1` application/runtime error
  - `2` CLI usage error (clap; also desktop argument errors)
  - `3` missing external dependency or unsupported Wayland session
  - `4` capture cancelled
- Error classification lives in `apps/cli/src/error.rs`:
  - `CaptureError::Cancelled` → `capture_cancelled`, exit 4.
  - `ToolError::MissingProgram` from capture/clipboard/OCR → `missing_dependency`, exit 3.
  - `UnsupportedSession` from capture/clipboard → `unsupported_session`, exit 3.
  - everything else → `application_error`, exit 1.
- With `--json`, errors are a single JSON line on stderr: `{"error":{"kind":"...","message":"..."}}`. Human errors are `error: <message>` on stderr. No success output is emitted before a failure is detected.
- Tests are integration tests invoking the built binary with sandboxed temp directories and fake external scripts on a minimal PATH, plus unit tests for argument parsing, error classification, and formatting.

## Consequences

Positive:

- Script-friendly JSON and stable exit codes; human output remains readable.
- Aliases and flags match documented workflow without ambiguity or placeholder commands.
- stderr-only logging keeps JSON parseable.
- Command handlers are thin: they build commands, call application services, and render results.

Negative / trade-offs:

- `info` is a presentation diagnostic that queries infrastructure directly rather than through an application use case; acceptable because it reports environment state, not business behavior.
- `lugsnap config` assumes config path resolution succeeds; without HOME/XDG_CONFIG_HOME it exits 1 (info degrades gracefully instead).
- Default screenshot filenames use epoch milliseconds rather than formatted calendar dates.
- Shell completion is printed, not installed automatically.

## Related

- `docs/ERROR_HANDLING.md`
- `README.md` (Usage / exit codes)
- ADR 0001 (layered workspace)
