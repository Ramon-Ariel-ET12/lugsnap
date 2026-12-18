# lugsnap engineering documentation

This directory documents how lugsnap is built and maintained. User-facing documentation lives in [`/web`](../web) and is published at <https://ramon-ariel-et12.github.io/lugsnap/>.

## Start here

- [Architecture overview](architecture/overview.md) — workspace crates, boundaries, entry points, and data flow.
- [Domain model](architecture/domain.md) — shared vocabulary and invariants.
- [Editor internals](internals/editor.md) — document state, rendering, crop, undo/redo, rotation, and coordinate mapping.
- [Editor keyboard and pointer](internals/editor-keyboard.md) — shortcut dispatch, pointer capture, and Escape precedence.
- [OCR internals](internals/ocr.md) — Tesseract hOCR pipeline, automatic full scan, optional region OCR, text selection, cache, and async execution.
- [Capture internals](internals/capture.md) — native Wayland capture, protocols, and output composition.
- [Files and configuration](internals/files-and-config.md) — XDG resolution, filename generation, and config validation.
- [Error handling](internals/error-handling.md) — exit codes, JSON errors, and error types.
- [Conventions](development/conventions.md) — coding, UI token, and testing conventions.
- [Building and debugging](development/build-and-debug.md) — environment setup, commands, Slint, and OCR debugging.
- [Status](development/status.md) — implemented capabilities and known limitations.
- [Roadmap](development/roadmap.md) — forward-looking work only.
- [Testing](testing/strategy.md) — automated layers, live OCR tests, and limitations.
- [Manual Wayland verification](testing/manual-wayland.md) — checklist and host-specific constraints.
- [Architecture Decision Records](adr/README.md) — durable architectural decisions.

## Related repository files

- [`../CHANGELOG.md`](../CHANGELOG.md) — canonical user-visible change history.
- [`../config.example.toml`](../config.example.toml) — validated configuration example.
- [`../packaging/arch/README.md`](../packaging/arch/README.md) — Arch packages (`lugsnap-git`, `lugsnap-bin`), shell installation helper, and license/release constraints.
- [`../web`](../web) — Astro/Starlight public documentation site (Bun toolchain).
