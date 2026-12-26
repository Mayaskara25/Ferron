use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ferron_ui::gfx::{clip_premul_rounded, render_svg_cover_argb_premul};
use image::imageops::{self, FilterType};

#[derive(Default)]
pub struct AppIconCache {
    icon_paths: HashMap<String, CachedIconPath>,
    rasterized: HashMap<(String, u32), Option<Vec<u32>>>,
}

struct CachedIconPath {
    path: Option<PathBuf>,
    checked_at: Instant,
}

const MISSING_ICON_RETRY: Duration = Duration::from_secs(3);

impl AppIconCache {
    pub(crate) fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.icon_paths.retain(|id, _| keep(id));
        self.rasterized.retain(|(id, _), _| keep(id));
    }
    /// Returns a cached premultiplied ARGB buffer (`size × size`) rendered with cover fit
    /// and rounded corners for `desktop_id`, or `None` if no icon file could be resolved.
    pub fn get_or_load(&mut self, desktop_id: &str, size: u32, radius: f32) -> Option<&[u32]> {
        self.get_or_load_with_names(desktop_id, &[], size, radius)
    }

    pub fn get_or_load_with_names(
        &mut self,
        desktop_id: &str,
        icon_names: &[String],
        size: u32,
        radius: f32,
    ) -> Option<&[u32]> {
        if size == 0 || desktop_id.is_empty() {
            return None;
        }
        let key = (desktop_id.to_owned(), size);
        if !self.rasterized.contains_key(&key) {
            let path = self.resolve_path(desktop_id, icon_names);
            if let Some(path) = path {
                if let Some(pixels) = rasterize_cover_icon(&path, size, radius) {
                    self.rasterized.insert(key.clone(), Some(pixels));
                }
            }
        }
        self.rasterized.get(&key).and_then(|opt| opt.as_deref())
    }

    fn resolve_path(&mut self, desktop_id: &str, icon_names: &[String]) -> Option<PathBuf> {
        let should_refresh =
            self.icon_paths
                .get(desktop_id)
                .is_none_or(|cached| match &cached.path {
                    Some(path) => !path.is_file(),
                    None => cached.checked_at.elapsed() >= MISSING_ICON_RETRY,
                });
        if should_refresh {
            let found = icon_names
                .iter()
                .find_map(|name| resolve_icon_file(name))
                .or_else(|| {
                    find_desktop_icon_name(desktop_id)
                        .and_then(|icon_name| resolve_icon_file(&icon_name))
                });
            self.icon_paths.insert(
                desktop_id.to_owned(),
                CachedIconPath {
                    path: found,
                    checked_at: Instant::now(),
                },
            );
        }
        self.icon_paths
            .get(desktop_id)
            .and_then(|cached| cached.path.clone())
    }
}

pub(super) fn rasterize_cover_icon(path: &Path, size: u32, radius: f32) -> Option<Vec<u32>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    let mut pixels = if ext == "svg" || ext == "svgz" {
        let bytes = fs::read(path).ok()?;
        render_svg_cover_argb_premul(&bytes, size, size)?
    } else {
        let img = image::open(path).ok()?.to_rgba8();
        let (sw, sh) = (img.width(), img.height());
        if sw == 0 || sh == 0 {
            return None;
        }
        // Center-crop to square for cover fit, then resize to target icon size.
        let side = sw.min(sh);
        let cx = (sw - side) / 2;
        let cy = (sh - side) / 2;
        let cropped = imageops::crop_imm(&img, cx, cy, side, side).to_image();
        let resized = if side == size {
            cropped
        } else {
            imageops::resize(&cropped, size, size, FilterType::Triangle)
        };
        resized
            .as_raw()
            .chunks_exact(4)
            .map(|px| {
                let a = px[3] as u32;
                if a == 0 {
                    0
                } else if a == 255 {
                    (255 << 24) | ((px[0] as u32) << 16) | ((px[1] as u32) << 8) | (px[2] as u32)
                } else {
                    let r = (px[0] as u32 * a + 127) / 255;
                    let g = (px[1] as u32 * a + 127) / 255;
                    let b = (px[2] as u32 * a + 127) / 255;
                    (a << 24) | (r << 16) | (g << 8) | b
                }
            })
            .collect()
    };

    if radius > 0.0 {
        clip_premul_rounded(&mut pixels, size, size, radius);
    }
    Some(pixels)
}

pub(crate) fn xdg_data_dirs() -> Vec<PathBuf> {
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

fn find_desktop_icon_name(desktop_id: &str) -> Option<String> {
    let file_name = if desktop_id.ends_with(".desktop") {
        desktop_id.to_owned()
    } else {
        format!("{desktop_id}.desktop")
    };
    // Desktop IDs can map '-' to '/' in subdirectories (e.g. kde-foo.desktop -> kde/foo.desktop).
    let subdir_rel = file_name.replace('-', "/");

    for base in xdg_data_dirs() {
        let apps = base.join("applications");
        for candidate in [apps.join(&file_name), apps.join(&subdir_rel)] {
            if candidate.is_file() {
                if let Some(icon) = parse_icon_from_desktop(&candidate) {
                    return Some(icon);
                }
            }
        }
    }
    None
}

fn parse_icon_from_desktop(path: &Path) -> Option<String> {
    let content = fs::read_to_string(path).ok()?;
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
        if in_desktop_entry {
            if let Some(value) = line.strip_prefix("Icon=") {
                let value = value.trim();
                if !value.is_empty() {
                    return Some(value.to_owned());
                }
            }
        }
    }
    None
}

fn resolve_icon_file(icon_name: &str) -> Option<PathBuf> {
    let icon_name = icon_name.strip_prefix("file://").unwrap_or(icon_name);
    let direct = Path::new(icon_name);
    if direct.is_absolute() && direct.is_file() {
        return Some(direct.to_path_buf());
    }
    let icon_name = icon_name_stem(icon_name);

    let data_dirs = xdg_data_dirs();
    let mut themes = vec![
        "hicolor".to_owned(),
        "Adwaita".to_owned(),
        "Papirus".to_owned(),
        "breeze".to_owned(),
        "AdwaitaLegacy".to_owned(),
    ];
    for base in &data_dirs {
        if let Ok(entries) = fs::read_dir(base.join("icons")) {
            themes.extend(entries.flatten().filter_map(|entry| {
                let path = entry.path();
                (path.is_dir()).then(|| entry.file_name().to_string_lossy().into_owned())
            }));
        }
    }
    themes.sort();
    themes.dedup();
    themes.sort_by_key(|theme| if theme == "hicolor" { 0 } else { 1 });
    let size_dirs = [
        "scalable/apps",
        "256x256/apps",
        "128x128/apps",
        "96x96/apps",
        "64x64/apps",
        "48x48/apps",
        "32x32/apps",
        "scalable/categories",
        "scalable/places",
        "48x48/places",
    ];
    let exts = ["svg", "png", "webp"];

    for base in &data_dirs {
        let icons_dir = base.join("icons");
        for theme in &themes {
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

    // Legacy pixmaps and ~/.icons fallback
    if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
        let home_icons = PathBuf::from(home).join(".icons");
        for ext in exts {
            let candidate = home_icons.join(format!("{icon_name}.{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    for base in &data_dirs {
        let pixmaps = base.join("pixmaps");
        for ext in exts {
            let candidate = pixmaps.join(format!("{icon_name}.{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let exact_pixmap = pixmaps.join(icon_name);
        if exact_pixmap.is_file() {
            return Some(exact_pixmap);
        }
    }

    None
}

fn icon_name_stem(icon_name: &str) -> &str {
    icon_name
        .strip_suffix(".svg")
        .or_else(|| icon_name.strip_suffix(".png"))
        .or_else(|| icon_name.strip_suffix(".webp"))
        .unwrap_or(icon_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_icon_only_from_desktop_entry_section() {
        let tmp = std::env::temp_dir().join("ferron_test_desktop_icon.desktop");
        fs::write(
            &tmp,
            "[Desktop Entry]\nName=Demo\nIcon=demo-app\n[Desktop Action New]\nIcon=other\n",
        )
        .unwrap();
        let parsed = parse_icon_from_desktop(&tmp);
        let _ = fs::remove_file(&tmp);
        assert_eq!(parsed.as_deref(), Some("demo-app"));
    }

    #[test]
    fn rasterize_cover_icon_renders_square_clipped_svg() {
        let tmp = std::env::temp_dir().join("ferron_test_cover_icon.svg");
        fs::write(
            &tmp,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><rect width="100" height="50" fill="#ff0000"/></svg>"##,
        )
        .unwrap();
        let pixels = rasterize_cover_icon(&tmp, 24, 6.0).unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!(pixels.len(), 24 * 24);
        // Center pixel should be opaque red, corner pixel clipped transparent.
        assert_eq!((pixels[12 * 24 + 12] >> 24) & 0xFF, 255);
        assert_eq!((pixels[0] >> 24) & 0xFF, 0);
    }

    #[test]
    fn missing_icon_paths_are_retried_after_installation() {
        let path = env::temp_dir().join(format!("ferron_retry_icon_{}.svg", std::process::id()));
        fs::write(
            &path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#ff0000"/></svg>"##,
        )
        .unwrap();

        let mut cache = AppIconCache::default();
        cache.icon_paths.insert(
            "new-app.desktop".into(),
            CachedIconPath {
                path: None,
                checked_at: Instant::now() - MISSING_ICON_RETRY,
            },
        );
        let found = cache.resolve_path("new-app.desktop", &[path.to_string_lossy().into_owned()]);
        let _ = fs::remove_file(&path);

        assert_eq!(found.as_deref(), Some(path.as_path()));
    }

    #[test]
    fn icon_name_extensions_are_removed_before_theme_lookup() {
        assert_eq!(icon_name_stem("app-icon.svg"), "app-icon");
        assert_eq!(icon_name_stem("app-icon.png"), "app-icon");
        assert_eq!(icon_name_stem("app-icon"), "app-icon");
    }

    #[test]
    fn installed_rustyfiles_icon_resolves_and_rasterizes() {
        if !Path::new("/usr/share/applications/rustyfiles.desktop").is_file() {
            return;
        }

        let icon_name = find_desktop_icon_name("rustyfiles.desktop").unwrap();
        let path = resolve_icon_file(&icon_name).unwrap();
        let pixels = rasterize_cover_icon(&path, 32, 7.0).unwrap();
        assert!(pixels.iter().any(|pixel| pixel >> 24 != 0));
    }
}
