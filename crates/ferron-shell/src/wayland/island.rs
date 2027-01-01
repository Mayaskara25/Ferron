//! Ferron AI conversation. It grows out of the Dynamic Island at the top of the screen.
use super::*;
use crate::dynamic_island::Placement;
use voice::{Event, Voice};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixDatagram,
    path::PathBuf,
    thread,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

#[path = "island_voice.rs"]
pub(super) mod voice;

const WIDTH: i32 = 560;
const HEIGHT: i32 = 300;
/// Matches the resting island drawn by the top bar.
const REST: (f32, f32) = (120., 25.);
const OPEN_WIDTH: f32 = 520.;
const INPUT_HEIGHT: f32 = 58.;
const TEXT_X: f32 = 64.;
const TEXT_RIGHT: f32 = 24.;
const LINE: f32 = 20.;
/// Distance of the button centers from the right edge.
const MIC: f32 = 74.;
const VOLUME: f32 = 34.;
/// A typed command counts as finished after this pause.
const IDLE: Duration = Duration::from_millis(900);
const BUTTON: f32 = 16.;
const INPUT_RIGHT: f32 = MIC + BUTTON + 10.;
const MIC_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="8.5" y="2.5" width="7" height="12" rx="3.5"/><path d="M5 11.5a7 7 0 0 0 14 0M12 18.5v3"/></svg>"#;
const MIC_OFF_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M15.5 9.5V6a3.5 3.5 0 0 0-6.8-1.1M8.5 8.5V11a3.5 3.5 0 0 0 5.6 2.8M5 11.5a7 7 0 0 0 11.3 5.5M19 11.5a7 7 0 0 1-.6 2.8M12 18.5v3M3.5 3.5l17 17"/></svg>"#;
const VOLUME_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6.5 9H3v6h3.5L11 19zM15 9a4.2 4.2 0 0 1 0 6M17.8 6.2a8.2 8.2 0 0 1 0 11.6"/></svg>"#;
const MUTED_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6.5 9H3v6h3.5L11 19zM16 9.5l5 5M21 9.5l-5 5"/></svg>"#;
const MAX_LINES: usize = 9;
const MAX_INPUT: usize = 2000;

fn socket() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("ferron-island.sock"))
}

/// Opens or closes the island of the running shell.
pub fn toggle() -> std::io::Result<()> {
    let path = socket().ok_or_else(|| std::io::Error::other("XDG_RUNTIME_DIR is not set"))?;
    UnixDatagram::unbound()?.send_to(b"toggle", path).map(drop)
}

/// A spring that can change direction at any time without a jump.
#[derive(Clone, Copy)]
struct Spring {
    value: f32,
    velocity: f32,
}

impl Spring {
    fn step(&mut self, target: f32, dt: f32, bouncy: bool) {
        let (stiffness, damping) = if bouncy { (260., 25.) } else { (420., 41.) };
        let steps = (dt / 0.002).ceil().max(1.);
        let dt = dt / steps;
        for _ in 0..steps as usize {
            self.velocity +=
                ((target - self.value) * stiffness - self.velocity * damping) * dt;
            self.value += self.velocity * dt;
        }
    }

    fn settled(&self, target: f32) -> bool {
        (self.value - target).abs() < 0.3 && self.velocity.abs() < 4.
    }
}

#[derive(Default)]
struct Input {
    text: String,
    /// Byte offset, always on a character boundary.
    cursor: usize,
    /// Where live speech is being written.
    heard: Option<std::ops::Range<usize>>,
}

impl Input {
    /// Replaces what was heard so far with a newer version.
    fn dictate(&mut self, text: &str) {
        let range = self.heard.take().unwrap_or(self.cursor..self.cursor);
        self.delete(range.start, range.end);
        if !text.is_empty() {
            if !self.text[..range.start].is_empty() && !self.text[..range.start].ends_with(' ') {
                self.insert(" ");
            }
            self.insert(text);
        }
        self.heard = Some(range.start..self.cursor);
    }
    /// Whether there is anything besides the live speech.
    fn typed(&self) -> bool {
        let heard = self.heard.clone().unwrap_or(0..0);
        !self.text[..heard.start].trim().is_empty() || !self.text[heard.end..].trim().is_empty()
    }
    fn insert(&mut self, text: &str) -> bool {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if text.is_empty() || self.text.len() + text.len() > MAX_INPUT {
            return false;
        }
        self.text.insert_str(self.cursor, &text);
        self.cursor += text.len();
        true
    }
    fn left(&self) -> usize {
        self.text[..self.cursor].char_indices().next_back().map_or(0, |(i, _)| i)
    }
    fn right(&self) -> usize {
        self.text[self.cursor..].chars().next().map_or(self.cursor, |c| self.cursor + c.len_utf8())
    }
    fn word_left(&self) -> usize {
        let before = self.text[..self.cursor].trim_end();
        before
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(i, c)| i + c.len_utf8())
    }
    fn delete(&mut self, from: usize, to: usize) {
        self.text.replace_range(from..to, "");
        self.cursor = from;
    }
    fn key(&mut self, event: &KeyEvent, ctrl: bool, shortcut: bool) {
        match event.keysym {
            Keysym::BackSpace => {
                let from = if ctrl { self.word_left() } else { self.left() };
                self.delete(from, self.cursor);
            }
            Keysym::Delete => self.delete(self.cursor, self.right()),
            Keysym::Left => self.cursor = if ctrl { self.word_left() } else { self.left() },
            Keysym::Right => self.cursor = self.right(),
            Keysym::Home => self.cursor = 0,
            Keysym::End => self.cursor = self.text.len(),
            _ if ctrl || shortcut => {}
            _ => {
                if let Some(text) = &event.utf8 {
                    self.insert(text);
                }
            }
        }
    }
}

/// The installed `ferron-ai`, next to this shell when possible.
fn program() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("ferron-ai")))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| "ferron-ai".into())
}

/// Talks to one `ferron-ai serve` process, which remembers the conversation.
pub(super) struct Ai {
    tx: std::sync::mpsc::Sender<Ask>,
    busy: bool,
    voice: Voice,
}

enum Ask {
    Question(String),
    /// An unfinished text. Clear commands in it run right away.
    Live { text: String, idle: bool },
}

pub(super) enum Reply {
    Answer(String),
    Live { text: String, status: Option<String>, complete: bool },
}

struct Engine {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Engine {
    fn start() -> Option<Self> {
        let mut child = Command::new(program())
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let stdin = child.stdin.take()?;
        let stdout = BufReader::new(child.stdout.take()?);
        Some(Self { child, stdin, stdout })
    }
    fn ask(&mut self, request: &serde_json::Value) -> Option<serde_json::Value> {
        let mut line = request.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).ok()?;
        line.clear();
        self.stdout.read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Ai {
    pub fn start(replies: Sender<Reply>, events: Sender<(u64, Event)>) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<Ask>();
        thread::Builder::new()
            .name("ferron-island".into())
            .spawn(move || {
                let mut engine: Option<Engine> = None;
                while let Ok(mut ask) = rx.recv() {
                    // Only the newest unfinished text matters.
                    while let Ask::Live { .. } = ask
                        && let Ok(newer) = rx.try_recv()
                    {
                        ask = newer;
                    }
                    if engine.is_none() {
                        engine = Engine::start();
                    }
                    let request = match &ask {
                        Ask::Question(text) => serde_json::json!(text),
                        Ask::Live { text, idle } => serde_json::json!({"live": text, "idle": idle}),
                    };
                    let reply = engine.as_mut().and_then(|e| e.ask(&request));
                    if reply.is_none() {
                        engine = None;
                    }
                    let reply = match ask {
                        Ask::Question(_) => Reply::Answer(
                            reply.as_ref().and_then(|r| r.as_str()).map_or_else(
                                || "Ferron AI stopped responding. Install or update ferron-ai, then try again.".into(),
                                str::to_owned,
                            ),
                        ),
                        Ask::Live { text, .. } => {
                            let reply = reply.unwrap_or_default();
                            Reply::Live {
                                text,
                                status: reply["status"].as_str().map(str::to_owned),
                                complete: reply["complete"] == true,
                            }
                        }
                    };
                    if replies.send(reply).is_err() {
                        return;
                    }
                }
            })
            .expect("start Ferron AI thread");
        Self { tx, busy: false, voice: Voice::new(events) }
    }
}

type EventQueue = channel::Channel<(u64, Event)>;

pub(super) fn install(
    handle: &calloop::LoopHandle<'_, ShellApp>,
    replies: channel::Channel<Reply>,
    events: EventQueue,
) {
    handle
        .insert_source(events, |event, _, app| {
            if let ChannelEvent::Msg((id, event)) = event {
                app.island_voice(id, event);
            }
        })
        .expect("register voice events");
    handle
        .insert_source(replies, |event, _, app| {
            let ChannelEvent::Msg(reply) = event else { return };
            let reply = match reply {
                Reply::Answer(reply) => reply,
                Reply::Live { text, status, complete } => {
                    app.island_live(&text, status, complete);
                    return;
                }
            };
            {
                app.island_ai.busy = false;
                if let Some(island) = app.island.as_mut() {
                    if !island.closing && island.power.is_none() {
                        app.island_ai.voice.speak(&reply);
                    }
                    island.question.clear();
                    island.answer = reply;
                    island.wrapped = None;
                    island.scroll = 0;
                }
            }
        })
        .expect("register Ferron AI replies");

    let (tx, rx) = channel::channel();
    thread::spawn(move || {
        let Some(path) = socket() else { return };
        let _ = std::fs::remove_file(&path);
        let socket = match UnixDatagram::bind(&path) {
            Ok(socket) => socket,
            Err(error) => {
                eprintln!("Ferron island shortcut unavailable: {error}");
                return;
            }
        };
        let mut buf = [0; 32];
        while let Ok(n) = socket.recv(&mut buf) {
            let request = match &buf[..n] {
                b"toggle" => None,
                b"confirm-shutdown" => Some(Power::Shutdown),
                b"confirm-reboot" => Some(Power::Reboot),
                _ => continue,
            };
            if tx.send(request).is_err() {
                return;
            }
        }
    });
    handle
        .insert_source(rx, |event, _, app| {
            if let ChannelEvent::Msg(request) = event {
                if let Some(power) = request {
                    if app.island.as_ref().is_some_and(|i| i.power.is_some()) { return; }
                    app.show_island(None, true);
                    app.island_ai.voice.stop_listening();
                    app.island_ai.voice.stop_speaking();
                    if let Some(i) = app.island.as_mut() {
                        i.power = Some((power, Instant::now()));
                        i.held = None;
                        i.input = Input::default();
                    }
                } else {
                    app.toggle_island(None);
                }
            }
        })
        .expect("register island shortcut");
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Power { Shutdown, Reboot }

impl Power {
    fn label(self) -> &'static str {
        match self { Self::Shutdown => "Shut Down", Self::Reboot => "Restart" }
    }
    fn confirm(self) {
        let action = match self { Self::Shutdown => "poweroff", Self::Reboot => "reboot" };
        thread::spawn(move || {
            if !Command::new("/usr/bin/systemctl").arg(action).status().is_ok_and(|s| s.success()) {
                eprintln!("Ferron: system refused {action}");
            }
        });
    }
}

const POWER_TIMEOUT: Duration = Duration::from_secs(20);

fn power_click(x: f64, y: f64, elapsed: Duration) -> Option<bool> {
    if !(76.0..112.0).contains(&y) || elapsed >= POWER_TIMEOUT { return None; }
    if (58.0..272.0).contains(&x) { return Some(false); }
    if (288.0..502.0).contains(&x) && elapsed >= Duration::from_millis(600) {
        return Some(true);
    }
    None
}

pub(super) struct Island {
    power: Option<(Power, Instant)>,
    pub layer: LayerSurface,
    viewport: Option<WpViewport>,
    frac_scale: Option<WpFractionalScaleV1>,
    pool: Option<SlotPool>,
    pub scale: f64,
    pub configured: bool,
    /// The last frame is not on screen yet.
    pub waiting: bool,
    focused: bool,
    closing: bool,
    rest: (f32, f32),
    region: (i32, i32),
    view: View,
    last: Instant,
    input: Input,
    answer: String,
    wrapped: Option<Vec<String>>,
    scroll: usize,
    /// Shown in place of the hint while Ferron thinks.
    question: String,
    /// Explains why voice stopped. Cleared by the next key or click.
    notice: Option<String>,
    /// The text that was last checked for commands, and when it changed.
    checked: (String, Instant),
    /// Whether the text was checked again after a pause.
    idle: bool,
    /// The speaker paused after the live text.
    pause: bool,
    /// Enter was pressed while still listening.
    send: bool,
    hover: Option<Button>,
    modifiers: Modifiers,
    held: Option<(KeyEvent, Instant)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Mic,
    Volume,
}

fn button_at(x: f64, y: f64) -> Option<Button> {
    let right = (WIDTH as f32 + OPEN_WIDTH) / 2.;
    [(Button::Mic, MIC), (Button::Volume, VOLUME)].into_iter().find_map(|(button, offset)| {
        let (dx, dy) = (x as f32 - (right - offset), y as f32 - INPUT_HEIGHT / 2.);
        (dx.abs() <= 20. && dy.abs() <= 20.).then_some(button)
    })
}

/// Everything that moves.
struct View {
    width: Spring,
    height: Spring,
    caret: Option<f32>,
    phase: f32,
    /// Jumps on every key and fades, so the blob reacts to typing.
    energy: f32,
    thinking: f32,
    level: f32,
    mic: f32,
    sound: f32,
    hover: [f32; 2],
}

impl View {
    fn still(rest: (f32, f32)) -> Self {
        let still = |value| Spring { value, velocity: 0. };
        Self {
            width: still(rest.0),
            height: still(rest.1),
            caret: None,
            phase: 0.,
            energy: 0.,
            thinking: 0.,
            level: 0.,
            mic: 0.,
            sound: 0.,
            hover: [0.; 2],
        }
    }
}

impl Drop for Island {
    fn drop(&mut self) {
        if let Some(scale) = self.frac_scale.take() {
            scale.destroy();
        }
        if let Some(viewport) = self.viewport.take() {
            viewport.destroy();
        }
    }
}

impl Island {
    fn target(&self) -> (f32, f32) {
        if self.closing {
            return self.rest;
        }
        if self.power.is_some() { return (OPEN_WIDTH, 132.); }
        let lines = self.wrapped.as_ref().map_or(0, Vec::len).min(MAX_LINES);
        let answer = if lines == 0 { 0. } else { lines as f32 * LINE + 18. };
        (OPEN_WIDTH, INPUT_HEIGHT + answer)
    }

    fn focus(&mut self, on: bool) {
        self.focused = on;
        self.held = None;
        self.layer.set_keyboard_interactivity(if on {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::None
        });
        self.layer.commit();
    }

    fn scroll(&mut self, lines: i32) {
        let hidden = self.wrapped.as_ref().map_or(0, Vec::len).saturating_sub(MAX_LINES);
        self.scroll = self.scroll.saturating_add_signed(lines as isize).min(hidden);
    }

    fn edit(&mut self, event: &KeyEvent) {
        let m = self.modifiers;
        self.notice = None;
        let before = (self.input.text.clone(), self.input.cursor);
        self.input.key(event, m.ctrl, m.logo || m.alt);
        if before != (self.input.text.clone(), self.input.cursor) {
            // From here on the words belong to the person typing.
            self.input.heard = None;
        }
        self.view.energy = 1.;
    }
}

impl ShellApp {
    pub(super) fn toggle_island(&mut self, output: Option<&wl_output::WlOutput>) {
        match &self.island {
            Some(island) if !island.closing => self.close_island(),
            _ => self.open_island(output),
        }
    }

    fn close_island(&mut self) {
        if let Some(island) = self.island.as_mut() {
            island.power = None;
            island.closing = true;
            island.focus(false);
        }
        // Speech never runs behind a closed island.
        self.island_ai.voice.stop_listening();
        self.island_ai.voice.stop_speaking();
    }

    fn open_island(&mut self, output: Option<&wl_output::WlOutput>) {
        self.show_island(output, false);
    }

    fn show_island(&mut self, output: Option<&wl_output::WlOutput>, power: bool) {
        let rest = match self.ai {
            Placement::Hidden if power => (REST.0, 0.),
            Placement::Hidden => return,
            Placement::Island => REST,
            // Without a resting island it slides out of the screen edge.
            Placement::Button => (REST.0, 0.),
        };
        self.close_popup();
        if let Some(island) = self.island.as_mut() {
            island.closing = false;
            island.focus(true);
            return;
        }
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            self.compositor.create_surface(&self.qh),
            Layer::Overlay,
            Some("ferron-island"),
            output,
        );
        layer.set_anchor(Anchor::TOP);
        layer.set_size(WIDTH as u32, HEIGHT as u32);
        layer.set_exclusive_zone(-1);
        let surf = layer.wl_surface();
        let viewport = self.viewporter.as_ref().map(|v| v.get_viewport(surf, &self.qh, ()));
        let frac_scale = self
            .frac_mgr
            .as_ref()
            .map(|m| m.get_fractional_scale(surf, &self.qh, ScaleTarget::Island));
        let scale = if viewport.is_some() {
            self.bars.values().map(|b| b.scale).fold(1., f64::max)
        } else {
            1.
        };
        // Settings can change it while the island is closed.
        self.island_ai.voice.muted = crate::dynamic_island::muted();
        let mut island = Island {
            power: None,
            layer,
            viewport,
            frac_scale,
            pool: None,
            scale,
            configured: false,
            waiting: false,
            focused: false,
            closing: false,
            rest,
            region: (0, 0),
            view: View::still(rest),
            last: Instant::now(),
            input: Input::default(),
            answer: String::new(),
            wrapped: None,
            scroll: 0,
            question: String::new(),
            notice: None,
            checked: (String::new(), Instant::now()),
            idle: true,
            pause: false,
            send: false,
            hover: None,
            modifiers: Modifiers::default(),
            held: None,
        };
        island.focus(true);
        self.island = Some(island);
    }

    /// Returns whether the island used the key.
    pub(super) fn island_key(&mut self, event: &KeyEvent) -> bool {
        let Some(island) = self.island.as_mut().filter(|i| i.focused) else {
            return false;
        };
        match event.keysym {
            Keysym::Escape => self.close_island(),
            _ if island.power.is_some() => return true,
            Keysym::Return | Keysym::KP_Enter => self.submit_island(),
            Keysym::Up => island.scroll(-1),
            Keysym::Down => island.scroll(1),
            Keysym::Page_Up => island.scroll(1 - MAX_LINES as i32),
            Keysym::Page_Down => island.scroll(MAX_LINES as i32 - 1),
            _ => {
                let dictating = island.input.heard.is_some();
                island.edit(event);
                if dictating && island.input.heard.is_none() {
                    // Listening starts again and adds to the edited text.
                    self.island_ai.voice.stop_listening();
                }
                island.held = Some((event.clone(), Instant::now() + Duration::from_millis(400)));
            }
        }
        true
    }

    pub(super) fn island_key_released(&mut self, event: &KeyEvent) {
        if let Some(island) = self.island.as_mut() {
            island.held.take_if(|(held, _)| held.raw_code == event.raw_code);
        }
    }

    pub(super) fn island_modifiers(&mut self, modifiers: Modifiers) {
        if let Some(island) = self.island.as_mut() {
            island.modifiers = modifiers;
        }
    }

    fn submit_island(&mut self) {
        let Some(island) = self.island.as_mut() else { return };
        let text = island.input.text.trim().to_owned();
        if self.island_ai.busy || island.power.is_some() {
            return;
        }
        if text.is_empty() || island.input.heard.is_some() && self.island_ai.voice.listening() {
            // Send the complete sentence instead of the live text.
            island.send = self.island_ai.voice.listening();
            self.island_ai.voice.finish_listening();
            return;
        }
        if matches!(text.to_ascii_lowercase().as_str(), "exit" | "quit") {
            self.close_island();
            return;
        }
        // The island keeps the keyboard, so the next question can be typed right away.
        island.input = Input::default();
        island.send = false;
        island.question = text.clone();
        island.notice = None;
        island.answer.clear();
        island.wrapped = None;
        island.scroll = 0;
        self.island_ai.voice.stop_speaking();
        self.island_ai.voice.stop_listening();
        self.island_ai.busy = self.island_ai.tx.send(Ask::Question(text)).is_ok();
    }

    /// Returns whether the event was on the island.
    pub(super) fn island_pointer(&mut self, event: &PointerEvent) -> bool {
        let Some(island) = self
            .island
            .as_mut()
            .filter(|i| i.layer.wl_surface() == &event.surface)
        else {
            return false;
        };
        if let Some((power, start)) = island.power {
            if matches!(event.kind, PointerEventKind::Press { button: BTN_LEFT, .. })
                && let Some(approved) = power_click(event.position.0, event.position.1, start.elapsed())
            {
                self.close_island();
                if approved { power.confirm(); }
            }
            return true;
        }
        match &event.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                island.hover = button_at(event.position.0, event.position.1);
            }
            PointerEventKind::Leave { .. } => island.hover = None,
            PointerEventKind::Press { button: BTN_LEFT, .. } if !island.closing => {
                island.notice = None;
                let voice = &mut self.island_ai.voice;
                match button_at(event.position.0, event.position.1) {
                    Some(Button::Mic) => {
                        voice.mic = !voice.mic;
                        if voice.mic {
                            // Talking over an answer stops it.
                            voice.stop_speaking();
                        } else {
                            voice.stop_listening();
                            // Keep the live text so it can be edited or sent.
                            island.input.heard = None;
                        }
                    }
                    Some(Button::Volume) => {
                        voice.muted = !voice.muted;
                        if voice.muted {
                            voice.stop_speaking();
                        }
                        if let Err(error) = crate::dynamic_island::set_muted(voice.muted) {
                            eprintln!("Ferron AI volume setting: {error}");
                        }
                    }
                    None => {}
                }
            }
            PointerEventKind::Axis { vertical, .. } => {
                let lines = if vertical.value120 != 0 {
                    vertical.value120.signum() * 2
                } else {
                    vertical.absolute.signum() as i32
                };
                if lines != 0 {
                    island.scroll(lines);
                }
            }
            _ => {}
        }
        true
    }

    fn island_voice(&mut self, id: u64, event: Event) {
        let spoken_answer = self.island_ai.voice.from_speech(id);
        let Some(event) = self.island_ai.voice.accept(id, event) else { return };
        let Some(island) = self.island.as_mut().filter(|i| !i.closing && i.power.is_none()) else { return };
        match event {
            Event::Partial(text, pause) => {
                island.input.dictate(&text);
                island.pause = pause;
            }
            Event::Playing => {
                if island.input.heard.is_some() {
                    // The next command is more important than the last answer.
                    self.island_ai.voice.stop_speaking();
                } else {
                    self.island_ai.voice.stop_listening();
                }
            }
            Event::Text(text) => {
                island.input.dictate(&text);
                // Never send a half-written question on its own.
                let send = !island.input.typed() || island.send;
                island.input.heard = None;
                island.send = false;
                if send && !text.is_empty() {
                    self.submit_island();
                }
            }
            Event::Error(error) => {
                // Turn the microphone off instead of failing again and again.
                if !spoken_answer {
                    self.island_ai.voice.mic = false;
                }
                island.input.heard = None;
                island.send = false;
                island.notice = Some(error);
            }
            _ => {}
        }
    }

    /// Lets Ferron act on commands before the text is finished.
    fn check_island(&mut self) {
        let Some(island) = self.island.as_mut().filter(|i| !i.closing) else { return };
        let text = &island.input.text;
        let idle = if island.checked.0 != *text {
            island.checked = (text.clone(), Instant::now());
            island.idle = text.trim().is_empty();
            std::mem::take(&mut island.pause)
        } else if std::mem::take(&mut island.pause) {
            true
        } else if !island.idle && island.input.heard.is_none() && island.checked.1.elapsed() >= IDLE {
            // Typed commands end with a pause. The microphone reports its own.
            island.idle = true;
            true
        } else {
            return;
        };
        let _ = self.island_ai.tx.send(Ask::Live { text: text.clone(), idle });
    }

    fn island_live(&mut self, text: &str, status: Option<String>, complete: bool) {
        let busy = self.island_ai.busy;
        let Some(island) = self.island.as_mut().filter(|i| !i.closing && !busy) else { return };
        if let Some(status) = status {
            island.answer = status;
            island.wrapped = None;
            island.scroll = 0;
        }
        // Everything was understood and nothing was typed since, so Enter is not needed.
        if complete && island.input.text == text {
            if island.input.heard.is_some() && self.island_ai.voice.listening() {
                self.island_ai.voice.command_complete();
            } else {
                self.submit_island();
            }
        }
    }

    /// Draws the next frame. The compositor paces it with frame callbacks.
    pub(super) fn paint_island(&mut self) -> Option<Duration> {
        if self.island.as_ref().and_then(|i| i.power).is_some_and(|(_, t)| t.elapsed() >= POWER_TIMEOUT) {
            self.close_island();
        }
        if self.island.as_ref().is_some_and(|i| i.power.is_none()) { self.check_island(); }
        let island = self.island.as_mut()?;
        let now = Instant::now();
        let voice = &mut self.island_ai.voice;
        // Listen only while the island is open, and never to Ferron's own voice.
        if voice.mic && island.power.is_none() && !island.closing && !self.island_ai.busy && !voice.playing() {
            voice.listen();
        }
        if let Some((event, at)) = island.held.take() {
            if now >= at {
                island.edit(&event);
                island.held = Some((event, now + Duration::from_millis(32)));
            } else {
                island.held = Some((event, at));
            }
        }
        if !island.configured || island.waiting {
            // Frames stop while the screen is off. Keep the timers running.
            return Some(Duration::from_millis(250));
        }
        if island.wrapped.is_none() {
            let width = OPEN_WIDTH - TEXT_X - TEXT_RIGHT;
            island.wrapped = Some(wrap(&mut self.fonts, &island.answer, width as i32));
        }

        let dt = now.saturating_duration_since(island.last).as_secs_f32().min(0.05);
        island.last = now;
        let busy = self.island_ai.busy;
        let (w, h) = island.target();
        let view = &mut island.view;
        view.width.step(w, dt, !island.closing);
        view.height.step(h, dt, !island.closing);
        view.energy *= (-4. * dt).exp();
        let ease = |value: &mut f32, target: f32, speed: f32| {
            *value += (target - *value) * (1. - (-speed * dt).exp());
        };
        let voice = &self.island_ai.voice;
        ease(&mut view.thinking, f32::from(busy || voice.transcribing), 6.);
        ease(&mut view.level, voice.level, 14.);
        ease(&mut view.mic, f32::from(voice.mic), 14.);
        ease(&mut view.sound, f32::from(!voice.muted), 14.);
        for (value, button) in view.hover.iter_mut().zip([Button::Mic, Button::Volume]) {
            ease(value, f32::from(island.hover == Some(button)), 16.);
        }
        if voice.playing() {
            // The blob talks along with the answer.
            let beat = (view.phase * 7.).sin() * (view.phase * 3.1).sin();
            view.energy = view.energy.max(0.35 + 0.35 * beat.abs());
        }
        view.energy = view.energy.max(view.level);
        view.phase += dt * (1. + 1.2 * view.energy + 2.6 * view.thinking);
        if island.closing && view.width.settled(w) && view.height.settled(h) {
            self.island = None;
            return None;
        }

        let scale = island.scale.max(1.);
        let (pw, ph) = (
            (WIDTH as f64 * scale).round() as i32,
            (HEIGHT as f64 * scale).round() as i32,
        );
        let need = (pw * ph * 4) as usize;
        if island.pool.as_ref().is_none_or(|p| p.len() < need) {
            island.pool = SlotPool::new(need * 2, &self.shm).ok();
        }
        let retry = Some(Duration::from_millis(100));
        let Some(pool) = island.pool.as_mut() else { return retry };
        let Ok((buffer, bytes)) = pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888)
        else {
            return retry;
        };
        // SlotPool aligns each ARGB pixel to four bytes.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast::<u32>(), bytes.len() / 4)
        };
        let hint = if let Some(notice) = &island.notice {
            notice.as_str()
        } else if busy {
            if island.question.is_empty() { "Thinking…" } else { &island.question }
        } else if voice.transcribing {
            "Transcribing…"
        } else if voice.listening() {
            "Listening…"
        } else if island.answer.is_empty() {
            "Ask Ferron anything…"
        } else {
            "Ask a follow-up…"
        };
        let mut cv = Canvas::with_scale(pixels, pw, ph, scale as f32);
        cv.clear(Color::TRANSPARENT);
        if let Some((power,start)) = island.power {
            draw_power(&mut cv, &mut self.fonts, view, power, start.elapsed(), scale as f32);
        } else {
            draw(
                &mut cv,
                &mut self.fonts,
                view,
                &island.input,
                island.wrapped.as_deref().unwrap_or_default(),
                island.scroll,
                island.focused,
                &hint,
                [voice.mic, !voice.muted],
                &mut self.svgs,
                scale as f32,
                dt,
            );
        }

        let surf = island.layer.wl_surface();
        if let Some(viewport) = &island.viewport {
            viewport.set_destination(WIDTH, HEIGHT);
        }
        // Clicks beside the island reach the windows below it.
        let region = (w as i32, h as i32);
        if island.region != region
            && let Ok(input) = Region::new(&self.compositor)
        {
            input.add((WIDTH - region.0) / 2, 0, region.0, region.1);
            surf.set_input_region(Some(input.wl_region()));
            island.region = region;
        }
        surf.damage_buffer(0, 0, pw, ph);
        if buffer.attach_to(surf).is_err() {
            return retry;
        }
        surf.frame(&self.qh, surf.clone());
        island.waiting = true;
        island.layer.commit();
        Some(Duration::from_millis(250))
    }
}

fn wrap(fonts: &mut Fonts, text: &str, width: i32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.trim().lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let joined = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
            if fonts.measure(14, &joined).0 <= width {
                line = joined;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // Long links and words without spaces break anywhere.
            for c in word.chars() {
                line.push(c);
                if fonts.measure(14, &line).0 > width && line.chars().count() > 1 {
                    line.pop();
                    lines.push(std::mem::replace(&mut line, c.to_string()));
                }
            }
        }
        // Keep single blank lines between paragraphs.
        if !line.is_empty() || lines.last().is_some_and(|l| !l.is_empty()) {
            lines.push(line);
        }
    }
    lines
}

/// Returns the visible part of the input and the caret position inside it.
fn visible<'a>(fonts: &mut Fonts, input: &'a Input, px: u16, width: i32) -> (&'a str, i32) {
    let mut start = 0;
    while fonts.measure(px, &input.text[start..input.cursor]).0 > width {
        start += input.text[start..].chars().next().map_or(1, char::len_utf8);
    }
    let mut end = input.text.len();
    while end > input.cursor && fonts.measure(px, &input.text[start..end]).0 > width {
        end = input.text[..end].char_indices().next_back().map_or(0, |(i, _)| i);
    }
    (&input.text[start..end], fonts.measure(px, &input.text[start..input.cursor]).0)
}

fn shorten(fonts: &mut Fonts, text: &str, px: u16, width: i32) -> String {
    if fonts.measure(px, text).0 <= width {
        return text.to_owned();
    }
    let mut short = text.to_owned();
    while short.pop().is_some() {
        let cut = format!("{}…", short.trim_end());
        if fonts.measure(px, &cut).0 <= width {
            return cut;
        }
    }
    String::new()
}

fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn draw_power(cv: &mut Canvas<'_>, fonts: &mut Fonts, view: &View, power: Power, elapsed: Duration, s: f32) {
    let h = view.height.value;
    body(cv, WIDTH as f32 * s / 2., view.width.value * s, h * s, 25. * s);
    if h < 114. || view.width.value < 485. { return; }
    let at = |n: f32| (n*s).round() as i32;
    let mut text = |cv: &mut Canvas<'_>, x: f32, y: f32, size: f32, label: &str, color| {
        let px = at(size) as u16;
        let left = at(x) - fonts.measure(px, label).0/2;
        fonts.draw(cv, left, at(y), px, color, label);
    };
    let white = Color::rgba(255,255,255,255);
    text(cv, 280., 30., 18., &format!("{} this computer?", power.label()), white);
    let left = POWER_TIMEOUT.as_secs().saturating_sub(elapsed.as_secs());
    text(cv, 280., 54., 14., &format!("Save your work first. Cancels in {left}s."), Color::rgba(185,185,194,255));
    for (x, label, color) in [(58., "Cancel", Color::rgba(54,54,60,255)), (288., power.label(), Color::rgba(205,48,57,255))] {
        cv.fill_rounded_rect(Rect::new(at(x), at(76.), at(214.), at(36.)), 18.*s, color);
        text(cv, x+107., 99., 15., label, white);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    view: &mut View,
    input: &Input,
    answer: &[String],
    scroll: usize,
    focused: bool,
    hint: &str,
    [mic, sound]: [bool; 2],
    svgs: &mut SvgCache,
    s: f32,
    dt: f32,
) {
    let (w, h) = (view.width.value.max(0.), view.height.value.max(0.));
    let center = cv.w as f32 / 2.;
    let open = ((w - REST.0) / (OPEN_WIDTH - REST.0)).clamp(0., 1.);
    let radius = (11. + 15. * open).min(h / 2.);
    body(cv, center, w * s, h * s, radius * s);

    let shown = smooth(0.35, 0.9, open) * smooth(25., 48., h);
    if shown <= 0. {
        return;
    }
    let left = center - w * s / 2.;
    let edge = center + w * s / 2.;
    let right = edge - TEXT_RIGHT * s;
    let middle = INPUT_HEIGHT * s / 2.;
    blob(cv, left + 33. * s, middle, 13. * s * (0.4 + 0.6 * shown), shown, view);

    let fade = |alpha: f32| Color::rgba(255, 255, 255, (255. * alpha * shown) as u8);
    let px = (16. * s).round().clamp(8., 256.) as u16;
    // The text follows the blob and slides into place.
    let x = (left + (TEXT_X + 14. * (1. - shown)) * s).round() as i32;
    let width = ((edge - INPUT_RIGHT * s) as i32 - x).max(0);
    let baseline = (middle + fonts.cap_height(px) / 2.).round() as i32;
    let (text, caret) = visible(fonts, input, px, width);
    if text.is_empty() {
        // The question breathes while Ferron thinks.
        let pulse = 0.12 * (view.phase * 1.6).sin() * view.thinking;
        let alpha = 0.42 + 0.16 * view.thinking + pulse;
        let hint = shorten(fonts, hint, px, width - (5. * s) as i32);
        // Leave room for the caret.
        fonts.draw(cv, x + (5. * s) as i32, baseline, px, fade(alpha), &hint);
    } else {
        fonts.draw(cv, x, baseline, px, fade(1.), text);
    }
    let target = caret as f32 / s;
    let at = view.caret.map_or(target, |at| at + (target - at) * (1. - (-28. * dt).exp()));
    view.caret = Some(at);
    if focused {
        let blink = 0.55 + 0.45 * (view.phase * 4.5).cos();
        let alpha = blink.max(view.energy).min(1.);
        cv.fill_rounded_rect(
            Rect::new(
                x + (at * s).round() as i32,
                (middle - 10. * s).round() as i32,
                (2. * s).round().max(1.) as i32,
                (20. * s).round() as i32,
            ),
            s,
            Color::rgba(140, 150, 255, (255. * alpha * shown) as u8),
        );
    }

    let icons = [
        (MIC, if mic { MIC_ICON } else { MIC_OFF_ICON }, view.mic, view.hover[0]),
        (VOLUME, if sound { VOLUME_ICON } else { MUTED_ICON }, 0., view.hover[1]),
    ];
    for (i, (offset, icon, active, hover)) in icons.into_iter().enumerate() {
        let on = if i == 0 { view.mic } else { view.sound };
        let cx = edge - offset * s;
        let circle = |cv: &mut Canvas<'_>, radius: f32, color: Color| {
            let size = (radius * 2.).round() as i32;
            let at = |c: f32| (c - size as f32 / 2.).round() as i32;
            cv.fill_rounded_rect(Rect::new(at(cx), at(middle), size, size), radius, color);
        };
        let violet = |alpha: f32| Color::rgba(106, 92, 255, (255. * alpha * shown) as u8);
        if active > 0.01 {
            // The ring follows the voice.
            circle(cv, (BUTTON + 6. * view.level) * s, violet(0.35 * active));
            circle(cv, BUTTON * s, violet(active));
        }
        circle(cv, BUTTON * s, fade(0.06 + 0.10 * hover));
        let size = (18. * s).round() as i32;
        // The island is black, so darker means more transparent.
        let light = Color::rgb(0, 0, 0).lerp(Color::WHITE, (0.5 + 0.45 * on.max(hover)) * shown);
        let at = |c: f32| (c - size as f32 / 2.).round() as i32;
        if active < 0.5 || shown >= 1. {
            settings::draw_tinted_svg(cv, svgs, icon, at(cx), at(middle), size, light);
        }
    }

    let px = (14. * s).round().clamp(8., 256.) as u16;
    for (i, line) in answer.iter().skip(scroll).take(MAX_LINES).enumerate() {
        let bottom = INPUT_HEIGHT + (i + 1) as f32 * LINE;
        // Lines appear as the island grows past them.
        let alpha = smooth(bottom - 4., bottom + 10., h) * 0.92;
        if alpha > 0. {
            let y = ((bottom - 7. + 5. * (0.92 - alpha)) * s).round() as i32;
            fonts.draw(cv, x, y, px, fade(alpha), line);
        }
    }
    let hidden = answer.len().saturating_sub(MAX_LINES);
    if hidden > 0 {
        let track = MAX_LINES as f32 * LINE;
        let size = track * MAX_LINES as f32 / answer.len() as f32;
        let y = INPUT_HEIGHT + (track - size) * scroll as f32 / hidden as f32;
        if y + size < h {
            cv.fill_rounded_rect(
                Rect::new(
                    (right + 10. * s) as i32,
                    (y * s) as i32,
                    (3. * s).round() as i32,
                    (size * s) as i32,
                ),
                1.5 * s,
                fade(0.25),
            );
        }
    }
}

/// Flat against the top of the screen, with fractional edges so slow movement stays smooth.
fn body(cv: &mut Canvas<'_>, center: f32, w: f32, h: f32, r: f32) {
    const SAMPLES: usize = 4;
    for y in 0..(h.ceil() as i32).min(cv.h) {
        let mut spans = [(0., 0.); SAMPLES];
        for (i, span) in spans.iter_mut().enumerate() {
            let sample = y as f32 + (i as f32 + 0.5) / SAMPLES as f32;
            if sample < h {
                let dy = (sample - (h - r)).max(0.);
                let half = w / 2. - r + (r * r - dy * dy).max(0.).sqrt();
                *span = (center - half, center + half);
            }
        }
        let min = spans.iter().map(|s| s.0).filter(|x| *x > 0.).fold(center, f32::min);
        let (x0, x1) = (min.floor().max(0.) as i32, (2. * center - min).ceil() as i32);
        for x in x0..x1.min(cv.w) {
            let cov: f32 = spans
                .iter()
                .map(|(a, b)| (b.min(x as f32 + 1.) - a.max(x as f32)).clamp(0., 1.))
                .sum();
            cv.blend_cov_f(x, y, Color::rgb(0, 0, 0), cov / SAMPLES as f32);
        }
    }
}

/// The listening blob: a soft shape whose outline and colors flow.
fn blob(cv: &mut Canvas<'_>, cx: f32, cy: f32, size: f32, alpha: f32, view: &View) {
    let t = view.phase;
    let wobble = 0.13 + 0.10 * view.energy + 0.05 * view.thinking;
    let size = size * (1. + 0.05 * (t * 2.3).sin() + 0.08 * view.energy);
    let reach = size * 1.9;
    let (cyan, violet, pink) = (
        Color::rgb(54, 214, 255),
        Color::rgb(106, 92, 255),
        Color::rgb(255, 79, 163),
    );
    for y in (cy - reach).floor() as i32..=(cy + reach).ceil() as i32 {
        for x in (cx - reach).floor() as i32..=(cx + reach).ceil() as i32 {
            if x < 0 || y < 0 || x >= cv.w || y >= cv.h {
                continue;
            }
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let distance = dx.hypot(dy);
            if distance > reach {
                continue;
            }
            let angle = dy.atan2(dx);
            let edge = size
                * (1.
                    + wobble
                        * (0.5 * (2. * angle + t * 1.3).sin()
                            + 0.35 * (3. * angle - t * 1.9).sin()
                            + 0.15 * (5. * angle + t * 2.7).sin()));
            let (u, v) = (dx / size, dy / size);
            let flow = 0.5 + 0.5 * (u * 1.6 + v * 1.1 + t * 1.1 + (v * 2.2 - t * 0.8).sin()).sin();
            let color = if flow < 0.5 {
                cyan.lerp(violet, flow * 2.)
            } else {
                violet.lerp(pink, flow * 2. - 1.)
            };
            let fill = (edge - distance + 0.5).clamp(0., 1.);
            let outside = ((distance - edge) / (reach - edge).max(1.)).clamp(0., 1.);
            let glow = (0.34 + 0.2 * view.energy) * (1. - outside).powi(3);
            cv.blend_cov_f(x, y, color, (fill + (1. - fill) * glow) * alpha);
            let shine = (1. - ((u + 0.32).hypot(v + 0.38) / 0.75)).clamp(0., 1.);
            if fill > 0. && shine > 0. {
                cv.blend_cov_f(x, y, Color::WHITE, 0.6 * shine * shine * fill * alpha);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Input {
        let mut input = Input::default();
        input.insert(text);
        input
    }

    #[test]
    fn springs_open_and_close_without_jumps() {
        for (from, to, bouncy) in [(120., 520., true), (520., 120., false)] {
            for dt in [1. / 144., 1. / 60., 0.05] {
                let mut spring = Spring { value: from, velocity: 0. };
                let mut time = 0.;
                while !spring.settled(to) {
                    spring.step(to, dt, bouncy);
                    time += dt;
                    assert!(time < 1.2, "never settled");
                    // The overshoot has to fit the surface and never undershoot the bar's island.
                    assert!((110.0..=WIDTH as f32).contains(&spring.value));
                }
            }
        }
    }

    #[test]
    fn editing_respects_characters_and_words() {
        let mut input = typed("open é\n🦀 now");
        assert_eq!(input.text, "open é🦀 now");
        input.cursor = input.word_left();
        input.cursor = input.left();
        input.delete(input.left(), input.cursor);
        assert_eq!(input.text, "open é now");
        input.delete(input.word_left(), input.cursor);
        assert_eq!((input.text.as_str(), input.cursor), ("open  now", 5));
        assert!(!input.insert("\u{1b}") && !input.insert(&"x".repeat(MAX_INPUT)));
        input.cursor = 0;
        assert_eq!((input.left(), input.word_left()), (0, 0));
    }

    #[test]
    fn live_speech_replaces_itself_and_keeps_typed_text() {
        let mut input = Input::default();
        for text in ["open", "open fire", "Open Firefox."] {
            input.dictate(text);
        }
        assert_eq!((input.text.as_str(), input.typed()), ("Open Firefox.", false));
        input.dictate("");
        assert!(input.text.is_empty());

        let mut input = typed("search for");
        input.dictate("rust");
        input.dictate("Rust traits");
        assert_eq!((input.text.as_str(), input.typed()), ("search for Rust traits", true));
        // A second sentence is added behind the first one.
        input.heard = None;
        input.dictate("today");
        assert_eq!(input.text, "search for Rust traits today");
    }

    #[test]
    fn long_text_stays_inside_the_island() {
        let mut fonts = Fonts::new();
        let text = format!("First words here.\n\n\n{} {}", "word ".repeat(60), "x".repeat(300));
        let lines = wrap(&mut fonts, &text, 430);
        assert!(lines.iter().all(|l| fonts.measure(14, l).0 <= 430));
        assert_eq!(lines[..2], ["First words here.", ""]);
        assert!(!lines[2].is_empty());
        assert!(wrap(&mut fonts, " \n ", 430).is_empty());

        let mut input = typed(&"héllo ".repeat(80));
        for cursor in [input.text.len(), 0] {
            input.cursor = cursor;
            let (text, caret) = visible(&mut fonts, &input, 16, 400);
            assert!(!text.is_empty() && (0..=400).contains(&caret));
            assert!(fonts.measure(16, text).0 <= 400);
        }
    }

    #[test]
    fn power_needs_explicit_timely_click() {
        assert_eq!(power_click(400., 90., Duration::ZERO), None);
        assert_eq!(power_click(400., 90., POWER_TIMEOUT), None);
        assert_eq!(power_click(400., 30., Duration::from_secs(1)), None);
        assert_eq!(power_click(160., 90., Duration::from_secs(1)), Some(false));
        assert_eq!(power_click(400., 90., Duration::from_secs(1)), Some(true));
    }
    #[test]
    fn buttons_have_their_own_targets() {
        let right = (WIDTH as f32 + OPEN_WIDTH) as f64 / 2.;
        let middle = INPUT_HEIGHT as f64 / 2.;
        assert_eq!(button_at(right - MIC as f64, middle), Some(Button::Mic));
        assert_eq!(button_at(right - VOLUME as f64, middle), Some(Button::Volume));
        assert_eq!(button_at(right - INPUT_RIGHT as f64, middle), None);
        assert_eq!(button_at(right - MIC as f64, middle + 30.), None);
        let mut fonts = Fonts::new();
        let short = shorten(&mut fonts, &"long question ".repeat(20), 16, 200);
        assert!(short.ends_with('…') && fonts.measure(16, &short).0 <= 200);
    }

    /// Set FERRON_PANEL_PREVIEW to a directory to look at the frames.
    #[test]
    fn draws_every_stage_of_opening() {
        let mut fonts = Fonts::new();
        let answer = wrap(&mut fonts, "Rust is a programming language focused on safety and speed. It prevents many memory bugs before a program ever runs.", 432);
        let full = INPUT_HEIGHT + answer.len() as f32 * LINE + 18.;
        for (name, w, h, text, busy) in [
            ("1-rest", 120., 25., "", false),
            ("2-opening", 330., 46., "Ask Ferron anything…", false),
            ("3-open", 520., 58., "Listening…", false),
            ("4-thinking", 520., 58., "What is Rust?", true),
            ("5-answer", 520., full, "Ask a follow-up…", false),
        ] {
            let s = 2;
            let (pw, ph) = (WIDTH * s, HEIGHT * s);
            let mut pixels = vec![0; (pw * ph) as usize];
            let mut view = View::still((w, h));
            view.phase = 1.7;
            view.thinking = f32::from(busy);
            let mic = name == "3-open";
            view.mic = f32::from(mic);
            view.sound = f32::from(!busy);
            view.level = 0.6 * view.mic;
            let lines: &[String] = if name == "5-answer" { &answer } else { &[] };
            draw(&mut Canvas::with_scale(&mut pixels, pw, ph, s as f32), &mut fonts, &mut view,
                &Input::default(), lines, 0, true, text, [mic, !busy], &mut SvgCache::default(),
                s as f32, 0.016);
            let alpha = |x: i32, y: i32| pixels[(y * pw + x) as usize] >> 24;
            let (left, bottom) = ((WIDTH - w as i32) / 2 * s, h as i32 * s);
            assert_eq!(alpha(left, 0), 255);
            assert_eq!(alpha(left - 1, 0), 0);
            assert_eq!(alpha(left, bottom - 1), 0);
            assert_eq!(alpha(pw / 2, bottom - 1), 255);
            assert_eq!(alpha(pw / 2, bottom), 0);
            // Nothing spills past the shape.
            assert!((0..ph).all(|y| (0..left).all(|x| alpha(x, y) == 0)));
            let colored = pixels.iter().any(|p| (p & 0xff) > ((p >> 16) & 0xff) + 12);
            assert_eq!(colored, name != "1-rest");
            if let Ok(dir) = std::env::var("FERRON_PANEL_PREVIEW") {
                image::RgbImage::from_fn(pw as u32, ph as u32 / 2, |x, y| {
                    let [a, r, g, b] = pixels[(y * pw as u32 + x) as usize].to_be_bytes();
                    let over = |c: u8, bg: u32| (c as u32 + bg * (255 - a as u32) / 255).min(255) as u8;
                    image::Rgb([over(r, 92), over(g, 120), over(b, 150)])
                })
                .save(std::path::Path::new(&dir).join(format!("{name}.png")))
                .unwrap();
            }
        }
    }
}
