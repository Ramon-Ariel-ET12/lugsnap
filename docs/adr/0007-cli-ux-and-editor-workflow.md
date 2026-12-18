# ADR 0007: CLI UX, Print Helper, and Editor Workflow

- Status: Accepted (amended by native capture ADR 0008 and new config/print script)
- Date: 2026-12-18

## Context

The goal is a Print-key screenshot workflow with no shell orchestration, no external screenshot tools, and immediate fullscreen editing. The CLI must be simple and predictable; capture must complete before editor UI; configuration must describe only real behavior.

## Decision

- **Primary CLI:** `lugsnap capture` captures the whole desktop natively and opens the fullscreen editor. `--monitor NAME` captures one output; `--no-edit` captures only; `-o` output; `-c` copy; `--windowed/--fullscreen` and `--initial-tool` override config. `lugsnap open IMAGE` opens existing file/stdin; `ocr`, `config show`, `info`, `completion` preserved.
- **Removed:** grim/slurp, region capture (`--region`/`-r` cancel exit 4), screen capture flag (`--screen`/`-s`), root `-i/--input` options, old `EnterAction`/`EscapeAction` config.
- **Print helper:** `scripts/print.sh` is a thin executable wrapper:
  ```bash
  exec "$bin" capture "$@"
  ```
  Resolves `$LUGSNAP_BIN` → `target/release/lugsnap` → `target/debug/lugsnap` → `lugsnap` on PATH; prints a build instruction if absent; never runs Cargo on key press; forwards args for manual testing. Hyprland/Sway binding examples documented. Old duplicate test wrapper removed.
- **Capture transport:** native `wlr-capture` PNG bytes are streamed directly to `lugsnap-desktop --input -` via stdin (no temp file). File/stdin inputs use bounded decode validation before launch.
- **Editor launch/settings:** `[desktop] start_fullscreen` (default true) + CLI overrides; `[editor] default_tool/show_toolbar/fit_image_on_open/confirm_before_discarding`; `[paths] output_dir`; `[editor.shortcuts]` 20 actions; `[ocr] enabled/engine/languages`; `[ui] theme`. Desktop loads the same XDG config for shortcuts/theme/OCR/paths; CLI launch args override mode/tool/output.
- **Config validation:** version 1, strict unknown-field rejection, shortcut conflicts, valid tool/theme/engine/languages; `config.example.toml` validated in tests; `config show` reports effective values/chords.

## Consequences

Positive:

- One-command capture-to-edit with no grim/slurp or temp files; Print helper minimal/inspectable.
- CLI flags unambiguous and aligned with native capture; settings all operational and validated.
- Print script argument forwarding testable via `LUGSNAP_BIN`.

Negative / trade-offs:

- Breaking CLI/config changes require updated docs/tests (done).
- Desktop reads config independently in addition to CLI loading it to resolve launch opts; both use the same config crate and CLI overrides take precedence for mode/tool/output.
- Print script assumes a built binary; it intentionally does not rebuild on key press.
