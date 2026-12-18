# Implementation status

Current implemented capabilities:

- Native Wayland capture: `ext-image-copy-capture-v1` preferred, `zwlr-screencopy-v1` fallback, cursor painting, logical-layout multi-output composition with mixed scale/rotation/negative coordinates/gaps.
- CLI: `capture`, `open`, `ocr`, `info`, `config show`, `completion`; human/JSON output; exit codes 0/1/2/3; `scripts/print.sh`.
- Editor: Select, Crop, Text, Rectangle, Ellipse, Arrow, Line, Freehand, Blur, Pixelate; undo/redo; non-destructive rendering; crop immediate presets/reset; rotation + rotated resize; inline multiline text; style controls; filled shapes.
- UI: centralized Slint tokens, three-zone top/bottom layout, contextual bottom options, popups/context menu, tooltips, unsaved-changes dialog, light/dark/system themes.
- OCR: automatic full-image execution on OCR activation; optional regional OCR; Tesseract hOCR with character boxes; read-only text layout with drag selection, caret, double-click word, triple-click line, Ctrl+A, Ctrl+C, Copy/Copy All; Unicode/punctuation handling; language diagnostics; cache and stale-result protection; background worker.
- Clipboard/export: `wl-copy` image/text, PNG export to `<XDG Pictures>/Screenshoots`, configurable chronological filename pattern/extension, collision-safe names, explicit `-o` override.
- Configuration: strict TOML v1 schema with all 20 editor shortcuts configurable; validated example config; layered built-in defaults → system (`/etc/xdg/lugsnap/config.toml` or `$XDG_CONFIG_DIRS`) → user (`$XDG_CONFIG_HOME`/`~/.config`) field-level merging and fallback.
- Packaging/release infrastructure: Arch PKGBUILDs in `packaging/arch` (`lugsnap-git` default, `lugsnap-bin` prebuilt x86_64), `.SRCINFO` files, `scripts/setup.sh`, `scripts/package-release.sh`, and manual-only `.github/workflows/release.yml` with license guard. Workspace version is `0.0.1`.
- Documentation: public Astro/Starlight site in `web/` (GitHub Pages `https://ramon-ariel-et12.github.io/lugsnap/`, built with Bun) and engineering docs in `docs/`; canonical root `CHANGELOG.md`.

Known limitations:

- Multi-output capture composition is unit-tested with mocked layouts; live testing requires a physical multi-monitor setup.
- Physical keyboard modifier shortcuts and hardware-mouse behavior require a physical check; virtual-keyboard injection does not propagate Ctrl into the Slint client.
- No XDG portal / X11 fallback.
- No license selected yet: initial `v0.0.1` GitHub Release publication and binary package redistribution are blocked; `lugsnap-bin` cannot install until an authorized release exists.
- Arch packages are validated locally from the repository; no AUR publication is performed.
- OCR requires system Tesseract and installed language packs; no inline language picker.
