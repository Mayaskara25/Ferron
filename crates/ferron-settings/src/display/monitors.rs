use anyhow::{Context, Result, ensure};
use cpui::{Style, Ui};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    process::Command,
    thread,
    time::{Duration, Instant},
};

#[path = "../../../ferron-shell/src/display_config.rs"]
mod config;

#[derive(Deserialize, Clone, Debug, PartialEq)]
struct Mode {
    width: i32,
    height: i32,
    refresh_rate: u32,
    is_preferred: bool,
}
#[derive(Deserialize, Clone, Debug, PartialEq)]
struct Logical {
    x: i32,
    y: i32,
    scale: f64,
    transform: String,
}
#[derive(Deserialize, Clone, Debug, PartialEq)]
struct Output {
    name: String,
    model: String,
    modes: Vec<Mode>,
    current_mode: Option<usize>,
    logical: Option<Logical>,
    vrr_supported: bool,
    vrr_enabled: bool,
}
#[derive(Clone, Debug, PartialEq)]
struct Screen {
    output: std::sync::Arc<Output>,
    enabled: bool,
    mode: usize,
    scale: f64,
    rotation: String,
    x: i32,
    y: i32,
    vrr: bool,
}
impl Screen {
    fn new(output: Output) -> Self {
        let mode = output.current_mode.unwrap_or_else(|| {
            output
                .modes
                .iter()
                .position(|m| m.is_preferred)
                .unwrap_or(0)
        });
        let l = output.logical.as_ref();
        let rotation = l
            .map_or("normal", |l| l.transform.as_str())
            .to_lowercase()
            .replace("flipped90", "flipped-90")
            .replace("flipped180", "flipped-180")
            .replace("flipped270", "flipped-270");
        Self {
            mode,
            rotation,
            enabled: l.is_some(),
            scale: l.map_or(1., |l| l.scale),
            x: l.map_or(0, |l| l.x),
            y: l.map_or(0, |l| l.y),
            vrr: output.vrr_enabled,
            output: std::sync::Arc::new(output),
        }
    }
    fn size(&self) -> (i32, i32) {
        let m = &self.output.modes[self.mode];
        let w = (m.width as f64 / self.scale).round() as i32;
        let h = (m.height as f64 / self.scale).round() as i32;
        if self.rotation.ends_with("90") || self.rotation.ends_with("270") {
            (h, w)
        } else {
            (w, h)
        }
    }
    fn place(&mut self, base: &Screen, side: usize) {
        let (w, h) = self.size();
        let (bw, bh) = base.size();
        (self.x, self.y) = match side {
            0 => (base.x - w, base.y),
            1 => (base.x + bw, base.y),
            2 => (base.x, base.y - h),
            _ => (base.x, base.y + bh),
        };
        self.enabled = true;
    }
    fn line(&self) -> Result<String> {
        let name = serde_json::to_string(&self.output.name)?;
        if !self.enabled {
            return Ok(format!("output {name} {{ off; }}"));
        }
        let m = &self.output.modes[self.mode];
        let vrr = if self.vrr && self.output.vrr_supported {
            "variable-refresh-rate;"
        } else {
            ""
        };
        Ok(format!(
            "output {name} {{ mode \"{}x{}@{:.3}\"; scale {}; transform \"{}\"; position x={} y={}; {vrr} }}",
            m.width,
            m.height,
            m.refresh_rate as f64 / 1000.,
            self.scale,
            self.rotation,
            self.x,
            self.y
        ))
    }
}

fn read_outputs() -> Result<Vec<Screen>> {
    let mut stream = UnixStream::connect(
        std::env::var_os("NIRI_SOCKET").context("Ferron session unavailable")?,
    )?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.write_all(b"\"Outputs\"\n")?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply)?;
    let mut value: serde_json::Value = serde_json::from_str(&reply)?;
    let outputs: BTreeMap<String, Output> = serde_json::from_value(value["Ok"]["Outputs"].take())?;
    let mut screens: Vec<_> = outputs
        .into_values()
        .filter(|o| !o.modes.is_empty() && o.current_mode.is_none_or(|i| i < o.modes.len()))
        .map(Screen::new)
        .collect();
    screens.sort_by_key(|s| (!s.enabled, !s.output.name.starts_with("eDP")));
    Ok(screens)
}

fn check(screens: &[Screen]) -> Result<()> {
    ensure!(
        screens.iter().any(|s| s.enabled),
        "Keep at least one display enabled."
    );
    for (i, a) in screens.iter().enumerate().filter(|(_, s)| s.enabled) {
        let (w, h) = a.size();
        for b in screens[i + 1..].iter().filter(|s| s.enabled) {
            let (bw, bh) = b.size();
            ensure!(
                a.x + w <= b.x || b.x + bw <= a.x || a.y + h <= b.y || b.y + bh <= a.y,
                "{} and {} overlap. Drag one to another edge.",
                a.output.name,
                b.output.name
            );
        }
    }
    Ok(())
}
const START: &str = "// Ferron Settings displays\n";
const END: &str = "// End Ferron Settings displays\n";
fn render(old: &str, screens: &[Screen], mirror: &Option<config::Pair>) -> Result<String> {
    check(screens)?;
    let mut text = String::from(START);
    if let Some(pair) = mirror {
        text.push_str(&format!(
            "{}{}\n",
            config::MIRROR,
            serde_json::to_string(pair)?
        ));
    }
    let mut body = old;
    if let Some((before, rest)) = old.split_once(START) {
        ensure!(
            before.trim().is_empty(),
            "Display settings block moved. Check config.kdl."
        );
        let (managed, after) = rest
            .split_once(END)
            .context("Missing display settings end marker")?;
        body = after;
        for line in managed.lines().filter(|l| l.starts_with("output ")) {
            if !screens
                .iter()
                .any(|s| line.starts_with(&format!("output {:?} ", s.output.name)))
            {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    for s in screens {
        text.push_str(&s.line()?);
        text.push('\n');
    }
    text.push_str(END);
    text.push_str(body);
    Ok(text)
}
fn save(screens: &[Screen], mirror: &Option<config::Pair>) -> Result<()> {
    let path = config::path().canonicalize()?;
    let old = fs::read_to_string(&path)?;
    let text = render(&old, screens, mirror)?;
    let mut tmp = tempfile::Builder::new()
        .suffix(".kdl")
        .tempfile_in(path.parent().unwrap())?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file()
        .set_permissions(fs::metadata(&path)?.permissions())?;
    let result = Command::new("ferron")
        .args(["validate", "-c"])
        .arg(tmp.path())
        .output()?;
    ensure!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    ensure!(
        fs::read_to_string(&path)? == old,
        "Configuration changed. Try again."
    );
    tmp.persist(&path)?;
    Ok(())
}

#[derive(Default)]
pub(super) struct Panel {
    screens: Vec<Screen>,
    live: Vec<Screen>,
    mirror: Option<config::Pair>,
    helper: bool,
    reference: usize,
    selected: usize,
    last: Option<Instant>,
    pending: Option<thread::JoinHandle<Result<Vec<Screen>>>>,
    message: String,
}
#[derive(Clone, Copy)]
struct Drag(usize);
const SIDES: [&str; 5] = ["Left", "Right", "Above", "Below", "Mirror"];
fn side(s: &Screen, base: &Screen) -> usize {
    let (w, h) = s.size();
    if s.x + w <= base.x {
        0
    } else if s.x >= base.x + base.size().0 {
        1
    } else if s.y + h <= base.y {
        2
    } else {
        3
    }
}

impl Panel {
    fn poll(&mut self, ui: &mut Ui<'_>) {
        if self.pending.as_ref().is_some_and(|job| job.is_finished()) {
            match self.pending.take().unwrap().join() {
                Ok(Ok(outputs)) => {
                    if self.live != outputs {
                        self.live = outputs.clone();
                        self.screens = outputs;
                        self.mirror = config::mirror();
                        self.reference = self
                            .mirror
                            .as_ref()
                            .and_then(|(src, _)| {
                                self.screens
                                    .iter()
                                    .position(|s| s.output.name == *src && s.enabled)
                            })
                            .unwrap_or(0);
                        self.selected = usize::from(self.reference == 0 && self.screens.len() > 1);
                        self.message.clear();
                    }
                    self.helper = config::helper().is_some();
                }
                Ok(Err(err)) => self.message = err.to_string(),
                Err(_) => self.message = "Could not read connected displays".into(),
            }
        }
        if self.pending.is_none()
            && self
                .last
                .is_none_or(|t| t.elapsed() > Duration::from_secs(2))
        {
            self.last = Some(Instant::now());
            self.pending = Some(thread::spawn(read_outputs));
        }
        ui.request_repaint_after(if self.pending.is_some() {
            Duration::from_millis(70)
        } else {
            Duration::from_secs(2)
        });
    }
    fn move_screen(&mut self, i: usize, edge: usize) {
        if i >= self.screens.len() || i == self.reference {
            return;
        }
        let base = self.screens[self.reference].clone();
        let s = &mut self.screens[i];
        if edge == 4 {
            if !self.helper {
                self.message = "Install wl-mirror to mirror a display.".into();
                return;
            }
            self.mirror = Some((base.output.name.clone(), s.output.name.clone()));
            if !s.enabled {
                s.place(&base, 1);
            }
        } else {
            if self
                .mirror
                .as_ref()
                .is_some_and(|(src, dst)| s.output.name == *dst || s.output.name == *src)
            {
                self.mirror = None;
            }
            s.place(&base, edge);
        }
        self.selected = i;
        self.message.clear();
    }
    fn diagram(&mut self, ui: &mut Ui<'_>) {
        let names: Vec<_> = self
            .screens
            .iter()
            .enumerate()
            .filter(|(_, s)| s.enabled)
            .map(|(i, s)| (i, s.output.name.clone()))
            .collect();
        let previous = self.reference;
        ui.row().w_fill().items_center().children(|ui| {
            ui.text("Reference display").w_fill();
            ui.select(&mut self.reference, &names).w(152);
        });
        if self.reference != previous {
            self.selected = previous;
        }
        ui.text("Drag a display to an edge, or drop it in the center to mirror.")
            .muted()
            .text_sm();
        let base = &self.screens[self.reference];
        let mut drop = None;
        let dragging = ui.drag_payload::<Drag>().is_some();
        let accent = ui.theme().accent;
        let muted = ui.theme().foreground.alpha(0.06);
        for row in [[5, 2, 5], [0, 4, 1], [5, 3, 5]] {
            ui.row().w_fill().gap(6).children(|ui| {
                for edge in row {
                    if edge == 5 {
                        ui.container(Style::row().w_fill()).children(|_| {});
                        continue;
                    }
                    let current =
                        self.screens.iter().enumerate().find(|(i, s)| {
                            *i != self.reference && s.enabled && side(s, base) == edge
                        });
                    let label = if dragging {
                        SIDES[edge].to_owned()
                    } else if edge == 4 {
                        base.output.name.clone()
                    } else if let Some((_, s)) = current {
                        s.output.name.clone()
                    } else {
                        SIDES[edge].to_string()
                    };
                    let bg = if edge == 4 {
                        accent.alpha(0.26)
                    } else if current.is_some() {
                        accent.alpha(0.16)
                    } else {
                        muted
                    };
                    let (_, tile) = ui
                        .container(
                            Style::row()
                                .items_center()
                                .justify_center()
                                .w_fill()
                                .h(54)
                                .rounded(9)
                                .bg(bg),
                        )
                        .hover(|s| s.bg(accent.alpha(0.34)))
                        .children_with_response(|ui| {
                            ui.text(label).text_sm();
                        });
                    if let Some((i, _)) = current {
                        ui.drag_source(&tile, || Drag(i));
                    }
                    if let Some(Drag(i)) = ui.drop_target::<Drag>(&tile).drop() {
                        drop = Some((i, edge));
                    }
                }
            });
        }
        if let Some((i, edge)) = drop {
            self.move_screen(i, edge);
        }
        if let Some((src, dst)) = &self.mirror {
            let mut extend = false;
            ui.row().w_fill().items_center().children(|ui| {
                ui.text(format!("Mirror {src} → {dst}")).w_fill();
                if ui.button("Extend").outline().clicked() {
                    extend = true;
                }
            });
            if extend {
                self.mirror = None;
            }
        }
        if !self.helper {
            ui.text("Fullscreen mirroring requires wl-mirror.")
                .muted()
                .text_sm();
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui<'_>) {
        self.poll(ui);
        ui.heading("Connected displays").text_size(16);
        if self.screens.is_empty() {
            ui.text(if self.message.is_empty() {
                "Checking connected displays…"
            } else {
                &self.message
            })
            .muted();
            return;
        }
        ui.card().w_fill().gap(10).children(|ui| {
            for (i, s) in self.screens.iter().enumerate() {
                let bg = ui
                    .theme()
                    .accent
                    .alpha(if i == self.selected { 0.15 } else { 0.04 });
                let (_, tile) = ui
                    .container(
                        Style::row()
                            .items_center()
                            .w_fill()
                            .gap(8)
                            .px(12)
                            .py(10)
                            .rounded(10)
                            .bg(bg),
                    )
                    .children_with_response(|ui| {
                        ui.text(format!("{}   {}", s.output.name, s.output.model))
                            .w_fill()
                            .truncate();
                        ui.text(if s.enabled {
                            {
                                let m = &s.output.modes[s.mode];
                                format!("{} × {}  ·  {:.0}%", m.width, m.height, s.scale * 100.)
                            }
                        } else {
                            "Off".into()
                        })
                        .muted()
                        .text_sm();
                    });
                if tile.clicked() {
                    self.selected = i;
                }
                if i != self.reference {
                    ui.drag_source(&tile, || Drag(i));
                }
            }
            if self.screens.len() > 1 {
                self.diagram(ui);
            }
            ui.separator();
            let i = self.selected;
            let base = self.screens[self.reference].clone();
            let s = &mut self.screens[i];
            ui.heading(format!("{} settings", s.output.name))
                .text_size(14);
            if i != self.reference {
                let was = s.enabled;
                ui.switch(&mut s.enabled, "Use this display");
                if s.enabled && !was {
                    s.place(&base, 1);
                }
                if !s.enabled
                    && self
                        .mirror
                        .as_ref()
                        .is_some_and(|(a, b)| a == &s.output.name || b == &s.output.name)
                {
                    self.mirror = None;
                }
            }
            let mut edge = None;
            if s.enabled {
                let modes: Vec<_> = s
                    .output
                    .modes
                    .iter()
                    .enumerate()
                    .map(|(j, m)| {
                        (
                            j,
                            format!(
                                "{} × {} · {:.2} Hz",
                                m.width,
                                m.height,
                                m.refresh_rate as f64 / 1000.
                            ),
                        )
                    })
                    .collect();
                let mut scales: Vec<_> = [0.75, 1., 1.25, 1.5, 1.75, 2., 2.5, 3.]
                    .into_iter()
                    .map(|x| (x, format!("{:.0}%", x * 100.)))
                    .collect();
                if !scales.iter().any(|(x, _)| *x == s.scale) {
                    scales.push((s.scale, format!("{:.1}%", s.scale * 100.)));
                }
                let rotations: Vec<_> = [
                    "normal",
                    "90",
                    "180",
                    "270",
                    "flipped",
                    "flipped-90",
                    "flipped-180",
                    "flipped-270",
                ]
                .into_iter()
                .map(|x| (x.to_owned(), x))
                .collect();
                let old = s.clone();
                choice(ui, "Resolution and refresh rate", &mut s.mode, &modes);
                choice(ui, "Scale", &mut s.scale, &scales);
                choice(ui, "Rotation", &mut s.rotation, &rotations);
                if s.output.vrr_supported {
                    ui.switch(&mut s.vrr, "Variable refresh rate");
                }
                if i != self.reference {
                    let mut value = if self
                        .mirror
                        .as_ref()
                        .is_some_and(|(a, b)| a == &base.output.name && b == &s.output.name)
                    {
                        4
                    } else {
                        side(&old, &base)
                    };
                    let before = value;
                    let options: Vec<_> = SIDES
                        .iter()
                        .copied()
                        .enumerate()
                        .take(if self.helper { 5 } else { 4 })
                        .collect();
                    choice(ui, "Placement", &mut value, &options);
                    if s.size() != old.size() && value == 4 {
                        s.place(&base, side(&old, &base));
                    }
                    if value != before || (s.size() != old.size() && value != 4) {
                        edge = Some(value);
                    }
                } else if s.size() != old.size() {
                    let new_base = s.clone();
                    for (j, other) in self.screens.iter_mut().enumerate() {
                        if j != i && other.enabled {
                            other.place(&new_base, side(other, &old));
                        }
                    }
                }
            }
            if let Some(edge) = edge {
                self.move_screen(i, edge);
            }
            ui.row().w_fill().gap(8).children(|ui| {
                ui.spacer();
                if ui.button("Revert").outline().clicked() {
                    self.screens = self.live.clone();
                    self.reference = 0;
                    self.mirror = config::mirror();
                    self.message.clear();
                }
                if ui.button("Apply displays").clicked() {
                    match save(&self.screens, &self.mirror) {
                        Ok(()) => {
                            self.message = "Display configuration saved.".into();
                            self.last = None;
                        }
                        Err(err) => self.message = err.to_string(),
                    }
                }
            });
            if !self.message.is_empty() {
                ui.text(&self.message).text_sm();
            }
        });
    }
}
fn choice<V: PartialEq + Clone, T: std::fmt::Display>(
    ui: &mut Ui<'_>,
    label: &str,
    value: &mut V,
    options: &[(V, T)],
) {
    ui.row().w_fill().items_center().children(|ui| {
        ui.text(label).w_fill();
        ui.select(value, options).w(220);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(name: &str) -> Screen {
        Screen::new(Output {
            name: name.into(),
            model: String::new(),
            modes: vec![Mode {
                width: 1920,
                height: 1200,
                refresh_rate: 60026,
                is_preferred: true,
            }],
            current_mode: Some(0),
            logical: Some(Logical {
                x: 0,
                y: 0,
                scale: 1.25,
                transform: "Normal".into(),
            }),
            vrr_supported: false,
            vrr_enabled: false,
        })
    }
    #[test]
    fn placement_uses_scaled_rotated_dimensions() {
        let base = screen("eDP-1");
        let mut ext = screen("HDMI-A-1");
        ext.rotation = "90".into();
        assert!(check(&[base.clone(), ext.clone()]).is_err());
        for (edge, expected) in [(-960, 0), (1536, 0), (0, -1536), (0, 960)]
            .into_iter()
            .enumerate()
        {
            ext.place(&base, edge);
            assert_eq!((ext.x, ext.y), expected);
            assert_eq!(side(&ext, &base), edge);
            assert!(check(&[base.clone(), ext.clone()]).is_ok());
        }
    }
    #[test]
    fn updates_retain_disconnected_displays_and_unrelated_config() {
        let base = screen("eDP-1");
        let mut ext = screen("HDMI-A-1");
        ext.place(&base, 0);
        let original = "// existing settings\nbinds {}\n";
        let pair = Some(("eDP-1".into(), "HDMI-A-1".into()));
        let both = render(original, &[base.clone(), ext], &pair).unwrap();
        assert!(both.contains(config::MIRROR));
        let solo = render(&both, &[base.clone()], &None).unwrap();
        assert!(solo.ends_with(original));
        assert!(solo.contains("HDMI-A-1"));
        assert!(!solo.contains(config::MIRROR));
        assert_eq!(render(&solo, &[base], &None).unwrap(), solo);
    }
}
