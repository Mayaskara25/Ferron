# Ferron Login

Ferron Login is a Rust GTK 3 greeter for Ferron and other Wayland desktops. Cage provides
a Wayland display on VT1 and greetd owns the PAM conversation and session.
Ferron is the default. Use the bottom-left menu to choose an installed
Wayland desktop before authenticating. The menu reads system session entries
with plain executable paths and literal arguments from /usr/share/wayland-sessions.
The saved account is shown at boot. Click **Sign in** or press Enter to
start authentication. Click the account name to switch users. No Qt, Plasma, KWallet or SDDM package is required by
the interface. Login requires a password. Fingerprint unlock inside an existing Ferron session
is independent of this setting.

## Fedora installation

Run these commands from the repository root as the desktop user. Preview
uses the desktop wallpaper, accepts no passwords and disables power actions.
Press Escape to exit.

```sh
./crates/compositor/install-greeter.sh --preview
./crates/compositor/install-greeter.sh --activate
```

The installer expects the installed Ferron session, Rust, Python 3.11+,
pkg-config, ffmpeg and systemd. It installs Cage, greetd, its SELinux policy
and GTK 3 development files through dnf. It leaves the vendor greetd PAM file
and default configuration intact. It generates a local /etc/pam.d/greetd
override from the vendor file using Fedora's password-auth authentication
substack. This affects all greetd logins on the machine. The installer refuses
to overwrite a custom policy. Uninstall removes the override only if unchanged.
A systemd drop-in selects the Ferron config.
Without --activate it installs files without switching the display-manager
alias. With --activate the change takes effect on reboot. Keep the previous
manager installed until you verify login and logout on the physical machine.

The installing user supplies the default account and shared background.
A user systemd path unit watches Ferron settings and profile changes. It
generates a softened wallpaper and small portrait readable by the greetd
group under /var/cache/ferron-greeter/desktop. Original home files retain
their permissions. To refresh after replacing an image in place, run

```sh
systemctl --user start ferron-greeter-sync.service
```

## Updating a failed login service from a console

Run the installer as your desktop user. If greetd hit the restart limit, use
the following commands to start the corrected greeter without rebooting.

```sh
./crates/compositor/install-greeter.sh && sudo systemctl reset-failed greetd && sudo systemctl start greetd
```

The greeter command must begin with an executable. greetd prepends `exec`,
so the renderer and GTK environment variables are arguments to /usr/bin/env.

## Recovery

If the login screen fails, switch to Ctrl+Alt+F3 and log in at the console.
Inspect the service and restore SDDM if it is still installed.

```sh
journalctl -b -u greetd.service
sudo systemctl enable --force sddm.service
sudo systemctl reboot
```

For a local staging check use `DESTDIR=$(mktemp -d) ./crates/compositor/install-greeter.sh`.
The tests exercise login, cancellation and retry against an isolated IPC peer.
They do not run PAM or claim a physical seat.
