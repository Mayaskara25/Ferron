#!/usr/bin/env bash
# One-time, read-only import from the system Ollama store. Run as your normal user.
set -euo pipefail
umask 077
dest="$HOME/.local/share/ferron/ai/models"
mkdir -p "$dest"
tmp=$(mktemp -d "$dest/.import.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
ollama list >"$tmp/list"
while read -r name rest; do
    [[ "$name" == NAME || -z "$name" ]] && continue
    file="${name//\//_}.gguf"
    [[ -f "$dest/$file" ]] && continue
    ollama show --modelfile "$name" >"$tmp/model"
    # The first FROM is the language model. Vision projectors aren't used by text chat.
    blob=$(awk '/^FROM / {print $2; exit}' "$tmp/model")
    if [[ ! "$blob" =~ ^/usr/share/ollama/\.ollama/models/blobs/sha256-([0-9a-f]{64})$ ]]; then
        echo "Skipping $name (not in the system model store)" >&2
        continue
    fi
    hash=${BASH_REMATCH[1]}
    echo "Importing $name"
    if [[ -r "$blob" ]]; then
        cp --reflink=auto "$blob" "$tmp/data"
    else
        sudo -u ollama -- /usr/bin/cat -- "$blob" >"$tmp/data"
    fi
    echo "$hash  $tmp/data" | sha256sum --check
    if [[ $(head -c4 "$tmp/data") != GGUF ]]; then
        echo "Skipping $name (not GGUF)" >&2
        continue
    fi
    chmod 600 "$tmp/data"
    mv -n "$tmp/data" "$dest/$file"
done <"$tmp/list"
echo "Refresh Reasoning in Ferron Settings to see imported models."
