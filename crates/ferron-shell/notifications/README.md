# Ferron Notifications

This is a Ferron adaptation of [Plush 0.1.0](https://github.com/codethare/plush), distributed under the MIT license in LICENSE. It uses Rust, Wayland layer shell and the desktop notification D-Bus interface. The daemon draws up to four animated banners and keeps no persistent history. Left click invokes a supplied default action. Other clicks dismiss the banner. Inline action buttons are unsupported.

## Installation

Run `bash crates/ferron-shell/update.sh` from the repository root. Ferron Shell owns the notification bus name. The renderer connects to Wayland on the first banner and releases its connection, fonts and buffers after the final exit animation. The updater retires the legacy standalone Ferron unit.

The systemd user manager needs the compositor's WAYLAND_DISPLAY environment variable. Sound uses paplay to play an embedded glass ping. Open `ferron-settings --notifications` for a preview, sound and Do Not Disturb. Use `ferron-shell --notifications dismiss all` to clear the visible stack.
