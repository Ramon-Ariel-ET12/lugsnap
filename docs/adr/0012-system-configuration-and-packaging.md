# 0012 — System/user layered configuration, Arch packaging, and manual releases

- Status: Accepted
- Date: 2026-12-18

## Context

lugsnap only read a single user config file, so packages could not ship administrator-controlled defaults that users inherit and override. Arch Linux needs a development VCS package and a prebuilt release package with clear dependencies, system configuration via pacman backups, and an installation helper. Releases must stay explicitly authorized by the project owner and must not bypass the unresolved license choice.

## Decision

- Configuration precedence is built-in defaults → first existing system file in `$XDG_CONFIG_DIRS` (default `/etc/xdg/lugsnap/config.toml`) → user file (`$XDG_CONFIG_HOME/lugsnap/config.toml`, fallback `~/.config/lugsnap/config.toml`). Files are parsed as strict partial TOML layers (`deny_unknown_fields`), validated per layer, and merged field by field into `Config`; user fields override corresponding system fields while omitted user fields inherit system values. Deleting the user file falls back to the system layer, and both missing yields defaults. `XDG_CONFIG_DIRS` uses colon-separated absolute directories in order (relative/empty ignored, `/etc/xdg` fallback). Invalid or malformed layers are reported clearly even when a user file exists.
- `LoadedConfig`/`config show`/`info` expose both user and selected system paths and existence. The desktop settings loader uses the same merged `lugsnap_config::load()`.
- Arch packages live under `packaging/arch`:
  - `lugsnap-git` is the default/primary package: VCS source from `git+https://github.com/Ramon-Ariel-ET12/lugsnap.git#branch=main`, `pkgver()` formatted as `RELEASE.rREVISION` from the workspace version and commit count, builds with Cargo, depends on explicit runtime library packages and `ttf-dejavu`, and uses `optdepends` for clipboard/OCR tools.
  - `lugsnap-bin` installs only the exact x86_64 GitHub Release archive for its `pkgver`, verifies a real SHA-256 checksum (no `SKIP`), never builds from source, and only declares tested `x86_64`.
  - Both provide/conflict on `lugsnap` and each other, install `/etc/xdg/lugsnap/config.toml` as a pacman `backup` file from the validated `config.example.toml`, install `/usr/share/lugsnap/scripts/print.sh`, docs, and conditional `LICENSE`, and never create or overwrite user configuration.
- `scripts/setup.sh` is the single installation entry point, defaults to `lugsnap-git`, supports `--git`/`--bin`/`--help`, validates Arch Linux and build prerequisites, refuses root, and invokes the PKGBUILD via `makepkg -si` rather than duplicating build logic.
- Version metadata is aligned to `0.0.1` across Cargo workspace/lockfile and web package metadata. Releases are manual-only via `.github/workflows/release.yml` (`workflow_dispatch`, explicit version matching Cargo.toml/CHANGELOG, default `dry_run = true`, explicit license guard, archive checksum comparison against `lugsnap-bin`) plus deterministic `scripts/package-release.sh` packaging.
- No license is selected; commit nothing implying a license and block release publication/package redistribution until the owner chooses one.

## Consequences

- Users can drop partial overrides in `~/.config/lugsnap/config.toml`; system administration works through `/etc/xdg/lugsnap/config.toml` with pacman `.pacnew` handling.
- `lugsnap-bin` cannot be installed until an authorized v`pkgver` GitHub Release exists; `lugsnap-git` tracks upstream `main` and requires build tools.
- The initial `v0.0.1` release and binary package redistribution remain blocked on the missing license decision; local package/application validation can proceed without publishing.
