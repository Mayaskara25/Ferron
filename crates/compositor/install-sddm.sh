#!/usr/bin/env bash
# Run as your desktop user. DESTDIR=/tmp/... stages files without changing the host.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/../.."
case ${1:-} in
    ""|--build-only|--uninstall) ;;
    *) echo "Usage: $0 [--build-only|--uninstall]" >&2; exit 2 ;;
esac
prefix=${DESTDIR:-}
if [[ -n $prefix && ( $prefix != /* || $prefix == / ) ]]; then
    echo "DESTDIR must be an absolute staging directory other than /" >&2
    exit 2
fi
if [[ -z $prefix && $EUID == 0 ]]; then
    echo "Run as the desktop user, without sudo." >&2
    exit 1
fi

config=${XDG_CONFIG_HOME:-$HOME/.config}
data=${XDG_DATA_HOME:-$HOME/.local/share}
user_config=$config/ferron/config.kdl
units=$config/systemd/user
backup_suffix=.ferron-backup
files_dst=$data/dbus-1/services/org.freedesktop.FileManager1.service

backup_if_foreign() {
    local src=$1 target=$2 marker=${3:-}
    local backup=$target$backup_suffix
    if [[ -e $target && ! -e $backup ]] && ! cmp -s -- "$src" "$target"; then
        if [[ -z $marker ]] || ! grep -qsF "$marker" "$target"; then
            cp -a -- "$target" "$backup"
        fi
    fi
}

restore_or_remove() {
    local target=$1
    local backup=$target$backup_suffix
    if [[ -e $backup ]]; then
        mv -f -- "$backup" "$target"
    else
        rm -f -- "$target"
    fi
}

if [[ ${1:-} == --uninstall ]]; then
    admin=()
    if [[ -z $prefix ]]; then
        admin=(sudo)
        sudo -v
        systemctl --user stop \
            ferron-desktop.target \
            ferron-shell.service \
            ferron-services.service \
            ferron-wallpaper.service \
            ferron-stasis.service \
            ferron-auth-agent.service 2>/dev/null || true
        "${admin[@]}" systemctl disable --now bustd.service 2>/dev/null || true
    fi

    for binary in ferron-shell ferron-apps ferron-services ferron-wallpaper ferron-ocr stasis ferron-settings ferron-auth ferron-keyring ferron-unlock ferron-settings-cpui oo7-daemon; do
        rm -f -- "$prefix$HOME/.local/bin/$binary"
    done
    for unit in \
        ferron-desktop.target \
        ferron-shutdown.target \
        ferron-services.service \
        ferron-shell.service \
        ferron-wallpaper.service \
        ferron-auth-agent.service \
        ferron-stasis.service; do
        rm -f -- "$prefix$units/$unit"
    done
    if [[ -e $prefix$units/oo7-daemon.service$backup_suffix ]] \
        || grep -qsF '%h/.local/bin/oo7-daemon' "$prefix$units/oo7-daemon.service" 2>/dev/null; then
        restore_or_remove "$prefix$units/oo7-daemon.service"
    fi
    if grep -qsFx 'SystemdService=ferron-files.service' "$prefix$files_dst"; then
        restore_or_remove "$prefix$files_dst"
    fi
    if grep -qsFx 'BusName=org.freedesktop.FileManager1' "$prefix$units/ferron-files.service"; then
        restore_or_remove "$prefix$units/ferron-files.service"
    fi
    restore_or_remove "$prefix$data/dbus-1/services/org.freedesktop.Notifications.service"
    restore_or_remove "$prefix$data/applications/ferron-settings-cpui.desktop"
    restore_or_remove "$prefix$data/icons/hicolor/128x128/apps/ferron-settings.png"
    restore_or_remove "$prefix$data/applications/Alacritty.desktop"
    restore_or_remove "$prefix$data/icons/hicolor/128x128/apps/ferron-terminal.png"
    if command -v update-desktop-database >/dev/null && [[ -d $prefix$data/applications ]]; then
        update-desktop-database "$prefix$data/applications"
    fi

    "${admin[@]}" rm -f -- \
        "$prefix/usr/local/bin/ferron" \
        "$prefix/usr/local/bin/ferron-session" \
        "$prefix/usr/share/xdg-desktop-portal/ferron-portals.conf" \
        "$prefix/usr/local/bin/bustd" \
        "$prefix/etc/systemd/system/bustd.service" \
        "$prefix/usr/share/wayland-sessions/ferron.desktop"

    if [[ -z $prefix ]]; then
        systemctl --user daemon-reload 2>/dev/null || true
        "${admin[@]}" systemctl daemon-reload
        printf '%s\n' 'Uninstalled Ferron. User configs were preserved.'
    else
        printf 'Removed staged Ferron from %s\n' "$prefix"
    fi
    exit 0
fi

export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
./scripts/prepare-extensions.sh
cargo_cmd=(cargo)
if command -v rtk >/dev/null; then cargo_cmd=(rtk cargo); fi
release() {
    local dir=$1 out=$2
    shift 2
    printf '\nBuilding %s\n' "$*"
    CARGO_TARGET_DIR="$PWD/$out" "${cargo_cmd[@]}" build --locked --release --manifest-path "$dir/Cargo.toml" "$@"
}
# The root GPUI demo is also named ferron. Only the compositor supplies the session binary.
release . target -p ferron-shell -p ferron-services --bins
release . target -p bustd --features glob-ignore
release crates/stasis crates/stasis/target --bin stasis
release crates/ferron-settings crates/ferron-settings/target --bins
release crates/oo7 target/oo7 -p oo7-daemon --bin oo7-daemon --no-default-features --features native_crypto
(
    if [[ $(uname -m) == x86_64 ]]; then
        export BINDGEN_EXTRA_CLANG_ARGS="${BINDGEN_EXTRA_CLANG_ARGS:---target=x86_64-unknown-linux-gnu}"
    fi
    release crates/compositor crates/compositor/target -p ferron --bin ferron
)

res=crates/compositor/resources
bin=crates/compositor/target/release/ferron
settings=crates/ferron-settings
"$bin" validate -c "$res/default-config.kdl"
if [[ -f $user_config ]]; then "$bin" validate -c "$user_config"; fi
sh -n "$res/ferron-session"
if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "$res/ferron.desktop" "$res/Alacritty.desktop"
fi
if [[ ${1:-} == --build-only ]]; then exit 0; fi

admin=()
if [[ -z $prefix ]]; then admin=(sudo); sudo -v; fi
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
put() {
    "${admin[@]}" install -Dm"$1" "$2" "$prefix$3"
}
user_file() {
    install -Dm"$1" "$2" "$prefix$3"
}
for binary in ferron-shell ferron-apps ferron-services ferron-wallpaper; do
    user_file 755 "target/release/$binary" "$HOME/.local/bin/$binary"
done
user_file 755 "$res/ferron-ocr" "$HOME/.local/bin/ferron-ocr"
user_file 755 crates/stasis/target/release/stasis "$HOME/.local/bin/stasis"
for binary in ferron-settings ferron-auth ferron-keyring ferron-unlock; do
    user_file 755 "$settings/target/release/$binary" "$HOME/.local/bin/$binary"
done
# Retain existing desktop actions and shortcuts after the Settings rename.
ln -sfn ferron-settings "$prefix$HOME/.local/bin/ferron-settings-cpui"
user_file 755 target/oo7/release/oo7-daemon "$HOME/.local/bin/oo7-daemon"
for unit in "$res"/ferron-{desktop.target,shutdown.target,services.service,shell.service} \
    crates/ferron-services/data/ferron-wallpaper.service \
    "$settings"/integration/ferron-auth-agent.service; do
    user_file 644 "$unit" "$units/${unit##*/}"
done
notif_src=crates/ferron-shell/notifications/data/org.freedesktop.Notifications.service
notif_dst=$data/dbus-1/services/org.freedesktop.Notifications.service
backup_if_foreign "$notif_src" "$prefix$notif_dst" 'ferron-shell'
user_file 644 "$notif_src" "$notif_dst"
# Browser "Show in folder" calls use D-Bus independently of the MIME handler.
if [[ -x $prefix$HOME/.local/bin/rustyfiles ]] && grep -qsE '^inode/directory=rustyfiles[.]desktop(;|$)' "$prefix$config/mimeapps.list"; then
    backup_if_foreign "$res/ferron-files.service" "$prefix$units/ferron-files.service"
    backup_if_foreign "$res/org.freedesktop.FileManager1.service" "$prefix$files_dst"
    user_file 644 "$res/ferron-files.service" "$units/ferron-files.service"
    user_file 644 "$res/org.freedesktop.FileManager1.service" "$files_dst"
fi
sed \
    -e 's|/usr/bin/stasis|%h/.local/bin/stasis|g' \
    -e 's|^PartOf=graphical-session\.target$|PartOf=graphical-session.target ferron-desktop.target|' \
    -e '/^RestartSec=/a TimeoutStopSec=5s' \
    crates/stasis/packaging/systemd/user/stasis.service > "$work/ferron-stasis.service"
user_file 644 "$work/ferron-stasis.service" "$units/ferron-stasis.service"
if [[ ! -f $prefix$units/oo7-daemon.service ]]; then
    sed 's|@dbus_known_name@|org.freedesktop.secrets|;s|@libexecdir@/@binary@|%h/.local/bin/oo7-daemon|;s/WantedBy=default.target/WantedBy=graphical-session.target/; /^\[Service\]/a Environment=RUST_LOG=warn' \
        crates/oo7/server/data/oo7-daemon.service.in > "$work/oo7-daemon.service"
    user_file 644 "$work/oo7-daemon.service" "$units/oo7-daemon.service"
fi
if [[ ! -f $prefix$config/stasis/stasis.rune ]]; then
    user_file 644 "$res/stasis.rune" "$config/stasis/stasis.rune"
fi
settings_desktop="$data/applications/ferron-settings-cpui.desktop"
if [[ -f $prefix$settings_desktop ]]; then
    backup_if_foreign "$res/ferron-settings-cpui.desktop" "$prefix$settings_desktop"
    if grep -q '^Icon=' "$prefix$settings_desktop"; then
        sed -i '0,/^Icon=/s|^Icon=.*|Icon=ferron-settings|' "$prefix$settings_desktop"
    else
        sed -i '/^\[Desktop Entry\]/a Icon=ferron-settings' "$prefix$settings_desktop"
    fi
else
    user_file 644 "$res/ferron-settings-cpui.desktop" "$settings_desktop"
fi
settings_icon="crates/ferron-themes/assets/icons/System Preferences.png"
settings_icon_dest="$data/icons/hicolor/128x128/apps/ferron-settings.png"
backup_if_foreign "$settings_icon" "$prefix$settings_icon_dest"
user_file 644 "$settings_icon" "$settings_icon_dest"
terminal_desktop="$data/applications/Alacritty.desktop"
backup_if_foreign "$res/Alacritty.desktop" "$prefix$terminal_desktop"
user_file 644 "$res/Alacritty.desktop" "$terminal_desktop"
terminal_icon="crates/ferron-themes/assets/icons/Terminal.png"
terminal_icon_dest="$data/icons/hicolor/128x128/apps/ferron-terminal.png"
backup_if_foreign "$terminal_icon" "$prefix$terminal_icon_dest"
user_file 644 "$terminal_icon" "$terminal_icon_dest"
if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$prefix$data/applications"
fi
if [[ ! -f $prefix$user_config ]]; then
    user_file 644 "$res/default-config.kdl" "$user_config"
elif grep -qx 'spawn-at-startup "waybar"' "$prefix$user_config"; then
    if [[ ! -e $prefix$user_config.before-shell ]]; then
        cp -a -- "$prefix$user_config" "$prefix$user_config.before-shell"
    fi
    sed -i --follow-symlinks 's/^spawn-at-startup "waybar"$/\/\/ The Ferron session starts the shell bar./' "$prefix$user_config"
fi
if [[ -f $prefix$user_config ]] && ! grep -Eq '^[[:space:]]*Super\+Shift\+O([[:space:]]|$)' "$prefix$user_config"; then
    awk '
        /^binds[[:space:]]*\{/ && !inserted {
            print
            print "    Super+Shift+O hotkey-overlay-title=\"Recognize Text (OCR)\" { spawn \"ferron-ocr\"; }"
            inserted = 1
            next
        }
        { print }
        END { if (!inserted) exit 1 }
    ' "$prefix$user_config" > "$work/config.kdl"
    user_file 644 "$work/config.kdl" "$user_config"
fi
alacritty_config="$config/alacritty/alacritty.toml"
if [[ ! -f $prefix$alacritty_config ]]; then
    user_file 644 "$res/alacritty.toml" "$alacritty_config"
fi

put 755 "$bin" /usr/local/bin/ferron
put 755 "$res/ferron-session" /usr/local/bin/ferron-session
put 644 "$res/ferron-portals.conf" /usr/share/xdg-desktop-portal/ferron-portals.conf
put 755 target/release/bustd /usr/local/bin/bustd
put 644 "$res/bustd.service" /etc/systemd/system/bustd.service
put 644 "$res/ferron.desktop" /usr/share/wayland-sessions/ferron.desktop
if [[ -z $prefix ]]; then
    "${admin[@]}" systemctl daemon-reload
    "${admin[@]}" systemctl enable bustd.service
    "${admin[@]}" systemctl restart bustd.service
    # Migrate only the old Ferron watcher. Its replacement is part of the D-Bus service.
    if grep -qsF 'ferron-settings-cpui --watch-alerts' "$units/ferron-alerts.service"; then
        systemctl --user disable --now ferron-alerts.service
        rm "$units/ferron-alerts.service"
    fi
    bash crates/ferron-shell/notifications/migrate.sh
    systemctl --user daemon-reload
    systemctl --user try-restart ferron-services.service ferron-wallpaper.service ferron-shell.service ferron-stasis.service
    printf '%s\n' 'Installed Ferron. Save your work and reboot before choosing Ferron in SDDM.'
else
    printf 'Staged Ferron in %s\n' "$prefix"
fi
