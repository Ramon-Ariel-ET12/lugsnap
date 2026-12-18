# Conventions

## Rust code style

- Edition 2024; workspace `rust-version = "1.95"` (Slint 1.19.1 MSRV). Toolchain file pins stable with `rustfmt` and `clippy`.
- Format with `cargo fmt --all`. Lint with `cargo clippy --workspace --all-targets -- -D warnings`. Do not suppress warnings or relax lints to make CI pass.
- Use `#![forbid(unsafe_code)]` in hand-written library/binary crates. `apps/desktop` uses `#![deny(unsafe_code)]` because Slint's item-tree macros expand to scoped `allow(unsafe_code)` items that conflict with a crate-level `forbid`; hand-written desktop code must not use unsafe.
- Prefer small, focused modules (roughly single-responsibility). Avoid giant `main.rs`/`lib.rs` files; split parsing, command execution, rendering, and error mapping.
- Use meaningful, concrete names. Prefer composition over trait-object frameworks or inheritance-like hierarchies.
- No unnecessary `unwrap`/`expect` in production paths. Tests may use `expect` with descriptive fixture messages. Do not use panics for user input, missing tools, I/O, or parsing failures.
- Avoid excessive cloning. Borrow where convenient; clone small validated values (`OcrLanguage`, `MonitorName`) at boundaries when ownership is simpler than lifetimes.
- Public APIs have doc comments explaining intent and behavior; keep the public surface small.
- Derive standard traits where useful (`Debug`, `Clone`, `PartialEq`, `Eq`, `Serialize`) but do not add serialization to domain types just for presentation; presentation owns DTOs (`apps/cli/src/commands/*`).
- Use newtypes/value objects for validated domain values (`Rect`, `MonitorName`, `OcrLanguage`, `Confidence`); keep fields private with accessors.
- `thiserror` for structured library/application errors. CLI classification and user-facing exit codes live in presentation (`apps/cli/src/error.rs`). `anyhow` is not currently needed; prefer precise typed errors.
- No global mutable state. Use explicit construction/composition (CLI is the composition root). No async runtime for current synchronous use cases.

## Architecture and dependency rules

- `crates/domain` must not depend on Slint, clap, Wayland, process execution, filesystem, or serialization. It may use `thiserror`.
- `crates/application` depends only on `lugsnap-domain` (and `thiserror`). It defines use cases and port traits, not concrete adapters.
- Infrastructure crates implement application ports and map adapter failures to shared application errors. Do not import presentation crates from infrastructure.
- Presentation constructs concrete adapters and invokes application use cases. Do not duplicate business rules in CLI/desktop code. The desktop viewer's image decode/display is presentation-only; future OCR/edit/export actions must reuse application services.
- Avoid circular dependencies, speculative crates, event buses, plugin runtimes, and DI frameworks. Add a crate only for a real responsibility boundary (for example, a future annotation/pixel crate).
- All external programs go through `lugsnap-process`. Never call `sh -c`, use shell concatenation, or build command strings from user input. Pass program + argument vector. Handle `MissingProgram` with installation hints. Discard stdout/stderr for tools like `wl-copy` that fork and may hold pipes open.

## Error handling

- Domain constructors return precise validation errors.
- Adapters return application error variants (`CaptureError`, `OcrError`, `ClipboardError`, `ExportError`) wrapping shared `ToolError` where an external process is involved.
- Use cases wrap failures in `ApplicationError`.
- CLI maps `ApplicationError` to stable kinds and exit codes (see `docs/ERROR_HANDLING.md`).
- Error messages should say what failed, which input/tool was involved, and how to fix missing dependencies. Never include secrets or credentials (lugsnap stores none).
- Logging goes to stderr via `tracing`; stdout is reserved for command output (human text/JSON). Never log to stdout from commands.

## CLI conventions

- Subcommand aliases are short and unambiguous: `capture`/`c`, `info`/`i`. Do not add ambiguous aliases.
- Long options are descriptive with short aliases where listed in the CLI definition.
- Incompatible options use clap conflicts (exit 2), never silent precedence.
- Commands must do real work. Do not add placeholder commands or flags that silently do nothing; planned runtime commands are not registered until implemented.
- Global `--json` changes successful output and errors; JSON is one line on stdout (success) or stderr (error). Paths are emitted as lossy UTF-8 strings in JSON; human output uses `Path::display()`.
- Exit codes are documented in CLI help and `docs/ERROR_HANDLING.md`.
- Default capture target is interactive region selection and must stay documented in help.
- Default capture saving uses XDG pictures when neither `--output` nor `--copy` is given; copy-only does not write files.

## Testing

- Tests must not require a running Wayland compositor, installed `grim`/`slurp`/`wl-copy`/`tesseract`, or a display.
- Infrastructure tests inject a fake `ProcessRunner` using interior mutability (`RefCell<VecDeque<...>>`) and assert exact program/args/stdin/capture settings. Keep pure parsing (TSV, slurp geometry) separately unit-tested.
- Do not mutate process environment in unit tests (edition 2024 requires unsafe for `set_var`, and parallel tests would race). Test env-derived logic through pure helper functions (`detect_from`, `config_path_from`, `default_directory`) or child processes with explicit `.env(...)`.
- CLI integration tests (`apps/cli/tests/cli.rs`) run the built binary with a sandboxed tempdir, `HOME`, `XDG_CONFIG_HOME`, `XDG_PICTURES_DIR`, and a minimal `PATH` containing fake shell scripts. Fake scripts must use shell builtins or absolute paths (for example `/bin/cat`) so tests do not depend on host tools accidentally.
- Never pollute the real user config, clipboard, or screenshot directories in tests.
- Test names describe behavior, not implementation trivia. Include failure/cancellation/missing-dependency paths, not only happy paths.
- Desktop unit tests cover argument parsing and viewer loading/errors. Slint UI compilation is verified by building `lugsnap-desktop`; window runtime tests are optional and headless CI does not open a window.

## Documentation

- Document reality: `docs/FEATURES.md` distinguishes implemented, partial, planned, and experimental; never mark planned work as done.
- Update documentation and ADRs in the same change as behavior/architecture changes.
- Public CLI behavior, config schema, exit codes, and external tool requirements belong in `README.md` and the relevant docs.
- ADR format: title, status, context, decision, consequences (positive/negative/neutral), and related docs. Increment the four-digit prefix in `docs/decisions/`.
- Keep documentation concise and link to code where useful.
- No agent attribution, generated signatures, or "TODO: implement" placeholders that pretend features exist.

## Configuration and paths

- XDG semantics: `XDG_CONFIG_HOME` must be absolute to take precedence; relative values fall back to `$HOME/.config`. `XDG_PICTURES_DIR` must be absolute; otherwise fall back to `$HOME/Pictures/Screenshots`.
- Missing config file uses defaults. Unknown config fields and invalid domain values are errors.
- Default screenshot files use `create_new` to avoid overwrites and add a numeric suffix on collision.
- Explicit output paths are written verbatim; parent directories are not created implicitly (default screenshots directory is created).
- No secrets are stored in config; no environment files or personal data belong in the repository.

## Commits and repository hygiene

- Use conventional commit messages: `feat:`, `fix:`, `docs:`, `test:`, `refactor:`, `chore:`.
- Use the repository's configured Git identity; do not set placeholder author identities.
- Commit `Cargo.lock`, `rust-toolchain.toml`, CI workflow, and docs. Do not commit `target/`, temporary screenshots, local configuration, or credentials; `.gitignore` covers build output and editor/OS noise.
- Review `git status` and staged changes before publishing.
- No license file exists yet; do not add a license without the project owner's explicit decision. Do not add attribution markers or generated-by signatures to files.
