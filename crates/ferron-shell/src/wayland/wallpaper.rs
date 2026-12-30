//! Only decode on wallpaper or output changes, off the Wayland thread.
use calloop::channel::Sender;
use ferron_services::services::display::wallpaper::{load_wallpaper_image, render_into_argb};
use ferron_themes::{ThemeKind, WallpaperConfig};
use std::{collections::HashMap, sync::mpsc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Size {
    pub width: i32,
    pub height: i32,
    pub rows: i32,
}

pub(super) enum Request {
    Resize(u32, Size),
    Remove(u32),
    Reload,
}

fn light_strip(size: Size, image: Option<&image::DynamicImage>, theme: ThemeKind) -> bool {
    let mut strip = vec![0; size.width as usize * size.rows as usize];
    render_into_argb(&mut strip, size.width, size.height, image, theme);
    // Require the average of each channel to be bright, not just one saturated color.
    let mut sums = [0u64; 3];
    for &pixel in &strip {
        for (i, sum) in sums.iter_mut().enumerate() {
            *sum += ((pixel >> (8 * i)) & 255) as u64;
        }
    }
    !strip.is_empty() && sums.iter().all(|&sum| sum >= 205 * strip.len() as u64)
}

pub(super) fn start(results: Sender<(u32, Size, bool)>) -> mpsc::Sender<Request> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut outputs = HashMap::new();
        let mut last = None;
        while let Ok(first) = rx.recv() {
            let mut pending = HashMap::new();
            for request in std::iter::once(first).chain(rx.try_iter()) {
                match request {
                    Request::Resize(id, size) => {
                        outputs.insert(id, size);
                        pending.insert(id, size);
                    }
                    Request::Remove(id) => {
                        outputs.remove(&id);
                        pending.remove(&id);
                    }
                    Request::Reload => {}
                }
            }
            let current = WallpaperConfig::load_saved()
                .ok()
                .and_then(|cfg| cfg.current);
            let theme = ThemeKind::load_saved().unwrap_or_default();
            let key = (current, theme);
            if last.as_ref() != Some(&key) {
                pending.clone_from(&outputs);
            }
            if pending.is_empty() {
                continue;
            }
            let image = key.0.as_deref().and_then(load_wallpaper_image);
            last = Some(key);
            for (id, size) in pending {
                let black = light_strip(size, image.as_ref(), theme);
                if results.send((id, size, black)).is_err() {
                    return;
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, Rgb, RgbImage};

    #[test]
    fn only_the_visible_strip_controls_contrast() {
        let size = Size {
            width: 20,
            height: 10,
            rows: 2,
        };
        for light in [true, false] {
            let image = DynamicImage::ImageRgb8(RgbImage::from_fn(20, 40, |_, y| {
                // Cover cropping starts at row 15. The rest is the opposite color.
                Rgb([if (15..17).contains(&y) == light {
                    235
                } else {
                    15
                }; 3])
            }));
            assert_eq!(light_strip(size, Some(&image), ThemeKind::Black), light);
            assert_eq!(
                light_strip(Size { height: 40, ..size }, Some(&image), ThemeKind::Black),
                !light
            );
        }
        assert!(light_strip(size, None, ThemeKind::White));
        assert!(!light_strip(size, None, ThemeKind::Black));
    }
}
