# Capture internals

`crates/capture` performs native Wayland screenshots through `wlr-capture 1.12.1` (`default-features = false`). `grim`, `slurp`, and shell orchestration are not used.

## Protocol selection

1. `lugsnap info` / capture probes the compositor for `ext-image-copy-capture-v1` + `ext-output-image-capture-source-manager-v1` (preferred).
2. If unavailable, it uses `zwlr-screencopy-v1` (wlroots v3+) fallback. `WLR_FORCE_SCREENCOPY=1` forces fallback for verification.
3. Unsupported sessions or missing protocols map to `CaptureError::{UnsupportedSession, MissingProtocol, ...}` (CLI exit code 3).

Capture uses `wlr_capture::wl::Client`; frames arrive over shared memory and are composed/encoded as PNG. Capture has a timeout (2 seconds) and rejects malformed or incomplete frames.

## Outputs and composition

- `capture_all_outputs = true` captures every output and composes them in the compositor's logical layout.
- `capture_all_outputs = false` selects `preferred_output` (or `--monitor`) or requires `--monitor` when multiple outputs exist.
- Output metadata includes logical position, logical size, transform/rotation, scale (including fractional scale), and opaque gaps. `compose_outputs` places frames on a transparent canvas, applies transforms/scaling/fractional rounding deterministically, and fills uncovered gaps opaque.
- `include_cursor = true` asks the compositor to paint cursors into captured frames.
- Capture completes before the editor process is spawned. The CLI streams encoded PNG bytes to `lugsnap-desktop` over stdin; no temp file is required.

## Platform helpers

`crates/platform-wayland` detects the Wayland session (`WAYLAND_DISPLAY`) and resolves executables on `PATH` (`tesseract`, `wl-copy`). `crates/process` is a shell-free `std::process::Command` wrapper with stdin payload support, shared by OCR and clipboard adapters; capture does not spawn external programs.

## Testing limits

Protocol selection, metadata handling, mixed-scale/rotated/negative-position layouts, fractional scales, gaps, and malformed frames are covered by mock/unit tests in `crates/capture`. Live verification on a single wlroots/Hyprland output covers both protocols; physical multi-monitor hardware is a manual check.
