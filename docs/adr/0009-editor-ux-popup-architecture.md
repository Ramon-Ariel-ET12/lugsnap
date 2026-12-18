# ADR 0009: Editor visual system, immediate crop, inline text, and popup state

- Status: Accepted (amended by ADR 0010 for pure transient interactions, Shapes-only dropdown with bottom Fill checkbox, OCR and file management)
- Date: 2026-12-18

## Context

The first fullscreen editor milestone proved the document model, capture flow, OCR
pipeline, and Slint shell, but its presentation was still prototype-like: a
floating properties card covered the canvas, the top toolbar was not centered,
controls used inconsistent dimensions, crop required an Apply step, text needed a
side-panel text field before placement, and popovers closed while the pointer
moved toward their contents because the canvas pointer handler closed them on
every move event.

## Decision

1. **Centralized design tokens.** `apps/desktop/ui/tokens.slint` exports `Theme`
   and `Metrics`. `app.slint` consumes only those tokens for colors, spacing,
   control heights, icon boxes, radii, typography, toolbar heights, popover
   geometry, and shadows. Spacing uses the scale 4/8/12/16/24/32.
2. **Three-area editor chrome.** A 48px top toolbar (equal flexible side zones
   around a fixed 333px center tool group), a central clipped canvas, a fixed 48px
   bottom contextual options bar (equal 160px side zones so active-tool options
   are centered), and a 24px status strip. Options are always at the bottom;
   popovers and menus overlay the canvas rather than occupying a permanent panel.
3. **Immediate, non-destructive crop.** Crop regions live in source coordinates
   in `EditorDocument`; annotations also remain in source coordinates. A valid
   drag release or handle move/resize commits the crop immediately as one undo
   step, with no Apply action. While Crop is active the editor displays the full
   source with an even-odd dim mask outside the crop, a border, and eight handles;
   other tools display the cropped composition. `render()` always applies the
   crop for export/copy; `reset_crop` restores the full source, and Escape only
   cancels an unfinished drag.
4. **Inline text editing.** Selecting Text and clicking the canvas starts a
   transient `TextEditingState` and focuses a transparent multiline Slint
   `TextInput` directly over the image. The pending annotation is hidden from the
   rendered view while editing; clicking outside commits once (text and style
   atomically), Escape cancels without changing the document. Bottom options
   (color, font size, bold, italic, alignment) update the draft live and keep text
   input focused. Global shortcuts are suppressed while text input is active.
5. **Filled shapes and direct styling.** `AnnotationStyle` gains fill enabled,
   fill color, opacity, bold, and italic. Rectangles and ellipses render real
   filled interiors before their borders. Style/size controls apply to the
   selected annotation when present, otherwise to the default style, without
   changing the active tool. Clicking a compatible shape with its tool active
   selects it for move/resize/style editing; clicking empty canvas starts a new
   shape. Bottom Width/Height steppers resize the selected shape directly. ADR
   0010 subsequently restricted the Shapes dropdown to the five shape types and
   made Fill an explicit bottom checkbox with Fill color shown only when enabled.
6. **Centralized popup and context-menu state.** `apps/desktop/src/popup.rs`
   owns one `PopupState` (Shapes, More, color palettes, ContextMenu). Slint holds
   no independent open booleans and never closes popups on pointer move or focus
   changes. Outside pointer-down, Escape, trigger toggle, and item activation are
   the only close paths. Menus sit above a click-away layer, use full-surface
   touch areas so padding does not fall through, and context menus are placed by
   tested `place_menu` clamping. Context-menu items are a model built in Rust
   with keyboard navigation (Up/Down/Enter/Escape) and hover focus. Color palette
   swatches and menu items remain interactive while moving from the trigger.

## Consequences

- `app.slint` is declarative presentation only; document, crop, text, shape,
  popup, and interaction transitions remain in Rust and are unit tested.
- Crop handles and selection handles use the shared viewport transform; canvas
  rendering switches between full-source crop view and cropped composition.
- Text edits are atomic history entries rather than per-keystroke undo entries.
- Menus are consistent across header, bottom bar, and canvas context actions, and
  their state can be tested without a compositor.
- The editor still has no per-annotation font-family picker, OCR language picker
  in the UI, or UI for custom colors beyond the seven presets (OCR drag selection
  is implemented in ADR 0010).
