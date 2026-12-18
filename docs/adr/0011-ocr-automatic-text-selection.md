# 0011 — Automatic OCR and read-only text selection

- Status: Accepted
- Date: 2026-12-18

## Context

OCR recognition already worked through Tesseract, but interaction design created two usability problems: activating OCR required drawing a region before any recognition ran, and recognized output was selected as independent character/word/line/block graphic units with hover/selection boxes. Users expect OCR to behave like a screenshot text grabber: click OCR, get recognized text for the whole image, drag over text as in a text editor, and copy it.

Tesseract's TSV format only exposes word boxes, so character-precise selection also required real character geometry.

## Decision

- Use Tesseract hOCR with `-c hocr_char_boxes=1` through the existing `ProcessRunner`/stdin pipeline. Parse `ocrx_cinfo` character boxes and confidences into `OcrChar` inside the existing block/line/word hierarchy. Character boxes are never fabricated by dividing word rectangles. Missing character spans fall back to a single word unit using word geometry.
- Activating the OCR toolbar button or shortcut immediately scans the full image (`OcrTarget::FullImage`) asynchronously with existing loading/error feedback. Optional regional OCR remains as a secondary bottom-bar action (`SelectingRegion` with crop-style dim mask/border), using the same OCR pipeline and in-memory region raster extraction.
- Keep OCR phase (`Idle`, `SelectingRegion`, `Processing`, `Ready`, `SelectingText`, `Error`) and OCR interaction state separate from `EditorDocument`, annotations, and Crop state. OCR reads `render_for_ocr()` (crop + privacy effects only), never mutates the source image or crop, and uses source revision + region-keyed cache with monotonic operation IDs to discard stale results.
- Flatten recognized results into `OcrTextLayout` (glyph, space, line-break, paragraph-break units) in reading order using natural punctuation/whitespace rules. Selection is a text-editor anchor/focus boundary range, not selected graphic entities.
- Pointer mapping maps view coordinates through `OcrOrigin` and viewport mapping to insertion boundaries. Drag selects contiguous reading-order text; double-click selects a word; triple-click selects a line; clicking text sets a caret; clicking far away clears selection. Screen overlay draws unfilled rectangular scan outlines around recognized words, merged selection highlight rectangles, and a caret—no resize handles or manipulation controls. OCR text is read-only and cannot create/move/resize annotations.
- Keyboard priority while OCR is active: `Ctrl+A` selects all recognized text, `Ctrl+C` copies the selected text without copying/exiting the image; tools and normal shortcuts resume after OCR exits. Escape clears selection or exits OCR mode per existing cancel precedence. Copy/Copy All reuse `WlCopyClipboard` through `OcrService`.

## Consequences

- Clicking OCR is a single-step full-image screenshot-to-text workflow; regional OCR remains available when needed.
- Character selection follows actual proportional glyph boxes; Unicode, punctuation, spaces, line breaks, and paragraph gaps reconstruct cleanly.
- OCR interaction no longer competes visually or behaviorally with annotation editing; annotation tools work only outside OCR.
- Ctrl+C no longer conflicts with image copy when OCR owns the interaction; unit tests cover shortcut priority because virtual keyboard injection on the host does not propagate Ctrl modifiers into Slint.
- A full-image OCR result can be larger to encode; runs off the UI thread and is cached by source revision so zoom/pan and annotation edits remain instant.
