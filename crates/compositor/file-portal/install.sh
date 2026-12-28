#!/usr/bin/env bash
# User-level Ferron portal. No changes to the installed file manager or GTK.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
config=${XDG_CONFIG_HOME:-$HOME/.config}
data=${XDG_DATA_HOME:-$HOME/.local/share}
units=$config/systemd/user
lib=$HOME/.local/libexec/ferron-portal
descriptors=$lib/portals
choice=$config/xdg-desktop-portal/ferron-portals.conf
rules=$config/ferron/config.kdl
picker=../../../target/picker-build/debug/rustyfiles
test -x "$picker"
test -f /usr/share/xdg-desktop-portal/portals/gtk.portal
python3 -B test_portal.py
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
source_config="$choice"
if [[ ! -f $source_config ]]; then source_config=/usr/share/xdg-desktop-portal/ferron-portals.conf; fi
if [[ ! -f $source_config ]]; then source_config=../resources/ferron-portals.conf; fi
awk '/^org\.freedesktop\.impl\.portal\.FileChooser=/ { next }
     { print }
     /^\[preferred\]$/ { print "org.freedesktop.impl.portal.FileChooser=ferron;gtk;"; found=1 }
     END { if (!found) exit 1 }' "$source_config" > "$work/conf"
if [[ -f $rules ]] && ! grep -q 'ferron-folder-picker' "$rules"; then
    cat "$rules" picker.kdl > "$work/config.kdl"
    ferron validate -c "$work/config.kdl"
fi

install -Dm755 "$picker" "$lib/ferron-folder-picker"
install -Dm755 ferron-portal.py "$lib/ferron-portal.py"
install -Dm644 ferron-portal.service "$units/ferron-portal.service"
bus=org.freedesktop.impl.portal.desktop.ferron.service
install -Dm644 "$bus" "$data/dbus-1/services/$bus"
# Fedora's portal broker scans a single descriptor directory. Retain the
# installed providers there, including the existing GTK, screencast and secret backends.
install -Dm644 ferron.portal "$descriptors/ferron.portal"
for f in /usr/share/xdg-desktop-portal/portals/*.portal; do
    if [[ ${f##*/} != ferron.portal ]]; then ln -sfn "$f" "$descriptors/"; fi
done
printf '[Service]\nEnvironment="XDG_DESKTOP_PORTAL_DIR=%%h/.local/libexec/ferron-portal/portals"\n' > "$work/override"
install -Dm644 "$work/override" "$units/xdg-desktop-portal.service.d/ferron-chooser.conf"
if [[ -f $choice && ! -f $choice.before-ferron ]]; then cp -p "$choice" "$choice.before-ferron"; fi
install -Dm644 "$work/conf" "$choice"
if [[ -f $work/config.kdl ]]; then
    cp -p "$rules" "$rules.before-folder-picker"
    cp "$work/config.kdl" "$rules"
fi
systemctl --user daemon-reload
busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig
systemctl --user restart ferron-portal.service
systemctl --user restart xdg-desktop-portal.service
systemctl --user is-active ferron-portal.service xdg-desktop-portal.service
