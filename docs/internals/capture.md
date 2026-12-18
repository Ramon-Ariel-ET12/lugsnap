# Capture internals

`crates/platform/src/capture.rs` performs native Wayland screenshots through `wlr-capture 1.12.1` (`default-features = false`). `grim`, `slurp`, and shell orchestration are not used.

## Protocol selection

1. `lugsnap info` / capture probes the compositor for `ext-image-copy-capture-v1` + `ext-output-image-capture-source-manager-v1` (preferred).
2. If unavailable, it uses `zwlr-screencopy-v1` (wlroots v3+) fallback. `WLR_FORCE_SCREENCOPY=1` forces fallback for verification.
3. Unsupported sessions or missing protocols map to `CaptureError::{UnsupportedSession, MissingProtocol, ...}` (CLI exit code 3).

Capture uses `wlr_capture::wl::Client`; frames arrive over shared memory, are composed in logical layout, validated against the editor limits (`MAX_IMAGE_DIMENSION = 16_384`, `MAX_IMAGE_PIXELS = 40_000_000`, overflow-safe bounds), and encoded as P6 PPM for fast internal transport. Export and clipboard adapters convert to PNG once. Capture has a timeout (2 seconds) and rejects malformed, incomplete, or oversized frames/layouts before allocating the composed canvas.

## Outputs and composition

- `capture_all_outputs = true` captures every output and composes them in the compositor's logical layout.
- `capture_all_outputs = false` selects `preferred_output` (or `--monitor`) or requires `--monitor` when multiple outputs exist.
- Output metadata includes logical position, logical size, transform/rotation, scale (including fractional scale), and opaque gaps. `compose_outputs` places frames on a transparent canvas, applies transforms/scaling/fractional rounding deterministically, and fills uncovered gaps opaque.
- `include_cursor = true` asks the compositor to paint cursors into captured frames.
- Capture completes before the editor is displayed. The CLI sends PPM bytes plus launch options to the persistent editor daemon over a Unix socket, or falls back to streaming PPM to `lugsnap-desktop` stdin; no temporary screenshot file is required.

## Platform helpers

`crates/platform/src/wayland.rs` detects the Wayland session (`WAYLAND_DISPLAY`) and resolves executables on `PATH` (`tesseract`, `wl-copy`). `crates/io/src/process.rs` is a shell-free `std::process::Command` wrapper with stdin payload support, optional wall-clock timeouts, and child kill/reap on timeout; it is shared by OCR, clipboard, and XDG user-dir adapters, while capture does not spawn external programs. `crates/platform/src/launcher.rs` and `ipc.rs` handle editor daemon IPC and direct-spawn fallback.

## Testing limits

Protocol selection, metadata handling, mixed-scale/rotated/negative-position layouts, fractional scales, gaps, malformed frames, and oversized layout rejection are covered by mock/unit tests in `crates/platform`. Live verification on a single wlroots/Hyprland output covers both protocols; physical multi-monitor hardware is a manual check.
