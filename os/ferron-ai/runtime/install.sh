#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
dest="$HOME/.local/lib/ferron/llama"
models="$HOME/.local/share/ferron/ai/models"
units="$HOME/.config/systemd/user"
mkdir -p "$dest" "$models" "$units"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
download() {
    curl --fail --location --proto '=https' --retry 2 --output "$tmp/download" "$1"
    echo "$2  $tmp/download" | sha256sum --check
}
if [[ $(uname -m) != x86_64 ]]; then echo 'This installer requires Linux x86-64.' >&2; exit 1; fi
download https://github.com/ggml-org/llama.cpp/releases/download/b13880/llama-b13880-bin-ubuntu-vulkan-x64.tar.gz de8998146335e3b1b3a05833e465219c067ff10b4794c3b100fe20b45f6ddb35
tar -xzf "$tmp/download" -C "$tmp"
cp -a "$tmp/llama-b13880/"{llama-server,lib*.so*,LICENSE} "$dest/"
if [[ ! -f "$models/ferron-action:v2.gguf" ]]; then
    src=${1:-"$HOME/.local/share/ferron/ai/v2/ferron-action-v2-Q8_0.gguf"}
    install -m600 "$src" "$models/ferron-action:v2.gguf"
fi
if [[ ! -f "$models/qwen3:0.6b.gguf" ]]; then
    hash=7f4030143c1c477224c5434f8272c662a8b042079a0a584f0a27a1684fe2e1fa
    download "https://registry.ollama.ai/v2/library/qwen3/blobs/sha256:$hash" "$hash"
    install -m600 "$tmp/download" "$models/qwen3:0.6b.gguf"
fi
install -m644 ferron-llama*.service ferron-llama-proxy.socket "$units/"
systemctl --user daemon-reload
systemctl --user enable --now ferron-llama-proxy.socket
systemctl --user try-restart ferron-llama-proxy.service
