#!/usr/bin/env bash
# Run as your desktop user. DESTDIR stages a preview without touching system files.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"
[[ $EUID != 0 ]] || { echo "Run as the desktop user, without sudo." >&2; exit 1; }
prefix=${DESTDIR:-}
[[ -z $prefix || ($prefix == /* && $prefix != /) ]] || exit 2
case ${1:-} in
    ""|--activate|--preview) ;;
    *) echo "Usage: $0 [--activate|--preview]" >&2; exit 2 ;;
esac
if [[ -z $prefix && ${1:-} != --preview ]]; then
    [[ -x /usr/local/bin/ferron && -x /usr/local/bin/ferron-session ]] || {
        echo "Install the Ferron compositor and session first." >&2; exit 1;
    }
    sudo -v
    if ! rpm -q greetd greetd-selinux cage gtk3-devel >/dev/null; then
        sudo dnf install greetd greetd-selinux cage gtk3-devel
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
trap 'rm -r -- "$work"' EXIT
if [[ ${1:-} == --preview ]]; then
    python3 greeter/sync.py "$work"
    "$bin" --preview "$work"
    exit
fi
cache=$prefix/var/cache/ferron-greeter/desktop
config=${XDG_CONFIG_HOME:-$HOME/.config}
units=$prefix$config/systemd/user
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
put 755 "$bin" /usr/local/bin/ferron-greeter
put 755 greeter/sync.py /usr/local/libexec/ferron-greeter-sync
put 644 greeter/ferron.toml /etc/greetd/ferron.toml
put 644 greeter/override.conf /etc/systemd/system/greetd.service.d/50-ferron.conf
mkdir -p "$units"
cat >"$units/ferron-greeter-sync.path" <<EOF
[Unit]
Description=Watch Ferron wallpaper and profile changes

[Path]
PathChanged=$config/ferron/settings.toml
PathChanged=%h/.local/share/ferron/profile.png

[Install]
WantedBy=default.target
EOF
cat >"$units/ferron-greeter-sync.service" <<EOF
[Unit]
Description=Prepare Ferron login wallpaper and portrait

[Service]
Type=oneshot
ExecStart=/usr/local/libexec/ferron-greeter-sync /var/cache/ferron-greeter/desktop
Nice=15
EOF
if [[ -n $prefix ]]; then
    echo "Staged Ferron Login in $prefix"
    exit
fi
sudo restorecon -R /etc/greetd /etc/ferron-login /var/cache/ferron-greeter /usr/local/bin/ferron-greeter /usr/local/libexec/ferron-greeter-sync /etc/systemd/system/greetd.service.d
sudo -u greetd test -x /usr/local/bin/ferron-greeter
for file in "$cache"/wallpaper.jpg "$cache"/profile.png; do
    if [[ -f $file ]]; then sudo -u greetd test -r "$file"; fi
done
systemctl --user daemon-reload
systemctl --user enable --now ferron-greeter-sync.path
sudo systemctl daemon-reload
sudo systemd-analyze verify greetd.service
if [[ ${1:-} == --activate ]]; then
    # Switch the display-manager alias only. Never stop the running desktop.
    sudo systemctl enable --force greetd.service
    [[ $(readlink -f /etc/systemd/system/display-manager.service) == */greetd.service ]]
    echo "Ferron Login selected for next boot. Keep the previous manager until login works."
else
    echo "Ferron Login installed. Run with --activate to select it for next boot."
fi
