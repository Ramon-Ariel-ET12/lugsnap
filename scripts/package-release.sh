#!/usr/bin/env bash
# Package already-built release binaries into the deterministic GitHub Release
# archive consumed by packaging/arch/lugsnap-bin/PKGBUILD.
#
# Usage: scripts/package-release.sh <version> <output-dir>
set -Eeuo pipefail

umask 022
export LC_ALL=C

if [[ $# -ne 2 ]]; then
  echo "usage: ${0##*/} <version> <output-dir>" >&2
  exit 2
fi

version="$1"
output_dir="$2"
script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"

if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "error: version must be plain semver without a leading v (got '$version')" >&2
  exit 2
fi

manifest_version="$(
  sed -n 's/^version = "\([0-9][^"]*\)"$/\1/p' "$repo_root/Cargo.toml" | head -n1
)"
if [[ "$manifest_version" != "$version" ]]; then
  echo "error: Cargo.toml workspace version '$manifest_version' does not match requested '$version'" >&2
  exit 1
fi

if [[ "$(uname -m)" != "x86_64" ]]; then
  echo "error: release archives are currently produced and tested only for x86_64" >&2
  exit 1
fi

target_dir="$repo_root/target/release"
cli="$target_dir/lugsnap"
desktop="$target_dir/lugsnap-desktop"
for binary in "$cli" "$desktop"; do
  if [[ ! -x "$binary" ]]; then
    echo "error: missing release binary $binary (run cargo build --workspace --release --locked)" >&2
    exit 1
  fi
done

actual_cli_version="$("$cli" --version)"
if [[ "$actual_cli_version" != "lugsnap $version" ]]; then
  echo "error: CLI version '$actual_cli_version' does not match 'lugsnap $version'" >&2
  exit 1
fi
actual_desktop_version="$("$desktop" --version)"
if [[ "$actual_desktop_version" != "lugsnap-desktop $version" ]]; then
  echo "error: desktop version '$actual_desktop_version' does not match 'lugsnap-desktop $version'" >&2
  exit 1
fi

asset_name="lugsnap-${version}-x86_64-unknown-linux-gnu"
stage="$(mktemp -d)"
trap 'rm -rf -- "$stage"' EXIT
root="$stage/$asset_name"
install -d -m 0755 "$root"

install -Dm755 "$cli" "$root/lugsnap"
install -Dm755 "$desktop" "$root/lugsnap-desktop"
install -Dm755 "$repo_root/scripts/print.sh" "$root/print.sh"
install -Dm644 "$repo_root/config.example.toml" "$root/config.example.toml"
install -Dm644 "$repo_root/README.md" "$root/README.md"
install -Dm644 "$repo_root/CHANGELOG.md" "$root/CHANGELOG.md"
if [[ -f "$repo_root/LICENSE" ]]; then
  install -Dm644 "$repo_root/LICENSE" "$root/LICENSE"
else
  echo "warning: LICENSE not found; this archive must not be published until a license is selected" >&2
fi

install -d -m 0755 "$output_dir"
output_dir="$(cd -- "$output_dir" && pwd)"
archive="$output_dir/${asset_name}.tar.gz"

# Deterministic archive ordering/metadata so repeated local packaging of the
# same binaries produces the same bytes.
tar --sort=name \
  --mtime='UTC 1970-01-01' \
  --owner=0 \
  --group=0 \
  --numeric-owner \
  -cf - -C "$stage" "$asset_name" | gzip -n > "$archive"

digest="$(sha256sum "$archive" | awk '{print $1}')"
printf '%s  %s\n' "$digest" "${asset_name}.tar.gz" > "$output_dir/SHA256SUMS"
echo "Created $archive"
echo "SHA-256 $digest"
