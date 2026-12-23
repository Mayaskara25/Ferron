#!/bin/sh
# Configure the current user only. The oo7 binary must already be installed.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/../../.." && pwd)
config=${XDG_CONFIG_HOME:-$HOME/.config}
data=${XDG_DATA_HOME:-$HOME/.local/share}
units=$config/systemd/user
services=$data/dbus-1/services
test -x "$HOME/.local/bin/oo7-daemon"
test -x /usr/libexec/gcr-prompter
mkdir -p "$units" "$services"
# Use the system GCR dialog for manual unlock. Keep the session desktop intact.
sed 's|@dbus_known_name@|org.freedesktop.secrets|;s|@libexecdir@/@binary@|%h/.local/bin/oo7-daemon|;s/^WantedBy=default.target$/WantedBy=graphical-session.target/;/^\[Unit\]/a PartOf=graphical-session.target\nBefore=xdg-desktop-autostart.target
/^\[Service\]/a Environment=RUST_LOG=warn' \
 "$root/crates/oo7/server/data/oo7-daemon.service.in" > "$units/oo7-daemon.service"
cat > "$services/org.freedesktop.secrets.service" <<'SERVICE'
[D-BUS Service]
Name=org.freedesktop.secrets
Exec=/usr/bin/false
SystemdService=oo7-daemon.service
SERVICE
# Prevent legacy clients from reactivating the old providers.
for name in org.kde.kwalletd5 org.kde.kwalletd6 org.kde.secretservicecompat org.freedesktop.impl.portal.desktop.kwallet; do
    printf '[D-BUS Service]\nName=%s\nExec=/usr/bin/false\n' "$name" > "$services/$name.service"
done

systemctl --user daemon-reload
systemctl --user reenable oo7-daemon.service
busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig
