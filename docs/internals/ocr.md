# OCR internals

The OCR engine and selection logic are split into infrastructure and desktop interaction layers:

- `crates/platform/src/ocr` invokes Tesseract and parses hOCR into domain types.
- `crates/core/src/application/ocr.rs` exposes `OcrService` over an `OcrEngine` port.
- `apps/desktop/src/ocr_region.rs` holds region geometry, phases, raster extraction, and stale-result acceptance.
- `apps/desktop/src/ocr_selection.rs` flattens `OcrDocument` into a logical text layout and range selection.
- `apps/desktop/src/ocr_cache.rs` caches results by source revision and region.
- `apps/desktop/src/controller.rs` orchestrates the interaction and UI properties.

## Engine adapter (`crates/platform/src/ocr`)

`TesseractEngine` implements both file and encoded-image recognition:

- Validates every `+`-separated requested language segment against `tesseract --list-langs`. The installed language list is cached once per process to avoid spawning `--list-langs` on every recognition. Missing packs return `OcrError::MissingLanguages { missing, available, hint }`; never silently falls back.
- Runs `tesseract stdin stdout -l <lang> -c hocr_char_boxes=1 hocr` for in-memory images (PNG bytes over stdin, no temp files) and the equivalent file command for `lugsnap ocr`.
- Uses `lugsnap_io::process::ProcessRunner` (shell-free; injectable for tests) with explicit timeouts (15 s language listing, 120 s recognition); timed-out children are killed and reaped.
- Parses hOCR with `crates/platform/src/ocr/parser.rs`:
  - Reads `ocr_page` → `ocr_carea`/`ocrx_block` → `ocr_line` → `ocrx_word` → `ocrx_cinfo` spans.
  - Uses engine-provided `x_bboxes` for character boxes and `x_conf` confidence; word `bbox`/`x_wconf`; line/block boxes fall back to measured unions.
  - Decodes XML/HTML entities (`&amp;`, numeric hex/decimal, etc.) and preserves UTF-8 text; multi-codepoint span content stays one unit.
  - Skips zero-area/whitespace spans, clamps confidence to 0–100, and reports malformed/non-UTF-8/unclosed structure as `OcrError::InvalidOutput`.
  - Preserves the block → line → word → character hierarchy in reading order.

Character boxes are real Tesseract glyph boxes (varying widths for proportional fonts), not word boxes divided by character count.

## Interaction phases (`ocr_region.rs`)

`OcrPhase::{Idle, SelectingRegion, Processing, Ready, SelectingText, Error}` is independent from editor tools and crop state.

- **Idle** — no OCR interaction.
- **SelectingRegion** — optional regional OCR only; entered by the bottom "Select region" control. Not the default after activation.
- **Processing** — background worker running for `OcrTarget::FullImage` or `OcrTarget::Region(Rect)`.
- **Ready** — recognized text available for selection.
- **SelectingText** — active pointer drag over recognized text.
- **Error** — last recognition failed; Retry/Dismiss available (`ocr_error` banner + bottom controls).

`OcrRegionDrag` normalizes drag bounds in image space (all four directions), clamps to image boundaries, rejects regions under `MIN_OCR_REGION_SIZE = 8` px, and converts to integer pixel rectangles. `crop_raster_region` extracts pixels in memory. `canvas_to_region_point` maps viewport-transformed canvas coordinates with zoom/pan/Fit into clamped image coordinates.

### Activation and targets

- Clicking the top OCR toolbar button or pressing `O` switches the tool to Select (preserving crop), then immediately calls `start_ocr_target(OcrTarget::FullImage)`. No region drag is required.
- Bottom "Select region" enters optional regional mode; releasing a valid drag calls `start_ocr_target(OcrTarget::Region(rect))`.
- The top OCR button always scans the full image even when OCR results are already visible.
- OCR never changes the document crop, source pixels, or annotations. It operates on `EditorDocument::render_for_ocr()` (active crop + privacy effects; ordinary annotations excluded). A region is extracted from that rendered composition, and `OcrOrigin` offsets document coordinates back into view coordinates.

## Logical text layout (`ocr_selection.rs`)

`OcrTextLayout::from_document` flattens blocks/lines/words/characters into a stream of units:

- **Glyph** units carry the engine character text and bounding box.
- **Space** units are inserted between words on the same line unless punctuation attaches without a space (e.g. closing punctuation or opening punctuation).
- **LineBreak** and **ParagraphBreak** units separate lines and blocks (`\n`, `\n\n`).

Each recognized word also records its glyph-unit span and bounding box; each visual line records its bounding box and glyph span. Words without engine character boxes become one fallback glyph unit using word geometry, so they remain selectable.

Selection is a text-editor range, not selected objects:

- `OcrSelection { anchor, focus }` stores insertion boundaries into the unit stream (`0..=units.len()`).
- `OcrTextLayout::boundary_at` maps a pointer to a boundary: inside a glyph choose before/after by glyph center; in whitespace find the nearest line and nearest boundary; far outside text returns `None`.
- Drag updates focus boundary; range text is the slice of units between normalized anchor/focus, preserving spaces, line breaks, and paragraph breaks in reading order. Reverse drags normalize naturally.
- Double-click maps the point to the nearest word span; triple-click maps to the nearest line span.
- `Ctrl+A` selects `(0, units.len())`. `Ctrl+C` copies `OcrSelection::text`.
- Ready results draw unfilled rectangular outlines over recognized word rectangles (stroke only, no fill or handles). Empty range renders a filled caret rectangle at the insertion boundary; non-empty selection renders one merged highlight rectangle per visual line (glyphs on the same line merged into a native-looking band). No resize handles or shape manipulation controls are drawn.
- Clicking far from text clears selection/caret; single clicking text sets a caret. OCR text is read-only: no moving/resizing/editing recognized units and no annotation creation while OCR is active.

## Clipboard and shortcuts

`OcrCopy`/selection copy use `WlCopyClipboard` through `OcrService`/the existing clipboard abstraction; copying recognized text runs on a worker thread (`wl-copy` timeout 10 s) and reports completion/errors back through the UI output callback. `Ctrl+C` while OCR is active (`controller::ocr_editor_shortcut` + `handle_copy_shortcut`) copies OCR selection text rather than image copy & exit. `Ctrl+A` selects all OCR text. Both are intercepted before normal shortcut resolution only while OCR is active; tools/shortcuts work normally otherwise.

`Ctrl+C` with no OCR selection shows "Select OCR text to copy" and never exits the editor.

## Async execution, staleness, and cache

- `start_ocr_target` increments a monotonic operation id, sets phase `Processing`, captures a sendable `EditorDocument::ocr_snapshot()`, and spawns a worker thread. The worker renders the cropped snapshot, extracts any region, encodes PNG, and runs `OcrService`/`TesseractEngine` — no full-image render/encode blocks the UI thread.
- The worker sends `(payload, error, operation_id)` through `slint::invoke_from_event_loop`; `handle_ocr_finished` applies results only when `should_accept_ocr_result` confirms the operation is current, phase is Processing, and pending source revision still matches current `source_revision`.
- New activations, region changes, Clear/Cancel, Escape, or source revision changes increment the operation id or update pending state so stale callbacks are discarded. Escape during Processing discards the result without blocking the worker.
- `OcrCache` stores `(source_revision, Option<Rect>, OcrDocument)` where `Option<Rect>` is `Some(region)` for regional OCR and `None` for full image. Matching source + target reuses the cached document immediately; zoom/pan/ordinary annotations leave the revision unchanged; crop/privacy edits invalidate it. Different region/target misses and clears prior overlay state.
- `invalidate_stale_ocr` runs from render/update paths; source revision changes clear OCR overlay/selection and interrupt stale processing UI state.

## Failure diagnostics

Missing Tesseract returns `ToolError::MissingProgram` (CLI exit 3). Missing language packs return all missing segments, installed languages, and distro install hints in the error banner/status; Retry re-runs the same target. Malformed output maps to `InvalidOutput`.
