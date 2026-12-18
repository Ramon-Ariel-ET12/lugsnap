# ADR 0004: Slint Desktop Editor UI

- Status: Accepted (amended: real top-toolbar editor, themes, fullscreen; layout/controls superseded by ADRs 0009 and 0010; renderer selection, async save, and fullscreen delay amended by ADR 0013)
- Date: 2026-12-17

## Context

lugsnap needs a native, lightweight Linux Wayland desktop UI with declarative components and clear separation from application logic; web/Electron is excluded. The editor needs immediate fullscreen startup, a minimalist top toolbar, canvas interaction, real tools, OCR overlay, zoom/pan, output actions, themes, and unsaved-change handling without putting capture/IO/business rules in Slint.

## Decision

- Use Slint 1.19.1 with default features disabled: `compat-1-18`, `std`, `backend-winit-wayland`, `renderer-software`, `renderer-femtovg`, `accessibility`.
- UI is compiled at build time from `apps/desktop/ui/app.slint`; `apps/desktop/src` parses args, loads config/settings, loads image, and owns `EditorController` bridging Slint callbacks to `EditorDocument`, output services, and OCR worker.
- Layout (amended by ADR 0009): 48px top toolbar with equal side zones around centered tools (Select/Crop/OCR/Shapes/Text/Blur/Pixelate/Undo/Redo) and Copy/Save/More/Close right; central clipped canvas; fixed 48px bottom contextual options bar with centered active-tool options and zoom/Fit right; 24px status strip; no floating properties panel. Design tokens live in `ui/tokens.slint`.
  - More popover holds output path and Save/Copy/Close; popovers/context menus are centrally managed by `PopupState` and never dismiss on pointer move/focus change.
  - Unsaved modal overlay with Save & exit / Discard / Cancel.
- Canvas displays the rendered document as a Slint `Image` from RGBA buffer; geometry x/y/width/height come from shared `ViewportState` transform so overlays/paths/handles/OCR boxes/pointer mapping align with zoom/pan. Previews/selection/handles/OCR boxes are Slint `Path` overlays.
- Document rendering happens on edit commits/save; Select move/resize re-renders the live raster from transient drag state on every pointer move (ADR 0010), while shape/freehand/crop reshaping uses vector Path/preview overlays. OCR runs in a worker thread and posts serialized result via `slint::invoke_from_event_loop`; no UI blocking during recognition/PNG encode.
- Shortcut configuration: central domain map; controller sets UI hint properties from configured chords; Slint suppresses global shortcuts while the inline multiline text editor or More output-path input has focus.
- Theme: `Theme` global with light/dark palette pairs; `[ui] theme` system/dark/light; system uses Slint `Palette.color-scheme == ColorScheme.dark`.
- Fullscreen: set XDG app ID `io.github.ramon-ariel-et12.lugsnap` before showing, show the window first, then request `set_fullscreen` via a 200ms Slint single-shot timer after map. With the arch-setup fullscreen allowlist entry for that app ID, Hyprland applied true fullscreen (`fullscreen=2/fullscreenClient=2`, `[0,0] 1920×1080`) and `WAYLAND_DEBUG=client` confirmed `xdg_toplevel.set_fullscreen(nil)`.

## Consequences

Positive:

- Finished, restrained UI with all controls connected to real operations (no fake toolbar buttons).
- UI code stays declarative; editor/OCR/export logic is testable without Slint.
- Configured shortcuts/theme/toolbar/fit/confirm behavior is data-driven from config.

Negative / trade-offs:

- Slint is single-threaded; document rasterization happens on UI thread commits (fast for typical screenshots), PNG encoding for Save and OCR happens off-thread for OCR but synchronously for Save.
- `apps/desktop` uses `deny(unsafe_code)` instead of `forbid` because Slint item-tree macros emit scoped `#[allow(unsafe_code)]` items.
- Fullscreen visual behavior depends on compositor honoring `xdg_toplevel.set_fullscreen`; manual check needed on normal compositor.
