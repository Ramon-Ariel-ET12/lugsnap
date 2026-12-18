# ADR 0001: Layered Rust Workspace

- Status: Superseded for crate granularity by [ADR 0013](0013-cohesive-workspace-performance-and-editor-daemon.md); dependency direction and purity rules remain in force
- Date: 2026-12-17

## Context

lugsnap needs a maintainable Rust codebase with clear boundaries between domain rules, application use cases, infrastructure adapters, and two presentations (CLI + Slint desktop). It must stay lightweight on Wayland without a plugin runtime/DI framework/global state.

## Decision

Use a Cargo workspace with explicit dependency direction:

- `crates/domain` — independent vocabulary/value rules (no UI, filesystem, process, serialization).
- `crates/application` — use cases (`CaptureService`, `EditorOpenService`, `EditorOutputService`, `OcrService`) and port traits/errors.
- Infrastructure adapters: `crates/capture` (native Wayland via `wlr-capture`), `crates/platform-wayland`, `crates/process` (non-capture external tools), `crates/image`, `crates/editor`, `crates/ocr`, `crates/clipboard`, `crates/export`, `crates/config`, `crates/editor-launcher`.
- Presentation: `apps/cli` (clap) and `apps/desktop` (Slint UI + controller). Both orchestrate through application services; Slint contains no protocol/process/path/export/business logic.
- Shared domain/application ports allow tests to inject fake capture backends, process runners, exporters, clipboards, OCR engines, and launchers. No event bus, plugin runtime, or global mutable state.

## Consequences

Positive:

- Enforces testable boundaries; headless tests run without compositor/display/external tools.
- Capture/editor/OCR can evolve independently; CLI and desktop share one editor/OCR/output semantics.
- Native capture composition and editor rasterization have pure, unit-testable modules.

Negative / trade-offs:

- More crates/manifests to maintain; workspace dependency wiring is explicit.
- `apps/desktop` depends on config/editor/OCR/export/clipboard/application directly for wiring, while domain/application remain dependency-clean.
- `wlr-capture` carries a Wayland/EGL support dependency graph even with default features disabled (see ADR 0008).
