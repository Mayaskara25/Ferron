#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/../.."
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
build=(cargo build --release --locked -p ferron-shell)
if command -v rtk >/dev/null; then
    rtk "${build[@]}"
else
    "${build[@]}"
fi

bin="$HOME/.local/bin"
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
mkdir -p "$bin" "$units"
tmp=$(mktemp "$bin/.ferron-shell.XXXXXXXX")
trap 'rm -f "$tmp"' EXIT
install -m755 "${CARGO_TARGET_DIR:-target}/release/ferron-shell" "$tmp"
mv -f "$tmp" "$bin/ferron-shell"
install -m644 crates/compositor/resources/ferron-shell.service "$units/"
systemctl --user daemon-reload
systemctl --user try-restart ferron-shell.service ferron-notifications.service
