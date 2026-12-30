//! Transient, input-transparent feedback for hardware keys and external changes.
use super::*;
use ferron_themes::assets;
use libpulse_binding::{
    callbacks::ListResult,
    context::{Context, FlagSet, State, subscribe::InterestMaskSet},
    mainloop::standard::{IterateResult, Mainloop},
    volume::Volume,
};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

const WIDTH: i32 = 286;
const HEIGHT: i32 = 62;
const FADE: Duration = Duration::from_millis(160);
const KEYBOARD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round"><rect x="1.5" y="9" width="21" height="12" rx="2"/><path d="M5 13h.5m4 0h.5m4 0h.5m4 0h.5M7 17h10M12 2v3M5 3l2 2m12-2-2 2"/></svg>"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    Display(u8),
    Keyboard(u8),
    Sound(AudioState),
}

fn volume(tx: Sender<Level>) -> Option<()> {
    let mut main = Mainloop::new()?;
    let mut ctx = Context::new(&main, "Ferron volume indicator")?;
    ctx.connect(None, FlagSet::NOAUTOSPAWN, None).ok()?;
    let dirty = Rc::new(Cell::new(true));
    let changed = dirty.clone();
    ctx.set_subscribe_callback(Some(Box::new(move |_, _, _| changed.set(true))));
    let previous = Rc::new(Cell::new(None));
    let mut ready = false;
    while let IterateResult::Success(_) = main.iterate(true) {
        match ctx.get_state() {
            State::Ready => {}
            State::Failed | State::Terminated => break,
            _ => continue,
        }
        if !ready {
            ctx.subscribe(InterestMaskSet::SINK | InterestMaskSet::SERVER, |_| {});
            ready = true;
        }
        if dirty.replace(false) {
            let tx = tx.clone();
            let previous = previous.clone();
            ctx.introspect()
                .get_sink_info_by_name("@DEFAULT_SINK@", move |item| {
                    if let ListResult::Item(sink) = item {
                        let n = sink.volume.max().0 as u64;
                        let norm = Volume::NORMAL.0 as u64;
                        let audio = AudioState {
                            volume_percent: ((100 * n + norm / 2) / norm).min(255) as u8,
                            muted: sink.mute,
                        };
                        // Publish the first sample too. WirePlumber often starts after the shell.
                        if previous.replace(Some(audio)) != Some(audio) {
                            let _ = tx.send(Level::Sound(audio));
                        }
                    }
                });
        }
    }
    None
}

fn read(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}
fn lights(tx: Sender<Level>) -> std::io::Result<()> {
    use inotify::{Inotify, WatchMask};
    let mut watcher = Inotify::init()?;
    let mut watches = Vec::new();
    for (class, keyboard) in [("/sys/class/backlight", false), ("/sys/class/leds", true)] {
        for entry in fs::read_dir(class).into_iter().flatten().flatten() {
            if keyboard
                && !entry
                    .file_name()
                    .to_string_lossy()
                    .contains("kbd_backlight")
            {
                continue;
            }
            let path = entry.path();
            let Some(max) = read(&path.join("max_brightness")).filter(|n| *n > 0) else {
                continue;
            };
            let value = path.join("brightness");
            let initial = read(&value);
            for file in [
                value.clone(),
                path.join("brightness_hw_changed"),
                path.join("actual_brightness"),
            ] {
                if let Ok(wd) = watcher
                    .watches()
                    .add(&file, WatchMask::MODIFY | WatchMask::CLOSE_WRITE)
                {
                    watches.push((wd, value.clone(), max, keyboard, initial));
                }
            }
        }
    }
    if watches.is_empty() {
        return Ok(());
    }
    let mut buf = [0; 2048];
    loop {
        for event in watcher.read_events_blocking(&mut buf)? {
            let Some((_, path, max, kbd, _)) = watches.iter().find(|v| v.0 == event.wd) else {
                continue;
            };
            let (path, max, kbd): (PathBuf, u64, bool) = (path.clone(), *max, *kbd);
            let Some(n) = read(&path) else { continue };
            let mut changed = false;
            for (_, _, _, _, prev) in watches.iter_mut().filter(|v| v.1 == path) {
                changed |= prev.replace(n) != Some(n);
            }
            if changed {
                let percent = ((n * 100 + max / 2) / max).min(100) as u8;
                let _ = tx.send(if kbd {
                    Level::Keyboard(percent)
                } else {
                    Level::Display(percent)
                });
            }
        }
    }
}

fn should_show_osd(level: Level, initial: bool, settings_popup_open: bool) -> bool {
    if initial {
        return false;
    }
    if settings_popup_open && matches!(level, Level::Display(_) | Level::Sound(_)) {
        return false;
    }
    true
}

pub(super) fn install(handle: calloop::LoopHandle<'_, ShellApp>) {
    let (tx, rx) = channel::channel();
    let audio = tx.clone();
    thread::spawn(move || {
        loop {
            volume(audio.clone());
            thread::sleep(Duration::from_secs(4));
        }
    });
    thread::spawn(move || {
        if let Err(err) = lights(tx) {
            eprintln!("Ferron light monitor: {err}");
        }
    });
    handle
        .insert_source(rx, |event, _, app| {
            if let ChannelEvent::Msg(level) = event {
                let initial = matches!(level, Level::Sound(_)) && app.audio_state.is_none();
                match level {
                    Level::Display(n) => app.brightness_percent = Some(n),
                    Level::Sound(state) => app.audio_state = Some(state),
                    Level::Keyboard(_) => {}
                }
                if let Some(popup) = app.popup.as_mut() {
                    popup.dirty = true;
                }
                let settings_popup_open = app
                    .popup
                    .as_ref()
                    .is_some_and(|popup| popup.kind == PopupKind::Settings);
                if should_show_osd(level, initial, settings_popup_open) {
                    app.show_osd(level);
                }
            }
        })
        .expect("register hardware indicator");
}

pub(super) struct Overlay {
    pub layer: LayerSurface,
    pub configured: bool,
    effect: Option<ExtBackgroundEffectSurfaceV1>,
    level: Level,
    expires: Instant,
    pub dirty: bool,
}
impl Drop for Overlay {
    fn drop(&mut self) {
        if let Some(fx) = self.effect.take() {
            fx.destroy();
        }
    }
}
impl ShellApp {
    fn show_osd(&mut self, level: Level) {
        let expires = Instant::now() + Duration::from_millis(1450);
        if let Some(osd) = &mut self.osd {
            osd.level = level;
            osd.expires = expires;
            osd.dirty = true;
            return;
        }
        let surf = self.compositor.create_surface(&self.qh);
        let Ok(empty) = Region::new(&self.compositor) else {
            return;
        };
        surf.set_input_region(Some(empty.wl_region()));
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surf,
            Layer::Overlay,
            Some("ferron-osd"),
            None,
        );
        layer.set_size(WIDTH as u32, HEIGHT as u32);
        layer.set_anchor(Anchor::TOP | Anchor::RIGHT);
        layer.set_exclusive_zone(-1);
        layer.set_margin(BAR_HEIGHT as i32 + 12, 14, 0, 0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        let effect = self
            .fx_mgr
            .as_ref()
            .map(|m| m.get_background_effect(layer.wl_surface(), &self.qh, ()));
        layer.commit();
        self.osd = Some(Overlay {
            layer,
            configured: false,
            effect,
            level,
            expires,
            dirty: true,
        });
    }
    pub(super) fn paint_osd(&mut self) -> Option<Duration> {
        let osd = self.osd.as_mut()?;
        let left = osd.expires.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.osd = None;
            return None;
        }
        let fading = left <= FADE;
        if osd.configured && (fading || osd.dirty) {
            let surf = osd.layer.wl_surface();
            let scale = osd
                .layer
                .wl_surface()
                .data::<smithay_client_toolkit::compositor::SurfaceData>()
                .map_or(1, |d| d.scale_factor().clamp(1, 4));
            let (w, h) = (WIDTH * scale, HEIGHT * scale);
            let Ok(mut pool) = SlotPool::new((w * h * 4) as usize, &self.shm) else {
                return Some(left);
            };
            let Ok((buf, bytes)) = pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else {
                return Some(left);
            };
            // SlotPool aligns each ARGB pixel to four bytes.
            let pixels = unsafe {
                std::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast::<u32>(), bytes.len() / 4)
            };
            let mut canvas = Canvas::with_scale(pixels, w, h, scale as f32);
            draw(
                &mut canvas,
                &mut self.fonts,
                &mut self.svgs,
                self.theme,
                osd.level,
                scale,
            );
            if !fading
                && let Some(fx) = &osd.effect
                && let Ok(region) = Region::new(&self.compositor)
            {
                for rect in &canvas.blur_rects {
                    region.add(rect.x, rect.y, rect.w, rect.h);
                }
                fx.set_blur_region(Some(region.wl_region()));
            }
            if fading {
                let alpha = left.as_millis() as u32 * 255 / FADE.as_millis() as u32;
                for pixel in pixels {
                    *pixel = u32::from_be_bytes(
                        pixel.to_be_bytes().map(|c| (c as u32 * alpha / 255) as u8),
                    );
                }
                if let Some(fx) = &osd.effect {
                    fx.set_blur_region(None);
                }
            }
            surf.set_buffer_scale(scale);
            surf.damage_buffer(0, 0, w, h);
            if buf.attach_to(surf).is_err() {
                return Some(left);
            }
            osd.layer.commit();
            osd.dirty = false;
        }
        Some(if fading {
            Duration::from_millis(16)
        } else {
            left - FADE
        })
    }
}

fn draw(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    theme: ThemeKind,
    level: Level,
    s: i32,
) {
    let (title, icon, value, muted) = match level {
        Level::Display(n) => ("Display brightness", assets::BRIGHTNESS, n, false),
        Level::Keyboard(n) => ("Keyboard light", KEYBOARD, n, false),
        Level::Sound(a) => (
            "Volume",
            if a.muted {
                assets::MUTE
            } else {
                assets::VOLUME_FULL
            },
            a.volume_percent,
            a.muted,
        ),
    };
    let mode = settings::glass_mode(theme);
    let text = mode.text_color();
    settings::panel_glass(
        cv,
        Rect::new(4 * s, 4 * s, (WIDTH - 8) * s, (HEIGHT - 8) * s),
        19. * s as f32,
        theme,
    );
    settings::draw_tinted_svg(cv, svgs, icon, 19 * s, 20 * s, 22 * s, text);
    let font = (13 * s) as u16;
    fonts.draw_styled(cv, 53 * s, 26 * s, true, font, text, title);
    let detail = if muted {
        "Muted".into()
    } else {
        format!("{value}%")
    };
    let x = (WIDTH - 20) * s - fonts.measure(font, &detail).0;
    fonts.draw(
        cv,
        x,
        26 * s,
        font,
        if value > 100 && !muted {
            Color::rgb(255, 66, 73)
        } else {
            text
        },
        &detail,
    );
    let track = Rect::new(53 * s, 36 * s, (WIDTH - 73) * s, 6 * s);
    cv.fill_rounded_rect(
        track,
        3. * s as f32,
        if theme == ThemeKind::Black {
            Color::rgba(255, 255, 255, 55)
        } else {
            Color::rgba(0, 0, 0, 46)
        },
    );
    if !muted {
        cv.fill_rounded_rect(
            Rect::new(
                track.x,
                track.y,
                track.w * i32::from(value.min(100)) / 100,
                track.h,
            ),
            3. * s as f32,
            text,
        );
        settings::overdrive(cv, track, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suppresses_display_and_sound_osd_while_quick_settings_open() {
        let sound = Level::Sound(AudioState {
            volume_percent: 50,
            muted: false,
        });
        assert!(!should_show_osd(Level::Display(50), true, false));
        assert!(should_show_osd(Level::Display(50), false, false));
        assert!(!should_show_osd(Level::Display(50), false, true));
        assert!(should_show_osd(sound, false, false));
        assert!(!should_show_osd(sound, false, true));
        assert!(should_show_osd(Level::Keyboard(50), false, true));
    }

    #[test]
    fn indicators_and_volume_warning() {
        let mut fonts = Fonts::new();
        let mut icons = SvgCache::default();
        for (name, level, red) in [
            ("brightness", Level::Display(45), false),
            ("keyboard", Level::Keyboard(50), false),
            (
                "volume",
                Level::Sound(AudioState {
                    volume_percent: 100,
                    muted: false,
                }),
                false,
            ),
            (
                "boost",
                Level::Sound(AudioState {
                    volume_percent: 125,
                    muted: false,
                }),
                true,
            ),
            (
                "mute",
                Level::Sound(AudioState {
                    volume_percent: 125,
                    muted: true,
                }),
                false,
            ),
        ] {
            let mut pixels = vec![0xff454963; (WIDTH * HEIGHT) as usize];
            draw(
                &mut Canvas::new(&mut pixels, WIDTH, HEIGHT),
                &mut fonts,
                &mut icons,
                ThemeKind::Black,
                level,
                1,
            );
            assert_eq!(pixels.contains(&0xffff3b44), red);
            if let Ok(dir) = std::env::var("FERRON_PANEL_PREVIEW") {
                image::RgbImage::from_fn(WIDTH as u32, HEIGHT as u32, |x, y| {
                    let [_, r, g, b] = pixels[(y * WIDTH as u32 + x) as usize].to_be_bytes();
                    image::Rgb([r, g, b])
                })
                .save(Path::new(&dir).join(format!("{name}.png")))
                .unwrap();
            }
        }
    }
}
