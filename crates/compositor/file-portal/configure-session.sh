#!/usr/bin/env bash
# Run after installing the FileChooser backend. Keep user window rules intact.
set -euo pipefail
cd "$(dirname "$0")"
config=${XDG_CONFIG_HOME:-$HOME/.config}
data=${XDG_DATA_HOME:-$HOME/.local/share}
rules=$config/ferron/config.kdl
units=$config/systemd/user
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

if [[ -f $rules ]] && ! grep -qF '// Ferron file chooser for applications launched by the compositor.' "$rules"; then
    cat "$rules" session.kdl > "$work/config.kdl"
    ferron validate -c "$work/config.kdl"
    cp -pn "$rules" "$rules.before-portal-environment"
    cp "$work/config.kdl" "$rules"
fi

# The dock launches applications from the systemd-managed shell, which can
# start before the compositor's activation environment has been imported.
printf '[Service]\nEnvironment=GTK_USE_PORTAL=1 QT_QPA_PLATFORMTHEME=xdgdesktopportal\n' > "$work/environment.conf"
install -Dm644 "$work/environment.conf" "$units/ferron-shell.service.d/file-chooser.conf"
if [[ -f $data/applications/rustyfiles.desktop && -x $HOME/.local/bin/rustyfiles ]]; then
    xdg-mime default rustyfiles.desktop inode/directory
fi
systemctl --user daemon-reload
systemctl --user set-environment GTK_USE_PORTAL=1 QT_QPA_PLATFORMTHEME=xdgdesktopportal
