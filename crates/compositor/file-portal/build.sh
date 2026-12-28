#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
out="$root/target/picker-build"
mkdir -p "$root/target"
stage=$(mktemp -d "$root/target/ferron-picker.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
# Only the standalone picker gets the Linux picker entry point.
git -C "$root/crates/ferron-files" archive HEAD:./ | tar -x -C "$stage"
cd "$stage"
python3 "$here/overlay.py"
CARGO_TARGET_DIR="$out" bash scripts/cargo-guard.sh build --locked -p rf-app --bin rustyfiles
