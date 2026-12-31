//! Typed, allowlisted desktop actions. Model output cannot grant execution or close permission.
use ferron_ipc::{Action as Ipc, Request, Response, SizeChange, Window, socket::Socket};
use serde::{Deserialize, Serialize};
use std::process::Command;
use std::time::{Duration, Instant};

pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Open { app: String },
    Close { id: u64 },
    Focus { id: u64 },
    Minimize { id: u64 },
    Maximize { id: u64, enabled: bool },
    Fullscreen { id: u64, enabled: bool },
    Floating { id: u64, enabled: bool },
    Split { left: u64, right: u64 },
    Volume { percent: u8 },
    Brightness { percent: u8 },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct App {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Target {
    pub id: u64,
    pub app_id: Option<String>,
    pub title: Option<String>,
    pub workspace: Option<u64>,
    pub focused: bool,
    pub minimized: bool,
    pub floating: bool,
    pub column: Option<usize>,
}
impl From<Window> for Target {
    fn from(w: Window) -> Self {
        Self {
            id: w.id,
            app_id: w.app_id,
            title: w.title,
            workspace: w.workspace_id,
            focused: w.is_focused,
            minimized: w.is_minimized,
            floating: w.is_floating,
            column: w.layout.pos_in_scrolling_layout.map(|pos| pos.0),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub enum Mode {
    #[default]
    Preview,
    Execute {
        confirmed_close: Option<u64>,
    },
}

pub trait Desktop {
    fn windows(&mut self) -> Result<Vec<Target>>;
    fn apps(&mut self) -> Result<Vec<App>>;
    fn send(&mut self, action: Ipc) -> Result<()>;
    fn launch(&mut self, id: &str) -> Result<()>;
    fn volume(&mut self, percent: u8) -> Result<()>;
    fn brightness(&mut self, percent: u8) -> Result<()>;
}

#[derive(Default)]
pub struct Ferron {
    socket: Option<Socket>,
}
impl Ferron {
    fn request(&mut self, request: Request) -> Result<Response> {
        if self.socket.is_none() {
            self.socket = Some(Socket::connect().map_err(|e| e.to_string())?);
        }
        self.socket
            .as_mut()
            .unwrap()
            .send(request)
            .map_err(|e| e.to_string())?
    }
}
fn run(name: &str, args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new(name)
        .args(args)
        .output()
        .map_err(|e| format!("{name}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{name} {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}
impl Desktop for Ferron {
    fn windows(&mut self) -> Result<Vec<Target>> {
        match self.request(Request::Windows)? {
            Response::Windows(ws) => Ok(ws.into_iter().map(Target::from).collect()),
            _ => Err("Unexpected windows reply".into()),
        }
    }
    fn apps(&mut self) -> Result<Vec<App>> {
        serde_json::from_slice(&run("ferron-apps", &["--list-applications"])?)
            .map_err(|e| e.to_string())
    }
    fn send(&mut self, action: Ipc) -> Result<()> {
        match self.request(Request::Action(action))? {
            Response::Handled => Ok(()),
            _ => Err("Unexpected action reply".into()),
        }
    }
    fn launch(&mut self, id: &str) -> Result<()> {
        // Launchers can pass standard streams to long-lived children. Never wait for pipe EOF.
        let status = Command::new("ferron-apps")
            .args(["--launch-application", id])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("Application launch failed: {status}"))
        }
    }
    fn volume(&mut self, percent: u8) -> Result<()> {
        run(
            "wpctl",
            &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{percent}%")],
        )
        .map(drop)
    }
    fn brightness(&mut self, percent: u8) -> Result<()> {
        run(
            "brightnessctl",
            &["--class=backlight", "set", &format!("{percent}%")],
        )
        .map(drop)
    }
}

fn resolve(apps: &[App], query: &str) -> Result<String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("Missing app".into());
    }
    if let Some(app) = apps.iter().find(|a| a.id == query) {
        return Ok(app.id.clone());
    }
    let mut matches = apps.iter().filter(|a| {
        a.name.eq_ignore_ascii_case(query)
            || a.id
                .trim_end_matches(".desktop")
                .eq_ignore_ascii_case(query)
    });
    match (matches.next(), matches.next()) {
        (Some(app), None) => Ok(app.id.clone()),
        (None, _) => Err(format!("Unknown app: {query}")),
        _ => Err("Ambiguous name, specify the desktop ID".into()),
    }
}
fn target(ws: &[Target], id: u64) -> Result<&Target> {
    ws.iter()
        .find(|w| w.id == id)
        .ok_or_else(|| format!("Window {id} no longer exists"))
}
fn pair(ws: &[Target], left: u64, right: u64) -> Result<(&Target, &Target)> {
    let a = target(ws, left)?;
    let b = target(ws, right)?;
    if left == right || a.workspace.is_none() || a.workspace != b.workspace {
        return Err("Split needs two distinct windows on one workspace".into());
    }
    for w in [a, b] {
        if w.minimized {
            return Err("Restore minimized windows before splitting".into());
        }
        if !w.floating
            && (w.column.is_none()
                || ws
                    .iter()
                    .any(|o| o.id != w.id && o.workspace == w.workspace && o.column == w.column))
        {
            return Err("Split requires unstacked windows".into());
        }
    }
    Ok((a, b))
}

fn wait(d: &mut impl Desktop, ready: impl Fn(&[Target]) -> Result<bool>) -> Result<Vec<Target>> {
    let start = Instant::now();
    loop {
        let ws = d.windows()?;
        if ready(&ws)? {
            return Ok(ws);
        }
        if start.elapsed() >= Duration::from_millis(1200) {
            return Err("Timed out verifying layout, some changes may have applied".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn split(d: &mut impl Desktop, left: u64, right: u64) -> Result<()> {
    for id in [left, right] {
        d.send(Ipc::UnsetWindowFullscreen { id: Some(id) })?;
        d.send(Ipc::UnsetWindowMaximizedToEdges { id: Some(id) })?;
        d.send(Ipc::MoveWindowToTiling { id: Some(id) })?;
    }
    d.send(Ipc::FocusWindow { id: right })?;
    let ws = wait(d, |ws| {
        let (a, b) = pair(ws, left, right)?;
        Ok(b.focused && a.column.is_some() && b.column.is_some())
    })?;
    let (a, b) = pair(&ws, left, right)?;
    let l = a.column.unwrap();
    let r = b.column.unwrap();
    if r != l + 1 {
        // Removing an earlier right column shifts the left column back by one.
        d.send(Ipc::MoveColumnToIndex {
            index: if r < l { l } else { l + 1 },
        })?;
    }
    for id in [left, right] {
        d.send(Ipc::SetWindowWidth {
            id: Some(id),
            change: SizeChange::SetProportion(50.),
        })?;
    }
    d.send(Ipc::FocusWindow { id: left })?;
    wait(d, |ws| {
        let (a, b) = pair(ws, left, right)?;
        Ok(a.focused && a.column.is_some_and(|n| b.column == Some(n + 1)))
    })?;
    Ok(())
}

/// Returns the resolved action. An acknowledged close can still prompt for unsaved work.
pub fn dispatch(d: &mut impl Desktop, action: Action, mode: Mode) -> Result<Action> {
    use Action::*;
    let execute = matches!(mode, Mode::Execute { .. });
    match action {
        Open { app } => {
            let app = resolve(&d.apps()?, &app)?;
            if execute {
                d.launch(&app)?
            }
            return Ok(Open { app });
        }
        Volume { percent } => {
            if percent > 100 {
                return Err("Volume must be 0..100".into());
            }
            if execute {
                d.volume(percent)?
            }
        }
        Brightness { percent } => {
            if !(1..=100).contains(&percent) {
                return Err("Brightness must be 1..100".into());
            }
            if execute {
                d.brightness(percent)?
            }
        }
        Split { left, right } => {
            pair(&d.windows()?, left, right)?;
            if execute {
                split(d, left, right)?
            }
        }
        _ => {
            let (id, ipc) = match action {
                Close { id } => {
                    if let Mode::Execute { confirmed_close } = mode
                        && confirmed_close != Some(id)
                    {
                        return Err(format!("Close needs --confirm-close {id}"));
                    }
                    (id, Ipc::CloseWindow { id: Some(id) })
                }
                Focus { id } => (id, Ipc::FocusWindow { id }),
                Minimize { id } => (id, Ipc::MinimizeWindow { id }),
                Maximize { id, enabled } => (
                    id,
                    if enabled {
                        Ipc::SetWindowMaximizedToEdges { id: Some(id) }
                    } else {
                        Ipc::UnsetWindowMaximizedToEdges { id: Some(id) }
                    },
                ),
                Fullscreen { id, enabled } => (
                    id,
                    if enabled {
                        Ipc::SetWindowFullscreen { id: Some(id) }
                    } else {
                        Ipc::UnsetWindowFullscreen { id: Some(id) }
                    },
                ),
                Floating { id, enabled } => (
                    id,
                    if enabled {
                        Ipc::MoveWindowToFloating { id: Some(id) }
                    } else {
                        Ipc::MoveWindowToTiling { id: Some(id) }
                    },
                ),
                _ => unreachable!(),
            };
            target(&d.windows()?, id)?;
            if execute {
                d.send(ipc)?
            }
        }
    }
    Ok(action)
}
