# ADR 0001: Layered Cargo Workspace

- Status: Accepted
- Date: 2026-12-17

## Context

lugsnap must grow from CLI screenshot capture and OCR into an interactive desktop editor without coupling business rules to Slint, clap, Wayland tools, or Tesseract. A single binary crate would encourage process and UI details to leak into shared logic and make later replacement of adapters difficult.

## Decision

Use a modular Cargo workspace with layered crates:

- `lugsnap-domain` — pure types and invariants, no IO/UI/process/Wayland/serialization dependencies.
- `lugsnap-application` — use cases (`CaptureService`, `OcrService`) and port traits (`ScreenCapture`, `ImageExporter`, `Clipboard`, `OcrEngine`), depending only on the domain.
- Infrastructure crates — `lugsnap-capture`, `lugsnap-clipboard`, `lugsnap-ocr`, `lugsnap-export`, `lugsnap-config`, plus low-level `lugsnap-process` and `lugsnap-platform-wayland` — implement ports and platform integration.
- Presentation crates — `apps/cli` (`lugsnap` binary) and `apps/desktop` (`lugsnap-desktop` Slint app) — compose adapters and invoke use cases.

Dependency direction is strictly inward toward domain/application. Generics over port traits and explicit construction in presentation are used instead of a DI framework, event bus, plugin runtime, or async runtime. No crate is created without a concrete responsibility; for example no `image` crate exists yet.

## Consequences

Positive:

- Domain and use cases are testable without a compositor, Tesseract, Slint, or clap.
- Infrastructure can be replaced (for example a native wlr-screencopy adapter or another OCR engine) behind stable ports.
- CLI and future desktop actions can share application logic.
- Clear ownership boundaries reduce circular dependencies and giant files.

Negative / trade-offs:

- More crates and manifests than a single binary; workspace dependency versions must be maintained centrally.
- Generic service types add some type signatures in presentation.
- The desktop app currently has only presentation-level image viewing because no editor use cases exist yet; future features must deliberately route through application services rather than adding shortcuts in the UI.

## Related

- `docs/ARCHITECTURE.md`
- `docs/DOMAIN.md`
- ADR 0002 (Wayland external tools), ADR 0003 (OCR abstraction), ADR 0004 (Slint desktop).
