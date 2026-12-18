#!/usr/bin/env bash
# Build reproducible release binaries for lugsnap.
#
# Remaps checkout and Cargo registry paths to fixed prefixes so binaries (and
# the deterministic release archive built by scripts/package-release.sh) do not
# depend on the absolute checkout location.
set -Eeuo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"
registry_src="${CARGO_HOME:-${HOME}/.cargo}/registry/src"
target_dir="${CARGO_TARGET_DIR:-${repo_root}/target}"

cd -- "$repo_root"
remap_args=("--remap-path-prefix=${repo_root}=/build/lugsnap" "--remap-path-prefix=${registry_src}=/build/cargo/registry/src")
case "$target_dir" in
  "$repo_root"/*) ;;
  *) remap_args+=("--remap-path-prefix=${target_dir}=/build/lugsnap/target") ;;
esac
export RUSTFLAGS="${remap_args[*]}${RUSTFLAGS:+ ${RUSTFLAGS}}"
exec cargo build --release --workspace --locked "$@"
