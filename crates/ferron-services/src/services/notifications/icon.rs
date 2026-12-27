//! Icon resolution for notification senders.
//!
//! Resolves desktop/app icons from system icon themes and decodes raster/SVG images.

use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use super::model::Icon;

type IconCache = HashMap<(String, String), Option<Icon>>;
fn icon_cache() -> &'static Mutex<IconCache> {
    static CACHE: OnceLock<Mutex<IconCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Resolve an icon for a notification. Only uses theme identifiers and desktop-entry
/// icons under system/user data directories. Never opens an arbitrary client path.
pub fn resolve(name: &str, app: &str) -> Icon {
    resolve_app_icon(name, app).unwrap_or_else(fallback_bell_icon)
}

/// Tray items share the theme cache but supply their own fallback.
pub fn resolve_app_icon(name: &str, app: &str) -> Option<Icon> {
    if name.len() > 512 || app.len() > 512 {
        return None;
    }
    let key = (name.to_owned(), app.to_owned());
    if let Some(cached) = icon_cache().lock().unwrap().get(&key).cloned() {
        return cached;
    }

    let resolved = find_app_icon(name, app);
    let mut cache = icon_cache().lock().unwrap();
    if cache.len() >= 128 {
        cache.clear();
    }
    cache.insert(key, resolved.clone());
    resolved
}

fn find_app_icon(name: &str, app: &str) -> Option<Icon> {
    let mut candidates = Vec::new();
    let push_candidate = |list: &mut Vec<String>, candidate: String| {
        if !candidate.is_empty()
            && candidate.len() <= 128
            && candidate
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
            && !list.iter().any(|existing| existing == &candidate)
        {
            list.push(candidate);
        }
    };

    if !name.is_empty() {
        push_candidate(&mut candidates, name.to_owned());
        // Prefer an explicit theme ID over a web app sharing its browser executable.
        if let Some(icon) = candidates
            .pop()
            .and_then(|key| resolve_icon_file(&key))
            .and_then(|path| load_icon_from_path(&path))
        {
            return Some(icon);
        }
    }
    if !app.is_empty() {
        let lower = app.trim().to_ascii_lowercase();
        let slug = lower.replace(' ', "-");
        for desktop_icon in find_desktop_icons(&lower, &slug) {
            // Only trust absolute paths declared in installed desktop files.
            if Path::new(&desktop_icon).is_absolute() {
                candidates.push(desktop_icon);
            } else {
                push_candidate(&mut candidates, desktop_icon);
            }
        }
        push_candidate(&mut candidates, slug);
        push_candidate(&mut candidates, lower);
    }
    if !name.is_empty() && !name.eq_ignore_ascii_case(app) {
        let lower = name.trim().to_ascii_lowercase();
        for desktop_icon in find_desktop_icons(&lower, &lower.replace(' ', "-")) {
            push_candidate(&mut candidates, desktop_icon);
        }
    }

    for key in &candidates {
        let path = if Path::new(key).is_absolute() {
            Some(PathBuf::from(key))
        } else {
            resolve_icon_file(key)
        };
        if let Some(icon) = path.and_then(|path| load_icon_from_path(&path)) {
            return Some(icon);
        }
    }
    None
}

fn xdg_data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(data_home) = env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(data_home));
    } else if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(home).join(".local/share"));
    }

    if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(home).join(".local/share/flatpak/exports/share"));
    }

    if let Some(data_dirs) = env::var_os("XDG_DATA_DIRS").filter(|v| !v.is_empty()) {
        for dir in env::split_paths(&data_dirs) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }

    for fallback in [
        "/usr/local/share",
        "/usr/share",
        "/var/lib/flatpak/exports/share",
    ] {
        let p = PathBuf::from(fallback);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    dirs
}

fn find_desktop_icons(app_lower: &str, app_slug: &str) -> Vec<String> {
    let mut exact = Vec::new();
    let mut name_prefix = Vec::new();
    let mut slug_prefix = Vec::new();

    for base in xdg_data_dirs() {
        let apps_dir = base.join("applications");
        let Ok(entries) = fs::read_dir(&apps_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();

            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let parsed = parse_desktop_entry(&content);
            let Some(icon_name) = parsed.icon else {
                continue;
            };

            let name_lower = parsed.name.to_ascii_lowercase();
            let wm_class_lower = parsed.startup_wm_class.to_ascii_lowercase();
            let exec_base = parsed
                .exec
                .split_whitespace()
                .next()
                .and_then(|cmd| Path::new(cmd).file_name())
                .and_then(|n| n.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();

            if stem == app_slug || stem == app_lower {
                return vec![icon_name];
            }
            if name_lower == app_lower
                || wm_class_lower == app_lower
                || wm_class_lower == app_slug
                || exec_base == app_slug
            {
                exact.push(icon_name);
            } else if !app_lower.is_empty() && name_lower.starts_with(&format!("{app_lower} ")) {
                name_prefix.push(icon_name);
            } else if !app_slug.is_empty()
                && (stem.starts_with(&format!("{app_slug}-"))
                    || exec_base.starts_with(&format!("{app_slug}-")))
            {
                slug_prefix.push(icon_name);
            }
        }
    }

    if app_lower == "ferron" || app_lower.is_empty() {
        return exact;
    }
    exact.extend(name_prefix);
    exact.extend(slug_prefix);
    exact
}

struct DesktopEntryMeta {
    name: String,
    icon: Option<String>,
    startup_wm_class: String,
    exec: String,
}

fn parse_desktop_entry(content: &str) -> DesktopEntryMeta {
    let mut meta = DesktopEntryMeta {
        name: String::new(),
        icon: None,
        startup_wm_class: String::new(),
        exec: String::new(),
    };
    let mut in_desktop_entry = false;
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        if let Some(v) = line.strip_prefix("Name=") {
            if meta.name.is_empty() {
                meta.name = v.trim().to_owned();
            }
        } else if let Some(v) = line.strip_prefix("Icon=") {
            let v = v.trim();
            if !v.is_empty() {
                meta.icon = Some(v.to_owned());
            }
        } else if let Some(v) = line.strip_prefix("StartupWMClass=") {
            meta.startup_wm_class = v.trim().to_owned();
        } else if let Some(v) = line.strip_prefix("Exec=") {
            meta.exec = v.trim().to_owned();
        }
    }
    meta
}

fn resolve_icon_file(icon_name: &str) -> Option<PathBuf> {
    let data_dirs = xdg_data_dirs();
    let themes = ["hicolor", "Adwaita", "Papirus", "breeze", "AdwaitaLegacy"];
    let size_dirs = [
        "64x64/apps",
        "128x128/apps",
        "48x48/apps",
        "256x256/apps",
        "32x32/apps",
        "scalable/apps",
        "48x48/places",
        "scalable/places",
        "scalable/status",
        "22x22/status",
        "24x24/status",
        "16x16/status",
        "symbolic/status",
        "scalable/panel",
    ];
    let exts = ["png", "svg", "webp"];

    for base in &data_dirs {
        let icons_dir = base.join("icons");
        for theme in themes {
            let theme_dir = icons_dir.join(theme);
            if !theme_dir.is_dir() {
                continue;
            }
            for size_dir in size_dirs {
                let dir = theme_dir.join(size_dir);
                for ext in exts {
                    let candidate = dir.join(format!("{icon_name}.{ext}"));
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    let pixmaps = Path::new("/usr/share/pixmaps");
    for ext in exts {
        let candidate = pixmaps.join(format!("{icon_name}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn load_icon_from_path(path: &Path) -> Option<Icon> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    if ext == "svg" || ext == "svgz" {
        let bytes = fs::read(path).ok()?;
        return svg_icon(&bytes);
    }

    let img = image::open(path).ok()?;
    let mut im = img.thumbnail(48, 48).to_rgba8();
    for p in im.pixels_mut() {
        let a = p[3] as u16;
        for v in &mut p.0[..3] {
            *v = ((*v as u16 * a + 127) / 255) as u8;
        }
    }
    Some(Icon {
        width: im.width(),
        height: im.height(),
        rgba: im.into_raw(),
    })
}

fn fallback_bell_icon() -> Icon {
    // A white bell on a rounded blue tile for senders without artwork.
    let mut rgba = vec![0; 64 * 64 * 4];
    for (i, p) in rgba.chunks_exact_mut(4).enumerate() {
        let x = (i % 64) as f32 - 31.5;
        let y = (i / 64) as f32 - 31.5;
        if (x.abs() - 16.).max(0.).hypot((y.abs() - 16.).max(0.)) > 16. {
            continue;
        }
        let bell = x.hypot(y + 4.) <= 13.
            || (y >= -4. && y <= 11. && x.abs() <= 13. + (y - 3.).max(0.) * 0.6)
            || x.hypot(y - 14.) <= 4.
            || x.hypot(y + 17.) <= 3.;
        p.copy_from_slice(&if bell {
            [255, 255, 255, 255]
        } else {
            [54, (142. - y) as u8, 245, 255]
        });
    }
    Icon {
        width: 64,
        height: 64,
        rgba,
    }
}

fn svg_icon(bytes: &[u8]) -> Option<Icon> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &opt).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(48, 48)?;
    let size = tree.size();
    let sx = 48.0 / size.width();
    let sy = 48.0 / size.height();
    let scale = sx.min(sy);
    let tx = (48.0 - size.width() * scale) * 0.5;
    let ty = (48.0 - size.height() * scale) * 0.5;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(Icon {
        width: 48,
        height: 48,
        rgba: pixmap.take(),
    })
}

pub(super) fn device_icon(name: &str, sender: &str, title: &str) -> Option<Icon> {
    let id = name.to_ascii_lowercase();
    let title = match sender.to_ascii_lowercase().as_str() {
        "ferron" | "networkmanager" | "network" | "nm-applet" | "network manager" => {
            title.to_lowercase()
        }
        _ => String::new(),
    };
    macro_rules! asset {
        ($path:literal) => {
            include_bytes!(concat!("../../../../ferron-themes/assets/icons/", $path)).as_slice()
        };
    }
    let bytes = if id.starts_with("network-wireless")
        || id.starts_with("wifi")
        || id == "network-wifi"
        || title.contains("wi-fi")
        || title.contains("wifi")
        || title.contains("wi‑fi")
    {
        asset!("sidebar/wifi.svg")
    } else if id.starts_with("network-wired")
        || id.starts_with("ethernet")
        || title.contains("ethernet")
    {
        asset!("sidebar/ethernet.svg")
    } else if id.starts_with("bluetooth") || title.contains("bluetooth") {
        asset!("bluetooth/bluetooth.svg")
    } else if id.starts_with("battery") || title.contains("battery") {
        asset!("battery/battery-half.svg")
    } else {
        return None;
    };
    let mut icon = svg_icon(bytes)?;
    for pixel in icon.rgba.chunks_exact_mut(4) {
        let alpha = pixel[3];
        pixel.copy_from_slice(&[alpha; 4]);
    }
    Some(icon)
}

#[test]
fn network_icons_are_distinct_and_scoped() {
    let wifi = device_icon("network-wireless-connected", "Ferron", "").unwrap();
    let wired = device_icon("", "Ferron", "Ethernet connected").unwrap();
    assert_ne!(wifi.rgba, wired.rgba);
    assert!(device_icon("", "Mail", "Wi-Fi password").is_none());
}
