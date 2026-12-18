#!/usr/bin/env bash
set -Eeuo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"

if [[ -n "${LUGSNAP_BIN:-}" ]]; then
  bin="$LUGSNAP_BIN"
elif [[ -x "$repo_root/target/release/lugsnap" ]]; then
  bin="$repo_root/target/release/lugsnap"
elif [[ -x "$repo_root/target/debug/lugsnap" ]]; then
  bin="$repo_root/target/debug/lugsnap"
elif command -v lugsnap >/dev/null 2>&1; then
  bin="$(command -v lugsnap)"
else
  echo "lugsnap binary not found; build with 'cargo build --release' or set LUGSNAP_BIN" >&2
  exit 1
fi

exec "$bin" capture "$@"
