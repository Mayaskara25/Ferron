//! One bottom layer per output, sharing the compositor window list and app icons.
use super::*;
use crate::{bar::global_menu::Windows, launcher::icons::AppIconCache};
use std::{process::Command, time::Instant};

const TIP: i32 = 36;
const HEIGHT: i32 = 80 + TIP;
const PAD: i32 = 12;
const STEP: i32 = 58;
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

    fn label(&self, index: usize) -> String {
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
        let Some(id) = self.selected(index) else {
            return fallback.into();
        };
        let title = self
            .titles
            .get(&id)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback);
        let mut label: String = title
            .chars()
            .filter(|c| !c.is_control())
            .take(100)
            .collect();
        if entry.windows.len() > 1 {
            label.push_str(&format!("  (+{})", entry.windows.len() - 1));
        }
        label
    }

    pub fn activate(&self, index: usize, cycle: bool) {
        let mut cmd = Command::new("ferron");
        cmd.args(["msg", "action"]);
        let target = if cycle || !self.can_minimize {
            self.target(index)
        } else {
            self.selected(index)
        };
        if let Some(id) = target {
            let action = if self.can_minimize && !cycle && self.focused == Some(id) {
                "MinimizeWindow"
            } else {
                "FocusWindow"
            };
            std::thread::spawn(move || {
                global_menu::send_ipc_action(serde_json::json!({"Action":{(action):{"id":id}}}))
            });
            return;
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
}
impl Layout {
    fn new(count: usize, output: i32) -> Self {
        let available = (output - 2 * PAD - 16).max(1);
        let step = (available / count.max(1) as i32).clamp(24, STEP);
        let count = count.min((available / step) as usize);
        Self {
            width: 2 * PAD + step * count as i32,
            step,
            count,
        }
    }
    fn hit(self, x: f64, y: f64) -> Option<usize> {
        if !((TIP + 16) as f64..HEIGHT as f64).contains(&y) || x < PAD as f64 || self.step == 0 {
            return None;
        }
        let i = ((x as i32 - PAD) / self.step) as usize;
        (i < self.count).then_some(i)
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
    lift: Vec<f32>,
    last: Instant,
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
    pub fn new(app: &ShellApp, output: &wl_output::WlOutput) -> Self {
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
            Layer::Top,
            Some("ferron-dock"),
            Some(output),
        );
        layer.set_anchor(Anchor::BOTTOM);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_margin(0, 0, 8, 0);
        layer.set_exclusive_zone(70);
        layer.set_size(Layout::new(PINS.len(), 1024).width as u32, HEIGHT as u32);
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
            lift: vec![],
            last: Instant::now(),
        }
    }
    pub fn pointer(&mut self, apps: &Apps, event: &PointerEvent) -> Option<(usize, bool)> {
        let hit = self
            .layout
            .hit(event.position.0, event.position.1)
            .filter(|i| *i < apps.entries.len());
        let old = self.hover;
        match event.kind {
            PointerEventKind::Leave { .. } => self.hover = None,
            PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => self.hover = hit,
            PointerEventKind::Press {
                button: button @ (BTN_LEFT | BTN_MIDDLE),
                ..
            } => return hit.map(|i| (i, button == BTN_MIDDLE)),
            _ => return None,
        }
        self.dirty |= self.hover != old;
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
        let layout = Layout::new(apps.entries.len(), output);
        let changed = self.layout != layout || self.scale != scale;
        let mut moving = false;
        self.lift.resize(layout.count, 0.);
        let now = Instant::now();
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
        if !changed && !self.dirty && self.theme == Some(theme) {
            return false;
        }
        let (w, h) = (
            (layout.width as f64 * scale).round() as i32,
            (HEIGHT as f64 * scale).round() as i32,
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
        draw(
            &mut cv,
            fonts,
            svgs,
            apps,
            layout,
            &self.lift,
            self.hover,
            theme,
            scale as f32,
        );
        let surface = self.layer.wl_surface();
        if changed {
            self.layer.set_size(layout.width as u32, HEIGHT as u32);
            if let Some(v) = &self.viewport {
                v.set_destination(layout.width, HEIGHT);
            }
            if let Ok(region) = Region::new(compositor) {
                for r in &cv.blur_rects {
                    region.add(r.x, r.y, r.w, r.h);
                }
                surface.set_input_region(Some(region.wl_region()));
                if let Some(fx) = &self.fx {
                    fx.set_blur_region(Some(region.wl_region()));
                }
            }
        }
        surface.damage_buffer(0, 0, w, h);
        if buffer.attach_to(surface).is_ok() {
            self.layer.commit();
        }
        self.layout = layout;
        self.scale = scale;
        self.theme = Some(theme);
        self.dirty = false;
        moving
    }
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
    hover: Option<usize>,
    theme: ThemeKind,
    s: f32,
) {
    let px = |v: f32| (v * s).round() as i32;
    let dark = theme == ThemeKind::Black;
    let offset = px(TIP as f32);
    let top = offset + px(16.);
    let panel = Rect::new(0, top, cv.w, cv.h - top);
    cv.transparent_blur(
        panel,
        21. * s,
        if dark {
            Color::rgba(18, 19, 26, 94)
        } else {
            Color::rgba(248, 249, 255, 98)
        },
    );
    cv.stroke_rounded_rect(
        panel,
        21. * s,
        s,
        Color::rgba(255, 255, 255, if dark { 67 } else { 150 }),
    );
    let ink = if dark {
        Color::WHITE
    } else {
        Color::rgb(32, 35, 48)
    };
    for (i, entry) in apps.entries.iter().take(layout.count).enumerate() {
        let step = layout.step as f32;
        let cx = px(PAD as f32 + step * (i as f32 + 0.5));
        let active = apps.focused.is_some_and(|id| entry.windows.contains(&id));
        let t = lift[i];
        let size = px((step * 0.79).min(46.) + t * step * 0.13);
        let x = cx - size / 2;
        let y = offset + px(46. - t * 13.) - size / 2;
        let r = size as f32 * 0.235;
        if i == PINS.len() {
            cv.fill_rect(
                Rect::new(cx - px(step / 2.), offset + px(28.), px(1.), px(39.)),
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
            let d = px(4.).max(3);
            let w = if active { px(11.) } else { d };
            cv.fill_rounded_rect(
                Rect::new(cx - w / 2, offset + px(73.), w, d),
                d as f32 / 2.,
                ink,
            );
        }
    }
    if let Some(i) = hover.filter(|i| *i < layout.count) {
        let font = px(13.) as u16;
        let center = px(PAD as f32 + layout.step as f32 * (i as f32 + 0.5));
        let mut text = apps.label(i);
        let limit = px(320.).min(cv.w - px(28.));
        if fonts.measure(font, &text).0 > limit {
            let dots = fonts.measure(font, "...").0;
            while !text.is_empty() && fonts.measure(font, &text).0 + dots > limit {
                text.pop();
            }
            text.push_str("...");
        }
        let width = fonts.measure(font, &text).0 + px(22.);
        let left = (center - width / 2).clamp(0, (cv.w - width).max(0));
        let tip = Rect::new(left, px(3.), width, px(28.));
        cv.fill_rounded_rect(
            tip,
            9. * s,
            if dark {
                Color::rgba(32, 33, 39, 238)
            } else {
                Color::rgba(251, 251, 253, 240)
            },
        );
        cv.stroke_rounded_rect(tip, 9. * s, s, Color::rgba(160, 160, 167, 104));
        fonts.draw(cv, left + px(11.), px(22.), font, ink, &text);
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
        assert_eq!(apps.label(3), "Editor  (+1)");
        assert_eq!(apps.selected(3), Some(8));
        assert_eq!(apps.target(3), Some(11));
        apps.focused = Some(11);
        assert_eq!(apps.target(3), Some(8));
        apps.update(Windows::default());
        assert_eq!(apps.entries.len(), PINS.len());
        assert_eq!(apps.target(3), None);
    }
    #[test]
    fn hit_regions_fit_even_on_narrow_outputs() {
        for w in [320, 768, 1920] {
            let l = Layout::new(15, w);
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
}
