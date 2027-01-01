#!/usr/bin/env bash
set -euo pipefail
[[ $(uname -sm) == 'Linux x86_64' ]] || { echo 'Linux x86-64 required' >&2; exit 1; }
command -v bwrap >/dev/null || { echo 'Install bubblewrap first' >&2; exit 1; }
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
curl --fail --location --proto '=https' --retry 2 -o "$dir/browser.gz" https://github.com/context-dot-dev/blood-browser/releases/download/v0.1.14/blood-browser-linux-x64.gz
echo "415e7da0b603b87ada0b6d73ee000b3125f3924b2be27360ba12cc6a5bdd13cd  $dir/browser.gz" | sha256sum --check
gzip -dc "$dir/browser.gz" >"$dir/browser"
install -Dm755 "$dir/browser" "$HOME/.local/bin/blood-browser"
