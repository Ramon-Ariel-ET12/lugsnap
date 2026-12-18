# ADR 0004: Slint Desktop UI and Initial Viewer Shell

- Status: Accepted
- Date: 2026-12-17

## Context

lugsnap needs a native, lightweight desktop UI on Linux Wayland with declarative components and clear separation from application logic. Web technologies and Electron are explicitly excluded. The first milestone should establish a compiling, launchable desktop shell with a real image-loading entry point, without pretending annotations or OCR overlays exist.

## Decision

- Use **Slint 1.19.1** with explicit minimal features:
  ```toml
  default-features = false
  features = ["compat-1-18", "std", "backend-winit-wayland",
              "renderer-software", "renderer-femtovg", "accessibility"]
  ```
  This keeps Wayland support, a CPU software renderer and FemtoVG renderer, and accessibility while omitting default features that pull X11/system tray extras. `compat-1-18` is required by Slint 1.19.1 (there is no `compat-1-19` feature).
- Compile `apps/desktop/ui/app.slint` at build time with `slint-build`.
- Keep the Slint markup declarative: `AppWindow` exposes input properties (`screenshot`, `has_image`, `image_name`, `status_text`, `window_title`, `app_version`) and a `Theme` global for colors/spacing/radius. It currently has no callbacks or actions.
- Rust side is split into small modules:
  - `main.rs` parses launch arguments, maps errors to exit codes, wires `AppWindow`, runs the Slint loop.
  - `args.rs` implements `--help`, `--version`, one optional image path, `--` separator, and usage errors (exit 2).
  - `viewer.rs` validates file existence/type, loads the image via `slint::Image::load_from_path`, derives display name/title, and maps decode/I/O errors.
- The UI is honestly labeled as a viewer shell: it displays a loaded image or a "No screenshot loaded" placeholder and states that annotation, OCR selection, and export controls are not implemented. No non-functional buttons or shortcuts are added.
- Use `#![deny(unsafe_code)]` in the desktop binary because Slint's item-tree macros expand to scoped `#[allow(unsafe_code)]` items, which conflict with a crate-level `forbid`. Hand-written code remains unsafe-free; all other crates use `forbid`.
- Slint's UI is single-threaded: future expensive work (OCR, large image transforms) must use worker threads and `slint::invoke_from_event_loop`, never block the UI thread.
- System dependencies: `pkg-config`, Fontconfig, `libxkbcommon`, and Wayland client libraries are required to build/run the desktop viewer (Arch: `pkg-config`, `fontconfig`, `libxkbcommon`, `wayland`; Debian/Ubuntu: `pkg-config`, `libfontconfig1-dev`, `libxkbcommon-dev`, `libwayland-dev`). Renderer runtime needs are handled by Slint software rendering or Mesa EGL for FemtoVG.

## Licensing note

Slint 1.19.1 is offered under `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`. Using Slint in an open-source project generally requires GPLv3-compatible licensing unless the Slint Royalty-free or commercial terms are used. The lugsnap project has **no license decision yet** and adds no LICENSE file; the owner must resolve project licensing and Slint terms before redistribution. This ADR does not grant a license or provide legal advice.

## Consequences

Positive:

- Native declarative UI with no browser/Electron runtime and a small Rust API.
- Compiles and launches on Wayland; tested with `SLINT_BACKEND=winit-software` in the development session.
- Clear separation: Slint markup holds presentation/theme only; Rust modules handle arguments and image loading.
- Honest milestone boundary: no fake annotation/OCR UI.

Negative / trade-offs:

- Linux desktop builds require system libraries (Fontconfig, xkbcommon, pkg-config), complicating CI; CI installs these packages.
- Headless environments can compile/test but cannot open the UI; no automated visual UI tests yet.
- Slint license choice must be resolved by the project owner before distributing binaries.
- The desktop app does not yet use application use cases because the only implemented desktop behavior is presentation-level image viewing; future editor features must not duplicate CLI business logic.

## Related

- `README.md` (License)
- `docs/ARCHITECTURE.md`
- ADR 0001 (layered workspace)
- `apps/desktop/ui/app.slint`
