# ADR 0005: CLI and Error Conventions

- Status: Accepted (amended by ADR 0007/0008: native capture, new commands, exit codes 0/1/2/3)
- Date: 2026-12-17

## Decision

- Command tree (clap derive only):
  - `lugsnap capture` (alias `c`): default whole-desktop native capture + fullscreen editor; `--monitor <OUTPUT>`, `--no-edit`, `-o/--output`, `-c/--copy`, `--windowed`/`--fullscreen`, `--initial-tool`. `--no-edit` conflicts with editor-only flags. Region/screen capture flags and root `-i` options were removed.
  - `lugsnap open <IMAGE>`: open file or stdin `-` (PNG/PPM) with `--windowed/--fullscreen`, `-o/--output`, `--initial-tool`.
  - `lugsnap ocr <IMAGE>`: `-l/--language`, `-c/--copy`; `--language` skips config loading.
  - `lugsnap config show`, `lugsnap info` (alias `i`), `lugsnap completion <SHELL>`.
  - Global `--json`, `-v/--verbose`, `-q/--quiet`. No arguments prints help and exits 0.
- `--json`: successful output is JSON on stdout; application errors are `{"error":{"kind","message"}}` on stderr (`unsupported_session`, `missing_capture_protocol`, `missing_dependency`, `application_error`). Clap usage errors stay plain text on stderr (even with `--json`) and exit 2.
- Exit codes: 0 success; 1 application/runtime; 2 usage; 3 unsupported Wayland session/missing native capture protocol/missing external dependency. Exit 4 (region cancelled) removed.
- Help: concise root help with copy-paste examples for primary capture, `--no-edit`, `--monitor`, windowed, open, stdin, OCR, config; capture/open subcommand help details overrides.
- Errors classify at the CLI boundary from typed application errors; logs/errors/warnings go to stderr, data/output to stdout. No custom registry/help generator.

## Consequences

Positive:

- Simple primary workflow and unambiguous flags (`--monitor` for output, `--fullscreen/--windowed` for editor mode).
- Stable parseable error contract and documented exit codes.
- No stale grim/slurp/region flags in help or tests.

Negative / trade-offs:

- Removed root `-i`/`-r`/`-s`/`--region`/`--screen` flags are breaking changes from the earlier uncommitted/milestone CLI; docs/scripts/tests updated together.
- Exit code 3 conflates session/protocol/dependency conditions by design, distinguished by JSON `kind`.
