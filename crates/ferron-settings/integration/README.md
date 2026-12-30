# Ferron desktop integration

Run these commands from the Ferron repository root. The settings app and oo7 use independent Cargo workspaces.

## Desktop alerts

Ferron Services listens for fingerprint events and confirmed bustd exits. Build the service and the on-demand popup with the combined installer in the SDDM section. The journal listener uses libsystemd directly and requires its development headers at build time. On Fedora these are in systemd-devel.

Settings runs only when opened. The standalone popup runs as `ferron-auth`, installed alongside `ferron-services`. Run `ferron-auth` for a preview. The installer retires the previous ferron-alerts.service and keeps the old Settings command as a compatibility symlink.

The watcher listens to fprintd verification signals on the system bus. These can also come from graphical applications. It cannot identify password-only terminal prompts. Dismiss closes the reminder. Use Password shows how to continue in the originating program and closes after three seconds. Only that program can cancel its authentication or advance its PAM conversation.

The graphical session starts the installed PolicyKit agent for commands that request authorization through PolicyKit. The agent owns its own credential dialog. Fingerprint events do not contain the requesting command or a password response channel.

The watcher requires read access to the bustd journal and a desktop notification daemon. A confirmed exit produces one notification with the process name. Previewing the fingerprint window never starts a verification.

## oo7 Secret Service

The session uses oo7 as the Secret Service provider. Fedora's pam_oo7 package supplies the SDDM module and login helper. Ferron handles graphical keyring unlock when ferron-keyring is installed beside oo7-daemon. GCR handles other GNOME prompts and serves as a fallback if the helper is absent. The PolicyKit agent handles authorization separately. `ferron-auth-agent.service` starts the first installed MATE, GNOME or KDE agent; on Arch Linux install `polkit-gnome` or `mate-polkit`.

```sh
sudo dnf install pam_oo7 gcr3 mate-polkit
rtk cargo build --manifest-path crates/ferron-settings/Cargo.toml --release --locked --bin ferron-keyring
install -Dm755 crates/ferron-settings/target/release/ferron-keyring ~/.local/bin/ferron-keyring
CARGO_TARGET_DIR="$PWD/target/oo7" rtk cargo build --manifest-path crates/oo7/Cargo.toml --release --locked -p oo7-daemon --bin oo7-daemon
install -Dm755 target/oo7/release/oo7-daemon ~/.local/bin/oo7-daemon
sh crates/ferron-settings/integration/oo7-session.sh
install -Dm644 crates/ferron-settings/integration/ferron-auth-agent.service ~/.config/systemd/user/ferron-auth-agent.service
systemctl --user daemon-reload
systemctl --user enable ferron-auth-agent.service
python3 crates/ferron-settings/integration/browser-storage.py
```

On Fedora the SDDM password stack must already include both the optional pam_oo7 auth and session entries. The helper starts during password login. oo7 starts with the graphical session, before desktop autostart clients. Sign out and sign in with your account password. Open `ferron-settings --credentials` to check whether Login is unlocked. Fingerprint-only sign-in, automatic login and keyrings protected by a different password can require manual unlock.

In Settings → Passwords, search by application or item label. View requires account password or fingerprint verification for each item and hides the value after 15 seconds. Add saves a new entry to the default collection. Labels are public. Applications can still access their own data through the unlocked Secret Service. Browser website passwords and other private app databases remain in those apps.

Run `python3 crates/ferron-settings/integration/browser-storage.py --code-only` to switch existing VS Code and Insiders legacy password store overrides to libsecret. Fully quit and reopen Code. You may need to sign in once if the old encryption key is unavailable.

The browser script updates local desktop launchers for Brave and Chrome to request libsecret. It backs up modified user files under `~/.config/ferron/before-libsecret`. Start a fresh browser process via its desktop launcher after switching. Existing cookies protected by a missing browser key may require signing in again. Keep an encrypted backup until you verify the new sessions.

## Wallpaper

The independent background process follows the current path in `~/.config/ferron/settings.toml`. Remove any other background process from startup to prevent overlapping surfaces.

```sh
rtk cargo build --release -p ferron-services --bins
install -Dm755 target/release/ferron-wallpaper ~/.local/bin/ferron-wallpaper
install -Dm644 crates/ferron-services/data/ferron-wallpaper.service ~/.config/systemd/user/ferron-wallpaper.service
systemctl --user daemon-reload
systemctl --user enable --now ferron-wallpaper.service
```

## SDDM

From the repository root run `./crates/compositor/install-sddm.sh` as your regular user. This builds all desktop components, installs the SDDM entry and starts the system bustd service. It leaves the current graphical session running. Save your work and reboot once after upgrading from the old launcher, then select Ferron. Set DESTDIR to an empty directory to stage the installation without administrator access.

### Separate Login password prompt

With the Ferron builds of oo7, ferron-keyring and ferron-unlock installed, enable a separate prompt at the next desktop login. This leaves the current session running. Chrome and Brave desktop launches wait for the Login collection before starting. Rerun the browser command after installing new web apps.

```sh
install -Dm644 crates/ferron-settings/integration/manual-keyring.conf ~/.config/systemd/user/oo7-daemon.service.d/manual-keyring.conf
install -Dm644 crates/ferron-settings/integration/ferron-unlock.service ~/.config/systemd/user/ferron-unlock.service
systemctl --user daemon-reload
systemctl --user enable ferron-unlock.service
python3 crates/ferron-settings/integration/browser-storage.py --wait-for-login --browsers-only
```

To restore automatic unlock at the next login, remove the manual-keyring.conf drop-in, disable ferron-unlock.service and reload the user manager. Existing browser profiles and keyring contents are unchanged.
