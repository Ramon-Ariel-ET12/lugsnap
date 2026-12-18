# ADR 0010: OCR completion, reliable interactions, XDG file management and UI polish

- Status: Accepted (amended: system Tesseract installation verified, selection rotation, Crop-session Escape cancellation; OCR interaction/selection model superseded by ADR 0011)
- Date: 2026-12-18

## Context

The editor already had a working native capture pipeline, non-destructive crop,
inline text, shapes, and centralized popup state. Remaining problems were
functional and interaction reliability: desktop OCR had no language diagnostics
and baked ordinary annotations into its input; OCR selections were single-unit
only; Select move/resize changed committed state during a drag while the raster
only re-rendered on release; Escape did not have one complete cancel path and
focus could be lost after inline editing; wheel zoom was inverted and its cursor
anchor math had the wrong sign; default output used `Screenshots` and an
unsortable timestamp under an environment variable that is not the XDG pictures
directory; shape styling was split between the Shapes dropdown (Outline/Filled
rows) and a pill-style Fill control; and lugsnap had no Wayland application ID,
so compositors could not apply a real-fullscreen policy.

## Decision

### OCR

- Keep `OcrEngine` as the single port. `TesseractEngine::recognize_encoded`
  feeds encoded bytes over `tesseract stdin stdout -l <lang> tsv`; no temporary
  files are created. File recognition still validates the path first
  (`InputNotFound`).
- Validate every requested language segment against `tesseract --list-langs`
  before recognition. Missing packs return `OcrError::MissingLanguages { missing,
  available, hint }` naming missing codes, installed codes, and Arch/Debian
  package hints; no silent fallback. CLI maps this to exit 3
  `missing_dependency`.
- OCR input is `EditorDocument::render_for_ocr()`: cropped source plus privacy
  effects only, excluding ordinary shape/text annotations. `source_revision`
  changes only for crop/privacy edits, so zoom/pan and ordinary annotations never
  invalidate `OcrCache`; stale results are discarded.
- `OcrSelection` supports `Word`, `Line`, `Block`, `All`, and reading-ordered
  `Words(Vec<WordRef>)` from rectangular drag selection. Text copy joins words
  with spaces and lines with newlines; OCR selection and annotation selection
  clear each other. `OcrOrigin` converts composition-space OCR rectangles to
  view space under the Crop tool before the shared `CanvasMapping` handles
  zoom/pan. Overlays are subtle translucent word fills/strokes with hover, drag
  marquee, and processing/error feedback.

### Editor interactions, Escape and zoom

- Keep transient `DragState` pure: Select move/resize and all drawing/crop drags
  never mutate committed document state until `pointer_up`. Live bounds/labels
  and rendered pixels (for move/resize) come from the transient annotation on
  every `pointer_move`; release commits from the same geometry as one history
  entry; `cancel_drag` just drops transient state so release after cancel is a
  no-op.
- Move crop aspect constraints into the document (`set_crop_aspect`,
  aspect-aware crop preview/commit) so one crop gesture produces one matching
  undo entry.
- Slint's `TouchArea` grab/up-continue behavior is relied on for pointer capture;
  controller coordinates clamp to the image edge, wheel input is ignored during
  gestures, and `handle_key` handles Escape before shortcut lookup. Escape
  precedence is unsaved dialog → popup/context menu → inline text → active
  gesture/pan/OCR drag (restore prior state, no commit) → OCR selection →
  annotation selection → Select tool (fit) → dirty prompt/close. Focus returns to
  the key-handler after inline editing or popup dismissal. The middle-button pan
  flag is set correctly and canvas hover events drive OCR hover highlighting.
- Add `ViewportState::zoom_at` to anchor zoom around the cursor with clamp
  no-ops, and `scroll_zoom_factor` mapping positive (wheel-up) deltas to zoom-in
  and negative to zoom-out. `handle_scroll` uses these instead of inverted sign
  and doubled pan math; Fit remains centered contain.
- **Selection rotation (follow-up):** annotations store a normalized `rotation`
  around their bounds center. Selection overlay draws an oriented box, rotated
  eight handles, a stem and circular rotation handle (flipped below near the top
  edge); `DragState::Rotate` is pure/transient like resize, rendering pixels live
  and committing one undo step. Raster draws rotated annotations via a padded
  temporary layer bilinearly composited around center; rotated privacy effects
  are masked to the rotated rectangle. Hit testing inverse-rotates points;
  resizing operates in the local axis frame and preserves rotation/anchor.
- **Crop-session Escape (follow-up):** the editor already cancelled unfinished
  crop drags; pressing Escape while still in Crop after a released crop change
  now cancels the crop session too, undoing crop steps back to the crop active
  when Crop was entered and returning to Select (`Crop cancelled`). Switching
  tools keeps the crop as committed.

### Files

- Resolve `<XDG Pictures>/Screenshoots` once in `lugsnap-export::paths`:
  `xdg-user-dir PICTURES` probe first, then a safe non-shell parser for
  `$XDG_CONFIG_HOME/user-dirs.dirs` (falls back to `$HOME/.config/user-dirs.dirs`)
  supporting `$HOME`/`${HOME}` and localized/UTF-8 paths while rejecting
  relative/invalid entries, then `$HOME/Pictures/Screenshoots`. `XDG_CONFIG_HOME`
  only locates the config file and is never treated as the Pictures path.
- Add domain `FilenamePattern`/`FileExtension`/`FileNaming`; config `[files]`
  (`filename_pattern` default `%Y-%m-%d-%H-%M-%S`, `extension` default `png`)
  with strict validation (chrono directives, no path separators/control chars/
  unsafe rendered stems, alphanumeric extension ≤16 bytes).
- Default exports use local time formatting and exclusive `create_new` names with
  `-001`..`-999` collision suffixes; explicit destinations remain verbatim and
  overwriting. The app owns no screenshot browser; chronological default names
  make external file managers sort chronologically.

### UI and fullscreen

- Shapes dropdown lists only Rectangle, Ellipse, Arrow, Line, Freehand; all style
  controls live in the bottom Tool Options. Fill is an explicit `OptionCheckbox`;
  Fill color is shown only when fill is enabled and never for Arrow/Line/
  Freehand. Choosing a shape preserves default fill style. Single Rust
  `bottom_context`/`shape_fillable` decides the contextual bar; `OptionChip`,
  `OptionCheckbox`, and `OptionValue` align all bottom controls on the same
  24px control row inside 36px slots. OCR busy/error tooltips are suppressed to
  avoid banner overlap.
- Set Slint XDG app ID `io.github.ramon-ariel-et12.lugsnap` before showing the
  window. Real fullscreen remains the compositor's native `set_fullscreen`
  behavior; the user's Hyprland `arch-setup` allowlist (`APP_WHITELIST`) was
  updated by the arch-setup agent to include this ID so true fullscreen
  (`fullscreen=2/fullscreenClient=2`) is applied instead of fake fullscreen.

## Consequences

- Desktop OCR is actually executable, non-blocking, language-diagnostic, and
  cache-aware without temp files; visible OCR overlays remain separate from
  annotations and fully reversible.
- Dragging/resizing/cropping feel immediate and Escape/cancel always restores
  state without history side effects; wheel zoom direction and anchoring are
  predictable.
- System Tesseract 5.5.5 (`tesseract`, `tesseract-data-eng`, `tesseract-data-spa`;
  available `eng`, `osd`, `spa`) was installed and used for live OCR and CLI
  verification; the gated `live_tesseract` test runs real recognition when the
  engine is available.
- Screenshot storage follows localized XDG Pictures with exact `Screenshoots`
  naming and collision safety; pattern mistakes fail configuration validation
  rather than writing unsafe paths.
- The editor interface is quieter: one shape-selection menu, one bottom styling
  row, explicit Fill checkbox, no duplicated controls.
- Fake fullscreen is never used; without the compositor allowlist, the client
  request is still sent but the compositor may downgrade it (documented).
