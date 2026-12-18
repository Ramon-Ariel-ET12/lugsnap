# Domain model

`crates/core/src/domain` defines the shared vocabulary. It is independent of Slint, processes, filesystem paths, and serialization.

## Geometry and images

- `Rect` — validated non-negative width/height rectangle in pixel coordinates.
- `RasterImage` — tightly packed RGBA8 pixels with non-zero dimensions and exact buffer length.
- `EncodedImage` — non-empty encoded bytes plus `ImageFormat::{Png, Ppm}`.
- `CaptureTarget::{Desktop, Monitor(MonitorName)}` and `CapturedScreenshot` describe capture output (`Desktop` captures all outputs composed in logical layout, or the configured preferred output when multi-output capture is off).
- `MonitorName` validates non-empty output connector names.

## Editor vocabulary

- `EditorTool` — `Select`, `Crop`, `Text`, `Rectangle`, `Ellipse`, `Arrow`, `Line`, `Freehand`, `Blur`, `Pixelate`.
- `TextAlign` — `Left`, `Center`, `Right`.
- `ThemePreference` — `System`, `Dark`, `Light`.
- `AnnotationKind`/`AnnotationStyle`/`Annotation` live in `crates/editor`; annotations hold source coordinates, optional text, style, and rotation (`radians`, normalized).
- Crop is represented by source-space bounds plus optional aspect ratio; `reset_crop` restores full source.

## Shortcuts

`ShortcutAction` enumerates 20 actions: select, crop, detect text, text, rectangle, ellipse, arrow, line, freehand, blur, pixelate, undo, redo, save, copy, delete, escape, zoom in, zoom out, fit.

- `KeyChord` parses optional `Ctrl`/`Shift`/`Alt` plus one key or named key.
- `ShortcutMap::from_bindings` rejects malformed chords and duplicate/conflicting bindings.
- Default bindings are defined in `ShortcutAction::default_binding`.

## OCR vocabulary

```text
OcrDocument
├── OcrBlock (lines)
│   └── OcrLine (words)
│       └── OcrWord (characters, optional)
│           └── OcrChar (text, bounding box, confidence)
```

- `OcrLanguage` — one or more `+`-separated traineddata names; segments allow ASCII letters/digits, `_`, `-`, `/`.
- `Confidence` — finite 0–100 value; `Confidence::ZERO` is available for missing confidence.
- `OcrChar` — recognized character or grapheme cluster with its own engine-provided bounding box and confidence.
- `OcrWord` — word text, bounding box, confidence, and character list (`characters()`; empty when the engine did not provide character boxes). `with_characters` attaches engine character boxes; character boxes are never fabricated by dividing a word box.
- `OcrLine` / `OcrBlock` — text, union bounding box, aggregate confidence, ordered children.
- `OcrDocument` — language and blocks; `text()` joins all lines with `\n`; `formatted_text()` separates blocks with a blank line.

The desktop layer flattens `OcrDocument` into a logical `OcrTextLayout` of glyph and whitespace units for text-editor selection and copying.

## File naming

`crates/core/src/domain/files.rs` defines:

- `FilenamePattern` — validates chrono strftime syntax, rejects path separators, traversal, control characters, and unsafe renders; default `%Y-%m-%d-%H-%M-%S`.
- `FileExtension` — ASCII alphanumeric up to 16 bytes; default `png`; lugsnap writes PNG data under the configured extension.
- `FileNaming` — combines pattern and extension; renders local-time names.

## Error vocabulary

Application and adapter error enums (`CaptureError`, `OcrError`, `ExportError`, `ImageError`, `ClipboardError`, `ToolError`, etc.) live in `crates/core/src/application/error.rs`; process errors live in `crates/io/src/process.rs` and configuration validation errors in `crates/io/src/config.rs`. CLI mapping is documented in [Error handling](../internals/error-handling.md).
