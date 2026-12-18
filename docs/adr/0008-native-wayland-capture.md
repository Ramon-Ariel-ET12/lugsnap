# ADR 0008: Native Wayland Capture via wlr-capture

- Status: Accepted (transport and input limits amended by ADR 0013)
- Date: 2026-12-18

## Context

The product must capture Wayland desktops directly in Rust, without `grim`, `slurp`, other external screenshot executables, shell commands, or an interactive external selector. Requirements:

- prefer `ext-image-copy-capture-v1`, fall back to deprecated `wlr-screencopy-unstable-v1`/`zwlr-screencopy-v1` where only that exists;
- support output enumeration, monitor identification, logical geometry, scaling, transforms, correct pixel format/stride, cursor inclusion, buffer lifecycle, errors;
- compose all outputs in actual compositor layout (mixed resolutions/scales, transforms, negative positions, gaps) or report inability;
- capture completes before editor initialization;
- no universal Wayland claim; document supported compositor capabilities.

## Research

- Official `ext-image-copy-capture-v1` + `ext-image-capture-source-v1` + `ext-output-image-capture-source-manager-v1` (wayland-protocols) is the modern replacement for wlroots screencopy. It supports output and toplevel sources, sessions/frames with buffer constraints, and cursor option (`paint_cursors`).
- `zwlr-screencopy-unstable-v1` (wayland-protocols-wlr) is deprecated but widely present on wlroots compositors; v3 provides buffer/linux-dmabuf/buffer_done constraints and `overlay_cursor`.
- Low-level crates: `wayland-client` 0.31 (MIT), `wayland-protocols` 0.32 (MIT), `wayland-protocols-wlr` 0.3, `smithay-client-toolkit` 0.21.1 (MIT, windowing/seat helpers not needed for headless capture-only), and `wlr-capture` 1.12.1 (MIT OR Apache-2.0, Rust 1.95, maintained wlr-utils crate).
- `wlr-capture::wl::Client` already implements:
  - binding protocol selection via `select_protocol(globals)`: ext preferred when both, screencopy fallback, None error;
  - output enumeration with `wl_output` + `xdg-output` logical geometry, physical mode, scale, transform, logical/capture size calculation;
  - shm capture singleton via `capture_output_once` (or dma-buf if `gpu` feature enabled), pixel format conversion/stride, transform reorientation, session/frame lifecycle, cursor painting via `set_paint_cursors`;
  - typed `CaptureError` with `NoOutputs`, `OutputNotFound`, `CaptureTimeout`, `Backend` context.
- `wlr-capture` default features are `gpu` (gbm) + `toolkit` (egui/EGL/fontconfig). Neither is needed for screenshots. With `default-features = false` it builds the core Wayland capture engine on shm only; it still links/compiles `wayland-client` (system libwayland), `wayland-scanner`/protocol crates, and optionally-loaded EGL/glow support (`edgefirst-egl`, `glow`, `libloading`) for its GPU readback module. No GBM system dependency is required without `gpu`.
- `wlr-capture` is published as a reusable internal library; its README notes the public API is not yet fully stabilised between minor releases. It is pinned to `1.12.1` in workspace dependencies.

## Decision

Use `wlr-capture` 1.12.1 with `default-features = false` as the Wayland protocol/probe/frame foundation, and implement lugsnap's own testable engine layer in `lugsnap-capture`:

- `WaylandCapture` builder (`include_cursor`, `capture_all_outputs`, `preferred_output`) implements `ScreenCapture`; `probe()` returns protocol + output summaries.
- Session detection first (`WaylandSession::detect`) for clear `UnsupportedSession`; connect via `wlr_capture::wl::Client::connect`; map errors:
  - missing protocol text ("no capture protocol: neither ...") → `CaptureError::MissingProtocol` with explicit troubleshooting guidance naming both protocols and wlroots compatibility;
  - `NoOutputs`, `OutputNotFound`, `CaptureTimeout` mapped directly;
  - other backend errors → `Failed(context)`; frame raster validation → `InvalidOutput`.
- Capture flow:
  1. enumerate outputs; select monitor/preferred/sole output or all outputs;
  2. set cursor painting before sessions; capture each output with 2s budget;
  3. convert `Frame::Shm(CapturedImage)` to validated `RasterImage`; dma-buf frame is rejected in shm-only config;
  4. compose: one output keeps native resolution; multiple outputs compose on logical bounding box (opaque black canvas), physical crop via capture/logical ratio, Triangle resize to logical intersection, blit at actual layout position, alpha forced opaque;
  5. encode lossless PNG once and wrap `CapturedScreenshot`.
- No external screenshot program or shell fallback. Capture runs before `EditorOpenService` launch (tested order).
- `wlr-capture`'s `WLR_FORCE_SCREENCOPY` debug environment knob is used only for manual/CI-free fallback verification on a compositor offering both protocols; normal selection prefers ext.

## Verification

- Unit tests (`crates/capture`): protocol preference/fallback/missing; error mapping with protocol guidance; timeout/missing output/no outputs; metadata summary; single-output native capture; multi-output mixed scale/fractional scale/rotation metadata/negative coordinates/gaps; monitor selection; preferred/sole output/multiple-output error; malformed frame buffer.
- Live on development host (Hyprland 0.57.2, single 1920×1080 output):
  - `lugsnap info` showed protocol `ext-image-copy-capture-v1` and output `HDMI-A-1` logical 1920×1080, capture 1920×1080 px, scale 1, transform normal.
  - `lugsnap capture --no-edit -o ...` produced a valid 1920×1080 RGBA PNG.
  - `WLR_FORCE_SCREENCOPY=1` showed `zwlr-screencopy-v1` and also produced a valid 1920×1080 PNG.
- Multi-monitor live verification is pending (only one output on host); composition correctness is verified by fixture tests, not live compositor.

## Consequences

Positive:

- Native ext protocol preferred, real legacy fallback, no external capture tool, correct logical layout handling, typed errors, and real live verification on both protocols.
- Own composition layer is protocol-independent and thoroughly unit tested; cursor option exposed; capture failure is atomic.

Negative / trade-offs:

- Depends on a third-party library whose API may change between minor versions; pinned 1.12.1.
- Shm-only path uses CPU copies; high-resolution/multi-output capture may be slower than zero-copy dma-buf (GPU feature intentionally disabled to avoid gbm/EGL dependency and complexity).
- Multi-monitor physical behavior (especially fractional scaling/rotation) remains to be confirmed on real multi-output compositors; unsupported actual layouts fail rather than fabricate output.
- No xdg-desktop-portal/X11 fallback; unsupported sessions get a clear error.
