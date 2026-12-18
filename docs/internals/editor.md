# Editor internals

The editor core lives in `crates/editor`. `EditorDocument` owns immutable source pixels (`Arc<RasterImage>`), the active crop rectangle, annotation list, tool/default style state, and undo/redo history. The Slint controller (`apps/desktop/src/controller.rs`) mediates all input and presentation; Slint does not hold business state.

## Document model

- **Source image** — never mutated. Crop, annotations, and privacy effects are non-destructive.
- **Annotations** — rectangles, ellipses, arrows, lines, freehand paths, text boxes, blur, and pixelate regions. Each has source-space geometry/bounds, style, kind, optional text, and normalized rotation in radians around its bounds center.
- **Crop** — source-space `Bounds`, optional aspect ratio, and overlay state. Immediate crop commits on pointer release (or preset/Reset) as one history entry; no Apply button exists. Switching tools preserves the crop; returning to Crop shows the full source with the crop overlay.
- **History** — up to 64 undo/redo steps storing lightweight document snapshots and shared source storage. Each pointer gesture commits at most one step on release. Escape/cancel drops transient state without history.
- **Dirty state** — set by edits, cleared on save; copying and closing/discarding exit without marking unsaved edits as saved.

Key APIs in `crates/editor/src/document.rs` (plus `ocr_snapshot()` for worker-thread OCR rendering):

- `EditorDocument::{new, tool, set_tool, render, render_view, render_for_ocr, source_revision}`
- `EditorDocument::{pointer_down, pointer_move, pointer_up, cancel_drag, interaction_kind, is_dragging, drag_changes_rendering}`
- `EditorDocument::{crop_bounds, crop_overlay, set_crop_bounds, set_crop_aspect, crop_aspect, reset_crop, crop_is_full}`
- `EditorDocument::{selection_bounds, selected_style, selected_rotation, selection_handles, selection_rotation_handle}` (internal `live_select_annotation` provides drag previews)
- `ViewportState::{new, transform, fit, zoom_by, zoom_at, pan_by}` and module function `scroll_zoom_factor`

## Rendering pipeline

`EditorDocument::render()` composes export pixels in this order:

1. Crop the immutable source to active crop bounds.
2. Apply privacy effects (`Blur`, `Pixelate`) to actual pixels. Rotated privacy regions mask the effect to the rotated rectangle.
3. Draw regular annotations (shapes, arrows/lines, freehand, text) translated into crop coordinates and clipped to the canvas. Text is rasterized directly with `ab_glyph` (preserving glyph layout/kern/alignment). Rotated annotations render to a padded temporary layer and composite with bilinear rotation around their center without cloning the whole target canvas.

Privacy effects use an exact separable sliding-window box blur (`O(area)` instead of `O(area × radius)`), with a pixel-exact test against a naive reference; rotated privacy effects operate on a bounded copied AABB region instead of cloning the whole image.

`render_view(skip)` renders the editing view: full source while Crop is active (with overlay), otherwise cropped composition. During move/resize/rotate drags, the live annotation from transient drag state replaces the committed one so pixels update on every pointer move. A `RenderCache` stores the composed base canvas excluding the dragged annotation for the active drag; each move draws only the live annotation and invalidates on commit/cancel/undo/crop/style changes. Cached and uncached renders are asserted pixel-identical in tests. `skip` hides an annotation being edited inline.

`render_for_ocr()` returns the cropped composition with privacy effects only—ordinary annotations are excluded from OCR input. `ocr_snapshot()` captures the sendable source/crop/privacy snapshot so the desktop controller renders/handles OCR input on a worker thread instead of blocking the UI.

`source_revision` increments only when pixels fed to OCR change (crop/privacy edits); ordinary annotations, zoom, and pan leave it unchanged.

## Coordinates and viewport

- `CanvasMapping` (`apps/desktop/src/preview.rs`) derives scale and offset from `ViewportState`.
- Annotations, crop, selection overlays, and OCR text rectangles all map from image/composition coordinates through the same mapping.
- OCR adds `OcrOrigin` offset when OCR ran on a sub-region extracted from the composition; view points subtract the origin before matching text layout boundaries.
- `ViewportState::zoom_at` keeps the image point under the cursor fixed while clamping zoom; `scroll_zoom_factor` maps wheel-up to zoom in and wheel-down to zoom out. Fit uses centered contain.
- HiDPI scale is handled by Slint/Wayland surface scaling; canvas pointer coordinates are in logical canvas pixels and converted through the mapping.

## Interaction state

The editor uses pure transient drag state instead of mutating committed annotations during a gesture:

- `InteractionKind::{Idle, Drawing, Moving, Resizing, Rotating, Cropping}`
- `DragState::{Draw, Move, Resize, Rotate, Crop}`
- Move/resize/rotate preview live geometry, labels, handles, and rendered pixels; pointer release commits the current geometry once; Escape or pointer cancel drops state and restores committed pixels.
- Resize handles are rotated with the selection and resize in the annotation's local frame; rotation handles flip below the selection near the top edge; hit testing inverse-rotates points.
- Shape tools hit-test compatible existing annotations to allow select/move/resize/rotate while keeping the shape tool active.

## Inline text

`apps/desktop/src/text_editing.rs` owns the draft text, target annotation, style, and commit policy. Slint renders a multiline `TextInput` positioned over the annotation. Clicking outside commits; Escape cancels and restores prior state/style. Typing suppresses global shortcuts.

## Popups and context menu

`apps/desktop/src/popup.rs` is the single popup state source (`PopupState`, `PopupKind`, placement). Popups open for Shapes, More, color pickers, and the right-click context menu. They stay open across hover/focus changes and close on trigger toggle, outside pointer-down, Escape, or item activation. Placement clamps inside the window above bottom chrome.

## OCR interaction

OCR is owned by the controller and `apps/desktop/src/ocr_region.rs`/`ocr_selection.rs`, not by `EditorDocument`. OCR activation immediately scans the full image; optional region OCR reuses the crop-style visual mask independently. Recognized text is flattened into read-only text units with anchor/focus selection. See [OCR internals](ocr.md).
