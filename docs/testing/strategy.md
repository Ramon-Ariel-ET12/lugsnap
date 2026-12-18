# Testing strategy

## Automated layers

- **Unit tests** — domain geometry/OCR/files/shortcuts, config validation, editor document/raster/viewport/rotation/undo, cached live-drag rendering equality/invalidations, exact separable blur vs naive reference, direct ab_glyph text metrics/alignment/antialiasing/Unicode, OCR hOCR parser, OCR text layout/selection, region geometry/cache/staleness, payload round-trip, popup state, preview path construction, text editing state, controller bottom context/shortcut priority, IPC framing/bounds/permissions, process timeouts/kill/reap, atomic explicit export, capture limit rejection.
- **Integration tests** — CLI command behavior with isolated HOME/XDG sandboxes and fake `tesseract`/desktop scripts; export path/name/collision/atomic tests; config example validation; editor document rendering tests.
- **Gated live OCR test** — `crates/platform/tests/live_tesseract.rs` runs real Tesseract on `fixtures/hello.png` when system `tesseract` with `eng` data is available; verifies text, real per-character boxes (proportional widths, not uniform division), confidence, languages, and missing-language diagnostics. Skips with a notice when unavailable.
- **Documentation tests** — `web` build (Astro/Starlight with Bun), `bun run check-links` for built-site internal links/anchors/base-prefix correctness, and `bun run check-repo-links` for relative Markdown links across README, CHANGELOG, `/docs`, and `/web` content (both run in CI).
- **Packaging tests** — `makepkg --printsrcinfo`, `makepkg --verifysource`, package builds, `namcap`, package content/install/removal checks, binary version/startup smoke tests, and `scripts/package-release.sh` archive/checksum validation. Release publication itself stays manual and license-gated.

Run gates:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-targets --locked
cargo test -p lugsnap-platform --test live_tesseract -- --nocapture
cargo build --workspace --locked
cd web && bun install --frozen-lockfile && bun run check && bun run build && bun run check-links && bun run check-repo-links
```

## What headless tests do not cover

- Live Wayland capture protocols/real compositor output composition (mock metadata/frames are tested).
- Slint window focus/hardware mouse precision/actual multi-monitor fullscreen policy; live checks on the single 1920×1080 Hyprland host cover capture, daemon warm sessions, fullscreen, uinput Ctrl+S save, Escape/cancel, and OCR copy. `wtype` does not propagate Ctrl into Slint; a uinput keyboard does.
- Clipboard ownership across real applications (unit tests use mock clipboard; manual `wl-paste` checks verify `wl-copy`).

## Live verification workflow

1. Build debug/release binaries.
2. Use `lugsnap info --json` to verify protocol/output/tool discovery.
3. Launch on the host Wayland session (windowed or fullscreen) and capture screenshots as evidence.
4. Exercise OCR with a multi-paragraph test image: automatic full scan, drag selection, multi-line/paragraph selection, double-click word, triple-click line, Select all, Copy/Copy All with `wl-paste`, zoom in/out + Fit, optional region OCR, Escape behavior.
5. Verify clipboard content in an external application or `wl-paste`.
6. Record environment limitations honestly; never claim unexecuted live checks as live.

See [Manual Wayland verification](manual-wayland.md) for exact checks and host constraints.
