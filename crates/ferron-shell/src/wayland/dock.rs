//! One bottom layer per output, sharing the compositor window list and app icons.
use super::dock_settings::{self, DockSettings};
use super::*;
use crate::{bar::global_menu::Windows, launcher::icons::AppIconCache};
use calloop::channel::Sender;
use inotify::{Inotify, WatchMask};
use std::{
    ffi::OsStr,
    process::Command,
    thread,
    time::{Duration, Instant},
};

const TIP: i32 = 36;
const HEIGHT: i32 = 80 + TIP;
const PAD: i32 = 12;
const STEP: i32 = 58;
const BOTTOM_GAP: i32 = 8;
const EDGE_REVEAL_HEIGHT: i32 = 2;
const HIDE_DELAY: Duration = Duration::from_millis(650);

pub(super) fn watch_settings(tx: Sender<DockSettings>) {
    let path = dock_settings::config_path();
    let Some(directory) = path.parent().map(std::path::Path::to_path_buf) else {
        eprintln!("Ferron dock: settings path has no parent directory");
        return;
    };
    let Some(filename) = path.file_name().map(OsStr::to_os_string) else {
        eprintln!("Ferron dock: settings path has no file name");
        return;
    };

    if let Err(error) = thread::Builder::new()
        .name("ferron-dock-settings".into())
        .spawn(move || {
            if let Err(error) = std::fs::create_dir_all(&directory) {
                eprintln!("Ferron dock: could not watch settings directory: {error}");
                return;
            }
            let mut watcher = match Inotify::init() {
                Ok(watcher) => watcher,
                Err(error) => {
                    eprintln!("Ferron dock: could not initialize settings watcher: {error}");
                    return;
                }
            };
            if let Err(error) = watcher.watches().add(
                &directory,
                WatchMask::CLOSE_WRITE | WatchMask::CREATE | WatchMask::MOVED_TO,
            ) {
                eprintln!("Ferron dock: could not watch settings directory: {error}");
                return;
            }

            let mut buffer = [0; 2048];
            loop {
                let events = match watcher.read_events_blocking(&mut buffer) {
                    Ok(events) => events,
                    Err(error) => {
                        eprintln!("Ferron dock: settings watcher failed: {error}");
                        return;
                    }
                };
                let changed = events
                    .into_iter()
                    .any(|event| event.name.as_deref() == Some(filename.as_os_str()));
                if !changed {
                    continue;
                }
                match DockSettings::load() {
                    Ok(settings) => {
                        if tx.send(settings).is_err() {
                            return;
                        }
                    }
                    Err(error) => eprintln!("Ferron dock: could not load settings: {error}"),
                }
            }
        })
    {
        eprintln!("Ferron dock: could not start settings watcher: {error}");
    }
}
const PINS: [(&str, &[&str]); 6] = [
    ("launcher", &["ferron-shell", "--launcher"]),
    ("org.gnome.Nautilus", &["nautilus"]),
    ("google-chrome", &["google-chrome"]),
    ("vscode", &["code"]),
    ("Alacritty", &["alacritty"]),
    ("ferron-settings-cpui", &["ferron-settings"]),
];

struct Entry {
    id: String,
    windows: Vec<u64>,
}
pub(super) struct Apps {
    entries: Vec<Entry>,
    focused: Option<u64>,
    titles: HashMap<u64, String>,
    minimized: Vec<u64>,
    can_minimize: bool,
    icons: AppIconCache,
}

impl Default for Apps {
    fn default() -> Self {
        Self {
            entries: PINS
                .iter()
                .map(|(id, _)| Entry {
                    id: id.to_string(),
                    windows: vec![],
                })
                .collect(),
            focused: None,
            titles: HashMap::new(),
            minimized: Vec::new(),
            can_minimize: false,
            icons: AppIconCache::default(),
        }
    }
}
impl Apps {
    pub fn update(&mut self, windows: Windows) {
        self.focused = windows.focused;
        self.titles = windows.titles;
        self.minimized = windows.minimized;
        self.can_minimize = windows.can_minimize;
        let mut entries = Self::default().entries;
        for (window, id) in windows.apps {
            let id = id.trim_end_matches(".desktop");
            if id.is_empty()
                || id.len() > 200
                || id.contains('/')
                || id.starts_with(['.', '-'])
                || id.contains("-..-")
            {
                continue;
            }
            let id = match id.to_lowercase().as_str() {
                "code" | "code-url-handler" => "vscode",
                "nautilus" => "org.gnome.Nautilus",
                "google-chrome-stable" => "google-chrome",
                "ferron-settings" => "ferron-settings-cpui",
                _ => id,
            };
            if let Some(entry) = entries
                .iter_mut()
                .skip(1)
                .find(|e| e.id.eq_ignore_ascii_case(id))
            {
                entry.windows.push(window);
            } else {
                entries.push(Entry {
                    id: id.to_string(),
                    windows: vec![window],
                });
            }
        }
        self.icons.retain(|id| entries.iter().any(|e| e.id == id));
        self.entries = entries;
    }
    fn target(&self, index: usize) -> Option<u64> {
        let ids = &self.entries.get(index)?.windows;
        let next = ids
            .iter()
            .position(|id| Some(*id) == self.focused)
            .map_or(0, |i| i + 1);
        ids.get(next).or_else(|| ids.first()).copied()
    }
    fn selected(&self, index: usize) -> Option<u64> {
        let ids = &self.entries.get(index)?.windows;
        self.focused
            .filter(|id| ids.contains(id))
            .or_else(|| ids.iter().find(|id| self.minimized.contains(id)).copied())
            .or_else(|| ids.first().copied())
    }

    fn label(&self, index: usize, id: Option<u64>) -> String {
        let entry = &self.entries[index];
        let names = [
            "Applications",
            "Files",
            "Google Chrome",
            "Visual Studio Code",
            "Terminal",
            "Settings",
        ];
        let fallback = names.get(index).copied().unwrap_or(&entry.id);
        let Some(id) = id else {
            return fallback.into();
        };
        let title = self
            .titles
            .get(&id)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback);
        title
            .chars()
            .filter(|c| !c.is_control())
            .take(100)
            .collect()
    }

    pub fn activate(&self, click: Click) {
        let (index, cycle) = match click {
            Click::Window(id, minimize) => return window_action(id, minimize),
            Click::Icon(index, cycle) => (index, cycle),
        };
        let mut cmd = Command::new("ferron");
        cmd.args(["msg", "action"]);
        let target = if cycle || !self.can_minimize {
            self.target(index)
        } else {
            self.selected(index)
        };
        if let Some(id) = target {
            return window_action(id, self.can_minimize && !cycle && self.focused == Some(id));
        } else if let Some((_, argv)) = PINS.get(index) {
            cmd.args(["spawn", "--"]).args(*argv);
        } else {
            return;
        }
        std::thread::spawn(move || {
            if let Err(err) = cmd.status() {
                eprintln!("Dock action failed: {err}");
            }
        });
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Layout {
    width: i32,
    step: i32,
    count: usize,
    pad: i32,
    tip: i32,
    content_start: i32,
    height: i32,
}
impl Layout {
    fn new(count: usize, output: i32, size: f32) -> Self {
        let scale = |value: i32| (value as f32 * size).round().max(1.0) as i32;
        let pad = scale(PAD);
        let available = (output - 2 * pad - scale(16)).max(1);
        let step = (available / count.max(1) as i32).clamp(scale(24), scale(STEP));
        let count = count.min((available / step) as usize);
        Self {
            width: 2 * pad + step * count as i32,
            step,
            count,
            pad,
            tip: scale(TIP),
            content_start: scale(TIP + 16),
            height: scale(HEIGHT),
        }
    }
    fn hit(self, x: f64, y: f64) -> Option<usize> {
        if !(self.content_start as f64..self.height as f64).contains(&y)
            || x < self.pad as f64
            || self.step == 0
        {
            return None;
        }
        let i = ((x as i32 - self.pad) / self.step) as usize;
        (i < self.count).then_some(i)
    }
}

pub(super) enum Click {
    Icon(usize, bool),
    Window(u64, bool),
}

fn window_action(id: u64, minimize: bool) {
    let action = if minimize {
        "MinimizeWindow"
    } else {
        "FocusWindow"
    };
    thread::spawn(move || {
        global_menu::send_ipc_action(serde_json::json!({"Action":{(action):{"id":id}}}))
    });
}

const ROW: i32 = 32;
const MAX_ROWS: usize = 8;

#[derive(Default, PartialEq)]
struct Menu {
    left: i32,
    width: i32,
    rows: Vec<(Option<u64>, String)>,
    total: usize,
    first: usize,
}

impl Menu {
    fn new(apps: &Apps, i: usize, layout: Layout, scroll: usize) -> Self {
        let ids = &apps.entries[i].windows;
        let total = ids.len().max(1);
        let first = scroll.min(total.saturating_sub(MAX_ROWS));
        let rows: Vec<_> = (first..total.min(first + MAX_ROWS))
            .map(|n| {
                let id = ids.get(n).copied();
                (id, apps.label(i, id))
            })
            .collect();
        let chars = rows
            .iter()
            .map(|(_, title)| title.chars().count())
            .max()
            .unwrap_or(0);
        let width = (chars as i32 * 8 + if ids.is_empty() { 30 } else { 72 })
            .clamp(116, 384)
            .min(layout.width);
        let center = layout.pad + layout.step * i as i32 + layout.step / 2;
        Self {
            left: (center - width / 2).clamp(0, layout.width - width),
            width,
            rows,
            total,
            first,
        }
    }

    fn height(&self) -> i32 {
        self.rows.len() as i32 * ROW + 8
    }

    fn hit(&self, x: i32, y: i32) -> Option<(u64, bool)> {
        if x < self.left || x >= self.left + self.width || y < 4 {
            return None;
        }
        let id = self.rows.get(((y - 4) / ROW) as usize)?.0?;
        Some((id, x >= self.left + self.width - 34))
    }
}

pub(super) struct Dock {
    pub layer: LayerSurface,
    pub configured: bool,
    pub dirty: bool,
    viewport: Option<WpViewport>,
    fx: Option<ExtBackgroundEffectSurfaceV1>,
    layout: Layout,
    pool: Option<SlotPool>,
    theme: Option<ThemeKind>,
    scale: f64,
    hover: Option<usize>,
    menu: Menu,
    highlighted: Option<(u64, bool)>,
    scroll: usize,
    lift: Vec<f32>,
    last: Instant,
    settings: DockSettings,
    visible: bool,
    pointer_inside: bool,
    hide_at: Option<Instant>,
    output_width: i32,
    surface_width: i32,
    surface_height: i32,
    blur_set: Vec<Rect>,
}
impl Drop for Dock {
    fn drop(&mut self) {
        if let Some(v) = self.viewport.take() {
            v.destroy();
        }
        if let Some(f) = self.fx.take() {
            f.destroy();
        }
    }
}
impl Dock {
    pub fn new(app: &ShellApp, output: &wl_output::WlOutput, settings: DockSettings) -> Self {
        let surface = app.compositor.create_surface(&app.qh);
        let viewport = app
            .viewporter
            .as_ref()
            .map(|v| v.get_viewport(&surface, &app.qh, ()));
        let fx = app
            .fx_mgr
            .as_ref()
            .map(|m| m.get_background_effect(&surface, &app.qh, ()));
        let layer = app.layer_shell.create_layer_surface(
            &app.qh,
            surface,
            Layer::Overlay,
            Some("ferron-dock"),
            Some(output),
        );
        let visible = !settings.auto_hide;
        layer.set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        let surface_height = if visible {
            (HEIGHT as f32 * settings.scale()).round() as i32
                + (BOTTOM_GAP as f32 * settings.scale()).round() as i32
        } else {
            EDGE_REVEAL_HEIGHT
        };
        layer.set_margin(0, 0, 0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_size(0, surface_height as u32);
        layer.commit();
        Self {
            layer,
            viewport,
            fx,
            dirty: true,
            configured: false,
            layout: Layout::default(),
            pool: None,
            theme: None,
            scale: 1.,
            hover: None,
            menu: Menu::default(),
            highlighted: None,
            scroll: 0,
            lift: vec![],
            last: Instant::now(),
            settings,
            visible,
            pointer_inside: false,
            hide_at: None,
            output_width: 0,
            surface_width: 0,
            surface_height,
            blur_set: Vec::new(),
        }
    }

    pub fn set_settings(&mut self, settings: DockSettings) {
        if self.settings == settings {
            return;
        }
        self.settings = settings;
        self.visible = !settings.auto_hide || self.pointer_inside;
        self.hide_at = None;
        self.dirty = true;
    }

    pub fn pointer(&mut self, apps: &Apps, event: &PointerEvent) -> Option<Click> {
        let hit = self
            .visible
            .then(|| self.layout.hit(event.position.0, event.position.1))
            .flatten()
            .filter(|i| *i < apps.entries.len());
        let old = self.hover;
        let previous = self.highlighted;
        let (x, y) = (event.position.0 as i32, event.position.1 as i32);
        let over_menu = self.visible && y < self.layout.content_start && !self.menu.rows.is_empty();
        self.highlighted = if over_menu { self.menu.hit(x, y) } else { None };
        match event.kind {
            PointerEventKind::Leave { .. } => {
                self.pointer_inside = false;
                self.hover = None;
                self.hide_at = self.settings.auto_hide.then(|| Instant::now() + HIDE_DELAY);
            }
            PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                self.pointer_inside = true;
                self.hide_at = None;
                if self.settings.auto_hide && !self.visible {
                    self.visible = true;
                    self.dirty = true;
                }
                if !over_menu {
                    self.hover = hit;
                }
            }
            PointerEventKind::Axis { vertical, .. } if over_menu && self.menu.total > MAX_ROWS => {
                let delta = if vertical.value120 != 0 {
                    vertical.value120
                } else if vertical.discrete != 0 {
                    vertical.discrete
                } else {
                    vertical.absolute.round() as i32
                };
                self.scroll = self
                    .menu
                    .first
                    .saturating_add_signed(delta.signum() as isize)
                    .min(self.menu.total - MAX_ROWS);
                self.highlighted = None;
                self.dirty = true;
            }
            PointerEventKind::Press {
                button: button @ (BTN_LEFT | BTN_MIDDLE),
                ..
            } => {
                if let Some((id, control)) = self.highlighted {
                    let minimize = control && apps.can_minimize && !apps.minimized.contains(&id);
                    return Some(Click::Window(id, minimize));
                }
                return hit.map(|i| Click::Icon(i, button == BTN_MIDDLE));
            }
            _ => return None,
        }
        if self.hover != old {
            self.scroll = 0;
        }
        self.dirty |= self.hover != old || previous != self.highlighted;
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        apps: &mut Apps,
        shm: &Shm,
        compositor: &CompositorState,
        fonts: &mut Fonts,
        svgs: &mut SvgCache,
        output: i32,
        scale: f64,
        theme: ThemeKind,
    ) -> bool {
        if !self.configured || output <= 0 {
            return false;
        }
        let scale = if self.viewport.is_some() {
            scale.max(1.)
        } else {
            1.
        };
        let now = Instant::now();
        let mut hide_pending = false;
        if should_hide(
            self.settings.auto_hide,
            self.visible,
            self.pointer_inside,
            self.hide_at,
            now,
        ) {
            self.hide_at = None;
            self.visible = false;
            self.hover = None;
            self.dirty = true;
        } else {
            hide_pending = self.hide_at.is_some();
        }
        let size_factor = self.settings.scale();
        let mut layout = Layout::new(apps.entries.len(), output, size_factor);
        self.hover = self.hover.filter(|&i| i < layout.count && self.visible);
        let mut menu_changed = false;
        if self.dirty || self.output_width != output {
            let menu = self
                .hover
                .map(|i| Menu::new(apps, i, layout, self.scroll))
                .unwrap_or_default();
            menu_changed = self.menu != menu;
            self.menu = menu;
        }
        if !self.menu.rows.is_empty() {
            // Grow upward, leaving the dock and its exclusive zone stationary.
            let extra = self.menu.height() + 6 - layout.tip;
            layout.tip += extra;
            layout.content_start += extra;
            layout.height += extra;
        }
        let content_height = layout.height + (BOTTOM_GAP as f32 * size_factor).round() as i32;
        let surface_height = if self.visible {
            content_height
        } else {
            EDGE_REVEAL_HEIGHT
        };
        let surface_width = if self.visible { layout.width } else { 0 };
        let changed = self.layout != layout
            || self.scale != scale
            || self.output_width != output
            || self.surface_width != surface_width
            || self.surface_height != surface_height;
        let mut moving = false;
        self.lift.resize(layout.count, 0.);
        let amount = (now.duration_since(self.last).as_secs_f32().min(0.024) * 10.).min(1.);
        self.last = now;
        for (i, v) in self.lift.iter_mut().enumerate() {
            let target = match self.hover.map(|h| h.abs_diff(i)) {
                Some(0) => 1.,
                Some(1) => 0.26,
                _ => 0.,
            };
            if *v != target {
                *v += (target - *v).clamp(-amount, amount);
                moving |= *v != target;
                self.dirty = true;
            }
        }
        if !changed && !menu_changed && !self.dirty && self.theme == Some(theme) {
            return moving || hide_pending;
        }
        let (w, h) = (
            ((if self.visible { layout.width } else { output }) as f64 * scale).round() as i32,
            (surface_height as f64 * scale).round() as i32,
        );
        let need = (w * h * 4) as usize;
        if self
            .pool
            .as_ref()
            .is_none_or(|p| p.len() < need || p.len() > need * 5)
        {
            self.pool = SlotPool::new(need * 2, shm).ok();
        }
        let Some(pool) = self.pool.as_mut() else {
            return false;
        };
        let Ok((buffer, bytes)) = pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else {
            return false;
        };
        // SlotPool aligns ARGB buffers to four bytes.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast::<u32>(), bytes.len() / 4)
        };
        let mut cv = Canvas::with_scale(pixels, w, h, scale as f32);
        cv.clear(Color::TRANSPARENT);
        if self.visible {
            draw(
                &mut cv,
                fonts,
                svgs,
                apps,
                layout,
                &self.lift,
                &self.menu,
                self.highlighted,
                theme,
                scale as f32,
                size_factor,
            );
        }
        let surface = self.layer.wl_surface();
        if changed {
            self.layer.set_anchor(if self.visible {
                Anchor::BOTTOM
            } else {
                Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT
            });
            self.layer
                .set_size(surface_width as u32, surface_height as u32);
            self.layer.set_exclusive_zone(-1);
            if let Some(v) = &self.viewport {
                v.set_destination(
                    if self.visible { layout.width } else { output },
                    surface_height,
                );
            }
            self.surface_width = surface_width;
            self.surface_height = surface_height;
        }
        if changed || menu_changed || self.blur_set != cv.blur_rects {
            if let Ok(region) = Region::new(compositor) {
                if self.visible {
                    if !self.menu.rows.is_empty() {
                        // Include the gap to keep the menu open on the way up from the icon.
                        region.add(self.menu.left, 0, self.menu.width, layout.content_start + 1);
                    }
                    for r in &cv.blur_rects {
                        region.add(r.x, r.y, r.w, r.h);
                    }
                }
                region.add(
                    0,
                    (surface_height - EDGE_REVEAL_HEIGHT).max(0),
                    if self.visible { layout.width } else { output },
                    EDGE_REVEAL_HEIGHT.min(surface_height),
                );
                surface.set_input_region(Some(region.wl_region()));
                if let Some(fx) = &self.fx {
                    if cv.blur_rects.is_empty() {
                        fx.set_blur_region(None);
                    } else {
                        let blur = Region::new(compositor);
                        if let Ok(blur) = blur {
                            for r in &cv.blur_rects {
                                blur.add(r.x, r.y, r.w, r.h);
                            }
                            fx.set_blur_region(Some(blur.wl_region()));
                        }
                    }
                }
            }
            self.blur_set.clone_from(&cv.blur_rects);
        }
        surface.damage_buffer(0, 0, w, h);
        if buffer.attach_to(surface).is_ok() {
            self.layer.commit();
        }
        self.layout = layout;
        self.scale = scale;
        self.output_width = output;
        self.theme = Some(theme);
        self.dirty = false;
        moving || hide_pending
    }
}

fn should_hide(
    auto_hide: bool,
    visible: bool,
    pointer_inside: bool,
    deadline: Option<Instant>,
    now: Instant,
) -> bool {
    auto_hide && visible && !pointer_inside && deadline.is_some_and(|deadline| now >= deadline)
}

const GEAR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><g fill="none" stroke="black"><circle cx="24" cy="24" r="14" stroke-width="5"/><circle cx="24" cy="24" r="18" stroke-width="6" stroke-dasharray="5 4.425"/><circle cx="24" cy="24" r="6" stroke-width="3"/></g></svg>"#;

#[allow(clippy::too_many_arguments)]
fn draw(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    apps: &mut Apps,
    layout: Layout,
    lift: &[f32],
    menu: &Menu,
    highlighted: Option<(u64, bool)>,
    theme: ThemeKind,
    s: f32,
    size_factor: f32,
) {
    let px = |v: f32| (v * s).round() as i32;
    let scaled_px = |v: f32| px(v * size_factor);
    let dark = theme == ThemeKind::Black;
    let offset = px(layout.tip as f32);
    let top = offset + scaled_px(16.);
    let panel = Rect::new(
        0,
        top,
        px(layout.width as f32),
        px(layout.height as f32) - top,
    );
    cv.transparent_blur(
        panel,
        21. * size_factor * s,
        if dark {
            Color::rgba(18, 19, 26, 94)
        } else {
            Color::rgba(248, 249, 255, 98)
        },
    );
    cv.stroke_rounded_rect(
        panel,
        21. * size_factor * s,
        size_factor * s,
        Color::rgba(255, 255, 255, if dark { 67 } else { 150 }),
    );
    let ink = if dark {
        Color::WHITE
    } else {
        Color::rgb(32, 35, 48)
    };
    for (i, entry) in apps.entries.iter().take(layout.count).enumerate() {
        let step = layout.step as f32;
        let cx = px(layout.pad as f32 + step * (i as f32 + 0.5));
        let active = apps.focused.is_some_and(|id| entry.windows.contains(&id));
        let t = lift[i];
        let size = px((step * 0.79).min(46. * size_factor) + t * step * 0.13);
        let x = cx - size / 2;
        let y = offset + px((46. - t * 13.) * size_factor) - size / 2;
        let r = size as f32 * 0.235;
        if i == PINS.len() {
            cv.fill_rect(
                Rect::new(
                    cx - px(step / 2.),
                    offset + scaled_px(28.),
                    scaled_px(1.),
                    scaled_px(39.),
                ),
                Color::rgba(145, 148, 158, 154),
            );
        }
        let bounds = Rect::new(x, y, size, size);
        if i == 0 {
            cv.fill_rounded_rect(bounds, r, Color::rgb(234, 238, 249));
            let colors = [
                0xff5058, 0xffb127, 0x44c890, 0x4a94ff, 0x7c68ef, 0xe674d5, 0x33bed4, 0x2683df,
                0xfa7348,
            ];
            let cell = size as f32 / 4.;
            for (k, c) in colors.iter().enumerate() {
                let a = x + ((0.60 + (k % 3) as f32) * cell).round() as i32;
                let b = y + ((0.60 + (k / 3) as f32) * cell).round() as i32;
                let d = (cell * 0.8).round() as i32;
                cv.fill_rounded_rect(
                    Rect::new(a, b, d, d),
                    d as f32 * 0.29,
                    Color(0xff000000 | c),
                );
            }
        } else if entry.id == "ferron-settings-cpui" {
            cv.fill_rounded_rect(bounds, r, Color::rgb(199, 204, 216));
            settings::draw_tinted_svg(cv, svgs, GEAR, x, y, size, Color::rgb(67, 75, 91));
        } else if let Some(pixels) = apps.icons.get_or_load(&entry.id, size as u32, r) {
            cv.blit_premul(x, y, size, size, pixels);
        } else {
            cv.fill_rounded_rect(bounds, r, Color::rgb(68, 110, 182));
            let initial = entry
                .id
                .rsplit('.')
                .next()
                .unwrap_or("")
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            let font = (size / 2) as u16;
            let tw = fonts.measure_styled(true, font, &initial).0;
            fonts.draw_styled(
                cv,
                cx - tw / 2,
                y + size * 2 / 3,
                true,
                font,
                Color::WHITE,
                &initial,
            );
        }
        if !entry.windows.is_empty() {
            let d = scaled_px(4.).max(2);
            let w = if active { scaled_px(11.) } else { d };
            cv.fill_rounded_rect(
                Rect::new(cx - w / 2, offset + scaled_px(73.), w, d),
                d as f32 / 2.,
                ink,
            );
        }
    }
    if menu.rows.is_empty() {
        return;
    }
    let x = px(menu.left as f32);
    let w = px(menu.width as f32);
    let h = px(menu.height() as f32);
    let bounds = Rect::new(x, 0, w, h);
    cv.fill_rounded_rect(
        bounds,
        12. * s,
        if dark {
            Color::rgba(32, 33, 39, 247)
        } else {
            Color::rgba(251, 251, 253, 248)
        },
    );
    cv.stroke_rounded_rect(bounds, 12. * s, s, Color::rgba(160, 160, 167, 105));
    let font = px(13.) as u16;
    for (n, (id, title)) in menu.rows.iter().enumerate() {
        let y = px((4 + n as i32 * ROW) as f32);
        let cy = y + px(16.);
        let active = id.is_some() && highlighted.map(|v| v.0) == *id;
        if active {
            cv.fill_rounded_rect(
                Rect::new(x + px(4.), y, w - px(8.), px(32.)),
                8. * s,
                Color::rgb(42, 114, 221),
            );
        }
        let color = if active { Color::WHITE } else { ink };
        let mut text = title.clone();
        let controls = id.is_some() && apps.can_minimize;
        let limit = w - px(if controls { 60. } else { 30. });
        if fonts.measure(font, &text).0 > limit {
            let dots = fonts.measure(font, "…").0;
            while !text.is_empty() && fonts.measure(font, &text).0 + dots > limit {
                text.pop();
            }
            text.push('…');
        }
        if id.is_some() && *id == apps.focused {
            cv.fill_rounded_rect(
                Rect::new(x + px(8.), cy - px(2.), px(4.), px(4.)),
                2. * s,
                color,
            );
        }
        let left = if id.is_some() {
            x + px(18.)
        } else {
            x + (w - fonts.measure(font, &text).0) / 2
        };
        fonts.draw(cv, left, cy + px(5.), font, color, &text);
        if let Some(id) = id.filter(|_| controls) {
            let cx = x + w - px(20.);
            let hot = highlighted == Some((id, true));
            let minimized = apps.minimized.contains(&id);
            let bg = if hot && !minimized {
                Color::rgb(255, 191, 59)
            } else {
                Color::rgba(143, 148, 161, 84)
            };
            cv.fill_rounded_rect(
                Rect::new(cx - px(10.), cy - px(10.), px(20.), px(20.)),
                10. * s,
                bg,
            );
            if minimized {
                cv.stroke_rounded_rect(
                    Rect::new(cx - px(5.), cy - px(4.), px(10.), px(8.)),
                    2. * s,
                    s,
                    color,
                );
            } else {
                cv.fill_rounded_rect(
                    Rect::new(cx - px(5.), cy - px(1.), px(10.), px(2.)),
                    s,
                    if hot { Color::rgb(77, 51, 10) } else { color },
                );
            }
        }
    }
    if menu.total > MAX_ROWS {
        let unit = (h - px(16.)) as f32 / menu.total as f32;
        cv.fill_rounded_rect(
            Rect::new(
                x + w - px(4.),
                px(8.) + (unit * menu.first as f32) as i32,
                px(2.),
                (unit * MAX_ROWS as f32).round() as i32,
            ),
            s,
            Color::rgba(145, 150, 160, 190),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn groups_windows_and_cycles_focus() {
        let mut apps = Apps::default();
        apps.update(Windows {
            apps: vec![
                (8, "Code".into()),
                (11, "code".into()),
                (13, "other".into()),
            ],
            focused: Some(8),
            titles: HashMap::from([(8, "Editor".into())]),
            ..Default::default()
        });
        assert_eq!(apps.entries.len(), PINS.len() + 1);
        assert_eq!(apps.label(3, Some(8)), "Editor");
        assert_eq!(apps.selected(3), Some(8));
        assert_eq!(apps.target(3), Some(11));
        apps.focused = Some(11);
        assert_eq!(apps.target(3), Some(8));
        apps.update(Windows::default());
        assert_eq!(apps.entries.len(), PINS.len());
        assert_eq!(apps.target(3), None);
    }
    #[test]
    fn terminal_rows_target_individual_windows() {
        let mut apps = Apps::default();
        apps.update(Windows {
            apps: vec![(17, "Alacritty".into()), (42, "alacritty".into())],
            focused: Some(17),
            titles: HashMap::from([(17, "Codex".into()), (42, "btop".into())]),
            minimized: vec![42],
            can_minimize: true,
        });
        let layout = Layout::new(apps.entries.len(), 1920, 1.);
        let m = Menu::new(&apps, 4, layout, 0);
        assert_eq!(
            m.rows,
            vec![(Some(17), "Codex".into()), (Some(42), "btop".into())]
        );
        assert_eq!(m.hit(m.left + 20, 20), Some((17, false)));
        assert_eq!(m.hit(m.left + 20, 20 + ROW), Some((42, false)));
        assert_eq!(m.hit(m.left + m.width - 18, 20), Some((17, true)));
        assert_eq!(m.hit(m.left + 20, m.height() + 1), None);
    }

    #[test]
    fn long_lists_scroll_and_titles_do_not_identify_windows() {
        let mut apps = Apps::default();
        apps.update(Windows {
            apps: (1..=12).map(|id| (id, "Code".into())).collect(),
            titles: (1..=12).map(|id| (id, "Editor".into())).collect(),
            ..Default::default()
        });
        let layout = Layout::new(apps.entries.len(), 320, 1.);
        let m = Menu::new(&apps, 3, layout, 99);
        assert_eq!(m.rows.len(), MAX_ROWS);
        assert_eq!(m.hit(m.left + 10, m.height() - 12), Some((12, false)));
        assert!(m.left >= 0 && m.left + m.width <= layout.width);
    }

    #[test]
    fn hit_regions_fit_even_on_narrow_outputs() {
        for w in [320, 768, 1920] {
            let l = Layout::new(15, w, 1.0);
            assert!(l.width <= w);
            assert_eq!(l.hit(24., 8.), None);
            for i in 0..l.count {
                assert_eq!(
                    l.hit(
                        (PAD + l.step * i as i32 + l.step / 2) as f64,
                        46. + TIP as f64
                    ),
                    Some(i)
                );
            }
            assert_eq!(l.hit(l.width as f64 - 1., 50. + TIP as f64), None);
        }
    }

    #[test]
    fn dock_size_scales_layout_and_local_hit_targets() {
        let output = 1920;
        let small = Layout::new(6, output, 0.6);
        let normal = Layout::new(6, output, 1.0);
        let large = Layout::new(6, output, 1.4);
        assert!(small.width < normal.width && normal.width < large.width);
        assert!(small.height < normal.height && normal.height < large.height);

        let first_center = small.pad + small.step / 2;
        assert_eq!(
            small.hit(first_center as f64, small.content_start as f64),
            Some(0)
        );
        assert!(small.hit(-1., small.content_start as f64).is_none());
    }

    #[test]
    fn auto_hide_waits_until_pointer_leaves_and_delay_expires() {
        let now = Instant::now();
        let deadline = now + HIDE_DELAY;
        assert!(!should_hide(
            true,
            true,
            true,
            Some(deadline),
            now + HIDE_DELAY
        ));
        assert!(!should_hide(true, true, false, Some(deadline), now));
        assert!(should_hide(
            true,
            true,
            false,
            Some(deadline),
            now + HIDE_DELAY
        ));
        assert!(!should_hide(
            false,
            true,
            false,
            Some(deadline),
            now + HIDE_DELAY
        ));
    }
}
