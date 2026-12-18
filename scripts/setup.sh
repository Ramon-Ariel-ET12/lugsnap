#!/usr/bin/env bash
# Arch Linux installation helper for lugsnap.
#
# Default: install lugsnap-git (latest upstream main branch).
# The PKGBUILDs under packaging/arch/ are the single source of truth; this
# script only validates the host and invokes makepkg as an unprivileged user.
set -Eeuo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"

usage() {
  cat <<'EOF'
Usage: ./scripts/setup.sh [--git | --bin | --help]

Install lugsnap on Arch Linux using the repository PKGBUILDs.

Options:
  --git       Install lugsnap-git from the latest upstream main branch (default)
  --bin       Install lugsnap-bin from an official prebuilt GitHub Release
  -h, --help  Show this help

Notes:
  - The default package is lugsnap-git, which clones and builds the latest
    upstream main branch from GitHub. Local uncommitted changes in this
    checkout are not included.
  - lugsnap-bin requires curl, network access, and the exact v<version>
    release archive to be published.
  - makepkg is never run as root; use pacman's normal privilege prompt for the
    final installation step.
  - Existing user configuration (~/.config/lugsnap/config.toml or
    $XDG_CONFIG_HOME/lugsnap/config.toml) is never created or overwritten.
EOF
}

mode=""
while (($#)); do
  case "$1" in
    --git)
      if [[ -n "$mode" ]]; then
        echo "error: choose only one of --git or --bin" >&2
        exit 2
      fi
      mode="git"
      ;;
    --bin)
      if [[ -n "$mode" ]]; then
        echo "error: choose only one of --git or --bin" >&2
        exit 2
      fi
      mode="bin"
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
  shift
done
mode="${mode:-git}"

if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
  echo "error: do not run this script or makepkg as root." >&2
  echo "Run it as your desktop user; makepkg/pacman will request privilege escalation when needed." >&2
  exit 1
fi

if [[ ! -r /etc/os-release ]]; then
  echo "error: cannot identify the operating system (/etc/os-release is unreadable)." >&2
  echo "This helper supports Arch Linux and Arch-based distributions only." >&2
  exit 1
fi
# shellcheck disable=SC1091
source /etc/os-release
if [[ "${ID:-}" != "arch" && " ${ID_LIKE:-} " != *" arch "* ]]; then
  echo "error: unsupported operating system '${PRETTY_NAME:-${ID:-unknown}}'." >&2
  echo "Use the PKGBUILDs on Arch Linux, or build from source elsewhere." >&2
  exit 1
fi

missing=()
require_command() {
  command -v "$1" >/dev/null 2>&1 || missing+=("$1")
}

require_command makepkg
require_command pacman
require_command fakeroot
require_command tar
require_command gzip
if [[ "$mode" == "git" ]]; then
  require_command git
  require_command cargo
  require_command rustc
  require_command pkgconf
  require_command gcc
else
  require_command curl
fi

if ((${#missing[@]})); then
  echo "error: missing required installation tools: ${missing[*]}" >&2
  if [[ "$mode" == "git" ]]; then
    echo "Install the prerequisites first (as root):" >&2
    echo "  sudo pacman -S --needed base-devel git rust pkgconf wayland libxkbcommon fontconfig" >&2
  else
    echo "Install the prerequisites first (as root):" >&2
    echo "  sudo pacman -S --needed base-devel curl" >&2
  fi
  echo "Then re-run: $0 $([[ "$mode" == "bin" ]] && echo "--bin" || echo "--git")" >&2
  exit 1
fi

if [[ "$mode" == "bin" ]]; then
  pkg_dir="$repo_root/packaging/arch/lugsnap-bin"
  package_name="lugsnap-bin"
else
  pkg_dir="$repo_root/packaging/arch/lugsnap-git"
  package_name="lugsnap-git"
fi

if [[ ! -f "$pkg_dir/PKGBUILD" ]]; then
  echo "error: PKGBUILD not found at $pkg_dir/PKGBUILD" >&2
  exit 1
fi

if [[ ! -w "$pkg_dir" ]]; then
  echo "error: package directory is not writable: $pkg_dir" >&2
  echo "Check ownership/permissions so makepkg can create its build directories." >&2
  exit 1
fi

echo "Installing ${package_name} from ${pkg_dir}"
echo "The build runs as $(id -un); make your choice at the pacman privilege prompt."
if [[ "$mode" == "bin" ]]; then
  echo "lugsnap-bin downloads (via curl, requiring network access) the exact official release archive for its pkgver and verifies its SHA-256 checksum."
fi

cd -- "$pkg_dir"
if makepkg -si --cleanbuild --noconfirm; then
  :
else
  status=$?
  echo "error: installation of ${package_name} failed (makepkg exit ${status})." >&2
  echo "Inspect the output above. For dependency issues, try installing the PKGBUILD's dependencies with pacman/yay first." >&2
  if [[ "$mode" == "bin" ]]; then
    echo "lugsnap-bin also requires the matching official v<version> GitHub Release archive to be published." >&2
  fi
  exit "$status"
fi

echo "Installed ${package_name}."
echo "Verify with: lugsnap --version && lugsnap config show"
echo "System-wide defaults: /etc/xdg/lugsnap/config.toml"
echo "User overrides: \$XDG_CONFIG_HOME/lugsnap/config.toml (fallback ~/.config/lugsnap/config.toml)"
