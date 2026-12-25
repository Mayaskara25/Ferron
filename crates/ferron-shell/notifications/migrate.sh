#!/usr/bin/env bash
# Retire only the standalone daemon installed by earlier Ferron releases.
set -euo pipefail
config=${XDG_CONFIG_HOME:-$HOME/.config}
unit="$config/systemd/user/ferron-notifications.service"
if grep -qFx 'ExecStart=%h/.local/bin/ferron-shell --notifications' "$unit" 2>/dev/null; then
    systemctl --user disable --now ferron-notifications.service
    unlink "$unit"
fi
# Extend the original blur rule without replacing a customized rule.
file="$config/ferron/config.kdl"
if grep -qF 'match namespace="^ferron-(shell(-menu)?|launcher)$"' "$file" 2>/dev/null; then
    sed -i --follow-symlinks 's/shell(-menu)?|launcher)\$/shell(-menu)?|launcher|dock)$/' "$file"
fi
