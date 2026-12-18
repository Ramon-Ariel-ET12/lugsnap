# Engineering conventions

## Rust and layering

- Rust stable, edition 2024, workspace `rust-version = "1.95"`.
- `crates/core/src/domain` must not depend on UI, process, filesystem, or serialization crates; `crates/core` stays a leaf apart from `chrono`/`thiserror`. `crates/editor` stays free of Slint/process/platform code, and `crates/io`/`crates/platform` own adapters.
- Business rules and document state live in domain/application/editor code, never duplicated in Slint.
- Hand-written crates use `#![forbid(unsafe_code)]`; `apps/desktop` uses `#![deny(unsafe_code)]` because Slint macros emit scoped `allow` annotations.
- Production code must not use `unwrap()` or `expect()`; propagate typed errors or handle gracefully.
- Public APIs have concise `///` documentation.
- Avoid unnecessary dependencies and duplicate abstractions; reuse `OcrService`, `ProcessRunner`, clipboard/export/config ports.

## UI and design tokens

- `apps/desktop/ui/tokens.slint` is the single source of colors, spacing (`4/8/12/16/24/32`), typography, radii, control sizes, strokes, popup geometry, and OCR colors.
- `app.slint` must not hardcode literal colors, arbitrary spacing, or one-off padding fixes.
- Keep control dimensions consistent and the bottom toolbar geometry stable across tools.
- Slint stays declarative: presentation properties and path command strings only; decisions such as bottom-context selection are computed in Rust.
- Popups use `apps/desktop/src/popup.rs` (`PopupState`) as the single source of truth.
- Heavy work (OCR snapshot rendering/recognition, PNG save/copy, clipboard text copy) runs off the Slint UI thread; worker results return through Slint callbacks/invoke and stale results are dropped. Drag rendering reuses the document base cache instead of replaying all effects.
- Persistent daemon IPC uses bounded frames in `crates/platform/src/ipc.rs`; keep the socket directory `0700`, socket `0600`, single-instance lock/stale cleanup, and direct-spawn fallback intact.
- Keyboard focus and Escape precedence route through the controller; never implement a second competing Escape chain in Slint.

## Interaction invariants

- Every gesture provides immediate visual feedback; transient drag state is pure and committed only on release (one gesture = one undo step).
- Escape always cancels and never commits/applies/saves/copies/exports.
- OCR recognition starts automatically on OCR activation; optional regional OCR is independent from Crop and never modifies crop/document pixels.
- OCR text selection is a read-only text range (anchor/focus), not graphical object selection; no annotation creation/moving/resizing during OCR.
- `Ctrl+C` while OCR is active copies OCR text; outside OCR it keeps its configured image copy behavior.

## Testing and quality gates

Required before publishing changes:

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-targets --locked
cargo build --workspace --locked
bash -n scripts/print.sh scripts/setup.sh scripts/package-release.sh scripts/build-release.sh
shellcheck scripts/print.sh scripts/setup.sh scripts/package-release.sh scripts/build-release.sh
```

Run `cargo test -p lugsnap-platform --test live_tesseract` when system Tesseract with `eng` data is installed. Live Wayland/GUI verification follows [manual-wayland.md](../testing/manual-wayland.md). Documentation site builds with Bun: `cd web && bun install --frozen-lockfile && bun run build` (`web/bun.lock` is the source of truth; Bun is the web toolchain). Packaging checks live in [`packaging/arch/README.md`](../../packaging/arch/README.md).

## Documentation

- Current behavior only; no development diary or before/after narratives.
- `/web` documents user behavior and configuration; `/docs` documents implementation and maintenance.
- `CHANGELOG.md` at repository root is the canonical user-visible changelog; the docs site syncs it at build time.
- Keep keyboard shortcut tables aligned with `crates/core/src/domain/shortcuts.rs` and configuration references aligned with `crates/io/src/config.rs`/`config.example.toml` (including system → user precedence).
- Releases are manual-only via `.github/workflows/release.yml`; never create a tag or GitHub Release without explicit user authorization, and never publish before a license is selected.
