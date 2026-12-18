# ADR 0003: OCR Abstraction and Tesseract 5 Adapter

- Status: Accepted (amended for in-memory editor OCR, stdin transport, language validation, hOCR character boxes, and automatic OCR workflow; see ADR 0010 and ADR 0011)
- Date: 2026-12-17

## Context

OCR is a primary editor feature and must remain testable and replaceable. No direct Tesseract coupling is allowed outside the OCR crate. The CLI needs file recognition; the editor needs recognition of the current rendered frame without the UI blocking.

## Decision

- `OcrEngine` port in `lugsnap-application` has:
  - `recognize(&OcrRequest { image_path, options })` for file-based CLI OCR;
  - `recognize_encoded(&EncodedImage, &OcrOptions)` for in-memory editor frames;
  - `available_languages()` listing installed language data names.
- `lugsnap-ocr::TesseractEngine` invokes `tesseract <path> stdout -l <lang> tsv` with explicit argument vectors via `lugsnap-process` (never shell). File existence is validated in the adapter (`InputNotFound`).
- Before recognition, every requested `+`-separated language segment is validated against `tesseract --list-langs`; missing packs return `OcrError::MissingLanguages { missing, available, hint }` with package hints and no silent fallback (CLI exit 3, editor banner + Retry).
- For `recognize_encoded`, the adapter feeds encoded bytes over Tesseract stdin (`tesseract stdin stdout -l <lang> tsv`); no temporary files are created.
- `parse_tsv` validates the 12-column header (BOM tolerant), filters level-5 words, skips zero-size/empty/negative-confidence rows, clamps confidence 0–100, overflow-checks rects, groups words by `(page, block, paragraph, line)` and blocks by `(page, block)`, computes mean confidence, sorts deterministically.
- `OcrService::recognize_encoded` is called from a desktop worker thread with the editor's rendered raster encoded to PNG; the UI receives JSON-serialized OcrDocument payload via `slint::invoke_from_event_loop`. The worker owns no Slint state; stale results compared by `source_revision` are discarded.
- OCR input is `EditorDocument::render_for_ocr()` (cropped source + privacy effects only). OCR overlays/selections live in the desktop controller, separate from editor annotations; hover, word click, rectangular drag multi-selection in reading order, line/block/all/word selection, and clip copy are supported. Cache keyed by source revision (crop/privacy changes invalidate; viewport and regular annotations do not).
- Tesseract absence surfaces `ToolError::MissingProgram` with package hints; CLI exit 3, editor error banner/status.

## Consequences

Positive:

- OCR remains behind one port; tests use fake runners/mock engines.
- UI never blocks on Tesseract/PNG encoding for OCR; cache avoids redundant runs.
- Structured results preserve geometry/confidence and grouping.

Negative / trade-offs:

- In-memory OCR creates no temp files; it relies on Tesseract reading the image from stdin (verified with Tesseract 5.5.5).
- Cache currently invalidates instead of incrementally updating; source revision is conservative for privacy/crop undo-redo.
- Live successful OCR was verified with system Tesseract 5.5.5 (`tesseract`, `tesseract-data-eng`, `tesseract-data-spa` installed on the host; available `eng`, `osd`, `spa`) and a fixture PNG; parser/adapter/mock tests remain the headless CI baseline.
