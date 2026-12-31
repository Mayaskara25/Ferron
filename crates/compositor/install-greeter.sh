#!/usr/bin/env bash
# Run as your desktop user. DESTDIR stages a preview without touching system files.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"
prefix=${DESTDIR:-}
[[ -z $prefix || ($prefix == /* && $prefix != /) ]] || exit 2
if [[ -z $prefix && $EUID == 0 ]]; then
    echo "Run as the desktop user, without sudo." >&2
    exit 1
fi
case ${1:-} in
    ""|--activate|--preview|--uninstall) ;;
    *) echo "Usage: $0 [--activate|--preview|--uninstall]" >&2; exit 2 ;;
esac

config=${XDG_CONFIG_HOME:-$HOME/.config}
data=${XDG_DATA_HOME:-$HOME/.local/share}
units=$prefix$config/systemd/user
backup_suffix=.ferron-backup

backup_admin_once() {
    local src=$1 target=$prefix$2
    local backup=$target$backup_suffix
    if [[ -e $target && ! -e $backup ]] && ! cmp -s -- "$src" "$target"; then
        "${admin[@]}" cp -a -- "$target" "$backup"
    fi
}

restore_or_remove_admin() {
    local target=$prefix$1
    local backup=$target$backup_suffix
    if [[ -e $backup ]]; then
        "${admin[@]}" mv -f -- "$backup" "$target"
    else
        "${admin[@]}" rm -f -- "$target"
    fi
}

if [[ ${1:-} == --uninstall ]]; then
    admin=()
    if [[ -z $prefix ]]; then
        admin=(sudo)
        sudo -v
        systemctl --user disable --now ferron-greeter-sync.path ferron-greeter-sync.service 2>/dev/null || true
        prev_dm_file=/etc/ferron-login/previous-display-manager
        if [[ -L /etc/systemd/system/display-manager.service ]] \
            && [[ $(readlink -f /etc/systemd/system/display-manager.service) == */greetd.service ]]; then
            if [[ -f $prev_dm_file ]]; then
                prev_dm=$(head -n1 "$prev_dm_file" | tr -d '[:space:]')
                if [[ -n $prev_dm && $prev_dm != greetd.service ]]; then
                    sudo systemctl enable --force "$prev_dm" || true
                fi
            else
                sudo systemctl disable greetd.service || true
            fi
        fi
    fi

    rm -f -- "$units/ferron-greeter-sync.path" "$units/ferron-greeter-sync.service"
    if [[ -f $prefix/etc/ferron-login/greetd.pam ]]; then
        # Never delete a locally edited PAM configuration.
        if cmp -s "$prefix/etc/ferron-login/greetd.pam" "$prefix/etc/pam.d/greetd"; then
            "${admin[@]}" rm -f -- "$prefix/etc/pam.d/greetd"
        fi
        "${admin[@]}" rm -f -- "$prefix/etc/ferron-login/greetd.pam"
    fi
    restore_or_remove_admin /etc/greetd/ferron.toml
    restore_or_remove_admin /etc/systemd/system/greetd.service.d/50-ferron.conf
    if [[ -d $prefix/etc/systemd/system/greetd.service.d ]]; then
        "${admin[@]}" rmdir --ignore-fail-on-non-empty "$prefix/etc/systemd/system/greetd.service.d" 2>/dev/null || true
    fi
    "${admin[@]}" rm -f -- \
        "$prefix/usr/local/bin/ferron-greeter" \
        "$prefix/usr/local/libexec/ferron-greeter-sync" \
        "$prefix/etc/ferron-login/account" \
        "$prefix/etc/ferron-login/previous-display-manager"
    if [[ -d $prefix/etc/ferron-login ]]; then
        "${admin[@]}" rmdir --ignore-fail-on-non-empty "$prefix/etc/ferron-login" 2>/dev/null || true
    fi
    "${admin[@]}" rm -rf -- "$prefix/var/cache/ferron-greeter"

    if [[ -z $prefix ]]; then
        systemctl --user daemon-reload 2>/dev/null || true
        sudo systemctl daemon-reload
        echo "Uninstalled Ferron Login."
    else
        echo "Removed staged Ferron Login from $prefix"
    fi
    exit 0
fi

if [[ -z $prefix && ${1:-} != --preview ]]; then
    [[ -x /usr/local/bin/ferron && -x /usr/local/bin/ferron-session ]] || {
        echo "Install the Ferron compositor and session first." >&2; exit 1;
    }
    sudo -v
    if command -v rpm >/dev/null && command -v dnf >/dev/null; then
        if ! rpm -q greetd greetd-selinux cage gtk3-devel >/dev/null; then
            sudo dnf install greetd greetd-selinux cage gtk3-devel
        fi
    fi
fi
for tool in ffmpeg python3 pkg-config cargo; do command -v "$tool" >/dev/null; done
pkg-config --exists gtk+-3.0
cargo_cmd=(cargo)
if command -v rtk >/dev/null; then cargo_cmd=(rtk cargo); fi
(
    cd greeter
    "${cargo_cmd[@]}" build --locked --release -j1
    "${cargo_cmd[@]}" test --locked --release -j1
)
bin=greeter/target/release/ferron-greeter
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
if [[ ${1:-} == --preview ]]; then
    python3 greeter/sync.py "$work"
    "$bin" --preview "$work"
    exit
fi
# Fedora's system-auth may accept a fingerprint before ever prompting
# for a password. Only change the auth substack for greetd, keeping
# vendor account, session, keyring and SELinux rules intact.
vendor=/usr/lib/pam.d/greetd
pam=$prefix/etc/pam.d/greetd
if [[ -e $pam || -L $pam ]]; then
    if [[ -L $pam ]] || ! cmp -s "$pam" "$prefix/etc/ferron-login/greetd.pam"; then
        echo "Existing local greetd PAM policy found. Refusing to replace it." >&2
        exit 1
    fi
fi
if [[ ! -r $vendor || ! -r /etc/pam.d/password-auth ]] ||
    grep -Eq '^[[:space:]]*-?auth[[:space:]].*pam_fprintd[.]so' /etc/pam.d/password-auth; then
    echo "Ferron Login needs Fedora's password-auth stack without fingerprint prompts." >&2
    exit 1
fi
awk '
    $1 == "auth" && $2 == "substack" && $3 == "system-auth" {
        $3 = "password-auth"
        replaced++
    }
    { print }
    END { if (replaced != 1) exit 1 }
' "$vendor" > "$work/greetd.pam" || {
    echo "Unknown greetd PAM layout. No login files changed." >&2
    exit 1
}
cache=$prefix/var/cache/ferron-greeter/desktop
admin=()
if [[ -z $prefix ]]; then
    admin=(sudo)
    sudo install -d -m755 /var/cache/ferron-greeter
    sudo install -d -o "$UID" -g greetd -m2750 "$cache"
else
    mkdir -p "$cache"
fi
python3 greeter/sync.py "$cache"
put() { "${admin[@]}" install -Dm"$1" "$2" "$prefix$3"; }
id -un > "$work/account"
put 644 "$work/account" /etc/ferron-login/account
put 644 "$work/greetd.pam" /etc/ferron-login/greetd.pam
put 644 "$work/greetd.pam" /etc/pam.d/greetd
put 755 "$bin" /usr/local/bin/ferron-greeter
put 755 greeter/sync.py /usr/local/libexec/ferron-greeter-sync
backup_admin_once greeter/ferron.toml /etc/greetd/ferron.toml
put 644 greeter/ferron.toml /etc/greetd/ferron.toml
backup_admin_once greeter/override.conf /etc/systemd/system/greetd.service.d/50-ferron.conf
put 644 greeter/override.conf /etc/systemd/system/greetd.service.d/50-ferron.conf
cat >"$work/ferron-greeter-sync.path" <<EOF
[Unit]
Description=Watch Ferron wallpaper and profile changes

[Path]
PathChanged=$config/ferron/settings.toml
PathChanged=$data/ferron/profile.png

[Install]
WantedBy=default.target
EOF
cat >"$work/ferron-greeter-sync.service" <<EOF
[Unit]
Description=Prepare Ferron login wallpaper and portrait

[Service]
Type=oneshot
ExecStart=/usr/local/libexec/ferron-greeter-sync /var/cache/ferron-greeter/desktop
Nice=15
EOF
install -Dm644 "$work/ferron-greeter-sync.path" "$units/ferron-greeter-sync.path"
install -Dm644 "$work/ferron-greeter-sync.service" "$units/ferron-greeter-sync.service"
if [[ -n $prefix ]]; then
    echo "Staged Ferron Login in $prefix"
    exit
fi
if command -v restorecon >/dev/null; then
    sudo restorecon -R /etc/pam.d/greetd /etc/greetd /etc/ferron-login /var/cache/ferron-greeter /usr/local/bin/ferron-greeter /usr/local/libexec/ferron-greeter-sync /etc/systemd/system/greetd.service.d
fi
sudo -u greetd test -x /usr/local/bin/ferron-greeter
for file in "$cache"/wallpaper.jpg "$cache"/profile.png; do
    if [[ -f $file ]]; then sudo -u greetd test -r "$file"; fi
done
systemctl --user daemon-reload
systemctl --user enable --now ferron-greeter-sync.path
sudo systemctl daemon-reload
sudo systemd-analyze verify greetd.service
if [[ ${1:-} == --activate ]]; then
    prev_dm_file=/etc/ferron-login/previous-display-manager
    if [[ ! -e $prev_dm_file && -L /etc/systemd/system/display-manager.service ]]; then
        current_dm=$(basename "$(readlink -f /etc/systemd/system/display-manager.service)")
        if [[ -n $current_dm && $current_dm != greetd.service ]]; then
            printf '%s\n' "$current_dm" > "$work/previous-display-manager"
            put 644 "$work/previous-display-manager" "$prev_dm_file"
        fi
    fi
    # Switch the display-manager alias only. Never stop the running desktop.
    sudo systemctl enable --force greetd.service
    [[ $(readlink -f /etc/systemd/system/display-manager.service) == */greetd.service ]]
    echo "Ferron Login selected for next boot. Keep the previous manager until login works."
else
    echo "Ferron Login installed. Run with --activate to select it for next boot."
fi
