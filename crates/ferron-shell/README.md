# Ferron Shell quick controls

Open the controls beside the clock. **Window** shows whether the focused window
is tiled or floating and changes only that window. **Theme** switches Ferron
and the desktop color preference together. Applications choose whether to follow
that preference.

## Dock

Each display has a centered dock. The launcher comes first, followed by pinned
applications in your saved order. Other running apps appear after the divider.
Hover over an app to choose an open window by title.

In **Settings → Desktop & Dock**, search **Available applications** and select
**Pin**, or drag an app into **Pinned applications**. Drop it above or below
another app to choose its position. Drag a pinned row to reorder it, or focus
the row and press Alt + ↑ or Alt + ↓. Use the minus button to unpin an app.
You can also right-click a dock icon to pin or unpin it.

Adjust the dock size from 60% to 140%. An always-visible dock reserves space
at the bottom of each display. With auto-hide enabled, move the pointer to the
bottom edge to reveal the dock over windows without resizing them. Changes
apply to every display and are saved in
`~/.config/ferron/dock.conf` (or `$XDG_CONFIG_HOME/ferron/dock.conf`).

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

Ferron automatically detects either [wl-screenrec](https://github.com/rosalyntg/wl-screenrec)
(preferred) or `wf-recorder` on `~/.local/bin` or `PATH`, and uses `slurp` for
region selection. If neither recorder is installed, the Control Center tile
displays **Set up** and opens a setup prompt with **Copy Command** and **Check
Again** so recording can be configured without restarting the shell.

The tested `wl-screenrec` revision is `cd5d5a9f75369c48f22cc17f7f531f5ebf9a634c`
(building from source requires Rust, Clang, pkg-config and the FFmpeg
development libraries):

```sh
cargo install --locked --git https://github.com/rosalyntg/wl-screenrec.git --rev cd5d5a9f75369c48f22cc17f7f531f5ebf9a634c --root "$HOME/.local" wl-screenrec
```

Alternatively, install `wf-recorder` and `slurp` from your distribution's
package manager.

Select **Screen Record** to open the centered picker. Choose **Quality**
(**Fast**, **High**, or **Ultra**), **FPS** (**30**, **60**, or **120**), and
**Size** (**Native**, **1080p**, or **720p**), then pick **Full Screen** or
**Select Region** (via `slurp`). Press Escape to cancel region selection. The
picker also has a Cancel button. A red dot beside the controls indicates
recording. Open the panel and select **Stop recording** to finalize the MP4.
The output folder is `$(xdg-user-dir VIDEOS)/Recordings`, with a fallback to
`~/Videos/Recordings`. The recorder captures video without audio.

In **Fast** mode, the recorder uses its default hardware encoder unless the
shell service sets `FERRON_RECORD_SOFTWARE_ENCODER` (for example `h264_nvenc`
or `libx264`). **High** and **Ultra** modes use `libx264` (`yuv420p`) at CRF 18
and CRF 14 respectively for sharper desktop UI and text capture.

With NVENC encoders, `wl-screenrec` may hang during shutdown after saving
the recording, so stopping can take about 4 seconds.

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
