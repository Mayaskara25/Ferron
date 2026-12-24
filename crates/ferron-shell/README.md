# Ferron Shell quick controls

Open the controls beside the clock. **Window** shows whether the focused window
is tiled or floating and changes only that window. **Theme** switches Ferron
and the desktop color preference together. Applications choose whether to follow
that preference.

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
