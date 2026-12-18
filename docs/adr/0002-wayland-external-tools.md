# ADR 0002: Wayland Capture Through grim/slurp and wl-copy

- Status: Superseded for screenshot capture by ADR 0008 (wl-copy clipboard decision remains)
- Date: 2026-12-17

## Context

The initial milestone needed real Wayland capture and clipboard support quickly without implementing native protocol clients. X11 and cross-platform support were out of scope.

## Original decision (historical)

- Screenshot capture used external `grim` and `slurp` via the shell-free `lugsnap-process` runner: region selection with slurp, capture with grim (`-g`, `-o`, PNG or PPM output to stdout), decode validation, cancellation on slurp exit 1/empty stderr.
- Clipboard uses `wl-copy` (external executable) with `-t image/png` for images and plain `wl-copy` for text, stdin bytes written and closed, stdout/stderr discarded to avoid forked owner hangs.
- Missing executables map to `ToolError::MissingProgram` with install hints (CLI exit 3).

## Superseded capture part

`grim`/`slurp` are removed. Capture is now native via `wlr-capture` (ADR 0008); no external screenshot executable or shell path exists. The `wl-copy` clipboard integration remains justified as an unrelated external tool and is retained.

## Consequences

Positive:

- Clipboard behavior and shell-free argument-vector execution remain tested.
- Capture no longer depends on grim/slurp availability, section parsing, or their limitations.

Negative / trade-offs:

- `wl-copy` remains an optional external runtime dependency for clipboard image/text operations; failures can lack diagnostics because output is discarded to prevent owner hangs.
- Legacy docs/tests mentioning grim/slurp were rewritten; old `region`/`Cancelled` semantics are gone.
