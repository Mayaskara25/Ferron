#!/usr/bin/env bash
# Build a disposable x86_64 preview, keeping binaries and work files out of the profile.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/.."
if [[ $(uname -m) != x86_64 || $EUID == 0 ]]; then
    echo "Run as a regular user on x86_64. Only ISO packaging needs sudo." >&2
    exit 1
fi
if ! command -v mkarchiso >/dev/null && ! command -v podman >/dev/null; then
    echo "Install archiso on Arch, or Podman on Fedora (sudo dnf install podman)." >&2
    exit 1
fi

if ! command -v magick >/dev/null; then
    echo "Install ImageMagick to prepare the BIOS boot splash." >&2
    exit 1
fi
project=os/ferron-installer
cargo_cmd=(cargo)
if command -v rtk >/dev/null; then cargo_cmd=(rtk cargo); fi
"${cargo_cmd[@]}" build --locked --release --manifest-path "$project/Cargo.toml" --target-dir "$project/target"
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
cp -a os/archiso "$stage/profile"
# GRUB scales the full artwork. Vesamenu needs a PNG matching its video mode.
splash=os/archiso/syslinux/splash.png
install -m644 "$splash" "$stage/profile/grub/splash.png"
magick "$splash" -resize '640x480!' -strip "PNG24:$stage/profile/syslinux/splash.png"
install -Dm755 "$project/target/release/ferron-installer" "$stage/profile/airootfs/usr/local/bin/ferron-installer"
output="${FERRON_ISO_OUT:-$HOME/Ferron-ISO}"
mkdir -p "$output"
output=$(realpath "$output")
if command -v mkarchiso >/dev/null; then
    work=$(sudo mktemp -d /var/tmp/ferron-iso.XXXXXXXX)
    sudo mkarchiso -v -r -w "$work" -o "$output" "$stage/profile"
else
    # Only mount temporary copies. The privileged Arch container runs mkarchiso,
    # never Cargo, and does not need a bind mount of the checkout or home directory.
    mkdir "$stage/out"
    sudo podman run --rm --privileged \
        -v "$stage/profile:/profile:ro" -v "$stage/out:/out:rw" \
        docker.io/library/archlinux:base bash -euc '
            pacman -Syu --needed --noconfirm archiso grub
            mkarchiso -v -w /work -o /out /profile
        '
    cp "$stage"/out/*.iso "$output/"
fi
printf 'Open the ISO in virt-manager from %s\n' "$output"
