# Files and configuration internals

## Configuration loading (`crates/config`)

- Config file: `$XDG_CONFIG_HOME/lugsnap/config.toml`, falling back to `$HOME/.config/lugsnap/config.toml`. Missing file uses defaults.
- TOML with strict unknown-field rejection and `version = 1` validation.
- Sections: `[desktop]`, `[capture]`, `[paths]`, `[files]`, `[editor]`, `[editor.shortcuts]`, `[ocr]`, `[ui]`.
- Invalid tools, themes, languages, empty OCR languages, invalid shortcut chords/conflicts, invalid filename patterns, and invalid extensions are errors.
- Empty `[paths] output_dir` normalizes to `None`, meaning dynamic XDG resolution at export time.
- `config.example.toml` is parsed and validated by the `lugsnap-config` test suite.

CLI overrides take precedence over config: `--windowed`/`--fullscreen`, `--initial-tool`, `-o/--output`, `--monitor`, and `ocr --language` (which skips config loading).

## Default output directory (`crates/export/src/paths.rs`)

Resolution order:

1. `xdg-user-dir PICTURES` (if executable and returns an absolute safe path).
2. Safe non-shell parse of `$XDG_CONFIG_HOME/user-dirs.dirs` (fallback `$HOME/.config/user-dirs.dirs`) for `XDG_PICTURES_DIR`: supports quoted values, `$HOME` and `${HOME}` expansion, localized/UTF-8 paths and comments; rejects relative or invalid entries.
3. `$HOME/Pictures/Screenshoots`.

The frames subdirectory is exactly `Screenshoots` (intentional spelling). `XDG_CONFIG_HOME` only locates config; it does not redirect the Pictures path. No shell is invoked; parsing is a literal file parser.

## Filenames and collision safety (`crates/domain/src/files.rs`, `crates/export`)

- Default pattern `%Y-%m-%d-%H-%M-%S` rendered with local time via `chrono::Local::now()`.
- `[files] filename_pattern` uses chrono strftime directives; validation rejects path separators, traversal components (`..`), control characters, invalid directives, and unsafe rendered names. `extension` is ASCII alphanumeric (no dot, max 16 bytes); lugsnap always writes PNG data under the chosen suffix.
- Default exports use exclusive creation (`OpenOptions::create_new(true)`); same-second collisions append `-001`, `-002`, ... (up to `-999`), never overwriting existing files.
- Explicit `-o` destinations are used verbatim and may overwrite; missing parent directories are an error.
- `ExportError` distinguishes `CreateDirectory`, `InvalidFilename`, `NameExhausted`, `InvalidDirectory`, and `NoDestination`.

## Config reference ownership

The public configuration reference lives in the documentation site (`/web/src/content/docs/configuration/index.mdx`). Keep it synchronized with `crates/config/src/lib.rs` and `config.example.toml`; this engineering document describes only internal resolution/validation behavior.
