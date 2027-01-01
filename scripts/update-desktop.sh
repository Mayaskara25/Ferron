#!/usr/bin/env bash
# Refresh the shell and Settings without reinstalling the desktop session.
# Pass --ai-preview to show Ferron AI outside Ferron OS. It also installs ferron-ai
# and adds the Super+Alt shortcut to your Ferron config if it is missing.
# The choice is remembered in ~/.config/ferron/ai-preview. Delete that file to undo it.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
features=()
preview=false
case "${1:-}" in
    "") ;;
    --ai-preview) features=(--features ai-preview); preview=true ;;
    *) echo "Usage: $0 [--ai-preview]" >&2; exit 2 ;;
esac
marker="${XDG_CONFIG_HOME:-$HOME/.config}/ferron/ai-preview"
if [[ -e "$marker" ]]; then features=(--features ai-preview); preview=true; fi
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
binaries=(target/release/ferron-shell crates/ferron-settings/target/release/ferron-settings)
if $preview; then
    features=()
    build . ferron-ai
    binaries+=(target/release/ferron-ai)
fi

for binary in "${binaries[@]}"; do
    if [[ ! -x "$binary" ]]; then
        echo "Missing executable $binary. Installation stopped." >&2
        exit 1
    fi
done

bin="$HOME/.local/bin"
install -d "$bin"
install -m755 "${binaries[@]}" "$bin/"
if $preview; then install -d "$(dirname "$marker")"; touch "$marker"; fi
systemctl --user restart ferron-shell.service

# Add the shortcut last. Shells without --island would start a second desktop.
add_shortcut() {
    local config="${XDG_CONFIG_HOME:-$HOME/.config}/ferron/config.kdl" new
    [[ -f "$config" ]] || return 0
    # Done already, or moved to another key by hand.
    if grep -- '"--island"' "$config" | grep -qv '^ *Ctrl+Alt '; then return 0; fi
    new=$(mktemp)
    awk -v bind="    Super+Alt hotkey-overlay-title=\"Ask Ferron AI\" { release { spawn \"$bin/ferron-shell\" \"--island\"; }; }" \
        '/^ *Ctrl\+Alt .*"--island"/ { next } { print } /^binds[ \t]*\{[ \t]*$/ && !done { print bind; done = 1 }' "$config" >"$new"
    if grep -q -- '"--island"' "$new" && ferron validate -c "$new" >/dev/null 2>&1; then
        # Keep the oldest backup.
        [[ -e "$config.before-island" ]] || cp -p "$config" "$config.before-island"
        cat "$new" >"$config"
        echo "Added the Super+Alt shortcut. Backup: $config.before-island"
    else
        echo "Could not add the Super+Alt shortcut. Add it to $config yourself." >&2
    fi
    rm -f "$new"
}
if $preview; then add_shortcut; fi
echo "Updated Ferron Shell and Settings. Close and reopen Settings to load the new version."
