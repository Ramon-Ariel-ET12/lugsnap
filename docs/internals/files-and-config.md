# Files and configuration internals

## Configuration loading (`crates/io/src/config.rs`)

- Precedence: built-in defaults → first existing system file in `$XDG_CONFIG_DIRS` (default `/etc/xdg/lugsnap/config.toml`) → user file `$XDG_CONFIG_HOME/lugsnap/config.toml` (fallback `$HOME/.config/lugsnap/config.toml`).
- `XDG_CONFIG_DIRS` entries are split on `:`; absolute directories are searched in order and deduplicated, relative/empty entries are ignored, and `/etc/xdg` is the fallback when no absolute entry remains. `XDG_CONFIG_HOME` must be absolute; otherwise `$HOME/.config` is used.
- Layers are parsed as partial TOML with `#[serde(deny_unknown_fields)]`, validated (including `version = 1` when present, scalar fields, and shortcut chord syntax), and merged field by field into `Config`: user fields override system fields; unspecified user fields inherit system values. A missing or deleted user file automatically falls back to the system layer; no files yields `Config::default()`.
- A malformed or invalid layer is always reported (`ConfigError::Io`, `Parse`, `UnsupportedVersion`, field-specific validation errors, `InvalidShortcuts`), even when a user file exists. Merged config is validated again so cross-layer shortcut conflicts are rejected.
- `LoadedConfig` exposes the user `path`/`exists`, `system_path` (first existing candidate or first search candidate when none exists), `system_exists`, and effective `config`. `config show --json` exposes the same path fields; human output prints both layers.
- Empty `[paths] output_dir` and `[capture] preferred_output` normalize to `None`; an explicit empty user value overrides and clears a non-empty system value. `[paths] output_dir` empty resolves dynamically at export time.
- `config.example.toml` is parsed and validated by the `lugsnap-io` test suite and installed as `/etc/xdg/lugsnap/config.toml` by both Arch packages (pacman backup entry).
- Both Arch packages never touch user config. `scripts/setup.sh` validates the host and invokes the PKGBUILD; releases publish manual-only.

CLI overrides take precedence over config: `--windowed`/`--fullscreen`, `--initial-tool`, `-o/--output`, `--monitor`, and `ocr --language` (which skips config loading).

## Default output directory (`crates/io/src/export/paths.rs`)

Resolution order:

1. `xdg-user-dir PICTURES` (if executable and returns an absolute safe path).
2. Safe non-shell parse of `$XDG_CONFIG_HOME/user-dirs.dirs` (fallback `$HOME/.config/user-dirs.dirs`) for `XDG_PICTURES_DIR`: supports quoted values, `$HOME` and `${HOME}` expansion, localized/UTF-8 paths and comments; rejects relative or invalid entries.
3. `$HOME/Pictures/Screenshoots`.

The frames subdirectory is exactly `Screenshoots` (intentional spelling). `XDG_CONFIG_HOME` only locates config; it does not redirect the Pictures path. No shell is invoked; parsing is a literal file parser.

## Filenames and collision safety (`crates/core/src/domain/files.rs`, `crates/io/src/export`)

- Default pattern `%Y-%m-%d-%H-%M-%S` rendered with local time via `chrono::Local::now()`.
- `[files] filename_pattern` uses chrono strftime directives; validation rejects path separators, traversal components (`..`), control characters, invalid directives, and unsafe rendered names. `extension` is ASCII alphanumeric (no dot, max 16 bytes); lugsnap always writes PNG data under the chosen suffix.
- Default exports use exclusive creation (`OpenOptions::create_new(true)`); same-second collisions append `-001`, `-002`, ... (up to `-999`), never overwriting existing files.
- Explicit `-o` destinations are used verbatim and may overwrite atomically: bytes are written to a unique temporary file in the destination directory, synced, then renamed over the destination; failures clean up the temporary file and preserve any previous destination. Missing parent directories are an error.
- `ExportError` distinguishes `CreateDirectory`, `InvalidFilename`, `NameExhausted`, `InvalidDirectory`, and `NoDestination`.

## Config reference ownership

The public configuration reference lives in the documentation site (`/web/src/content/docs/configuration/index.mdx`). Keep it synchronized with `crates/io/src/config.rs` and `config.example.toml`; this engineering document describes only internal resolution/validation behavior.
