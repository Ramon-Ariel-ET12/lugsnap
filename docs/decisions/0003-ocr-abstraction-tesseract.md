# ADR 0003: OCR Abstraction with a Tesseract 5 Adapter

- Status: Accepted
- Date: 2026-12-17

## Context

lugsnap needs text recognition with words, lines, blocks, bounding boxes, confidence values, and language configuration. Tesseract 5 is a practical initial engine, but the codebase must not depend on Tesseract details throughout domain, application, and presentation layers, and future engines should be addable without refactoring use cases. Heavyweight ML frameworks are not justified for the initial milestone.

## Decision

- Define OCR domain types in `lugsnap-domain`: `OcrLanguage` (validated language syntax), `OcrOptions`, `Confidence` (finite 0–100), `OcrWord`, `OcrLine`, `OcrBlock`, and `OcrDocument`.
- Define the `OcrEngine` port in `lugsnap-application::ports` and the `OcrService` use case (input validation, engine call, optional clipboard copy).
- Implement `TesseractEngine` in `lugsnap-ocr`:
  - check that the input path is an existing file first (`InputNotFound`);
  - invoke `tesseract <image> stdout -l <language> tsv` via `lugsnap-process` (no shell; no `--psm` override in this milestone, i.e. Tesseract default page segmentation);
  - parse Tesseract 5 TSV strictly (12-column header validation, line-numbered errors for malformed rows, CRLF tolerance);
  - skip non-word rows (`level != 5`), negative confidence rows, empty words, and zero-sized boxes;
  - clamp word confidence to 0–100, sort/group deterministically into words → lines → blocks, compute union bounding boxes and mean confidences, and attach the requested language to the document;
  - map missing executable/non-zero exit/parse failures to `OcrError` (`ToolError::MissingProgram`, `CommandFailed`, `InvalidOutput`).
- No other crate may depend on Tesseract directly; presentation serializes only domain `OcrDocument` data.
- CLI exposes OCR as `lugsnap ocr <IMAGE>` with `-l/--language` and `-c/--copy`; language defaults to `[ocr] language` in config (`eng`).
- Tests use a scripted `ProcessRunner` and TSV fixtures rather than requiring Tesseract in the development/CI environment.

## Consequences

Positive:

- Tesseract can be replaced by implementing `OcrEngine`; `OcrService`, CLI rendering, and domain models remain unchanged.
- Structured domain model exposes words, lines, blocks, boxes, confidence, and language through JSON output.
- CLI invocation keeps dependencies light and avoids binding to Tesseract C APIs.
- Strict parser produces clear errors and does not panic on malformed output.

Negative / trade-offs:

- Runtime requires Tesseract 5 and language data installed; the development environment did not have `tesseract`, so live OCR was verified only through fake executable integration tests.
- Spawning a process per image has overhead compared with linked libraries; acceptable for single-image CLI use and replaceable later.
- Default page segmentation may not fit every screenshot; exposing `--psm`/layout options through `OcrOptions` is future work.
- Mean confidence and bounding-box union semantics are simple aggregates defined by the adapter/domain model; they are not statistical calibrations.
- Only TSV output is used; hOCR/PDF/ALTO and word-level font/style metadata are not modeled.

## Related

- `docs/DOMAIN.md`
- `docs/ARCHITECTURE.md`
- `docs/FEATURES.md` (P1 OCR)
