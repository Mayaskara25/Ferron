#!/usr/bin/env bash
# Refresh the shell and Settings without reinstalling the desktop session.
# Pass --ai-preview to show Ferron AI outside Ferron OS.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
features=()
case "${1:-}" in
    "") ;;
    --ai-preview) features=(--features ai-preview) ;;
    *) echo "Usage: $0 [--ai-preview]" >&2; exit 2 ;;
esac
cargo_cmd=(cargo)
if command -v rtk >/dev/null; then cargo_cmd=(rtk cargo); fi

# Settings has its own workspace. The root target may contain an obsolete copy.
build() {
    local project=$1 package=$2
    "${cargo_cmd[@]}" build --locked --release --manifest-path "$project/Cargo.toml" \
        --target-dir "$project/target" -p "$package" --bin "$package" "${features[@]}"
}

build . ferron-shell
build crates/ferron-settings ferron-settings

shell=target/release/ferron-shell
settings=crates/ferron-settings/target/release/ferron-settings
for binary in "$shell" "$settings"; do
    if [[ ! -x "$binary" ]]; then
        echo "Missing executable $binary. Installation stopped." >&2
        exit 1
    fi
done

bin="$HOME/.local/bin"
install -d "$bin"
install -m755 "$shell" "$settings" "$bin/"
systemctl --user restart ferron-shell.service
echo "Updated Ferron Shell and Settings. Close and reopen Settings to load the new version."
