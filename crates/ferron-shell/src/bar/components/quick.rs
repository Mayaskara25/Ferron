use calloop::channel::Sender;
use ferron_themes::ThemeKind;
use std::{
    env, fs, io,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

#[derive(Default, Clone, Copy)]
pub struct State {
    pub bluetooth: Option<bool>,
    pub quiet: bool,
    pub floating: Option<bool>,
    pub recording: bool,
    pub stopping: bool,
    pub record_options: bool,
}
pub enum Update {
    Bluetooth(Option<bool>),
    Layout(u64, bool),
    Finished,
    Quiet(bool),
    Theme(ThemeKind),
}
pub enum Action {
    Bluetooth(Option<bool>),
    Theme(ThemeKind),
    Layout(u64, bool),
    Quiet(bool),
}

#[derive(Debug)]
pub enum RecordTarget {
    FullScreen(Option<String>),
    Region,
}

fn home() -> PathBuf {
    PathBuf::from(env::var_os("HOME").unwrap_or_default())
}
fn quiet_file() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("ferron/notifications/quiet")
}

fn run(program: &str, args: &[&str]) -> io::Result<String> {
    let output = Command::new(program)
        .env("LC_ALL", "C")
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "{program} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}
fn notify(title: &str, message: &str) {
    let _ = run(
        "notify-send",
        &["-a", "Ferron", "-i", "preferences-system", title, message],
    );
}
fn bluetooth() -> Option<bool> {
    run("bluetoothctl", &["show"])
        .ok()?
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("Powered: ")
                .map(|state| state == "yes")
        })
}
fn window_mode(json: &str, id: u64) -> Option<bool> {
    let windows: serde_json::Value = serde_json::from_str(json).ok()?;
    windows
        .as_array()?
        .iter()
        .find(|w| w["id"].as_u64() == Some(id))?["is_floating"]
        .as_bool()
}

fn apply(action: Action, tx: &Sender<Update>) -> io::Result<()> {
    match action {
        Action::Bluetooth(value) => {
            if let Some(on) = value {
                run("bluetoothctl", &["power", if on { "on" } else { "off" }])?;
            }
            let _ = tx.send(Update::Bluetooth(bluetooth()));
        }
        Action::Quiet(on) => {
            let file = quiet_file();
            if on {
                fs::create_dir_all(file.parent().unwrap())?;
                fs::write(file, b"")?;
            } else if file.exists() {
                fs::remove_file(file)?;
            }
            let _ = tx.send(Update::Quiet(on));
        }
        Action::Layout(id, previous) => {
            let result = run(
                "ferron",
                &[
                    "msg",
                    "action",
                    "toggle-window-floating",
                    "--id",
                    &id.to_string(),
                ],
            );
            // Layer-shell focus can suppress menu snapshots while the popup is open.
            let actual = run("ferron", &["msg", "-j", "windows"])
                .ok()
                .and_then(|json| window_mode(&json, id))
                .unwrap_or(if result.is_ok() { !previous } else { previous });
            let _ = tx.send(Update::Layout(id, actual));
            result?;
        }
        Action::Theme(theme) => {
            run(
                "busctl",
                &[
                    "--user",
                    "call",
                    "org.ferron.Service",
                    "/org/ferron/Appearance",
                    "org.ferron.Appearance",
                    "SetTheme",
                    "s",
                    theme.name(),
                ],
            )?;
            let _ = tx.send(Update::Theme(theme));
            let dark = theme == ThemeKind::Black;
            let schema = "org.gnome.desktop.interface";
            run(
                "gsettings",
                &[
                    "set",
                    schema,
                    "color-scheme",
                    if dark { "prefer-dark" } else { "prefer-light" },
                ],
            )?;
            if matches!(
                run("gsettings", &["get", schema, "gtk-theme"])?.as_str(),
                "'Adwaita'" | "'Adwaita-dark'"
            ) {
                run(
                    "gsettings",
                    &[
                        "set",
                        schema,
                        "gtk-theme",
                        if dark { "Adwaita-dark" } else { "Adwaita" },
                    ],
                )?;
            }
        }
    }
    Ok(())
}

pub struct Controls {
    pub state: State,
    pending_layout: Option<u64>,
    tx: Sender<Update>,
    stop: Option<mpsc::Sender<()>>,
}
impl Controls {
    pub fn new(tx: Sender<Update>) -> Self {
        Self {
            state: State::default(),
            pending_layout: None,
            tx,
            stop: None,
        }
    }
    pub fn refresh(&mut self) {
        self.state.quiet = quiet_file().exists();
        self.action(Action::Bluetooth(None));
    }
    pub fn toggle_layout(&mut self, id: u64) {
        if let Some(previous) = self.state.floating {
            if self.pending_layout.is_some() {
                return;
            }
            self.pending_layout = Some(id);
            self.state.floating = Some(!previous);
            self.action(Action::Layout(id, previous));
        }
    }
    pub fn update(&mut self, msg: Update, theme: &mut ThemeKind, focused: Option<u64>) {
        match msg {
            Update::Bluetooth(value) => self.state.bluetooth = value,
            Update::Quiet(on) => self.state.quiet = on,
            Update::Theme(value) => *theme = value,
            Update::Layout(id, floating) => {
                self.pending_layout = None;
                if focused == Some(id) {
                    self.state.floating = Some(floating);
                }
            }
            Update::Finished => {
                self.stop = None;
                self.state.recording = false;
                self.state.stopping = false;
                self.state.record_options = false;
            }
        }
    }
    pub fn action(&self, action: Action) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            if let Err(err) = apply(action, &tx) {
                notify("Could not update control", &err.to_string());
            }
        });
    }

    pub fn toggle_record_options(&mut self) {
        if !self.state.recording && !self.state.stopping {
            self.state.record_options = !self.state.record_options;
        }
    }

    pub fn record(&mut self, target: RecordTarget) {
        if self.state.stopping {
            return;
        }
        if let Some(stop) = self.stop.take() {
            self.state.stopping = true;
            let _ = stop.send(());
            return;
        }
        let (stop, rx) = mpsc::channel();
        self.stop = Some(stop);
        self.state.recording = true;
        self.state.record_options = false;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = record(target, rx);
            let _ = tx.send(Update::Finished);
            match result {
                Ok(Some(path)) => notify("Recording saved", &path.display().to_string()),
                Ok(None) => {}
                Err(e) => notify("Screen recording failed", &e.to_string()),
            }
        });
    }
}

fn record(target: RecordTarget, stop: mpsc::Receiver<()>) -> io::Result<Option<PathBuf>> {
    let (output, geometry) = match target {
        RecordTarget::FullScreen(output) => (output, None),
        RecordTarget::Region => {
            let Some(geometry) = select_region(&stop)? else {
                return Ok(None);
            };
            (None, Some(geometry))
        }
    };

    let dir = run("xdg-user-dir", &["VIDEOS"])
        .ok()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join("Videos"))
        .join("Recordings");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!(
        "Ferron {}.mp4",
        chrono::Local::now().format("%Y-%m-%d %H-%M-%S%.3f")
    ));
    let local = home().join(".local/bin/wl-screenrec");
    let mut cmd = Command::new(if local.is_file() {
        local
    } else {
        PathBuf::from("wl-screenrec")
    });
    cmd.arg("--filename").arg(&path).args(["--max-fps", "30"]);
    if let Some(geometry) = geometry {
        cmd.arg("--geometry").arg(geometry);
    } else if let Some(name) = output {
        cmd.arg("--output").arg(name);
    }
    if let Ok(encoder) = env::var("FERRON_RECORD_SOFTWARE_ENCODER") {
        cmd.args([
            "--no-hw",
            "--ffmpeg-encoder",
            &encoder,
            "--encode-pixfmt",
            "yuv420p",
        ]);
    }
    // Let the control panel close before the first frame.
    if stop.recv_timeout(Duration::from_millis(300)) != Err(mpsc::RecvTimeoutError::Timeout) {
        return Ok(None);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| io::Error::other(format!("Cannot start wl-screenrec: {e}")))?;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if stop.recv_timeout(Duration::from_millis(300)) != Err(mpsc::RecvTimeoutError::Timeout) {
            // Only signal our own unreaped child. SIGINT flushes the MP4 trailer.
            if run("kill", &["-INT", &child.id().to_string()]).is_err() {
                let _ = child.kill();
            }
            break child.wait()?;
        }
    };
    if !status.success() || !path.metadata().is_ok_and(|m| m.len() > 0) {
        if path.metadata().is_ok_and(|m| m.len() == 0) {
            let _ = fs::remove_file(&path);
        }
        return Err(io::Error::other(
            "wl-screenrec could not finish recording. Check the Ferron shell log.",
        ));
    }
    Ok(Some(path))
}

fn select_region(stop: &mpsc::Receiver<()>) -> io::Result<Option<String>> {
    let mut child = Command::new("slurp")
        .args(["-f", "%x,%y %wx%h"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| io::Error::other(format!("Cannot start region selector: {error}")))?;

    loop {
        match stop.try_recv() {
            Ok(()) | Err(mpsc::TryRecvError::Disconnected) => {
                child.kill()?;
                let _ = child.wait();
                return Ok(None);
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }

        if child.try_wait()?.is_some() {
            let output = child.wait_with_output()?;
            if !output.status.success() {
                let message = String::from_utf8_lossy(&output.stderr);
                let message = message.trim();
                return if message.is_empty() {
                    Ok(None)
                } else {
                    Err(io::Error::other(format!(
                        "Region selector failed: {message}"
                    )))
                };
            }
            let geometry = String::from_utf8_lossy(&output.stdout);
            return parse_geometry(&geometry).map(Some);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn parse_geometry(value: &str) -> io::Result<String> {
    let invalid = || io::Error::other("Region selector returned invalid geometry");
    let value = value.trim();
    let (origin, size) = value.split_once(' ').ok_or_else(invalid)?;
    let (x, y) = origin.split_once(',').ok_or_else(invalid)?;
    let (width, height) = size.split_once('x').ok_or_else(invalid)?;
    let x = x.parse::<i32>().map_err(|_| invalid())?;
    let y = y.parse::<i32>().map_err(|_| invalid())?;
    let width = width.parse::<u32>().map_err(|_| invalid())?;
    let height = height.parse::<u32>().map_err(|_| invalid())?;
    // H.264 with 4:2:0 chroma needs even dimensions. Round inward so we
    // never capture a pixel outside the selected area.
    let (width, height) = (width & !1, height & !1);
    if width == 0 || height == 0 {
        return Err(invalid());
    }
    Ok(format!("{x},{y} {width}x{height}"))
}

#[cfg(test)]
mod tests {
    use super::{Controls, State, ThemeKind, Update, parse_geometry, window_mode};

    #[test]
    fn reads_target_even_when_popup_has_focus() {
        let windows = r#"[{"id":2,"is_floating":false},{"id":5,"is_floating":true}]"#;
        assert_eq!(window_mode(windows, 5), Some(true));
        assert_eq!(window_mode(windows, 2), Some(false));
        assert_eq!(window_mode(windows, 8), None);
    }

    #[test]
    fn layout_result_only_updates_its_own_window() {
        let (tx, _rx) = calloop::channel::channel();
        let mut controls = Controls::new(tx);
        let mut theme = ThemeKind::Black;
        controls.state.floating = Some(false);
        controls.update(Update::Layout(42, true), &mut theme, Some(3));
        assert_eq!(controls.state.floating, Some(false));
        controls.update(Update::Layout(42, true), &mut theme, Some(42));
        assert_eq!(controls.state.floating, Some(true));
    }

    #[test]
    fn parses_slurp_geometry_including_negative_monitor_origins() {
        assert_eq!(
            parse_geometry("-1920,24 1280x720").unwrap(),
            "-1920,24 1280x720"
        );
    }

    #[test]
    fn rejects_empty_or_zero_sized_regions() {
        assert_eq!(parse_geometry("-10,4 301x199").unwrap(), "-10,4 300x198");
        assert!(parse_geometry("1,2 1x50").is_err());
        assert!(parse_geometry("").is_err());
        assert!(parse_geometry("10,20 0x300").is_err());
        assert!(parse_geometry("10,20 300x0").is_err());
        assert!(parse_geometry("invalid").is_err());
    }

    #[test]
    fn recording_options_toggle_only_while_idle() {
        let (tx, _) = calloop::channel::channel();
        let mut controls = Controls::new(tx);
        controls.toggle_record_options();
        assert!(controls.state.record_options);
        controls.toggle_record_options();
        assert!(!controls.state.record_options);

        controls.state = State {
            recording: true,
            ..State::default()
        };
        controls.toggle_record_options();
        assert!(!controls.state.record_options);
    }
}
