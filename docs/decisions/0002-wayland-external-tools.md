# ADR 0002: Wayland Capture Through grim/slurp and wl-copy

- Status: Accepted
- Date: 2026-12-17

## Context

lugsnap targets Linux Wayland desktops with wlroots-compatible functionality (for example Hyprland and Sway). The initial milestone needs real screenshot capture and clipboard integration without writing native protocol clients or taking on a heavy toolkit dependency. X11 and cross-platform support are out of scope.

## Decision

- Integrate with the system utilities `grim` (capture), `slurp` (interactive region selection), and `wl-copy` (clipboard) through the shared `lugsnap-process` crate.
- Execute programs directly with `std::process::Command` and explicit argument vectors. Never use `sh -c`, shell interpolation, or string-concatenated command lines. User inputs (monitor name, language, paths) are validated domain values or individual `OsString` arguments.
- Detect a Wayland session via `WAYLAND_DISPLAY` and `XDG_SESSION_TYPE` in `lugsnap-platform-wayland`; missing/non-Wayland sessions map to `UnsupportedSession` (CLI exit 3).
- Capture flow:
  - Region (default): run `slurp`, parse `x,y wxh` into `Rect` (negative origins allowed), run `grim -g <rect> -t png -`.
  - Fullscreen: `grim -t png -`.
  - Monitor: `grim -o <name> -t png -`.
  - Validate the PNG signature on stdout; empty slurp output or exit without stderr means cancellation.
- Clipboard: run `wl-copy [-t image/png]` with stdin bytes and **discard stdout/stderr** to avoid hangs from its forked clipboard owner.
- Map missing executables to `ToolError::MissingProgram` with installation hints and non-zero exits to `ToolError::CommandFailed` with stderr context.
- Do not implement X11, xdg-desktop-portal, or native wlr-screencopy in this milestone; those would be alternative `ScreenCapture` implementations if future requirements justify them.

## Consequences

Positive:

- Working capture and clipboard on wlroots-compatible compositors with a small Rust dependency footprint.
- Shell-free invocation eliminates command injection through user-controlled values.
- Adapter is testable with scripted `ProcessRunner` fakes and CLI tests with fake executables on `PATH`.
- Capture logic sits behind `ScreenCapture` and can be replaced later without touching application/export code.

Negative / trade-offs:

- Requires external tools at runtime; missing tools produce runtime errors rather than bundling capture logic.
- Does not work on compositors lacking `wlr-screencopy`/`wlr-layer-shell` (for example GNOME Shell) without a future portal adapter.
- slurp geometry is logical layout space while grim output pixels depend on scale; the initial adapter does not remap coordinates for fractional scaling.
- `wl-copy` discarding output hides its stderr, so failure messages usually say "no error output"; program/status remain available.

## Related

- `docs/ARCHITECTURE.md`
- `docs/ERROR_HANDLING.md`
- ADR 0001 (layered workspace)
