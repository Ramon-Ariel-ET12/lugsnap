# Implementation status

Current implemented capabilities:

- Architecture: four cohesive libraries (`core`, `io`, `platform`, `editor`) plus CLI/desktop binaries; domain/application pure, editor isolated, CLI free of Slint.
- Native Wayland capture: `ext-image-copy-capture-v1` preferred, `zwlr-screencopy-v1` fallback, cursor painting, logical-layout multi-output composition with mixed scale/rotation/negative coordinates/gaps, pre-allocation editor-limit validation, and P6 PPM transport (converted to PNG once for export/clipboard).
- CLI: `capture`, `open`, `ocr`, `info`, `config show`, `completion`; human/JSON output; exit codes 0/1/2/3; `scripts/print.sh`.
- Editor: Select, Crop, Text, Rectangle, Ellipse, Arrow, Line, Freehand, Blur, Pixelate; undo/redo; non-destructive rendering; crop immediate presets/reset; rotation + rotated resize; inline multiline text; style controls; filled shapes.
- UI: centralized Slint tokens, three-zone top/bottom layout, contextual bottom options, popups/context menu, tooltips, unsaved-changes dialog, light/dark/system themes.
- OCR: automatic full-image execution on OCR activation; optional regional OCR; Tesseract hOCR with character boxes; read-only text layout with drag selection, caret, double-click word, triple-click line, Ctrl+A, Ctrl+C, Copy/Copy All; Unicode/punctuation handling; language diagnostics; cache and stale-result protection; background worker.
- Performance/responsiveness: direct `ab_glyph` text (no `imageproc`), O(area) exact box blur, bounded rotated-privacy work, drag render base cache, async save/copy and OCR rendering/recognition/text-copy workers, cached Tesseract language list, 50 ms fullscreen-after-show request with ~110/170 ms retries, FemtoVG default renderer with opt-in software feature build.
- Persistent editor daemon: lazy `lugsnap-desktop --daemon` over per-user `$XDG_RUNTIME_DIR/lugsnap/editor.sock` (0700 dir/0600 socket, lock/stale recovery, bounded framed IPC, 300 s default idle exit, direct-spawn fallback, `LUGSNAP_NO_DAEMON=1` override).
- Clipboard/export: `wl-copy` image/text, PNG export to `<XDG Pictures>/Screenshoots`, configurable chronological filename pattern/extension, collision-safe names, explicit `-o` override with atomic temp+rename replacement; external tools have explicit timeouts and killed/reaped children.
- Configuration: strict TOML v1 schema with all 20 editor shortcuts configurable; validated example config; layered built-in defaults → system (`/etc/xdg/lugsnap/config.toml` or `$XDG_CONFIG_DIRS`) → user (`$XDG_CONFIG_HOME`/`~/.config`) field-level merging and fallback.
- Packaging/release infrastructure: Arch PKGBUILDs in `packaging/arch` (`lugsnap-git` default, `lugsnap-bin` prebuilt x86_64), `.SRCINFO` files, `scripts/setup.sh`, `scripts/package-release.sh`, and manual-only `.github/workflows/release.yml` with license guard. Workspace version is `0.0.1`.
- Documentation: public Astro/Starlight site in `web/` (GitHub Pages `https://ramon-ariel-et12.github.io/lugsnap/`, built with Bun) and engineering docs in `docs/`; canonical root `CHANGELOG.md`.

Known limitations:

- Multi-output capture composition is unit-tested with mocked layouts; live testing requires a physical multi-monitor setup.
- Physical hardware-mouse precision and multi-monitor hardware checks remain manual; live Ctrl+S save and Escape/cancel were verified using a uinput virtual keyboard, while `wtype` alone does not propagate Ctrl into the Slint client.
- No XDG portal / X11 fallback. The default packaged renderer is FemtoVG; systems without working EGL/OpenGL must build with the documented `renderer-software` feature.
- The warm daemon holds a hidden Slint window and editor/image buffers until its 300 s idle exit: measured RSS was ~20 MB fresh, ~115 MB after the first session, and plateaued around ~190 MB after repeated sessions on the test host (idle CPU 0 ticks over a 2 s sample); `LUGSNAP_NO_DAEMON=1` avoids residency when desired.
- No license selected yet: initial `v0.0.1` GitHub Release publication and binary package redistribution are blocked; `lugsnap-bin` cannot install until an authorized release exists.
- Arch packages are validated locally from the repository; no AUR publication is performed.
- OCR requires system Tesseract and installed language packs; no inline language picker.
