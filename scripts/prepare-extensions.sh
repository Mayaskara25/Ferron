#!/usr/bin/env bash
# Bootstrap a clean source checkout. Never overwrite the developer's extension repository.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/.."
dest=../ferron-extension/extensions
if [[ -f "$dest/Cargo.toml" ]]; then exit 0; fi
if [[ -e ../ferron-extension ]]; then
    echo "Existing ../ferron-extension is missing extensions/Cargo.toml. Check the source checkout." >&2
    exit 1
fi
# Review native code before updating this pin with git rev-parse HEAD:extensions/crates.
tree=8445edaa6be9fe662638195b58b55c3fcf9ed02c
stage=$(mktemp -d ../.ferron-source.XXXXXXXX)
trap 'rm -rf -- "$stage"' EXIT
git clone --quiet --bare --single-branch --branch main https://github.com/FerronOS/ferron-extension.git "$stage/source"
mkdir -p "$stage/extensions/crates"
git --git-dir="$stage/source" archive "$tree" | tar -x -C "$stage/extensions/crates"
# Resolve the host SDK even if Ferron's checkout directory is named differently.
python3 - "$stage/extensions/Cargo.toml" <<'PY'
from pathlib import Path
import json,sys
lines=['[workspace]', 'resolver = "3"', 'members = ["crates/*"]', '[workspace.dependencies]']
for name in ('ferron-ui', 'ferron-themes'):
    path=json.dumps(str(Path.cwd() / 'crates' / name),ensure_ascii=False)
    lines.append(f'{name} = {{ path = {path} }}')
Path(sys.argv[1]).write_text('\n'.join(lines)+'\n')
PY
mkdir ../ferron-extension
mv "$stage/extensions" "$dest"
