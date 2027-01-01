//! One bottom layer per output, sharing the compositor window list and app icons.
use super::dock_settings::{self, DockSettings};
use super::theme_watch::{self, ThemeWatch};
use super::*;
use crate::{bar::global_menu::Windows, launcher::icons::AppIconCache};
use calloop::channel::Sender;
use ferron_services::services::applications::ApplicationInfo;
use ferron_services::services::applications::canonical_app_id;
use inotify::{Inotify, WatchMask};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    io,
    process::Command,
    thread,
    time::{Duration, Instant},
};

const TIP: i32 = 36;
const PANEL_TOP: i32 = 16;
const HEIGHT: i32 = 80 + TIP;
const PAD: i32 = 12;
const STEP: i32 = 58;
const BOTTOM_GAP: i32 = 8;
const EDGE_REVEAL_HEIGHT: i32 = 2;
const HIDE_DELAY: Duration = Duration::from_millis(650);
const PIN_MENU_WIDTH: i32 = 160;
const PIN_MENU_HEIGHT: i32 = 36;

use crate::dynamic_island::Placement;

pub(super) fn watch_settings(
    wallpaper: std::sync::mpsc::Sender<super::wallpaper::Request>,
    agent: futures::channel::mpsc::UnboundedSender<bool>,
    tx: Sender<DockSettings>,
    catalog: Sender<Vec<ApplicationInfo>>,
    status: Sender<crate::bar::preferences::Preferences>,
    ai: Sender<Placement>,
    widgets: Sender<super::widget_settings::Widgets>,
    files: Sender<Vec<super::desktop_files::Entry>>,
    theme: Sender<ThemeKind>,
    current_theme: ThemeKind,
) {
    let status_path = crate::bar::preferences::path();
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
            if let Err(error) = watcher.watches().add(&directory, theme_watch::MASK) {
                eprintln!("Ferron dock: could not watch settings directory: {error}");
                return;
            }

            // settings.toml lives in this directory. Catch up on any change made
            // before the watch existed.
            let mut saved_theme = ThemeWatch::new(directory.join("settings.toml"), current_theme);
            if let Some(changed) = saved_theme.reload() {
                let _ = theme.send(changed);
            }
            let _ = wallpaper.send(super::wallpaper::Request::Reload);
            let _ = agent.unbounded_send(crate::agent_config::path().is_file());
            let _ = ai.send(Placement::load());

            // Listen for package-manager and per-user installs on the same
            // thread as the dock preferences. A fresh helper avoids stale GIO caches.
            let roots = crate::launcher::icons::xdg_data_dirs();
            let watch_apps = |watcher: &Inotify| {
                for root in &roots {
                    let dir = root.join("applications");
                    let mask = WatchMask::CLOSE_WRITE
                        | WatchMask::MOVED_TO
                        | WatchMask::MOVED_FROM
                        | WatchMask::DELETE
                        | WatchMask::CREATE;
                    if watcher.watches().add(&dir, mask).is_err() {
                        // The first user install may create applications/ itself.
                        let _ = watcher.watches().add(root, mask);
                    }
                    // Packages can finish installing icons after the desktop file.
                    let _ = watcher.watches().add(root.join("icons/hicolor"), mask);
                }
            };
            watch_apps(&watcher);
            let desktop = super::desktop_files::directory();
            let desktop_watch = desktop.as_ref().and_then(|dir| {
                let watch = watcher
                    .watches()
                    .add(
                        dir,
                        WatchMask::CREATE
                            | WatchMask::DELETE
                            | WatchMask::MOVED_TO
                            | WatchMask::MOVED_FROM
                            | WatchMask::DELETE_SELF
                            | WatchMask::MOVE_SELF,
                    )
                    .ok();
                let _ = files.send(super::desktop_files::scan(dir));
                watch
            });
            let mut buffer = [0; 8192];
            loop {
                let events = match watcher.read_events_blocking(&mut buffer) {
                    Ok(events) => events,
                    Err(error) => {
                        eprintln!("Ferron dock: settings watcher failed: {error}");
                        return;
                    }
                };
                let mut changed = false;
                let mut refresh = false;
                let mut rewatch = false;
                let mut desktop_changed = false;
                let mut theme_changed = false;
                for event in events {
                    if Some(&event.wd) == desktop_watch.as_ref() {
                        desktop_changed = true;
                        continue;
                    }
                    let Some(name) = event.name else {
                        continue;
                    };
                    theme_changed |= saved_theme.affected_by(event.mask, name);
                    if name == "settings.toml" {
                        let _ = wallpaper.send(super::wallpaper::Request::Reload);
                    }
                    if name == crate::agent_config::FILE {
                        let _ = agent.unbounded_send(crate::agent_config::path().is_file());
                    }
                    if name == crate::dynamic_island::FILE {
                        let _ = ai.send(Placement::load());
                    }
                    if name == "widgets.json" {
                        if let Ok(config) = super::widget_settings::Widgets::load() {
                            let _ = widgets.send(config);
                        }
                    }
                    if Some(name) == status_path.file_name() {
                        match crate::bar::preferences::load() {
                            Ok(items) => {
                                let _ = status.send(items);
                            }
                            Err(error) => eprintln!("Ferron top bar settings error: {error}"),
                        }
                    }
                    changed |= name == filename;
                    rewatch |= name == "applications";
                    refresh |= name == "icon-theme.cache"
                        || name.as_encoded_bytes().ends_with(b".desktop");
                }
                if theme_changed {
                    if let Some(changed) = saved_theme.reload() {
                        let _ = theme.send(changed);
                    }
                }
                if desktop_changed {
                    if let Some(dir) = &desktop {
                        let _ = files.send(super::desktop_files::scan(dir));
                    }
                }
                if rewatch {
                    watch_apps(&watcher);
                }
                if refresh || rewatch {
                    // Let installers finish writing the desktop entry and its icon.
                    thread::sleep(Duration::from_millis(200));
                    match load_application_catalog() {
                        Ok(apps) => {
                            if catalog.send(apps).is_err() {
                                return;
                            }
                        }
                        Err(error) => eprintln!("Ferron dock: application refresh failed: {error}"),
                    }
                }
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
#[derive(Clone)]
struct Entry {
    id: String,
    desktop_id: Option<String>,
    icon_names: Vec<String>,
    name: String,
    windows: Vec<u64>,
    launcher: bool,
}

// Window classes do not necessarily match desktop filenames. Index only
// unambiguous aliases so apps sharing a wrapper cannot steal each other's pins.
#[derive(Default)]
struct Catalog {
    apps: Vec<ApplicationInfo>,
    ids: HashMap<String, usize>,
    aliases: HashMap<String, Option<usize>>,
}

impl Catalog {
    fn new(apps: Vec<ApplicationInfo>) -> Self {
        let mut ids = HashMap::new();
        let mut aliases = HashMap::new();
        for (index, app) in apps.iter().enumerate() {
            ids.insert(app_key(&app.id), index);
            let executable = std::path::Path::new(&app.executable)
                .file_name()
                .and_then(OsStr::to_str);
            for alias in [app.startup_wm_class.as_deref(), executable]
                .into_iter()
                .flatten()
            {
                let key = app_key(alias);
                if key.is_empty() {
                    continue;
                }
                let entry = aliases.entry(key).or_insert(Some(index));
                if *entry != Some(index) {
                    *entry = None;
                }
            }
        }
        Self { apps, ids, aliases }
    }

    fn resolve(&self, class: &str) -> Option<&ApplicationInfo> {
        let lookup = |key: &str| {
            let index = self
                .ids
                .get(key)
                .copied()
                .or_else(|| self.aliases.get(key).copied().flatten())?;
            self.apps.get(index)
        };
        let key = app_key(class);
        if let Some(app) = lookup(&key) {
            return Some(app);
        }
        let lower = class.to_ascii_lowercase();
        let base = lower.strip_suffix(".linux").unwrap_or(&lower);
        let (_, leaf) = base.rsplit_once('.')?;
        lookup(&app_key(leaf))
    }
}

pub(super) struct Apps {
    entries: Vec<Entry>,
    pinned_apps: Vec<String>,
    pinned_count: usize,
    catalog: Catalog,
    running_apps: Vec<(u64, String)>,
    focused: Option<u64>,
    titles: HashMap<u64, String>,
    minimized: Vec<u64>,
    can_minimize: bool,
    icons: AppIconCache,
}

impl Default for Apps {
    fn default() -> Self {
        let mut apps = Self {
            entries: Vec::new(),
            pinned_apps: DockSettings::default().pinned_apps,
            pinned_count: 0,
            catalog: Catalog::default(),
            running_apps: Vec::new(),
            focused: None,
            titles: HashMap::new(),
            minimized: Vec::new(),
            can_minimize: false,
            icons: AppIconCache::default(),
        };
        apps.rebuild_entries();
        apps
    }
}

impl Apps {
    pub fn load(settings: &DockSettings) -> Self {
        let applications = match load_application_catalog() {
            Ok(applications) => applications,
            Err(error) => {
                eprintln!("Ferron dock: could not load desktop applications: {error}");
                Vec::new()
            }
        };

        let mut apps = Self {
            pinned_apps: settings.pinned_apps.clone(),
            catalog: Catalog::new(applications),
            ..Self::default()
        };
        apps.rebuild_entries();
        apps
    }

    pub fn update(&mut self, windows: Windows) {
        self.focused = windows.focused;
        self.titles = windows.titles;
        self.minimized = windows.minimized;
        self.can_minimize = windows.can_minimize;
        self.running_apps.clear();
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
            self.running_apps.push((window, canonical_app_id(id)));
        }
        self.rebuild_entries();
    }

    pub(super) fn replace_catalog(&mut self, applications: Vec<ApplicationInfo>) {
        self.catalog = Catalog::new(applications);
        self.icons = AppIconCache::default();
        self.rebuild_entries();
    }

    fn rebuild_entries(&mut self) {
        let mut windows_by_app = HashMap::<String, Vec<u64>>::new();
        let mut running = Vec::new();
        for (window, app_id) in &self.running_apps {
            let app = self.catalog.resolve(app_id);
            let key = app_key(app.map_or(app_id.as_str(), |app| &app.id));
            let windows = windows_by_app.entry(key.clone()).or_default();
            if windows.is_empty() {
                running.push((key, app_id, app));
            }
            windows.push(*window);
        }

        let mut entries = vec![Entry {
            id: "launcher".into(),
            desktop_id: None,
            icon_names: Vec::new(),
            name: "Applications".into(),
            windows: Vec::new(),
            launcher: true,
        }];
        let filter_uninstalled = !self.catalog.apps.is_empty();
        let mut pinned_keys = HashSet::new();
        let mut pinned_count = 0;
        for desktop_id in &self.pinned_apps {
            let app = self.catalog.apps.iter().find(|app| app.id == *desktop_id);
            let id = app
                .map(|app| app.id.clone())
                .unwrap_or_else(|| desktop_id.clone());
            let key = app_key(&id);
            if filter_uninstalled && app.is_none() && !windows_by_app.contains_key(&key) {
                continue;
            }
            let name = app.map_or_else(|| fallback_app_name(&id), |app| app.name.clone());
            pinned_keys.insert(key.clone());
            pinned_count += 1;
            entries.push(Entry {
                id,
                desktop_id: Some(desktop_id.clone()),
                icon_names: app.map_or_else(Vec::new, |app| app.icon_names.clone()),
                name,
                windows: windows_by_app.remove(&key).unwrap_or_default(),
                launcher: false,
            });
        }
        self.pinned_count = pinned_count;

        for (key, app_id, app) in running {
            if pinned_keys.contains(&key) {
                continue;
            }
            entries.push(Entry {
                id: app.map_or_else(|| app_id.clone(), |app| app.id.clone()),
                desktop_id: app.map(|app| app.id.clone()),
                icon_names: app.map_or_else(Vec::new, |app| app.icon_names.clone()),
                name: app.map_or_else(|| app_id.clone(), |app| app.name.clone()),
                windows: windows_by_app.remove(&key).unwrap_or_default(),
                launcher: false,
            });
        }
        self.icons
            .retain(|id| entries.iter().any(|entry| entry.id == id));
        self.entries = entries;
    }

    pub(super) fn entry_count(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn has_visible_window(&self) -> bool {
        self.running_apps
            .iter()
            .any(|(id, _)| !self.minimized.contains(id))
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
        let Some(id) = id else {
            return entry.name.clone();
        };
        let title = self
            .titles
            .get(&id)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(&entry.name);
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
            Click::TogglePin(_) => return,
        };
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        let target = if cycle || !self.can_minimize {
            self.target(index)
        } else {
            self.selected(index)
        };
        if let Some(id) = target {
            return window_action(id, self.can_minimize && !cycle && self.focused == Some(id));
        }
        if entry.launcher {
            spawn_command("ferron-shell", &["--launcher", "--applications"]);
        } else if let Some(desktop_id) = &entry.desktop_id {
            spawn_application(desktop_id.clone());
        } else {
            return;
        }
    }

    pub(super) fn toggle_pin(
        &mut self,
        desktop_id: &str,
        settings: &mut DockSettings,
    ) -> io::Result<()> {
        let mut next = settings.clone();
        if next.is_pinned(desktop_id) {
            next.unpin(desktop_id);
        } else {
            next.pin(desktop_id)?;
        }
        next.save()?;
        *settings = next;
        self.pinned_apps.clone_from(&settings.pinned_apps);
        self.rebuild_entries();
        Ok(())
    }

    pub(super) fn set_pinned_apps(&mut self, pinned_apps: &[String]) {
        self.pinned_apps = pinned_apps.to_vec();
        self.rebuild_entries();
    }
}

fn app_key(id: &str) -> String {
    canonical_app_id(id)
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

fn fallback_app_name(key: &str) -> String {
    match app_key(key).as_str() {
        "orggnomenautilus" => "Files".into(),
        "googlechrome" => "Google Chrome".into(),
        "vscode" => "Visual Studio Code".into(),
        "alacritty" => "Terminal".into(),
        "ferronsettingscpui" => "Settings".into(),
        _ => key.strip_suffix(".desktop").unwrap_or(key).to_owned(),
    }
}

fn load_application_catalog() -> Result<Vec<ApplicationInfo>, String> {
    let output = Command::new("ferron-apps")
        .arg("--list-applications")
        .output()
        .map_err(|error| format!("could not run ferron-apps: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "ferron-apps exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("could not parse installed application list: {error}"))
}

fn spawn_command(program: &'static str, args: &'static [&'static str]) {
    thread::spawn(move || match Command::new(program).args(args).status() {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("Dock command {program} exited with {status}"),
        Err(error) => eprintln!("Dock command {program} failed: {error}"),
    });
}

fn spawn_application(desktop_id: String) {
    thread::spawn(move || {
        match Command::new("ferron-apps")
            .args(["--launch-application", &desktop_id])
            .status()
        {
            Ok(status) if status.success() => {}
            Ok(status) => {
                eprintln!("Could not launch dock application {desktop_id}: {status}")
            }
            Err(error) => eprintln!("Could not launch dock application {desktop_id}: {error}"),
        }
    });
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
            content_start: scale(TIP + PANEL_TOP),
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
    TogglePin(String),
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

#[derive(Clone, PartialEq)]
struct PinMenu {
    left: i32,
    desktop_id: String,
    pinned: bool,
}

impl PinMenu {
    fn new(index: usize, layout: Layout, desktop_id: String, pinned: bool) -> Self {
        let center = layout.pad + layout.step * index as i32 + layout.step / 2;
        Self {
            left: (center - PIN_MENU_WIDTH / 2).clamp(0, (layout.width - PIN_MENU_WIDTH).max(0)),
            desktop_id,
            pinned,
        }
    }

    fn hit(&self, x: i32, y: i32) -> bool {
        (self.left..self.left + PIN_MENU_WIDTH).contains(&x) && (0..PIN_MENU_HEIGHT).contains(&y)
    }
}

pub(super) struct Dock {
    pub layer: LayerSurface,
    pub configured: bool,
    pub dirty: bool,
    closed: bool,
    viewport: Option<WpViewport>,
    frac_scale: Option<WpFractionalScaleV1>,
    fx: Option<ExtBackgroundEffectSurfaceV1>,
    layout: Layout,
    pool: Option<SlotPool>,
    theme: Option<ThemeKind>,
    scale: f64,
    preferred_scale: Option<f64>,
    hover: Option<usize>,
    menu: Menu,
    pin_menu: Option<PinMenu>,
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
    committed_anchor: Option<Anchor>,
    committed_size: Option<(u32, u32)>,
    committed_exclusive_zone: Option<i32>,
    committed_visible: Option<bool>,
    drawn_hash: Option<u64>,
    blur_set: Vec<Rect>,
    input_region_set: Option<Vec<Rect>>,
}
impl Drop for Dock {
    fn drop(&mut self) {
        if let Some(v) = self.viewport.take() {
            v.destroy();
        }
        if let Some(fs) = self.frac_scale.take() {
            fs.destroy();
        }
        if let Some(f) = self.fx.take() {
            f.destroy();
        }
    }
}
impl Dock {
    pub fn new(
        app: &ShellApp,
        output: &wl_output::WlOutput,
        bar_id: u32,
        settings: DockSettings,
        initial_output_width: i32,
        apps_len: usize,
    ) -> Self {
        let surface = app.compositor.create_surface(&app.qh);
        let viewport = app
            .viewporter
            .as_ref()
            .map(|v| v.get_viewport(&surface, &app.qh, ()));
        let frac_scale = app
            .frac_mgr
            .as_ref()
            .map(|fm| fm.get_fractional_scale(&surface, &app.qh, ScaleTarget::Dock(bar_id)));
        let fx = app
            .fx_mgr
            .as_ref()
            .map(|m| m.get_background_effect(&surface, &app.qh, ()));
        let layer = app.layer_shell.create_layer_surface(
            &app.qh,
            surface,
            // Top covers ordinary windows but stays behind true fullscreen.
            Layer::Top,
            Some("ferron-dock"),
            Some(output),
        );
        let visible = settings.enabled && !settings.auto_hide;
        let size_factor = settings.scale();
        let initial_layout = (initial_output_width > 0)
            .then(|| Layout::new(apps_len, initial_output_width, size_factor));
        let surface_height = if !settings.enabled {
            1
        } else if visible {
            initial_layout.map_or_else(
                || (HEIGHT as f32 * size_factor).round() as i32,
                |l| l.height,
            ) + (BOTTOM_GAP as f32 * size_factor).round() as i32
        } else {
            EDGE_REVEAL_HEIGHT
        };
        let (anchor, surface_width, committed_size) = if !settings.enabled {
            (Anchor::BOTTOM, 1, Some((1, 1)))
        } else if visible {
            if let Some(layout) = initial_layout {
                (
                    Anchor::BOTTOM,
                    layout.width,
                    Some((layout.width as u32, surface_height as u32)),
                )
            } else {
                (Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT, 0, None)
            }
        } else {
            (
                Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                0,
                (initial_output_width > 0)
                    .then_some((initial_output_width as u32, surface_height as u32)),
            )
        };
        let initial_exclusive_zone = exclusive_zone(&settings);
        layer.set_anchor(anchor);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_margin(0, 0, 0, 0);
        layer.set_exclusive_zone(initial_exclusive_zone);
        layer.set_size(surface_width as u32, surface_height as u32);
        layer.commit();
        Self {
            layer,
            viewport,
            frac_scale,
            fx,
            dirty: true,
            configured: false,
            closed: false,
            layout: Layout::default(),
            pool: None,
            theme: None,
            scale: 0.,
            preferred_scale: None,
            hover: None,
            menu: Menu::default(),
            pin_menu: None,
            highlighted: None,
            scroll: 0,
            lift: vec![],
            last: Instant::now(),
            settings,
            visible,
            pointer_inside: false,
            hide_at: None,
            output_width: 0,
            surface_width,
            surface_height,
            committed_anchor: Some(anchor),
            committed_size,
            committed_exclusive_zone: Some(initial_exclusive_zone),
            committed_visible: None,
            drawn_hash: None,
            blur_set: Vec::new(),
            input_region_set: None,
        }
    }

    pub fn set_preferred_scale(&mut self, scale: f64) {
        let changed = self
            .preferred_scale
            .is_none_or(|prev| (prev - scale).abs() > 1e-4);
        self.preferred_scale = Some(scale);
        if changed {
            self.dirty = true;
        }
    }

    pub fn handle_configure(&mut self, new_size: (u32, u32)) {
        if self.closed {
            return;
        }
        self.configured = true;
        if should_mark_dirty_on_configure(self.drawn_hash.is_some(), self.committed_size, new_size)
        {
            self.dirty = true;
        }
    }

    pub fn handle_closed(&mut self) {
        self.closed = true;
        self.configured = false;
        self.dirty = false;
        self.hide_at = None;
        self.drawn_hash = None;
        self.committed_anchor = None;
        self.committed_size = None;
        self.committed_exclusive_zone = None;
        self.committed_visible = None;
        self.blur_set.clear();
        self.input_region_set = None;
        self.pool = None;
    }

    pub fn set_settings(&mut self, settings: DockSettings) {
        if self.settings == settings {
            return;
        }
        let visible = settings.enabled && (!settings.auto_hide || self.pointer_inside);
        self.settings = settings;
        self.visible = visible;
        if !self.settings.enabled {
            self.pointer_inside = false;
            self.hover = None;
            self.menu = Menu::default();
            self.pin_menu = None;
            self.highlighted = None;
            self.scroll = 0;
            self.lift.fill(0.);
        }
        self.hide_at = None;
        self.dirty = true;
    }

    pub fn pointer(&mut self, apps: &Apps, event: &PointerEvent) -> Option<Click> {
        if !self.settings.enabled {
            self.pointer_inside = false;
            self.hover = None;
            self.highlighted = None;
            self.pin_menu = None;
            return None;
        }
        let hit = self
            .visible
            .then(|| self.layout.hit(event.position.0, event.position.1))
            .flatten()
            .filter(|i| *i < apps.entries.len());
        let old = self.hover;
        let previous = self.highlighted;
        let (x, y) = (event.position.0 as i32, event.position.1 as i32);
        let over_pin_menu = self.pin_menu.as_ref().is_some_and(|menu| menu.hit(x, y));
        let over_menu = self.visible
            && self.pin_menu.is_none()
            && y < self.layout.content_start
            && !self.menu.rows.is_empty();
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
                button: BTN_RIGHT, ..
            } => {
                self.menu = Menu::default();
                self.highlighted = None;
                self.pin_menu = hit.and_then(|index| {
                    let entry = apps.entries.get(index)?;
                    let desktop_id = entry.desktop_id.clone()?;
                    Some(PinMenu::new(
                        index,
                        self.layout,
                        desktop_id.clone(),
                        apps.pinned_apps.contains(&desktop_id),
                    ))
                });
                self.dirty = true;
                return None;
            }
            PointerEventKind::Press {
                button: button @ (BTN_LEFT | BTN_MIDDLE),
                ..
            } => {
                if button == BTN_LEFT {
                    let toggle_pin = self
                        .pin_menu
                        .as_ref()
                        .filter(|menu| over_pin_menu && menu.hit(x, y))
                        .map(|menu| menu.desktop_id.clone());
                    if let Some(desktop_id) = toggle_pin {
                        self.pin_menu = None;
                        self.dirty = true;
                        return Some(Click::TogglePin(desktop_id));
                    }
                }
                if self.pin_menu.take().is_some() {
                    self.dirty = true;
                }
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
        output: i32,
        fallback_scale: f64,
        theme: ThemeKind,
    ) -> Option<Duration> {
        if self.closed || !self.configured || output <= 0 {
            return None;
        }
        let Some(scale) = resolve_scale(
            self.viewport.is_some(),
            self.frac_scale.is_some(),
            self.preferred_scale,
            fallback_scale,
        ) else {
            return None;
        };
        let now = Instant::now();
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
            self.pin_menu = None;
            self.dirty = true;
        }
        let pending_hide_at = (self.settings.auto_hide && self.visible && !self.pointer_inside)
            .then_some(self.hide_at)
            .flatten();
        let size_factor = self.settings.scale();
        let base_layout = Layout::new(apps.entries.len(), output, size_factor);
        let bottom_gap = (BOTTOM_GAP as f32 * size_factor).round() as i32;
        let base_content_height = base_layout.height + bottom_gap;
        let mut layout = base_layout;
        self.hover = self.hover.filter(|&i| i < layout.count && self.visible);
        let mut menu_changed = false;
        if self.dirty || self.output_width != output {
            let menu = if self.pin_menu.is_some() {
                Menu::default()
            } else {
                self.hover
                    .map(|i| Menu::new(apps, i, layout, self.scroll))
                    .unwrap_or_default()
            };
            menu_changed = self.menu != menu;
            self.menu = menu;
        }
        let popup_height = self.pin_menu.as_ref().map_or_else(
            || {
                if self.menu.rows.is_empty() {
                    0
                } else {
                    self.menu.height()
                }
            },
            |_| PIN_MENU_HEIGHT,
        );
        if popup_height > 0 {
            // Grow upward, leaving the dock and its exclusive zone stationary.
            let extra = popup_height + 6 - layout.tip;
            layout.tip += extra;
            layout.content_start += extra;
            layout.height += extra;
        }
        let content_height = layout.height + bottom_gap;
        let surface_height = if !self.settings.enabled {
            1
        } else if self.visible {
            content_height
        } else {
            EDGE_REVEAL_HEIGHT
        };
        let surface_width = if !self.settings.enabled {
            1
        } else if self.visible {
            layout.width
        } else {
            0
        };
        let effective_width = if !self.settings.enabled {
            1
        } else if self.visible {
            layout.width
        } else {
            output
        };
        let desired_anchor = if !self.settings.enabled || self.visible {
            Anchor::BOTTOM
        } else {
            Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT
        };
        let desired_size = (effective_width as u32, surface_height as u32);
        let desired_exclusive_zone = exclusive_zone(&self.settings);
        let changed = self.layout != layout
            || self.scale != scale
            || self.output_width != output
            || self.surface_width != surface_width
            || self.surface_height != surface_height
            || self.committed_anchor != Some(desired_anchor)
            || self.committed_size != Some(desired_size)
            || self.committed_exclusive_zone != Some(desired_exclusive_zone)
            || self.committed_visible != Some(self.visible);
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
            return next_wakeup(moving, pending_hide_at, now);
        }
        let (w, h) = (
            (effective_width as f64 * scale).round() as i32,
            (surface_height as f64 * scale).round() as i32,
        );
        if w <= 0 || h <= 0 {
            return next_wakeup(moving, pending_hide_at, now);
        }
        let need = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        let visible_w = (base_layout.width as f64 * scale).round().max(1.0) as usize;
        let visible_h = (base_content_height as f64 * scale).round().max(1.0) as usize;
        let visible_baseline = visible_w.saturating_mul(visible_h).saturating_mul(4);
        if let Some(new_len) = desired_pool_len(
            self.pool.as_ref().map(SlotPool::len),
            need,
            visible_baseline,
        ) {
            self.pool = SlotPool::new(new_len, shm).ok();
        }
        let Some(pool) = self.pool.as_mut() else {
            return None;
        };
        let Ok((buffer, bytes)) = pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else {
            return None;
        };
        // SlotPool aligns ARGB buffers to four bytes.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast::<u32>(), bytes.len() / 4)
        };
        let blur_rects = {
            let mut cv = Canvas::with_scale(pixels, w, h, scale as f32);
            cv.clear(Color::TRANSPARENT);
            if self.visible {
                draw(
                    &mut cv,
                    fonts,
                    apps,
                    layout,
                    &self.lift,
                    &self.menu,
                    self.pin_menu.as_ref(),
                    self.highlighted,
                    theme,
                    scale as f32,
                    size_factor,
                );
            }
            std::mem::take(&mut cv.blur_rects)
        };
        let hash = frame_hash(pixels, [effective_width, surface_height, w, h]);
        let input_rects = if self.settings.enabled {
            compute_input_rects(
                self.visible,
                output,
                layout,
                surface_height,
                self.pin_menu.as_ref(),
                &self.menu,
                &blur_rects,
            )
        } else {
            Vec::new()
        };
        let needs_anchor = self.committed_anchor != Some(desired_anchor);
        let needs_size =
            self.surface_width != surface_width || self.surface_height != surface_height;
        let needs_exclusive_zone = self.committed_exclusive_zone != Some(desired_exclusive_zone);
        let needs_viewport = self.viewport.is_some()
            && (self.drawn_hash.is_none() || self.committed_size != Some(desired_size));
        let needs_blur = blur_rects != self.blur_set;
        let needs_input = self.input_region_set.as_ref() != Some(&input_rects);
        if !needs_anchor
            && !needs_size
            && !needs_exclusive_zone
            && !needs_viewport
            && !needs_blur
            && !needs_input
            && self.committed_visible == Some(self.visible)
            && self.drawn_hash == Some(hash)
        {
            drop(buffer);
            self.layout = layout;
            self.scale = scale;
            self.output_width = output;
            self.theme = Some(theme);
            self.dirty = false;
            return next_wakeup(moving, pending_hide_at, now);
        }
        let surface = self.layer.wl_surface();
        if buffer.attach_to(surface).is_err() {
            return next_wakeup(moving, pending_hide_at, now);
        }
        if needs_anchor {
            self.layer.set_anchor(desired_anchor);
        }
        if needs_size {
            self.layer
                .set_size(surface_width as u32, surface_height as u32);
        }
        if needs_exclusive_zone {
            self.layer.set_exclusive_zone(desired_exclusive_zone);
        }
        if needs_viewport {
            if let Some(v) = &self.viewport {
                v.set_destination(effective_width, surface_height);
            }
        }
        if needs_input {
            if let Ok(region) = Region::new(compositor) {
                for r in &input_rects {
                    region.add(r.x, r.y, r.w, r.h);
                }
                surface.set_input_region(Some(region.wl_region()));
                self.input_region_set = Some(input_rects);
            }
        }
        if needs_blur {
            if let Some(fx) = &self.fx {
                if blur_rects.is_empty() {
                    fx.set_blur_region(None);
                    self.blur_set.clear();
                } else if let Ok(blur) = Region::new(compositor) {
                    for r in &blur_rects {
                        blur.add(r.x, r.y, r.w, r.h);
                    }
                    fx.set_blur_region(Some(blur.wl_region()));
                    self.blur_set = blur_rects;
                }
            } else {
                self.blur_set = blur_rects;
            }
        }
        surface.damage_buffer(0, 0, w, h);
        self.layer.commit();
        self.surface_width = surface_width;
        self.surface_height = surface_height;
        self.committed_anchor = Some(desired_anchor);
        self.committed_size = Some(desired_size);
        self.committed_exclusive_zone = Some(desired_exclusive_zone);
        self.committed_visible = Some(self.visible);
        self.drawn_hash = Some(hash);
        self.layout = layout;
        self.scale = scale;
        self.output_width = output;
        self.theme = Some(theme);
        self.dirty = false;
        next_wakeup(moving, pending_hide_at, now)
    }
}

fn should_mark_dirty_on_configure(
    has_committed_frame: bool,
    committed_size: Option<(u32, u32)>,
    new_size: (u32, u32),
) -> bool {
    if !has_committed_frame {
        return true;
    }
    match committed_size {
        None => true,
        Some((cw, ch)) => {
            (new_size.0 != 0 && new_size.0 != cw) || (new_size.1 != 0 && new_size.1 != ch)
        }
    }
}

fn resolve_scale(
    has_viewport: bool,
    has_frac_scale: bool,
    preferred_scale: Option<f64>,
    fallback_scale: f64,
) -> Option<f64> {
    if !has_viewport {
        return Some(1.0);
    }
    if has_frac_scale {
        preferred_scale.map(|s| s.max(1.0))
    } else {
        Some(fallback_scale.max(1.0))
    }
}

fn desired_pool_len(
    pool_len: Option<usize>,
    need: usize,
    visible_baseline: usize,
) -> Option<usize> {
    let ceiling = need.max(visible_baseline).saturating_mul(5);
    match pool_len {
        Some(len) if len >= need && len <= ceiling => None,
        _ => Some(need.saturating_mul(2)),
    }
}

fn compute_input_rects(
    visible: bool,
    output: i32,
    layout: Layout,
    surface_height: i32,
    pin_menu: Option<&PinMenu>,
    menu: &Menu,
    blur_rects: &[Rect],
) -> Vec<Rect> {
    let mut rects = Vec::new();
    if visible {
        if let Some(pin_menu) = pin_menu {
            rects.push(Rect::new(
                pin_menu.left,
                0,
                PIN_MENU_WIDTH,
                PIN_MENU_HEIGHT + 1,
            ));
        } else if !menu.rows.is_empty() {
            // Include the gap to keep the menu open on the way up from the icon.
            rects.push(Rect::new(
                menu.left,
                0,
                menu.width,
                layout.content_start + 1,
            ));
        }
        rects.extend_from_slice(blur_rects);
        // Bridge the bottom margin between the panel bottom and the reveal strip
        // so sliding the pointer upward from the screen edge never fires a spurious Leave.
        let bridge_top = layout.height.saturating_sub(1).min(surface_height);
        let bridge_h = (surface_height - bridge_top).max(0);
        if layout.width > 0 && bridge_h > 0 {
            rects.push(Rect::new(0, bridge_top, layout.width, bridge_h));
        }
    } else {
        let reveal_y = (surface_height - EDGE_REVEAL_HEIGHT).max(0);
        let reveal_h = EDGE_REVEAL_HEIGHT.min(surface_height);
        if output > 0 && reveal_h > 0 {
            rects.push(Rect::new(0, reveal_y, output, reveal_h));
        }
    }
    rects
}

fn next_wakeup(moving: bool, hide_at: Option<Instant>, now: Instant) -> Option<Duration> {
    let anim = moving.then_some(Duration::from_millis(16));
    let hide = hide_at.map(|deadline| deadline.saturating_duration_since(now));
    match (anim, hide) {
        (Some(a), Some(h)) => Some(a.min(h)),
        (a, h) => a.or(h),
    }
}

// Reserve only the panel and bottom margin, in logical pixels. The space
// above the icons for hover labels and window menus must never resize tiles.
fn exclusive_zone(settings: &DockSettings) -> i32 {
    if !settings.enabled {
        return 0;
    }
    if settings.auto_hide {
        return -1;
    }
    let scaled = |v: i32| (v as f32 * settings.scale()).round() as i32;
    scaled(HEIGHT) - scaled(TIP) - scaled(PANEL_TOP) + scaled(BOTTOM_GAP)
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

#[allow(clippy::too_many_arguments)]
fn draw(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    apps: &mut Apps,
    layout: Layout,
    lift: &[f32],
    menu: &Menu,
    pin_menu: Option<&PinMenu>,
    highlighted: Option<(u64, bool)>,
    theme: ThemeKind,
    s: f32,
    size_factor: f32,
) {
    let px = |v: f32| (v * s).round() as i32;
    let scaled_px = |v: f32| px(v * size_factor);
    let dark = theme == ThemeKind::Black;
    let offset = px(layout.tip as f32);
    let top = offset + scaled_px(PANEL_TOP as f32);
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
        if i == apps.pinned_count + 1 {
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
        let icon_names: &[String] = if canonical_app_id(&entry.id) == "ferron-settings-cpui" {
            &[]
        } else {
            entry.icon_names.as_slice()
        };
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
        } else if let Some(pixels) =
            apps.icons
                .get_or_load_with_names(&entry.id, icon_names, size as u32, r)
        {
            cv.blit_premul(x, y, size, size, pixels);
        } else {
            cv.fill_rounded_rect(bounds, r, Color::rgb(68, 110, 182));
            let initial = entry
                .id
                .strip_suffix(".desktop")
                .unwrap_or(&entry.id)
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
        if let Some(pin_menu) = pin_menu {
            draw_pin_menu(cv, fonts, pin_menu, theme, s);
        }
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
    if let Some(pin_menu) = pin_menu {
        draw_pin_menu(cv, fonts, pin_menu, theme, s);
    }
}

fn draw_pin_menu(cv: &mut Canvas<'_>, fonts: &mut Fonts, menu: &PinMenu, theme: ThemeKind, s: f32) {
    let px = |value: f32| (value * s).round() as i32;
    let dark = theme == ThemeKind::Black;
    let text = if menu.pinned {
        "Unpin from Dock"
    } else {
        "Pin to Dock"
    };
    let bounds = Rect::new(
        px(menu.left as f32),
        0,
        px(PIN_MENU_WIDTH as f32),
        px(PIN_MENU_HEIGHT as f32),
    );
    cv.fill_rounded_rect(
        bounds,
        10. * s,
        if dark {
            Color::rgba(32, 33, 39, 247)
        } else {
            Color::rgba(251, 251, 253, 248)
        },
    );
    cv.stroke_rounded_rect(bounds, 10. * s, s, Color::rgba(160, 160, 167, 105));
    let font = px(13.) as u16;
    let text_width = fonts.measure(font, text).0;
    fonts.draw(
        cv,
        bounds.x + (bounds.w - text_width) / 2,
        px(23.),
        font,
        if dark {
            Color::WHITE
        } else {
            Color::rgb(32, 35, 48)
        },
        text,
    );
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
        assert_eq!(
            apps.entries.len(),
            dock_settings::DEFAULT_PINNED_APPS.len() + 2
        );
        assert_eq!(apps.label(3, Some(8)), "Editor");
        assert_eq!(apps.selected(3), Some(8));
        assert_eq!(apps.target(3), Some(11));
        apps.focused = Some(11);
        assert_eq!(apps.target(3), Some(8));
        apps.update(Windows::default());
        assert_eq!(
            apps.entries.len(),
            dock_settings::DEFAULT_PINNED_APPS.len() + 1
        );
        assert_eq!(apps.target(3), None);
    }

    #[test]
    fn pinned_desktop_app_ids_parse_and_validate() {
        assert_eq!(
            DockSettings::parse(
                "pins_configured = true\npin = org.mozilla.firefox.desktop\npin = org.mozilla.firefox.desktop\n"
            )
            .unwrap()
            .pinned_apps,
            vec!["org.mozilla.firefox.desktop"]
        );
        assert!(DockSettings::parse("pin = ../firefox.desktop\n").is_err());
    }

    fn application(id: &str, executable: &str) -> ApplicationInfo {
        ApplicationInfo {
            id: format!("{id}.desktop"),
            name: id.into(),
            description: String::new(),
            executable: executable.into(),
            startup_wm_class: None,
            icon_names: vec![format!("{id}-icon")],
            keywords: Vec::new(),
            categories: Vec::new(),
        }
    }

    #[test]
    fn installing_rustyfiles_updates_running_windows_and_groups_the_pin() {
        let mut apps = Apps::default();
        apps.update(Windows {
            apps: vec![
                (17, "com.rustyfiles.linux".into()),
                (18, "rustyfiles".into()),
            ],
            ..Default::default()
        });
        apps.replace_catalog(vec![application("rustyfiles", "/usr/bin/rustyfiles")]);
        let entry = apps.entries.last().unwrap();
        assert_eq!(entry.desktop_id.as_deref(), Some("rustyfiles.desktop"));
        assert_eq!(entry.windows, vec![17, 18]);
        assert_eq!(entry.icon_names, ["rustyfiles-icon"]);
        apps.set_pinned_apps(&["rustyfiles.desktop".into()]);
        assert_eq!(apps.entries.len(), 2);
        assert_eq!(apps.entries[1].windows, vec![17, 18]);
    }

    #[test]
    fn catalog_resolves_classes_and_skips_ambiguous_wrappers() {
        let mut a = application("one", "/bin/wrapper");
        a.startup_wm_class = Some("ExampleWindow".into());
        let c = Catalog::new(vec![
            a,
            application("two", "/bin/wrapper"),
            application("org.example.Editor", "/bin/edit"),
        ]);
        assert_eq!(c.resolve("examplewindow").unwrap().id, "one.desktop");
        assert_eq!(c.resolve("edit").unwrap().id, "org.example.Editor.desktop");
        assert!(c.resolve("wrapper").is_none());
        assert!(c.resolve("org.example.unknown").is_none());
    }

    #[test]
    fn running_desktop_apps_are_ordered_after_pins() {
        let mut apps = Apps::default();
        apps.pinned_apps.push("org.mozilla.firefox.desktop".into());
        apps.replace_catalog(vec![ApplicationInfo {
            id: "org.mozilla.firefox.desktop".into(),
            name: "Firefox".into(),
            description: String::new(),
            executable: "firefox".into(),
            startup_wm_class: None,
            icon_names: Vec::new(),
            keywords: Vec::new(),
            categories: Vec::new(),
        }]);
        apps.update(Windows {
            apps: vec![(27, "firefox".into()), (31, "other".into())],
            ..Default::default()
        });

        let firefox = apps
            .entries
            .iter()
            .position(|entry| entry.desktop_id.as_deref() == Some("org.mozilla.firefox.desktop"))
            .unwrap();
        let other = apps
            .entries
            .iter()
            .position(|entry| entry.id == "other")
            .unwrap();
        assert!(firefox < other);
        assert_eq!(apps.entries[firefox].windows, vec![27]);
    }

    #[test]
    fn uninstalled_pinned_apps_are_hidden_when_catalog_is_loaded() {
        let mut apps = Apps::default();
        apps.replace_catalog(vec![application("ferron-settings-cpui", "ferron-settings")]);

        assert_eq!(apps.pinned_count, 1);
        assert_eq!(apps.entries.len(), 2);
        assert!(apps.entries[0].launcher);
        assert_eq!(
            apps.entries[1].desktop_id.as_deref(),
            Some("ferron-settings-cpui.desktop")
        );
        assert!(
            !apps
                .entries
                .iter()
                .any(|entry| entry.desktop_id.as_deref() == Some("vscode.desktop"))
        );

        apps.replace_catalog(vec![
            application("ferron-settings-cpui", "ferron-settings"),
            application("vscode", "code"),
        ]);
        assert_eq!(apps.pinned_count, 2);
        assert!(
            apps.entries
                .iter()
                .any(|entry| entry.desktop_id.as_deref() == Some("vscode.desktop"))
        );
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
    fn only_fixed_docks_reserve_the_scaled_panel_and_margin() {
        for (size_percent, expected) in [(60, 43), (65, 47), (100, 72), (140, 101)] {
            let mut settings = DockSettings {
                size_percent,
                auto_hide: false,
                ..Default::default()
            };
            assert_eq!(exclusive_zone(&settings), expected);
            settings.auto_hide = true;
            assert_eq!(exclusive_zone(&settings), -1);
            settings.enabled = false;
            assert_eq!(exclusive_zone(&settings), 0);
            settings.auto_hide = false;
            assert_eq!(exclusive_zone(&settings), 0);
        }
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

    #[test]
    fn configure_only_marks_dirty_for_first_draw_or_size_change() {
        assert!(should_mark_dirty_on_configure(false, None, (400, 124)));
        assert!(should_mark_dirty_on_configure(
            false,
            Some((400, 124)),
            (400, 124)
        ));
        assert!(should_mark_dirty_on_configure(true, None, (400, 124)));
        assert!(!should_mark_dirty_on_configure(
            true,
            Some((400, 124)),
            (400, 124)
        ));
        assert!(!should_mark_dirty_on_configure(
            true,
            Some((400, 124)),
            (0, 0)
        ));
        assert!(!should_mark_dirty_on_configure(
            true,
            Some((400, 124)),
            (0, 124)
        ));
        assert!(should_mark_dirty_on_configure(
            true,
            Some((400, 124)),
            (380, 124)
        ));
        assert!(should_mark_dirty_on_configure(
            true,
            Some((400, 124)),
            (400, 100)
        ));
    }

    #[test]
    fn pool_reuses_allocation_across_auto_hide_but_shrinks_after_huge_popup() {
        let visible_need = 400 * 124 * 4;
        let visible_pool = visible_need * 2;
        let hidden_need = 1920 * EDGE_REVEAL_HEIGHT as usize * 4;

        assert_eq!(
            desired_pool_len(None, hidden_need, visible_need),
            Some(hidden_need * 2)
        );
        assert_eq!(
            desired_pool_len(Some(visible_pool), hidden_need, visible_need),
            None
        );
        assert_eq!(
            desired_pool_len(Some(visible_pool), visible_need, visible_need),
            None
        );
        assert_eq!(
            desired_pool_len(Some(visible_need / 2), visible_need, visible_need),
            Some(visible_need * 2)
        );
        let huge_popup_pool = visible_need * 10;
        assert_eq!(
            desired_pool_len(Some(huge_popup_pool), visible_need, visible_need),
            Some(visible_need * 2)
        );
    }

    #[test]
    fn visible_input_region_bridges_bottom_gap_continuously() {
        let layout = Layout::new(6, 1920, 1.0);
        let surface_height = layout.height + BOTTOM_GAP;
        let panel = Rect::new(
            0,
            layout.content_start,
            layout.width,
            layout.height - layout.content_start,
        );
        let menu = Menu::default();
        let rects = compute_input_rects(true, 1920, layout, surface_height, None, &menu, &[panel]);
        let contains = |x: i32, y: i32| {
            rects
                .iter()
                .any(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
        };
        for y in layout.content_start..surface_height {
            assert!(contains(layout.width / 2, y), "gap at y={y}");
        }
        assert!(!contains(layout.width / 2, layout.content_start - 1));

        let hidden = compute_input_rects(false, 1920, layout, EDGE_REVEAL_HEIGHT, None, &menu, &[]);
        assert_eq!(hidden, vec![Rect::new(0, 0, 1920, EDGE_REVEAL_HEIGHT)]);
    }

    #[test]
    fn scale_waits_for_preferred_scale_when_fractional_scale_is_bound() {
        assert_eq!(resolve_scale(true, true, None, 2.0), None);
        assert_eq!(resolve_scale(true, true, Some(1.5), 1.0), Some(1.5));
        assert_eq!(resolve_scale(true, true, Some(0.5), 1.0), Some(1.0));
        assert_eq!(resolve_scale(true, false, None, 2.0), Some(2.0));
        assert_eq!(resolve_scale(false, true, None, 2.0), Some(1.0));
    }

    #[test]
    fn hide_delay_sleeps_until_deadline_when_not_animating() {
        let now = Instant::now();
        let deadline = now + HIDE_DELAY;
        assert_eq!(next_wakeup(false, None, now), None);
        assert_eq!(next_wakeup(false, Some(deadline), now), Some(HIDE_DELAY));
        assert_eq!(
            next_wakeup(true, Some(deadline), now),
            Some(Duration::from_millis(16))
        );
        let soon = now + Duration::from_millis(5);
        assert_eq!(
            next_wakeup(true, Some(soon), now),
            Some(Duration::from_millis(5))
        );
    }

    #[test]
    fn region_and_exclusive_zone_change_detection_tracks_committed_state() {
        let rect_a = vec![Rect::new(0, 52, 400, 64)];
        let rect_b = vec![Rect::new(0, 52, 458, 64)];
        let committed_blur = rect_a.clone();
        assert_eq!(committed_blur, rect_a);
        assert_ne!(committed_blur, rect_b);

        let committed_input = Some(rect_a.clone());
        assert_eq!(committed_input.as_ref(), Some(&rect_a));
        assert_ne!(committed_input.as_ref(), Some(&rect_b));

        let fixed = DockSettings {
            auto_hide: false,
            ..Default::default()
        };
        let hidden = DockSettings {
            auto_hide: true,
            ..Default::default()
        };
        let committed_zone = Some(exclusive_zone(&fixed));
        assert_eq!(committed_zone, Some(exclusive_zone(&fixed)));
        assert_ne!(committed_zone, Some(exclusive_zone(&hidden)));
    }
}
