# Ferron Notifications

This is a Ferron adaptation of [Plush 0.1.0](https://github.com/codethare/plush), distributed under the MIT license in LICENSE. It uses Rust, Wayland layer shell and the desktop notification D-Bus interface. The daemon draws up to four animated banners and keeps no persistent history. Left click invokes a supplied default action. Other clicks dismiss the banner. Inline action buttons are unsupported.

## Installation

Run from the repository root. The shell runs the notification UI in a dedicated process with its own Wayland event loop. Disable any other notification daemon in compositor startup and stop its running instance before starting this unit. Aether's default configuration includes the blur rule for the ferron-notifications layer.

```sh
rtk cargo test --release --locked -p ferron-notifications
rtk cargo build --release --locked -p ferron-shell
install -Dm755 target/release/ferron-shell ~/.local/bin/ferron-shell
install -Dm644 crates/ferron-shell/notifications/data/ferron-notifications.service ~/.config/systemd/user/ferron-notifications.service
install -Dm644 crates/ferron-shell/notifications/data/org.freedesktop.Notifications.service ~/.local/share/dbus-1/services/org.freedesktop.Notifications.service
systemctl --user daemon-reload
systemctl --user enable --now ferron-notifications.service
```

The systemd user manager needs the compositor's WAYLAND_DISPLAY environment variable. The unit retries during startup. Sound uses paplay to play an original synthesized tone. Open `ferron-settings-cpui --notifications` for a preview, sound and Do Not Disturb. Use `ferron-shell --notifications dismiss all` to clear the visible stack.
