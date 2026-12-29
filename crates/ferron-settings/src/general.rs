use crate::sidebar::Page;
use cpui::{Color, CursorIcon, Font, IconName, Key, Rect, Sizing, Ui};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Storage,
    Login,
    Browser,
    Language,
    Time,
}

pub(super) struct Disk {
    pub(super) total: f64,
    pub(super) available: f64,
}

pub(super) fn home_disk() -> Option<Disk> {
    disk(&home())
}

fn disk(path: &Path) -> Option<Disk> {
    let name = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::uninit();
    // SAFETY: the path is NUL-terminated and statvfs initializes stats on success.
    let stats = unsafe {
        if libc::statvfs(name.as_ptr(), stats.as_mut_ptr()) != 0 {
            return None;
        }
        stats.assume_init()
    };
    let unit = stats.f_frsize as f64 / 1_073_741_824.;
    let total = stats.f_blocks as f64 * unit;
    (total > 0.).then_some(Disk {
        total,
        available: stats.f_bavail as f64 * unit,
    })
}

fn login_items(dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "desktop") || !path.is_file() {
            continue;
        }
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        let lines = text
            .lines()
            .skip_while(|line| line.trim() != "[Desktop Entry]")
            .skip(1)
            .take_while(|line| !line.starts_with('['));
        let mut name = None;
        let mut hidden = false;
        for line in lines {
            if let Some(value) = line.strip_prefix("Name=") {
                name = Some(value.to_string());
            }
            hidden |= matches!(
                line.trim(),
                "Hidden=true" | "X-GNOME-Autostart-enabled=false"
            );
        }
        if !hidden && let Some(name) = name {
            names.push(name);
        }
    }
    names.sort();
    names
}

fn locale(category: &str) -> String {
    ["LC_ALL", category, "LANG"]
        .iter()
        .find_map(|k| env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "C".into())
}

fn local_time() -> Option<String> {
    let mut result = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: localtime_r fills result on success and now lives through the call.
    let t = unsafe {
        let now = libc::time(std::ptr::null_mut());
        if libc::localtime_r(&now, result.as_mut_ptr()).is_null() {
            return None;
        }
        result.assume_init()
    };
    Some(format!(
        "{:04}-{:02}-{:02}   {:02}:{:02}",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min
    ))
}

fn zone() -> String {
    fs::read_link("/etc/localtime")
        .ok()
        .and_then(|p| {
            p.to_str()?
                .split_once("zoneinfo/")
                .map(|(_, z)| z.to_owned())
        })
        .unwrap_or_default()
}

fn command(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program)
        .env("LC_ALL", "C")
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err
            .lines()
            .next()
            .unwrap_or("Could not apply this change.")
            .to_owned())
    }
}

// xdg-settings attempts to resolve Exec as a single binary. Ferron browser
// launchers may use a quoted wrapper, so set the registered desktop ID directly.
const WEB_TYPES: [&str; 4] = [
    "x-scheme-handler/https",
    "x-scheme-handler/http",
    "text/html",
    "application/xhtml+xml",
];

fn gio_default(output: &str) -> Option<&str> {
    let (_, id) = output.lines().next()?.rsplit_once(": ")?;
    id.trim().ends_with(".desktop").then_some(id.trim())
}

fn handler(mime: &str) -> Result<String, String> {
    match command("gio", &["mime", mime]) {
        Ok(out) => Ok(gio_default(&out).unwrap_or_default().to_owned()),
        Err(_) => command("xdg-mime", &["query", "default", mime]),
    }
}

fn set_handler(mime: &str, id: &str) -> Result<(), String> {
    command("gio", &["mime", mime, id]).or_else(|_| command("xdg-mime", &["default", id, mime]))?;
    if handler(mime)? != id {
        return Err(format!("Unable to verify {id} for {mime}."));
    }
    Ok(())
}

fn set_browser(id: &str) -> Result<String, String> {
    if !browsers().iter().any(|(candidate, _)| candidate == id) {
        return Err(
            "The selected browser is no longer installed. Reopen Default Web Browser.".into(),
        );
    }
    let previous = WEB_TYPES
        .iter()
        .map(|mime| handler(mime))
        .collect::<Result<Vec<_>, _>>()?;
    for (i, mime) in WEB_TYPES.iter().enumerate() {
        if previous[i] == id {
            continue;
        }
        if let Err(err) = set_handler(mime, id) {
            for (kind, old) in WEB_TYPES[..=i].iter().zip(&previous) {
                if !old.is_empty() && old != id {
                    let _ = set_handler(kind, old);
                }
            }
            return Err(err);
        }
    }
    Ok(id.to_owned())
}

// Only offer installed applications that advertise web link support.
fn browsers() -> Vec<(String, String)> {
    let mut dirs = vec![
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/share")),
    ];
    dirs.extend(env::split_paths(
        &env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into()),
    ));
    let mut seen = std::collections::HashSet::new();
    let mut list = Vec::new();
    for dir in dirs {
        for file in fs::read_dir(dir.join("applications"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let id = file.file_name().to_string_lossy().into_owned();
            if !id.ends_with(".desktop")
                || id.starts_with('-')
                || !seen.insert(id.clone())
                || !file.path().is_file()
            {
                continue;
            }
            let Ok(text) = fs::read_to_string(file.path()) else {
                continue;
            };
            let mut name = None;
            let mut web = false;
            let mut hidden = false;
            for line in text
                .lines()
                .skip_while(|l| l.trim() != "[Desktop Entry]")
                .skip(1)
                .take_while(|l| !l.starts_with('['))
            {
                if let Some(v) = line.strip_prefix("Name=") {
                    name = Some(v.to_string());
                }
                if let Some(v) = line.strip_prefix("MimeType=") {
                    web = v.split(';').any(|t| t == "x-scheme-handler/https");
                }
                hidden |= matches!(line.trim(), "Hidden=true" | "NoDisplay=true");
            }
            if web
                && !hidden
                && let Some(name) = name
            {
                list.push((id, name));
            }
        }
    }
    list.sort_by(|a, b| a.1.cmp(&b.1));
    list
}

fn home() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub struct General {
    open: Option<Section>,
    disk: Option<Disk>,
    login: PathBuf,
    items: Vec<String>,
    zone: String,
    zones: Vec<(String, String)>,
    browser: String,
    options: Vec<(String, String)>,
    loading: Option<thread::JoinHandle<(String, Vec<(String, String)>)>>,
    applying: Option<thread::JoinHandle<Result<String, String>>>,
    message: String,
}

impl General {
    pub fn load() -> Self {
        let login = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".config"))
            .join("autostart");
        Self {
            open: None,
            disk: home_disk(),
            items: login_items(&login),
            login,
            zone: zone(),
            zones: vec![],
            browser: String::new(),
            options: vec![],
            loading: None,
            applying: None,
            message: String::new(),
        }
    }

    fn folder(&mut self, path: PathBuf) {
        if let Err(e) = Command::new("rustyfiles")
            .arg(path)
            .spawn()
            .map(|mut child| thread::spawn(move || child.wait()))
        {
            self.message = format!("Could not open Ferron Files ({e})");
        }
    }

    fn toggle(&mut self, section: Section) {
        self.message.clear();
        if self.open == Some(section) {
            self.open = None;
            return;
        }
        self.open = Some(section);
        match section {
            Section::Storage => self.disk = home_disk(),
            Section::Login => self.items = login_items(&self.login),
            Section::Browser if self.loading.is_none() => {
                self.loading = Some(thread::spawn(|| {
                    let current = handler(WEB_TYPES[0]).unwrap_or_default();
                    let mut list = browsers();
                    if !list.iter().any(|(id, _)| id == &current) {
                        list.insert(
                            0,
                            (
                                current.clone(),
                                if current.is_empty() {
                                    "Choose a browser".into()
                                } else {
                                    current.clone()
                                },
                            ),
                        );
                    }
                    (current, list)
                }));
            }
            Section::Time => {
                self.zone = zone();
                let text = fs::read_to_string("/usr/share/zoneinfo/zone.tab").unwrap_or_default();
                let mut zones: Vec<_> = text
                    .lines()
                    .filter(|l| !l.starts_with('#'))
                    .filter_map(|l| l.split('\t').nth(2))
                    .map(str::to_owned)
                    .collect();
                zones.push("UTC".into());
                if !self.zone.is_empty() {
                    zones.push(self.zone.clone());
                }
                zones.sort();
                zones.dedup();
                self.zones = zones
                    .into_iter()
                    .map(|z| (z.clone(), z.replace('_', " ")))
                    .collect();
            }
            _ => {}
        }
    }

    fn details(&mut self, ui: &mut Ui, section: Section) {
        ui.column().w_fill().gap(10).children(|ui| {
            self.section_body(ui, section);
            if !self.message.is_empty() {
                ui.text(&self.message).muted().text_sm();
            }
        });
    }

    fn section_body(&mut self, ui: &mut Ui, section: Section) {
        match section {
            Section::Storage => {
                if let Some(d) = &self.disk {
                    ui.progress((1. - d.available / d.total).clamp(0., 1.))
                        .w_fill();
                    ui.text(format!(
                        "{:.1} GiB available of {:.1} GiB on the home volume",
                        d.available, d.total
                    ))
                    .text_sm()
                    .muted();
                } else {
                    ui.text("Storage information unavailable").muted();
                }
                if ui.button("Open home folder").outline().small().clicked() {
                    self.folder(home());
                }
            }
            Section::Login => {
                ui.text("Personal startup applications").font_medium();
                if self.items.is_empty() {
                    ui.text("No personal login items.").muted();
                }
                for name in &self.items {
                    ui.text(name).text_sm();
                }
                ui.text("Add or remove .desktop shortcuts in the startup folder. Changes take effect at your next login.").text_sm().muted();
                if ui.button("Open startup folder").outline().small().clicked() {
                    match fs::create_dir_all(&self.login) {
                        Ok(()) => self.folder(self.login.clone()),
                        Err(err) => self.message = err.to_string(),
                    }
                }
            }
            Section::Browser => {
                if self.loading.is_some() {
                    ui.text("Finding browsers…").muted();
                } else if self.options.is_empty() {
                    ui.text("No browsers found.").muted();
                } else {
                    ui.select(&mut self.browser, &self.options).w_fill();
                    if ui
                        .button("Set default browser")
                        .disabled(self.browser.is_empty() || self.applying.is_some())
                        .small()
                        .clicked()
                    {
                        let browser = self.browser.clone();
                        self.applying = Some(thread::spawn(move || set_browser(&browser)));
                    }
                }
            }
            Section::Language => {
                for (key, val) in [
                    ("Session language", locale("LC_MESSAGES")),
                    ("Date and time format", locale("LC_TIME")),
                    ("Number format", locale("LC_NUMERIC")),
                ] {
                    ui.row().w_fill().items_center().children(|ui| {
                        ui.text(key).text_sm().muted().w_fill();
                        ui.text(val).text_sm().selectable();
                    });
                }
            }
            Section::Time => {
                if let Some(now) = local_time() {
                    ui.text(now).font_medium();
                    ui.request_repaint_after(Duration::from_secs(15));
                }
                ui.text("System time zone").muted().text_sm();
                ui.select(&mut self.zone, &self.zones).w_fill();
                if ui
                    .button("Apply time zone")
                    .disabled(self.zone.is_empty() || self.applying.is_some())
                    .small()
                    .clicked()
                {
                    let zone = self.zone.clone();
                    self.applying = Some(thread::spawn(move || {
                        command("timedatectl", &["set-timezone", &zone])
                    }));
                }
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui) -> Option<Page> {
        if self.loading.as_ref().is_some_and(|job| job.is_finished()) {
            if let Ok((current, list)) = self.loading.take().unwrap().join() {
                self.browser = current;
                self.options = list;
            }
        }
        if self.applying.as_ref().is_some_and(|job| job.is_finished()) {
            match self.applying.take().unwrap().join() {
                Ok(Ok(_)) => {
                    ui.toast("Settings updated").success();
                }
                Ok(Err(e)) => {
                    ui.toast("Could not apply settings").description(e).danger();
                }
                Err(_) => {
                    ui.toast("Could not apply settings").danger();
                }
            }
        }
        if self.applying.is_some() || self.loading.is_some() {
            ui.request_repaint_after(Duration::from_millis(100));
        }
        let mut next = None;
        let storage = self
            .disk
            .as_ref()
            .map(|d| format!("{:.1} GiB free", d.available))
            .unwrap_or_default();
        let login = format!("{} personal", self.items.len());
        let lang = locale("LC_MESSAGES");
        let tz = zone().replace('_', " ");
        for (heading, rows) in [
            (
                "System",
                vec![
                    (
                        Section::Storage,
                        "Storage",
                        IconName::HardDrive,
                        0x858991,
                        storage,
                    ),
                    (
                        Section::Login,
                        "Login Items",
                        IconName::Rocket,
                        0x536be0,
                        login,
                    ),
                    (
                        Section::Browser,
                        "Default Web Browser",
                        IconName::Globe,
                        0x3478f6,
                        String::new(),
                    ),
                ],
            ),
            (
                "Language & Time",
                vec![
                    (
                        Section::Language,
                        "Language & Region",
                        IconName::Globe,
                        0x28a67a,
                        lang,
                    ),
                    (Section::Time, "Date & Time", IconName::Clock, 0xe68a32, tz),
                ],
            ),
        ] {
            ui.column().w_fill().gap(8).children(|ui| {
                ui.heading(heading).text_size(14);
                ui.card().w_fill().gap(6).children(|ui| {
                    for (i, (section, name, icon, tint, summary)) in rows.into_iter().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        if row(ui, name, icon, tint, &summary, self.open == Some(section)) {
                            self.toggle(section);
                        }
                        if self.open == Some(section) {
                            self.details(ui, section);
                        }
                    }
                });
            });
        }
        ui.column().w_fill().gap(8).children(|ui| {
            ui.heading("Desktop & Input").text_size(14);
            ui.card().w_fill().gap(6).children(|ui| {
                for (i, (page, icon, tint)) in [
                    (Page::DesktopDock, IconName::Monitor, 0x6865d9),
                    (Page::KeyboardShortcuts, IconName::Keyboard, 0x858991),
                    (Page::Users, IconName::User, 0x3478f6),
                ]
                .into_iter()
                .enumerate()
                {
                    if i > 0 {
                        ui.separator();
                    }
                    if row(ui, page.label(), icon, tint, "", false) {
                        next = Some(page);
                    }
                }
            });
        });
        next
    }
}

fn row(
    ui: &mut Ui,
    label: &'static str,
    icon: IconName,
    tint: u32,
    summary: &str,
    open: bool,
) -> bool {
    let theme = ui.theme();
    let response = ui
        .canvas(Sizing::FILL, 38)
        .focusable()
        .keys(&[Key::Enter, Key::Space])
        .aria_label(label)
        .paint(|p| {
            let (w, h) = p.size();
            let state = p.response();
            if state.hovered() || state.focused() {
                p.rounded(Rect::new(0., 0., w, h), 8., theme.foreground.alpha(0.06));
            }
            p.rounded(Rect::new(6., 6., 26., 26.), 7., Color::hex(tint));
            p.icon(icon, Rect::new(10., 10., 18., 18.), Color::hex(0xffffff));
            let font = Font::ui(14.);
            p.text(font, (44., 10.), label, theme.foreground);
            let x = w - 32. - p.measure(Font::ui(12.), summary);
            if x > 60. + p.measure(Font::ui(14.), label) {
                p.text(Font::ui(12.), (x, 11.), summary, theme.muted_foreground);
            }
            p.icon(
                if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                },
                Rect::new(w - 21., 11., 16., 16.),
                theme.muted_foreground,
            );
        });
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    response.clicked()
        || ui.key_pressed_on(&response, Key::Enter)
        || ui.key_pressed_on(&response, Key::Space)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_default_browser_id() {
        assert_eq!(
            gio_default(
                "Default application for x-scheme-handler/https: brave-browser.desktop\nRegistered applications:\n chrome.desktop"
            ),
            Some("brave-browser.desktop")
        );
        assert_eq!(gio_default("No default applications for text/html"), None);
    }

    #[test]
    fn only_shows_enabled_personal_startup_entries() {
        let dir = tempfile::tempdir().unwrap();
        for (file, body) in [
            (
                "enabled.desktop",
                "Name=Calendar\n[Desktop Action Open]\nName=Open",
            ),
            ("disabled.desktop", "Name=Hidden\nHidden=true"),
            ("ignored.txt", "Name=Ignored"),
        ] {
            fs::write(dir.path().join(file), format!("[Desktop Entry]\n{body}\n")).unwrap();
        }
        assert_eq!(login_items(dir.path()), vec!["Calendar"]);
    }
}
