# Domain Model

The `lugsnap-domain` crate defines the shared business vocabulary. It is independent of UI, process execution, filesystem, Wayland, CLI, and serialization crates. All fallible constructors return typed errors; no production constructor panics.

## Geometry

### `Rect`

An axis-aligned integer rectangle in logical screen or image pixel coordinates.

- Fields (private): `x: i32`, `y: i32`, `width: u32`, `height: u32`.
- Invariants: `width > 0` and `height > 0`. Coordinates may be negative because a multi-output Wayland layout can extend left of or above the origin.
- Construction: `Rect::new(x, y, width, height) -> Result<Rect, RectError>`.
- Errors: `RectError::ZeroWidth`, `RectError::ZeroHeight`.
- Display format: `"{x},{y} {width}x{height}"`, matching slurp's geometry shape.
- Accessors: `x()`, `y()`, `width()`, `height()`.

`Rect` is used for interactive selection geometry and OCR bounding boxes. OCR parsing skips zero-sized or empty words rather than constructing invalid rectangles; aggregate boxes are unions of valid word boxes.

## Capture concepts

### `MonitorName`

A Wayland output name such as `DP-1` or `HDMI-A-1`.

- Construction: `MonitorName::new(value) -> Result<Self, MonitorNameError>`.
- Rules: must not be empty; must not contain control characters.
- Why: the value is passed as a direct argument to `grim -o`; rejecting control characters avoids malformed diagnostics and nonsensical names. (No shell is used, so this is validation, not shell escaping.)

### `CaptureTarget`

```rust
pub enum CaptureTarget {
    Region,                 // interactive region selection
    Fullscreen,             // whole logical desktop
    Monitor(MonitorName),   // one named Wayland output
}
```

`kind()` returns `"region"`, `"fullscreen"`, or `"monitor"` for reports.

### `CapturedScreenshot`

- Private fields: `png_bytes: Vec<u8>`, `selected_region: Option<Rect>`.
- Construction: `CapturedScreenshot::new(png_bytes, selected_region) -> Result<Self, CaptureImageError>` rejects empty bytes (`EmptyImage`).
- Semantic rule: `selected_region` is `Some` only for successful interactive `Region` captures.
- Accessors: `png_bytes()`, `selected_region()`.

Format-level PNG validation (signature) belongs to the capture adapter; the domain only enforces non-emptiness. Export and clipboard ports receive the byte slice.

## OCR concepts

### `OcrLanguage`

Validated Tesseract language selection.

- Grammar: one or more `+`-separated non-empty segments; each segment contains only ASCII alphanumeric characters and `_`, `-`, `/`.
- Examples accepted: `eng`, `eng+deu`, `chi_sim`, `script/Latin`.
- Errors: `Empty`, `EmptySegment`, `InvalidCharacter(char)`.
- Default: `eng`.
- `Display`/`as_str()` returns the value passed to Tesseract's `-l` option.

### `OcrOptions`

Currently wraps a single `OcrLanguage` (`OcrOptions::new(language)`, `language()`), defaulting to `eng`. Future options (page segmentation mode, whitelist, DPI) belong here rather than as adapter arguments scattered through code.

### `Confidence`

A recognition confidence percentage.

- Range: finite `f32` in `0.0..=100.0`.
- Construction: `Confidence::new(value) -> Result<Self, ConfidenceError>`.
- Errors: `NotFinite`, `OutOfRange`.
- `value()` returns the percentage as `f32`.

Tesseract TSV word confidences are clamped to `0..=100` before domain construction. Negative-confidence rows (Tesseract marks non-word rows with `-1`) are skipped. Line and block confidence values are arithmetic means of their word confidences.

### `OcrWord`

- Fields: `text: String`, `bounding_box: Rect`, `confidence: Confidence`.
- Construction: `OcrWord::new(text, rect, confidence)`.
- Accessors: `text()`, `bounding_box()`, `confidence()`.

### `OcrLine`

- Fields: `text`, `bounding_box`, `confidence`, `words: Vec<OcrWord>`.
- Construction: `OcrLine::new(...)`.
- Adapter semantics: text is the words joined by single spaces; the bounding box is the union of word boxes; confidence is the mean of word confidences; words stay in TSV word order.

### `OcrBlock`

- Fields: `text`, `bounding_box`, `confidence`, `lines: Vec<OcrLine>`.
- Construction: `OcrBlock::new(...)`.
- Adapter semantics: text is line texts joined with newlines; bounding box is the union of line boxes; confidence is the mean of all word confidences in the block; lines are in reading order grouped by `(page_num, block_num)`.

### `OcrDocument`

- Fields: `language: OcrLanguage`, `blocks: Vec<OcrBlock>`.
- Construction: `OcrDocument::new(language, blocks)`.
- `language()` returns the recognition language configuration used for the request.
- `blocks()` returns blocks in order.
- `text()` joins all line texts (across blocks, in order) with newlines. It does not add blank lines between blocks.

### Tesseract TSV mapping

Tesseract 5 TSV has 12 columns:

```text
level page_num block_num par_num line_num word_num left top width height conf text
```

The adapter (`lugsnap-ocr`) validates the exact header, parses rows with `splitn(12, '\t')` (so tabs inside text remain in the text field), handles CRLF, rejects malformed rows with a line number, skips rows where `level != 5` or `conf < 0`, skips empty words and zero-sized boxes, sorts by `(page, block, par, line, word_num)`, groups into lines by `(page, block, par, line)`, then into blocks by `(page, block)`. Header-only output is a valid empty document.

## Errors

Domain errors are precise value-construction failures:

- `RectError::{ZeroWidth, ZeroHeight}`
- `MonitorNameError::{Empty, ControlCharacter}`
- `CaptureImageError::EmptyImage`
- `OcrLanguageError::{Empty, EmptySegment, InvalidCharacter}`
- `ConfidenceError::{NotFinite, OutOfRange}`

Adapter and application failures live in `lugsnap-application` (`ToolError`, `CaptureError`, `ClipboardError`, `ExportError`, `OcrError`, `ApplicationError`) and are described in `docs/ERROR_HANDLING.md`. Domain types do not contain CLI exit codes, JSON shapes, or user-facing process hints.

## Entities not yet modeled

Annotations, editor documents, undo/redo history, selections, and history entries are intentionally absent until their features are implemented. Adding placeholder types now would create speculative abstractions without concrete behavior.
