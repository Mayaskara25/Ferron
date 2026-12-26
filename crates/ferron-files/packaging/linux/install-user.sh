#!/usr/bin/env bash
# Install the release for the current account under the same ID as the system launcher.
set -euo pipefail
cd "$(dirname "$0")/../.."
binary=target/release/rustyfiles
bin="$HOME/.local/bin"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
if [[ ! -x "$binary" ]]; then
    echo 'Build rustyfiles with scripts/cargo-guard.sh build --release --locked -p rf-app --bin rustyfiles first.' >&2
    exit 1
fi
if pgrep -u "$UID" -x rustyfiles >/dev/null; then
    echo 'Quit Ferron Files first. A running copy will handle new launcher requests.' >&2
    exit 1
fi
mkdir -p "$bin" "$apps"
stage=$(mktemp -d "$bin/.ferron-files.XXXXXXXX")
trap 'rm -f -- "$stage/rustyfiles" "$stage/rustyfiles.desktop"; rmdir "$stage"' EXIT
install -m755 "$binary" "$stage/rustyfiles"
desktop-file-install --dir="$stage" --set-key=Exec --set-value="\"$bin/rustyfiles\" %U" packaging/linux/rustyfiles.desktop
mv -f "$stage/rustyfiles" "$bin/rustyfiles"
install -m644 "$stage/rustyfiles.desktop" "$apps/rustyfiles.desktop"
update-desktop-database "$apps"
echo "Installed Ferron Files at $bin/rustyfiles"
