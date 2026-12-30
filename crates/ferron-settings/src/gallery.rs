use crate::{sidebar::Page, wallpaper::WallpaperConfig};
use cpui::{Bitmap, FileDialog, FileDialogOutcome, IconName, Style, Ui};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

type Thumbnail = (PathBuf, Option<Bitmap>);
#[derive(Default)]
pub struct Gallery {
    config: Option<WallpaperConfig>,
    thumbnails: HashMap<PathBuf, Option<Bitmap>>,
    loading: Vec<Receiver<Thumbnail>>,
    bundled: Vec<PathBuf>,
    system: Vec<PathBuf>,
    error: String,
}

// Wallpaper and lock-screen services consume persistent paths, including
// when the installed settings binary has no access to its source tree.
const BUNDLED: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/wallpapers.rs"));

fn bundled_wallpapers() -> std::io::Result<Vec<PathBuf>> {
    let root = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .ok_or_else(|| std::io::Error::other("No user data directory"))?;
    install_wallpapers(&root.join("ferron/wallpapers/bundled"))
}

fn install_wallpapers(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let dir = dir.canonicalize()?;
    let mut paths = Vec::new();
    for &(name, bytes) in BUNDLED {
        let path = dir.join(name);
        if std::fs::read(&path).as_deref().ok() != Some(bytes) {
            let tmp = dir.join(format!(".wallpaper-{}.tmp", std::process::id()));
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(tmp, &path)?;
        }
        paths.push(path);
    }
    Ok(paths)
}

// Each installed wallpaper pack can ship a light and dark version at
// multiple resolutions. Offer one landscape image per variant.
fn system_wallpapers() -> Vec<PathBuf> {
    let mut paths = vec![];
    for pack in std::fs::read_dir("/usr/share/wallpapers")
        .into_iter()
        .flatten()
        .flatten()
    {
        if pack.file_type().is_ok_and(|t| t.is_symlink()) {
            continue;
        }
        for variant in ["images", "images_dark"] {
            let dir = pack.path().join("contents").join(variant);
            let best = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter_map(|path| {
                    let (w, h) = image::image_dimensions(&path).ok()?;
                    if w < h || h == 0 {
                        return None;
                    }
                    let score = ((w as f32 / h as f32 - 16. / 9.).abs() * 100.) as u32;
                    Some((score, std::cmp::Reverse(w), path))
                })
                .min();
            if let Some((_, _, path)) = best {
                paths.push(path);
            }
        }
    }
    paths.sort();
    paths
}
fn label(path: &Path) -> String {
    if path.starts_with("/usr/share/wallpapers")
        && let Some(pack) = path.components().nth(4)
    {
        let variant = if path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n == "images_dark")
        {
            "Night"
        } else {
            "Day"
        };
        return format!("{} · {variant}", pack.as_os_str().to_string_lossy());
    }
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .trim()
        .to_owned()
}

fn thumbnail(path: &Path) -> Option<Bitmap> {
    let mut img = image::open(path)
        .ok()?
        .resize_to_fill(360, 216, image::imageops::FilterType::Triangle)
        .into_rgba8();
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        let dx = (18. - x.min(359 - x) as f32).max(0.);
        let dy = (18. - y.min(215 - y) as f32).max(0.);
        if dx * dx + dy * dy > 324. {
            pixel[3] = 0;
        }
    }
    Bitmap::from_rgba(360, 216, img.into_raw())
}
impl Gallery {
    fn load(&mut self, ui: &Ui<'_>, paths: Vec<PathBuf>) {
        let (tx, rx) = mpsc::channel();
        let wake = ui.waker();
        std::thread::spawn(move || {
            for path in paths {
                let bitmap = thumbnail(&path);
                if tx.send((path, bitmap)).is_err() {
                    break;
                }
                wake.wake();
            }
        });
        self.loading.push(rx);
    }
    fn update(&mut self, path: &Path, remove: bool) {
        let result = WallpaperConfig::load_saved().and_then(|mut cfg| {
            if remove {
                cfg.remove(path)?
            } else {
                cfg.set_current(path.to_owned())?
            }
            Ok(cfg)
        });
        match result {
            Ok(config) => {
                self.config = Some(config);
                self.error.clear()
            }
            Err(e) => self.error = e.to_string(),
        }
    }
    pub fn show(&mut self, ui: &mut Ui<'_>, page: &mut Page) {
        if self.config.is_none() {
            let cfg = match WallpaperConfig::load_saved() {
                Ok(c) => c,
                Err(e) => {
                    ui.text(e);
                    return;
                }
            };
            self.bundled = bundled_wallpapers().unwrap_or_else(|err| {
                self.error = format!("Could not load Ferron wallpapers ({err})");
                Vec::new()
            });
            self.system = system_wallpapers();
            let mut paths = self.bundled.clone();
            paths.extend(
                cfg.wallpapers
                    .iter()
                    .filter(|p| !self.bundled.contains(p) && !self.system.contains(p))
                    .cloned(),
            );
            paths.extend(self.system.iter().cloned());
            self.load(ui, paths);
            self.config = Some(cfg);
        }
        self.loading.retain(|rx| {
            loop {
                match rx.try_recv() {
                    Ok((path, image)) => {
                        self.thumbnails.insert(path, image);
                    }
                    Err(mpsc::TryRecvError::Empty) => return true,
                    Err(mpsc::TryRecvError::Disconnected) => return false,
                }
            }
        });
        if let Some(outcome) = ui.file_dialog_outcome("photos") {
            match outcome {
                FileDialogOutcome::Chosen(paths) => {
                    let paths: Vec<_> = paths
                        .iter()
                        .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
                        .collect();
                    if let Some(photo) = paths.first() {
                        if image::image_dimensions(photo).is_ok() {
                            self.update(photo, false);
                            self.load(ui, paths);
                        } else {
                            self.error = "Choose a valid PNG, JPEG or WebP image.".into();
                        }
                    }
                }
                FileDialogOutcome::Unavailable => {
                    self.error = "No file picker available. Check the desktop portal.".into()
                }
                _ => {}
            }
        }
        let config = self.config.clone().unwrap_or_default();
        ui.container(Style::row().w_fill().gap(18).items_center())
            .children(|ui| {
                if let Some(bitmap) = config
                    .current
                    .as_ref()
                    .and_then(|p| self.thumbnails.get(p))
                    .and_then(Option::as_ref)
                {
                    ui.image(bitmap).size(170, 102).alt("Current wallpaper");
                } else {
                    ui.icon(IconName::Image).size(48);
                }
                ui.column().w_fill().gap(8).children(|ui| {
                    ui.heading(
                        config
                            .current
                            .as_deref()
                            .map(label)
                            .unwrap_or_else(|| "Default wallpaper".into()),
                    )
                    .truncate()
                    .w_fill();
                    ui.text("Desktop and lock screen").muted().text_sm();
                    if ui
                        .button("Screen lock settings…")
                        .outline()
                        .small()
                        .clicked()
                    {
                        *page = Page::Display;
                        ui.request_repaint();
                    }
                });
            });
        if !self.error.is_empty() {
            ui.text(&self.error);
        }
        ui.separator();
        let mut apply = None;
        let mut remove = None;
        for (title, paths) in [
            ("Ferron wallpapers", self.bundled.clone()),
            ("System wallpapers", self.system.clone()),
            (
                "Your Photos",
                config
                    .wallpapers
                    .iter()
                    .filter(|p| !self.bundled.contains(p) && !self.system.contains(p))
                    .cloned()
                    .collect(),
            ),
        ] {
            if paths.is_empty() && title != "Your Photos" {
                continue;
            }
            ui.container(Style::row().w_fill().items_center())
                .children(|ui| {
                    ui.heading(title).text_size(15);
                    ui.spacer();
                    if title == "Your Photos"
                        && ui
                            .button("Add Photo…")
                            .icon(IconName::Plus)
                            .outline()
                            .small()
                            .clicked()
                    {
                        ui.show_file_dialog(
                            "photos",
                            FileDialog::open_file()
                                .filter("Images", &["jpg", "jpeg", "png", "webp"]),
                        );
                    }
                });
            ui.grid(142).w_fill().gap(12).children(|ui| {
                for path in paths {
                    ui.key(&path, |ui| {
                        ui.column().w_fill().gap(2).items_center().children(|ui| {
                            let active = config.current.as_ref() == Some(&path);
                            let theme = ui.theme();
                            let style = Style::column()
                                .p(5)
                                .gap(5)
                                .rounded(12)
                                .items_center()
                                .border(
                                    2,
                                    if active {
                                        theme.accent
                                    } else {
                                        theme.foreground.alpha(0.)
                                    },
                                );
                            let (_, card) = ui
                                .container(style)
                                .hover(|s| s.bg(theme.foreground.alpha(0.08)))
                                .children_with_response(|ui| {
                                    match self.thumbnails.get(&path) {
                                        Some(Some(bitmap)) => {
                                            ui.image(bitmap).size(126, 76).alt(label(&path));
                                        }
                                        Some(None) => {
                                            ui.text("Unavailable").muted();
                                        }
                                        None => {
                                            ui.spinner();
                                        }
                                    }
                                    ui.text(label(&path)).text_sm().truncate().w(120);
                                });
                            if card.clicked()
                                && self.thumbnails.get(&path).is_some_and(Option::is_some)
                            {
                                apply = Some(path.clone());
                            }
                            if title == "Your Photos"
                                && ui.button("Remove").small().ghost().clicked()
                            {
                                remove = Some(path.clone());
                            }
                        });
                    });
                }
            });
        }
        if let Some(path) = apply {
            self.update(&path, false);
            ui.request_repaint();
        }
        if let Some(path) = remove {
            self.update(&path, true);
            ui.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{Context, Offscreen, Theme};
    #[test]
    fn bundled_images_are_available_after_install() {
        let dir = std::env::temp_dir().join(format!("ferron-wallpapers-{}", std::process::id()));
        let paths = install_wallpapers(&dir).unwrap();
        assert!(!paths.is_empty());
        assert_eq!(paths, install_wallpapers(&dir).unwrap());
        for path in paths {
            assert!(image::image_dimensions(&path).is_ok());
            assert_eq!(label(&path), label(&path).trim());
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn settings_pages() {
        let mut app = crate::Settings::default();
        let sample = PathBuf::from("Example.jpg");
        app.gallery.config = Some(WallpaperConfig {
            current: Some(sample.clone()),
            wallpapers: vec![sample.clone()],
        });
        app.gallery.thumbnails.insert(
            sample,
            Bitmap::from_rgba(180, 108, [43, 148, 165, 255].repeat(180 * 108)),
        );
        if std::env::var_os("SETTINGS_LIVE_PREVIEW").is_some() {
            app.gallery.config = WallpaperConfig::load_saved().ok();
            app.gallery.system = system_wallpapers();
            for path in app
                .gallery
                .system
                .iter()
                .chain(&app.gallery.config.as_ref().unwrap().wallpapers)
            {
                app.gallery.thumbnails.insert(path.clone(), thumbnail(path));
            }
        }
        let mut renderer = Offscreen::new_transparent(920., 640., 1.).unwrap();
        let mut ctx = Context::new(Theme::dark());
        for page in [
            Page::Wallpaper,
            Page::Display,
            Page::Credentials,
            Page::TopBar,
            Page::Widgets,
        ] {
            app.page = page;
            for _ in 0..3 {
                ctx.frame(&mut renderer, &mut app);
            }
            let pixels = &renderer.snapshot().pixels;
            // Sample the sidebar gutter so additional page icons cannot cover the background.
            assert!(pixels[620 * 920 + 4] >> 24 < pixels[620 * 920 + 800] >> 24);
            if let Ok(dir) = std::env::var("SETTINGS_PREVIEW_DIR") {
                let mut data = b"P6\n920 640\n255\n".to_vec();
                for px in pixels {
                    data.extend_from_slice(&px.to_be_bytes()[1..]);
                }
                std::fs::write(format!("{dir}/{}-920.ppm", page.label()), data).unwrap();
            }
        }
    }
}
