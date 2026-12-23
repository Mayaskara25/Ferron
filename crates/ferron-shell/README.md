# Ferron Shell quick controls

Open the controls beside the clock. **Window** shows whether the focused window
is tiled or floating and changes only that window. **Appearance** switches Ferron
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

Select **Screen Record**, then choose **Full Screen** to record that display or
**Select Region** to drag a capture area with `slurp`. Press Escape to cancel
region selection, or click to cancel. A red dot beside the controls indicates
recording. Select **Stop recording** to finalize the MP4. The output folder is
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
