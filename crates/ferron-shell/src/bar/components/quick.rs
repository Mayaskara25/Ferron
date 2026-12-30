use calloop::channel::Sender;
use ferron_themes::ThemeKind;
use std::{
    env,
    ffi::OsStr,
    fs, io,
    io::{Read, Seek, SeekFrom, Write},
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::clients::bluetooth::BluetoothClient;
pub use crate::clients::bluetooth::BluetoothState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecorderBackend {
    WlScreenrec,
    WfRecorder,
}

impl RecorderBackend {
    pub fn name(self) -> &'static str {
        match self {
            Self::WlScreenrec => "wl-screenrec",
            Self::WfRecorder => "wf-recorder",
        }
    }
}

pub const WL_SCREENREC_INSTALL_CMD: &str = r#"cargo install --locked --git https://github.com/rosalyntg/wl-screenrec.git --rev cd5d5a9f75369c48f22cc17f7f531f5ebf9a634c --root "$HOME/.local" wl-screenrec"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecordQuality {
    #[default]
    Fast,
    High,
    Ultra,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecordFps {
    Fps30,
    #[default]
    Fps60,
    Fps120,
}

impl RecordFps {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fps30 => "30",
            Self::Fps60 => "60",
            Self::Fps120 => "120",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecordResolution {
    #[default]
    Native,
    P1080,
    P720,
}

impl RecordResolution {
    pub fn wl_screenrec_arg(self) -> Option<&'static str> {
        match self {
            Self::Native => None,
            Self::P1080 => Some("1920x1080"),
            Self::P720 => Some("1280x720"),
        }
    }

    pub fn wf_recorder_filter(self) -> Option<&'static str> {
        match self {
            Self::Native => None,
            Self::P1080 => Some("scale=-2:1080"),
            Self::P720 => Some("scale=-2:720"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RecordOptions {
    pub quality: RecordQuality,
    pub fps: RecordFps,
    pub resolution: RecordResolution,
}

#[derive(Default, Clone, Copy)]
pub struct State {
    pub bluetooth: BluetoothState,
    pub quiet: bool,
    pub floating: Option<bool>,
    pub recording: bool,
    pub stopping: bool,
    pub record_options: bool,
    pub recorder: Option<RecorderBackend>,
    pub has_slurp: bool,
    pub record_settings: RecordOptions,
}
pub enum Update {
    Layout(u64, bool),
    Finished,
    Quiet(bool),
    Theme(ThemeKind),
}
pub enum Action {
    Theme(ThemeKind),
    Layout(u64, bool),
    Quiet(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BluetoothCommand {
    Refresh { generation: u64 },
    SetPowered { generation: u64, enabled: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothEvent {
    pub generation: u64,
    pub state: BluetoothState,
    pub error: Option<String>,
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

pub async fn bluetooth_service(
    mut commands: UnboundedReceiver<BluetoothCommand>,
    events: Sender<BluetoothEvent>,
) {
    let mut client: Option<BluetoothClient> = None;
    let mut last_error: Option<String> = None;

    while let Some(command) = commands.recv().await {
        let event = match command {
            BluetoothCommand::Refresh { generation } => {
                match read_bluetooth_status(&mut client).await {
                    Ok(state) => {
                        last_error = None;
                        BluetoothEvent {
                            generation,
                            state,
                            error: None,
                        }
                    }
                    Err(error) => {
                        client = None;
                        log_bluetooth_error(&mut last_error, &error);
                        BluetoothEvent {
                            generation,
                            state: BluetoothState::Unavailable,
                            error: Some(error),
                        }
                    }
                }
            }
            BluetoothCommand::SetPowered {
                generation,
                enabled,
            } => match set_bluetooth_powered(&mut client, enabled).await {
                Ok(state) => {
                    last_error = None;
                    BluetoothEvent {
                        generation,
                        state,
                        error: None,
                    }
                }
                Err(error) => {
                    log_bluetooth_error(&mut last_error, &error);
                    let state = match read_bluetooth_status(&mut client).await {
                        Ok(actual) => actual,
                        Err(read_error) => {
                            client = None;
                            log_bluetooth_error(&mut last_error, &read_error);
                            BluetoothState::Unavailable
                        }
                    };
                    BluetoothEvent {
                        generation,
                        state,
                        error: Some(error),
                    }
                }
            },
        };

        if events.send(event).is_err() {
            return;
        }
    }
}

async fn bluetooth_client(
    client: &mut Option<BluetoothClient>,
) -> Result<&mut BluetoothClient, String> {
    Ok(match client {
        Some(client) => client,
        None => client.insert(BluetoothClient::connect().await?),
    })
}

async fn read_bluetooth_status(
    client: &mut Option<BluetoothClient>,
) -> Result<BluetoothState, String> {
    bluetooth_client(client).await?.get_status().await
}

async fn set_bluetooth_powered(
    client: &mut Option<BluetoothClient>,
    enabled: bool,
) -> Result<BluetoothState, String> {
    bluetooth_client(client).await?.set_powered(enabled).await
}

fn log_bluetooth_error(last_error: &mut Option<String>, message: &str) {
    if last_error.as_deref() != Some(message) {
        eprintln!("Ferron Bluetooth: {message}");
        *last_error = Some(message.to_owned());
    }
}

pub struct Controls {
    pub state: State,
    pending_layout: Option<u64>,
    tx: Sender<Update>,
    bluetooth_tx: Option<UnboundedSender<BluetoothCommand>>,
    bluetooth_generation: u64,
    stop: Option<mpsc::Sender<()>>,
}
impl Controls {
    pub fn new(tx: Sender<Update>) -> Self {
        Self {
            state: State::default(),
            pending_layout: None,
            tx,
            bluetooth_tx: None,
            bluetooth_generation: 0,
            stop: None,
        }
    }
    pub fn with_bluetooth(mut self, bluetooth_tx: UnboundedSender<BluetoothCommand>) -> Self {
        self.bluetooth_tx = Some(bluetooth_tx);
        self
    }
    pub fn refresh(&mut self) {
        self.state.quiet = quiet_file().exists();
        self.refresh_recorder();
        self.request_bluetooth_refresh();
    }
    pub fn refresh_recorder(&mut self) -> bool {
        let recorder = detect_recorder().map(|(backend, _)| backend);
        let has_slurp = detect_slurp();
        let changed = self.state.recorder != recorder || self.state.has_slurp != has_slurp;
        self.state.recorder = recorder;
        self.state.has_slurp = has_slurp;
        changed
    }
    pub fn copy_setup_command(&self) {
        thread::spawn(|| {
            let copied = Command::new("wl-copy")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .and_then(|mut child| {
                    if let Some(mut stdin) = child.stdin.take() {
                        stdin.write_all(WL_SCREENREC_INSTALL_CMD.as_bytes())?;
                    }
                    child.wait()
                })
                .is_ok_and(|status| status.success());
            if copied {
                notify(
                    "Install command copied",
                    "Paste in a terminal to build wl-screenrec, or install wf-recorder via your package manager.",
                );
            } else {
                notify(
                    "Screen recording setup",
                    "Install wf-recorder via your package manager, or build wl-screenrec with cargo.",
                );
            }
        });
    }
    pub fn request_bluetooth_refresh(&mut self) -> bool {
        let Some(tx) = &self.bluetooth_tx else {
            return false;
        };
        self.bluetooth_generation = self.bluetooth_generation.wrapping_add(1);
        if tx
            .send(BluetoothCommand::Refresh {
                generation: self.bluetooth_generation,
            })
            .is_err()
        {
            eprintln!("Ferron Bluetooth: service channel is unavailable");
            let changed = self.state.bluetooth != BluetoothState::Unavailable;
            self.state.bluetooth = BluetoothState::Unavailable;
            return changed;
        }
        false
    }
    pub fn toggle_bluetooth(&mut self) -> bool {
        let Some(enabled) = self.state.bluetooth.toggle_target() else {
            if matches!(
                self.state.bluetooth,
                BluetoothState::Unavailable | BluetoothState::Unknown
            ) {
                return self.request_bluetooth_refresh();
            }
            return false;
        };

        let Some(tx) = &self.bluetooth_tx else {
            let changed = self.state.bluetooth != BluetoothState::Unavailable;
            self.state.bluetooth = BluetoothState::Unavailable;
            return changed;
        };

        self.bluetooth_generation = self.bluetooth_generation.wrapping_add(1);
        if tx
            .send(BluetoothCommand::SetPowered {
                generation: self.bluetooth_generation,
                enabled,
            })
            .is_err()
        {
            eprintln!("Ferron Bluetooth: service channel is unavailable");
            let changed = self.state.bluetooth != BluetoothState::Unavailable;
            self.state.bluetooth = BluetoothState::Unavailable;
            return changed;
        }

        self.state.bluetooth = BluetoothState::from_status(true, enabled);
        true
    }
    pub fn apply_bluetooth_event(&mut self, event: BluetoothEvent) -> bool {
        if event.generation != self.bluetooth_generation {
            return false;
        }
        let changed = self.state.bluetooth != event.state;
        self.state.bluetooth = event.state;
        changed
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
            if !self.state.record_options {
                self.refresh_recorder();
            }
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
        let options = self.state.record_settings;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = record(target, options, rx);
            let _ = tx.send(Update::Finished);
            match result {
                Ok(Some(path)) => notify("Recording saved", &path.display().to_string()),
                Ok(None) => {}
                Err(e) => notify("Screen recording failed", &e.to_string()),
            }
        });
    }
}

fn find_executable_in(name: &str, local_bin: &Path, path_env: Option<&OsStr>) -> Option<PathBuf> {
    let local = local_bin.join(name);
    if local.is_file() {
        return Some(local);
    }
    let path_env = path_env?;
    for dir in env::split_paths(path_env) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn detect_recorder_in(
    local_bin: &Path,
    path_env: Option<&OsStr>,
) -> Option<(RecorderBackend, PathBuf)> {
    if let Some(path) = find_executable_in("wl-screenrec", local_bin, path_env) {
        return Some((RecorderBackend::WlScreenrec, path));
    }
    if let Some(path) = find_executable_in("wf-recorder", local_bin, path_env) {
        return Some((RecorderBackend::WfRecorder, path));
    }
    None
}

fn detect_recorder() -> Option<(RecorderBackend, PathBuf)> {
    let local_bin = home().join(".local/bin");
    let path_env = env::var_os("PATH");
    detect_recorder_in(&local_bin, path_env.as_deref())
}

fn detect_slurp() -> bool {
    let local_bin = home().join(".local/bin");
    let path_env = env::var_os("PATH");
    find_executable_in("slurp", &local_bin, path_env.as_deref()).is_some()
}

fn build_recorder_command(
    backend: RecorderBackend,
    binary: &Path,
    path: &Path,
    output: Option<&str>,
    geometry: Option<&str>,
    options: RecordOptions,
    software_encoder: Option<&str>,
) -> Command {
    let mut cmd = Command::new(binary);
    match backend {
        RecorderBackend::WlScreenrec => {
            cmd.arg("--filename")
                .arg(path)
                .args(["--max-fps", options.fps.as_str()]);
            if let Some(geometry) = geometry {
                cmd.arg("--geometry").arg(geometry);
            } else if let Some(name) = output {
                cmd.arg("--output").arg(name);
            }
            if let Some(resolution) = options.resolution.wl_screenrec_arg() {
                cmd.args(["--encode-resolution", resolution]);
            }
            match options.quality {
                RecordQuality::Fast => {
                    if let Some(encoder) = software_encoder {
                        cmd.args([
                            "--no-hw",
                            "--ffmpeg-encoder",
                            encoder,
                            "--encode-pixfmt",
                            "yuv420p",
                        ]);
                    }
                }
                RecordQuality::High => {
                    cmd.args([
                        "--no-hw",
                        "--ffmpeg-encoder",
                        "libx264",
                        "--encode-pixfmt",
                        "yuv420p",
                        "--ffmpeg-encoder-options",
                        "crf=18,preset=veryfast",
                    ]);
                }
                RecordQuality::Ultra => {
                    cmd.args([
                        "--no-hw",
                        "--ffmpeg-encoder",
                        "libx264",
                        "--encode-pixfmt",
                        "yuv420p",
                        "--ffmpeg-encoder-options",
                        "crf=14,preset=fast",
                    ]);
                }
            }
        }
        RecorderBackend::WfRecorder => {
            cmd.arg("-f").arg(path).args(["-r", options.fps.as_str()]);
            // Without --no-damage it waits for the screen to change, and ignores
            // SIGINT and SIGTERM for as long as it does not.
            cmd.arg("-D");
            if let Some(geometry) = geometry {
                cmd.arg("-g").arg(geometry);
            } else if let Some(name) = output {
                cmd.arg("-o").arg(name);
            }
            if let Some(filter) = options.resolution.wf_recorder_filter() {
                cmd.args(["-F", filter]);
            }
            match options.quality {
                RecordQuality::Fast => {
                    if let Some(encoder) = software_encoder {
                        cmd.args(["-c", encoder, "-x", "yuv420p"]);
                    }
                }
                RecordQuality::High => {
                    cmd.args([
                        "-c",
                        "libx264",
                        "-x",
                        "yuv420p",
                        "-p",
                        "crf=18",
                        "-p",
                        "preset=veryfast",
                    ]);
                }
                RecordQuality::Ultra => {
                    cmd.args([
                        "-c",
                        "libx264",
                        "-x",
                        "yuv420p",
                        "-p",
                        "crf=14",
                        "-p",
                        "preset=fast",
                    ]);
                }
            }
        }
    }
    cmd
}

fn record(
    target: RecordTarget,
    options: RecordOptions,
    stop: mpsc::Receiver<()>,
) -> io::Result<Option<PathBuf>> {
    let Some((backend, binary)) = detect_recorder() else {
        return Err(io::Error::other(
            "No screen recorder installed. Install wf-recorder or wl-screenrec.",
        ));
    };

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
    let software_encoder = env::var("FERRON_RECORD_SOFTWARE_ENCODER").ok();
    let mut cmd = build_recorder_command(
        backend,
        &binary,
        &path,
        output.as_deref(),
        geometry.as_deref(),
        options,
        software_encoder.as_deref(),
    );
    // Let the control panel close before the first frame.
    if stop.recv_timeout(Duration::from_millis(300)) != Err(mpsc::RecvTimeoutError::Timeout) {
        return Ok(None);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| io::Error::other(format!("Cannot start {}: {e}", backend.name())))?;
    let (status, stop_requested) = loop {
        if let Some(status) = child.try_wait()? {
            break (status, false);
        }
        if stop.recv_timeout(Duration::from_millis(300)) != Err(mpsc::RecvTimeoutError::Timeout) {
            break (stop_recorder_child(&mut child)?, true);
        }
    };
    if !recording_saved(status, stop_requested, &path) {
        if path.metadata().is_ok_and(|m| m.len() == 0) {
            let _ = fs::remove_file(&path);
        }
        return Err(io::Error::other(format!(
            "{} could not finish recording. Check the Ferron shell log.",
            backend.name()
        )));
    }
    Ok(Some(path))
}

fn recording_saved(status: ExitStatus, stop_requested: bool, path: &Path) -> bool {
    if status.success() {
        return path.metadata().is_ok_and(|m| m.len() > 0);
    }
    // wl-screenrec with NVENC writes the whole file, then hangs inside exit()
    // in the NVIDIA driver until it is killed.
    let force_ended = matches!(status.signal(), Some(9 | 15)); // SIGKILL, SIGTERM
    stop_requested && force_ended && mp4_is_complete(path).unwrap_or(false)
}

/// Whether the top-level boxes span the file exactly and include `moov`.
/// Only the box headers are read.
fn mp4_is_complete(path: &Path) -> io::Result<bool> {
    let mut file = fs::File::open(path)?;
    let length = file.metadata()?.len();
    let mut offset = 0_u64;
    let mut moov = false;
    while offset < length {
        let mut header = [0; 8];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut header)?;
        let [a, b, c, d, kind @ ..] = header;
        let mut size = u64::from(u32::from_be_bytes([a, b, c, d]));
        let mut header_size = 8;
        if size == 1 {
            let mut large = [0; 8];
            file.read_exact(&mut large)?;
            size = u64::from_be_bytes(large);
            header_size = 16;
        }
        // Size 0 means the writer never came back to fill it in.
        let Some(end) = offset.checked_add(size).filter(|_| size >= header_size) else {
            return Ok(false);
        };
        moov |= &kind == b"moov";
        offset = end;
    }
    Ok(moov && offset == length)
}

fn stop_recorder_child(child: &mut Child) -> io::Result<ExitStatus> {
    stop_recorder_child_with_timeouts(child, Duration::from_secs(3), Duration::from_secs(1))
}

fn stop_recorder_child_with_timeouts(
    child: &mut Child,
    int_timeout: Duration,
    term_timeout: Duration,
) -> io::Result<ExitStatus> {
    // Only signal our own unreaped child. SIGINT flushes the MP4 trailer cleanly.
    let pid = child.id().to_string();
    if run("kill", &["-INT", &pid]).is_err() {
        let _ = child.kill();
        return child.wait();
    }
    let int_deadline = Instant::now() + int_timeout;
    while Instant::now() < int_deadline {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = run("kill", &["-TERM", &pid]);
    let term_deadline = Instant::now() + term_timeout;
    while Instant::now() < term_deadline {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    child.wait()
}

fn select_region(stop: &mpsc::Receiver<()>) -> io::Result<Option<String>> {
    let mut child = Command::new("slurp")
        .args(["-f", "%x,%y %wx%h"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                io::Error::other(
                    "slurp is not installed. Install slurp to record a selected region.",
                )
            } else {
                io::Error::other(format!("Cannot start region selector: {error}"))
            }
        })?;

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
    use super::{
        BluetoothCommand, BluetoothEvent, BluetoothState, Controls, RecordFps, RecordOptions,
        RecordQuality, RecordResolution, RecorderBackend, State, ThemeKind, Update,
        build_recorder_command, detect_recorder_in, mp4_is_complete, parse_geometry,
        recording_saved, stop_recorder_child_with_timeouts, window_mode,
    };
    use std::{
        ffi::OsString,
        fs,
        os::unix::process::ExitStatusExt,
        path::Path,
        process::{Command, ExitStatus},
        time::{Duration, SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn stop_recorder_child_escalates_when_sigint_is_ignored() {
        let mut child = Command::new("sh")
            .args(["-c", "trap '' INT TERM; sleep 30"])
            .spawn()
            .expect("spawn shell");
        // Give the shell a moment to install traps.
        std::thread::sleep(Duration::from_millis(80));
        let status = stop_recorder_child_with_timeouts(
            &mut child,
            Duration::from_millis(120),
            Duration::from_millis(120),
        )
        .expect("reaped child");
        assert!(!status.success());
        assert!(child.try_wait().unwrap().is_some());
    }

    fn mp4_box(kind: &[u8; 4], payload: usize) -> Vec<u8> {
        let mut bytes = (8 + payload as u32).to_be_bytes().to_vec();
        bytes.extend_from_slice(kind);
        bytes.resize(8 + payload, 0);
        bytes
    }

    #[test]
    fn force_ended_recorder_keeps_only_a_complete_mp4() {
        let path = std::env::temp_dir().join(format!("ferron-mp4-{}.mp4", std::process::id()));
        let complete = |bytes: &[u8]| {
            fs::write(&path, bytes).unwrap();
            mp4_is_complete(&path).unwrap_or(false)
        };
        let (ftyp, mdat, moov) = (
            mp4_box(b"ftyp", 16),
            mp4_box(b"mdat", 64),
            mp4_box(b"moov", 32),
        );
        let good = [ftyp.clone(), mdat.clone(), moov.clone()].concat();
        assert!(complete(&good));

        let mut large = 1_u32.to_be_bytes().to_vec();
        large.extend_from_slice(b"mdat");
        large.extend_from_slice(&80_u64.to_be_bytes());
        large.resize(80, 0);
        assert!(complete(&[ftyp.clone(), large, moov.clone()].concat()));

        assert!(!complete(&good[..ftyp.len() + 20]));
        assert!(!complete(&good[..good.len() - 1]));
        assert!(!complete(&[ftyp.clone(), mdat.clone()].concat()));
        assert!(!complete(
            &[ftyp.clone(), vec![0, 0, 0, 0], b"mdat".to_vec(), moov].concat()
        ));
        assert!(!complete(&[]));

        // Wait statuses: killed by SIGKILL or SIGTERM, and exit code 1.
        let status = ExitStatus::from_raw;
        fs::write(&path, &good).unwrap();
        assert!(recording_saved(status(9), true, &path));
        assert!(recording_saved(status(15), true, &path));
        assert!(recording_saved(status(0), true, &path));
        assert!(!recording_saved(status(9), false, &path));
        assert!(!recording_saved(status(1 << 8), true, &path));
        fs::write(&path, [ftyp, mdat].concat()).unwrap();
        assert!(!recording_saved(status(9), true, &path));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn detect_recorder_prefers_wl_screenrec_then_falls_back_to_wf_recorder() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("ferron-recorder-test-{unique}"));
        let local_bin = root.join("local-bin");
        let path_dir = root.join("path-bin");
        fs::create_dir_all(&local_bin).unwrap();
        fs::create_dir_all(&path_dir).unwrap();
        let path_env = OsString::from(&path_dir);

        assert_eq!(detect_recorder_in(&local_bin, Some(&path_env)), None);

        let wf = path_dir.join("wf-recorder");
        fs::write(&wf, b"").unwrap();
        assert_eq!(
            detect_recorder_in(&local_bin, Some(&path_env)),
            Some((RecorderBackend::WfRecorder, wf))
        );

        let wl = local_bin.join("wl-screenrec");
        fs::write(&wl, b"").unwrap();
        assert_eq!(
            detect_recorder_in(&local_bin, Some(&path_env)),
            Some((RecorderBackend::WlScreenrec, wl))
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn build_recorder_command_formats_args_for_each_backend() {
        let wl_cmd = build_recorder_command(
            RecorderBackend::WlScreenrec,
            Path::new("/usr/bin/wl-screenrec"),
            Path::new("/tmp/out.mp4"),
            Some("eDP-1"),
            None,
            RecordOptions {
                quality: RecordQuality::Fast,
                fps: RecordFps::Fps30,
                resolution: RecordResolution::P1080,
            },
            Some("h264_nvenc"),
        );
        let wl_args: Vec<_> = wl_cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            wl_args,
            vec![
                "--filename",
                "/tmp/out.mp4",
                "--max-fps",
                "30",
                "--output",
                "eDP-1",
                "--encode-resolution",
                "1920x1080",
                "--no-hw",
                "--ffmpeg-encoder",
                "h264_nvenc",
                "--encode-pixfmt",
                "yuv420p",
            ]
        );

        let wl_ultra = build_recorder_command(
            RecorderBackend::WlScreenrec,
            Path::new("/usr/bin/wl-screenrec"),
            Path::new("/tmp/out.mp4"),
            None,
            None,
            RecordOptions {
                quality: RecordQuality::Ultra,
                fps: RecordFps::Fps60,
                resolution: RecordResolution::Native,
            },
            None,
        );
        let wl_ultra_args: Vec<_> = wl_ultra
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            wl_ultra_args,
            vec![
                "--filename",
                "/tmp/out.mp4",
                "--max-fps",
                "60",
                "--no-hw",
                "--ffmpeg-encoder",
                "libx264",
                "--encode-pixfmt",
                "yuv420p",
                "--ffmpeg-encoder-options",
                "crf=14,preset=fast",
            ]
        );

        assert!(!wl_args.iter().any(|a| a == "--no-damage" || a == "-D"));
        assert!(
            !wl_ultra_args
                .iter()
                .any(|a| a == "--no-damage" || a == "-D")
        );

        let wf_cmd = build_recorder_command(
            RecorderBackend::WfRecorder,
            Path::new("/usr/bin/wf-recorder"),
            Path::new("/tmp/out.mp4"),
            None,
            Some("10,20 640x480"),
            RecordOptions {
                quality: RecordQuality::High,
                fps: RecordFps::Fps60,
                resolution: RecordResolution::P720,
            },
            None,
        );
        let wf_args: Vec<_> = wf_cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            wf_args,
            vec![
                "-f",
                "/tmp/out.mp4",
                "-r",
                "60",
                "-D",
                "-g",
                "10,20 640x480",
                "-F",
                "scale=-2:720",
                "-c",
                "libx264",
                "-x",
                "yuv420p",
                "-p",
                "crf=18",
                "-p",
                "preset=veryfast",
            ]
        );
    }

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

    #[test]
    fn bluetooth_toggle_sends_power_command_only_for_present_adapters() {
        let (tx, _) = calloop::channel::channel();
        let (bt_tx, mut bt_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut controls = Controls::new(tx).with_bluetooth(bt_tx);

        controls.state.bluetooth = BluetoothState::On;
        assert!(controls.toggle_bluetooth());
        assert_eq!(controls.state.bluetooth, BluetoothState::Off);
        assert_eq!(
            bt_rx.try_recv(),
            Ok(BluetoothCommand::SetPowered {
                generation: 1,
                enabled: false
            })
        );

        assert!(controls.toggle_bluetooth());
        assert_eq!(controls.state.bluetooth, BluetoothState::On);
        assert_eq!(
            bt_rx.try_recv(),
            Ok(BluetoothCommand::SetPowered {
                generation: 2,
                enabled: true
            })
        );

        controls.state.bluetooth = BluetoothState::NoAdapter;
        assert!(!controls.toggle_bluetooth());
        assert_eq!(controls.state.bluetooth, BluetoothState::NoAdapter);
        assert!(bt_rx.try_recv().is_err());

        controls.state.bluetooth = BluetoothState::Unavailable;
        assert!(!controls.toggle_bluetooth());
        assert_eq!(
            bt_rx.try_recv(),
            Ok(BluetoothCommand::Refresh { generation: 3 })
        );

        controls.state.bluetooth = BluetoothState::Unknown;
        assert!(!controls.toggle_bluetooth());
        assert_eq!(
            bt_rx.try_recv(),
            Ok(BluetoothCommand::Refresh { generation: 4 })
        );
    }

    #[test]
    fn bluetooth_events_ignore_stale_generations_and_roll_back_failures() {
        let (tx, _) = calloop::channel::channel();
        let (bt_tx, mut bt_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut controls = Controls::new(tx).with_bluetooth(bt_tx);

        controls.state.bluetooth = BluetoothState::Off;
        assert!(controls.toggle_bluetooth());
        assert_eq!(controls.state.bluetooth, BluetoothState::On);
        let Ok(BluetoothCommand::SetPowered { generation, .. }) = bt_rx.try_recv() else {
            panic!("expected SetPowered command");
        };

        assert!(!controls.apply_bluetooth_event(BluetoothEvent {
            generation: generation - 1,
            state: BluetoothState::Unavailable,
            error: Some("stale".into()),
        }));
        assert_eq!(controls.state.bluetooth, BluetoothState::On);

        assert!(controls.apply_bluetooth_event(BluetoothEvent {
            generation,
            state: BluetoothState::Off,
            error: Some("rejected".into()),
        }));
        assert_eq!(controls.state.bluetooth, BluetoothState::Off);
    }

    #[test]
    fn bluetooth_toggle_marks_unavailable_when_command_channel_closed() {
        let (tx, _) = calloop::channel::channel();
        let (bt_tx, bt_rx) = tokio::sync::mpsc::unbounded_channel();
        drop(bt_rx);
        let mut controls = Controls::new(tx).with_bluetooth(bt_tx);
        controls.state.bluetooth = BluetoothState::Off;

        assert!(controls.toggle_bluetooth());
        assert_eq!(controls.state.bluetooth, BluetoothState::Unavailable);
    }

    #[test]
    fn refresh_requests_bluetooth_status_with_new_generation() {
        let (tx, _) = calloop::channel::channel();
        let (bt_tx, mut bt_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut controls = Controls::new(tx).with_bluetooth(bt_tx);

        controls.refresh();
        assert_eq!(
            bt_rx.try_recv(),
            Ok(BluetoothCommand::Refresh { generation: 1 })
        );
    }
}
