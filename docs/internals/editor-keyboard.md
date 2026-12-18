# Editor keyboard and pointer

## Shortcut dispatch

`crates/core/src/domain/shortcuts.rs` parses configurable chords and rejects conflicts. `apps/desktop/src/settings.rs` builds the effective map from config `[editor.shortcuts]`. Slint forwards key events to the controller (`handle_key`), which resolves configured chords after modal/popup/keyboard-capture handling.

Default shortcuts:

| Action | Default |
|---|---|
| Select | `V` |
| Crop | `X` |
| Detect text / OCR | `O` |
| Text | `T` |
| Rectangle | `R` |
| Ellipse | `C` |
| Arrow | `A` |
| Line | `L` |
| Freehand | `D` |
| Blur | `B` |
| Pixelate | `P` |
| Undo / Redo | `Ctrl+Z` / `Ctrl+Shift+Z` |
| Save & exit | `Ctrl+S` |
| Copy image & exit | `Ctrl+C` |
| Delete selected annotation | `Delete` |
| Escape / cancel | `Escape` |
| Zoom in / out | `+` / `-` |
| Fit image | `0` |

Toolbar tooltips and menu labels show effective configured chords.

## OCR keyboard priority

While OCR interaction is active (`OcrPhase != Idle`):

- `Ctrl+A` selects all recognized OCR text.
- `Ctrl+C` copies the active OCR text selection and does not copy/exit the image. With no selection it reports that text must be selected.
- Mouse drag selects text ranges; double-click selects a word; triple-click selects a line.
- Normal editor tool shortcuts and annotation manipulation are not applied to pointer events while OCR owns the canvas. Pressing a tool button or tool shortcut exits OCR mode first.
- Outside OCR, `Ctrl+C` performs image copy & exit as configured.

Because `C` (Ellipse) and `Ctrl+C` (Copy) share a key, OCR intercepts `Ctrl+C` before shortcut resolution. Plain `C` remains Ellipse outside OCR.

## Pointer routing

1. Slint `canvas-touch` emits `down`, `move`, `up`, `hover`, `pan-*`, `cancel`, and scroll events with canvas coordinates.
2. The controller updates canvas size, handles middle-button pan (`pan-down/move/up`), outside-popup pointer-down, and click-outside commit for inline text.
3. If OCR is active, `handle_ocr_pointer` owns left-button input:
   - `SelectingRegion`: drag region rectangle in clamped image coordinates; release starts recognition; too-small regions are rejected.
   - `Processing`: ignored except pointer cancel/Escape.
   - `Ready`/`SelectingText`: map pointer to an OCR text insertion boundary; click sets caret, drag selects a text range, double-click selects word, triple-click selects line. Clicks far from text clear selection. No annotation creation/move/resize occurs.
   - `Error`: pointer is inert; Retry/Dismiss/Escape handle the error.
4. Otherwise the controller maps view points to source space and forwards to `EditorDocument`.
5. Middle-button pan and wheel zoom work during OCR Ready/SelectingText and while waiting in region mode; wheel is ignored during active drags. Overlays recompute from the same viewport transform.

## Escape precedence

`handle_escape` implements one cancel chain and never saves, copies, commits, or exports:

1. Unsaved-changes dialog → cancel dialog.
2. Popup/context menu → close popup.
3. Inline text editing → cancel edit (`TextCommitPolicy::Escape`).
4. Active OCR interaction:
   - Region drag in progress → cancel drag, remain in optional region-selection mode.
   - `Processing`/`SelectingRegion`/`Error` → exit OCR mode to Idle (`OCR cancelled`).
   - `Ready`/`SelectingText`: active drag or existing selection → clear selection/caret, keep recognized text; if nothing selected → exit OCR mode.
5. Active editor pointer gesture (draw/move/resize/rotate/crop) → cancel via `cancel_gesture` and restore committed state.
6. Crop session changed and still in Crop tool → undo crop changes back to Crop-entry baseline, clear aspect, return to Select (`Crop cancelled`).
7. Selected annotation → deselect.
8. Non-Select tool → return to Select and fit.
9. Dirty document → unsaved prompt; clean document → close.

A pointer release after Escape cancellation is a no-op. Escape never automatically copies OCR text.

## Keyboard capture exceptions

- While inline text input is focused, Slint rejects normal key events so typing does not trigger tool shortcuts; Escape still routes through the controller.
- The unsaved dialog consumes Escape and Enter (save) / cancel.
- Popups without inline text support arrow navigation, Enter activation, and Escape; opening popups refocuses key handling on close.
- Slint's software/headless test environment does not exercise physical modifier propagation; controller shortcut logic is covered by unit tests and live checks where possible.
