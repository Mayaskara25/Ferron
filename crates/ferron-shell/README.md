# Ferron Shell quick controls

Open the controls beside the clock. **Window** shows whether the focused window
is tiled or floating and changes only that window. **Theme** switches Ferron
and the desktop color preference together. Applications choose whether to follow
that preference.

## Dock

Each display has a centered dock above the bottom edge. The first six shortcuts
open the Ferron launcher, Files (Nautilus), Google Chrome, Visual Studio Code,
Alacritty and Ferron Settings. Additional running apps appear after the divider.
A dot marks an open app and a wider mark indicates focus. Click an app to focus
it or cycle through its windows. The dock follows the desktop theme.

Open **Settings → Desktop & Dock** to resize the dock from 60% to 140% (icons
scale with it) or enable auto-hide. When auto-hide is enabled, move the pointer
to the bottom edge to reveal the dock; it stays open while hovered and hides
after the pointer leaves. Both preferences apply to every display immediately.
The dock overlays the full output rather than the compositor's non-exclusive
work area, and does not reserve workspace space in tiling or floating layouts.
They are stored in `~/.config/ferron/dock.conf` (or
`$XDG_CONFIG_HOME/ferron/dock.conf`) as `auto_hide` and `size_percent`.

## System tray

Ferron hosts StatusNotifierItem applications on the session bus and provides
`org.kde.StatusNotifierWatcher` when no other watcher owns it. Active icons
appear to the left of Wi-Fi. A red dot marks items that need attention.
Passive items are hidden. Legacy XEmbed icons require a separate bridge.

Left-click to activate an app or open its menu for menu-only items.
Right-click for its DBusMenu or native context menu. Middle-click and scrolling
are forwarded to the app. Available actions depend on the application.

Check the host registration with
`busctl --user get-property org.kde.StatusNotifierWatcher /StatusNotifierWatcher org.kde.StatusNotifierWatcher IsStatusNotifierHostRegistered`.
To exercise registration, status updates, actions and removal using a temporary
item, run `rtk cargo test -p ferron-shell --lib bar::tray::integration -- --ignored`
from the repository root on a session bus.

## Screen recording

Install [wl-screenrec](https://github.com/rosalyntg/wl-screenrec) and `slurp`
on the shell service's PATH. The tested recorder revision is
`cd5d5a9f75369c48f22cc17f7f531f5ebf9a634c`. Building from source requires Rust,
Clang, pkg-config and the FFmpeg development libraries.

```sh
cargo install --locked --git https://github.com/rosalyntg/wl-screenrec.git --rev cd5d5a9f75369c48f22cc17f7f531f5ebf9a634c --root "$HOME/.local" wl-screenrec
```

Select **Screen Record** to open the centered picker. Choose **Full Screen** to record that display or
**Select Region** to drag a capture area with `slurp`. Press Escape to cancel
region selection. The picker also has a Cancel button. A red dot beside the controls indicates
recording. Open the panel and select **Stop recording** to finalize the MP4. The output folder is
`$(xdg-user-dir VIDEOS)/Recordings`, with a fallback to `~/Videos/Recordings`.
The recorder captures video at up to 30 fps without audio.

The recorder uses its default hardware encoder unless the shell service sets
`FERRON_RECORD_SOFTWARE_ENCODER`. On machines without a working hardware encoder,
use a software encoder supported by the local FFmpeg build, for example in
`~/.config/systemd/user/ferron-shell.service.d/recording.conf`:

```ini
[Service]
Environment=FERRON_RECORD_SOFTWARE_ENCODER=libopenh264
```

After changing the service configuration, stop any current recording and run
`systemctl --user daemon-reload && systemctl --user restart ferron-shell.service`.
For recorder errors check `journalctl --user -u ferron-shell.service -n 40`.

## Hardware indicators

The shell uses the PulseAudio client library (also supported by PipeWire's PulseAudio server)
to listen for default output volume and mute changes. Install the libpulse development
package before building the shell. Linux backlight and keyboard LED changes come from
sysfs notifications. The top-right indicator accepts no input and fades out automatically.
Volume above 100% is shown in red. The shell slider and existing volume-key limit stay at 100%.
