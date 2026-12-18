# Arch Linux packaging

This directory contains the two independent Arch Linux packages for lugsnap:

| Package | Source | Architecture | Primary use |
|---|---|---|---|
| `lugsnap-git` | Upstream `main` branch (`git+https://…`) | `x86_64`, `aarch64` | **Recommended/default**: tracks the latest upstream commits |
| `lugsnap-bin` | Official GitHub Release archive for the exact `pkgver` | `x86_64` | Prebuilt binary installation without a Rust toolchain |

Both packages install the same executables and resources, provide `lugsnap`, and conflict with each other (and with any future `lugsnap` package), so they cannot be installed side by side. `lugsnap-bin` intentionally declares only `x86_64` because release archives are currently built and tested only for `x86_64-unknown-linux-gnu`.

## Package contents

- `/usr/bin/lugsnap` — CLI and capture workflow
- `/usr/bin/lugsnap-desktop` — Slint editor launched by the CLI
- `/etc/xdg/lugsnap/config.toml` — system-wide default configuration (tracked as a pacman backup file, so administrator edits are preserved and upgrades may create `.pacnew`)
- `/usr/share/lugsnap/scripts/print.sh` — upstream Print-key helper
- `/usr/share/doc/<pkgname>/` — README, changelog, example config
- `/usr/share/licenses/<pkgname>/LICENSE` — installed when the upstream repository contains a `LICENSE` file

User configuration (`$XDG_CONFIG_HOME/lugsnap/config.toml`, fallback `~/.config/lugsnap/config.toml`) is never created or overwritten by either package. lugsnap merges built-in defaults, the system file in `/etc/xdg/lugsnap/config.toml` (or the first existing `$XDG_CONFIG_DIRS/lugsnap/config.toml`), and the user file in that order.

## Runtime and build dependencies

Required runtime packages are `fontconfig`, `freetype2`, `expat`, `libpng`, `brotli`, `bzip2`, `zlib`, `gcc-libs`, `wayland`, `libxkbcommon`, and `ttf-dejavu`. Clipboard support and OCR are supplied by optional tools:

- `wl-clipboard` (`wl-copy`) for image/text clipboard operations
- `tesseract` plus `tesseract-data-*` language packs for OCR

`lugsnap-git` builds with `rust` (`cargo`), `git`, `pkgconf`, and the Wayland/XKB/Fontconfig development packages provided by `wayland`, `libxkbcommon`, and `fontconfig`. `lugsnap-bin` never builds from source; it only extracts and installs the verified release archive.

## Building and inspecting locally

```bash
cd packaging/arch/lugsnap-git
makepkg --printsrcinfo > .SRCINFO
makepkg --verifysource
makepkg -s --cleanbuild --noconfirm
namcap PKGBUILD
namcap lugsnap-git-*.pkg.tar.zst
```

The same commands work in `packaging/arch/lugsnap-bin`, except that `makepkg --verifysource` (and `build`) require the official v`pkgver` release archive to be published. `lugsnap-bin` never falls back to another version and contains no `SKIP` checksum for the archive: `sha256sums` must match the exact release asset generated from the same commit.

The repository installation helper wraps the same PKGBUILDs:

```bash
./scripts/setup.sh          # lugsnap-git (default)
./scripts/setup.sh --git    # lugsnap-git
./scripts/setup.sh --bin    # lugsnap-bin
./scripts/setup.sh --help
```

It refuses to run `makepkg` as root and does not maintain a second build recipe.

## Release and license status

No license has been selected for lugsnap yet: there is no root `LICENSE` file and no `license` field in `Cargo.toml`. Both PKGBUILDs use `license=('LicenseRef-Unlicensed')` to record the absence of a granted license; namcap consequently reports the missing license file, which is expected until a license is chosen. The Arch packages are prepared for local validation, but **neither package may be redistributed or published until the project owner chooses a license**. The manual `.github/workflows/release.yml` release workflow refuses to publish without a license, and `lugsnap-bin` currently has no published v0.0.1 release archive. Once a license is selected, add `LICENSE`, add the matching SPDX `license` field to the workspace `Cargo.toml`, regenerate the release archive/checksum, and update `sha256sums` before running the release workflow with the explicit version and `dry_run = false`.
