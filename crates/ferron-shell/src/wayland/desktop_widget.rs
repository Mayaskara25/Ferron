use super::*;
use crate::bar::{claude, codex, preferences::Item};
use center::Calendar;

const WIDTH: i32 = 212;
const HEIGHT: i32 = 206;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Calendar,
    Weather,
    Codex,
    Claude,
}
impl Kind {
    fn size(self) -> (i32, i32) {
        match self {
            Self::Calendar => (WIDTH, HEIGHT),
            Self::Weather => (weather::WIDTH, weather::HEIGHT),
            Self::Codex => (codex::WIDTH, HEIGHT),
            Self::Claude => (claude::WIDTH, HEIGHT),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Calendar => "calendar",
            Self::Weather => "weather",
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }
}

pub(super) struct DesktopWidget {
    kind: Kind,
    pub layer: LayerSurface,
    pub configured: bool,
    position_file: std::path::PathBuf,
    position: (i32, i32),
    limit: (i32, i32),
    grab: Option<(f64, f64)>,
    preview: wayland_client::protocol::wl_subsurface::WlSubsurface,
    image: wl_surface::WlSurface,
    viewport: Option<WpViewport>,
    painted: Option<(ferron_calendar_widget::Month, ThemeKind, i32, u64)>,
}

fn position_file(kind: Kind, name: &str) -> std::path::PathBuf {
    let key: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    crate::bar::preferences::path().with_file_name(format!("{}-position-{key}.json", kind.name()))
}

impl Drop for DesktopWidget {
    fn drop(&mut self) {
        self.preview.destroy();
        self.image.destroy();
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
    }
}

// Pointer coordinates stay relative to the stationary parent for the entire grab.
fn drag_position(
    origin: (i32, i32),
    grab: (f64, f64),
    point: (f64, f64),
    limit: (i32, i32),
) -> (i32, i32) {
    let axis = |start: i32, down: f64, now: f64, max: i32| {
        (start as f64 + now - down).round().clamp(0., max as f64) as i32
    };
    (
        axis(origin.0, grab.0, point.0, limit.0),
        axis(origin.1, grab.1, point.1, limit.1),
    )
}

impl DesktopWidget {
    fn move_to(&mut self, x: i32, y: i32) {
        self.position = (x.clamp(0, self.limit.0), y.clamp(0, self.limit.1));
        self.layer
            .set_margin(self.position.1, 0, 0, self.position.0);
        self.layer.commit();
    }

    pub fn pointer(&mut self, event: &PointerEvent) {
        match &event.kind {
            PointerEventKind::Press {
                button: BTN_LEFT, ..
            } => self.grab = Some(event.position),
            PointerEventKind::Motion { .. } => {
                if let Some(grab) = self.grab {
                    let (x, y) = drag_position(self.position, grab, event.position, self.limit);
                    self.preview
                        .set_position(x - self.position.0, y - self.position.1);
                    self.layer.commit();
                }
            }
            PointerEventKind::Release {
                button: BTN_LEFT, ..
            } => {
                let Some(grab) = self.grab.take() else { return };
                let (x, y) = drag_position(self.position, grab, event.position, self.limit);
                self.preview.set_position(0, 0);
                self.move_to(x, y);
                if let Err(e) = std::fs::write(
                    &self.position_file,
                    format!("[{},{}]", self.position.0, self.position.1),
                ) {
                    eprintln!("Could not save calendar position: {e}");
                }
            }
            _ => {}
        }
    }

    fn paint(
        &mut self,
        fonts: &mut Fonts,
        theme: ThemeKind,
        scale: i32,
        compositor: &CompositorState,
        shm: &Shm,
        weather: &weather::Weather,
        codex: &codex::Tracker,
        claude: &claude::Tracker,
    ) {
        let calendar = Calendar::current();
        let (width, height) = self.kind.size();
        let key = (
            calendar.0,
            theme,
            scale,
            match self.kind {
                Kind::Calendar => 0,
                Kind::Weather => weather.revision,
                Kind::Codex => codex.revision,
                Kind::Claude => claude.revision,
            },
        );
        if !self.configured || self.painted == Some(key) {
            return;
        }
        // Static widgets only change on a new day, theme or forecast. Release
        // the client mapping after commit instead of keeping a second frame.
        let extra = if self.viewport.is_some() {
            64
        } else {
            width * height * 4
        };
        let Ok(mut pool) =
            SlotPool::new((width * height * scale * scale * 4 + extra) as usize, shm)
        else {
            return;
        };
        let parent = self.layer.wl_surface();
        if self.painted.is_none() {
            // A transparent parent owns the grab. Only the child moves until drop.
            let (pw, ph) = if let Some(vp) = &self.viewport {
                vp.set_destination(width, height);
                (1, 1)
            } else {
                (width, height)
            };
            let Ok((blank, bytes)) = pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888)
            else {
                return;
            };
            bytes.fill(0);
            if blank.attach_to(parent).is_err() {
                return;
            }
            parent.damage_buffer(0, 0, pw, ph);
            let Ok(empty) = Region::new(compositor) else {
                return;
            };
            self.image.set_input_region(Some(empty.wl_region()));
        }
        let (w, h) = (width * scale, height * scale);
        let Ok((buffer, bytes)) = pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else {
            return;
        };
        // SlotPool returns aligned ARGB8888 pixels, just like the top bar.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast::<u32>(), bytes.len() / 4)
        };
        let mut cv = Canvas::with_scale(pixels, w, h, scale as f32);
        cv.clear(Color::TRANSPARENT);
        match self.kind {
            Kind::Claude => claude.card.draw(&mut cv, fonts, theme, 0, 0, calendar.height()),
            Kind::Codex => codex
                .card
                .draw(&mut cv, fonts, theme, 0, 0, calendar.height()),
            Kind::Calendar => calendar.draw(&mut cv, fonts, theme, 0, 0),
            Kind::Weather => {
                if let Some(card) = &weather.card {
                    card.draw(&mut cv, fonts, 0, 0, width);
                }
            }
        }
        let surface = &self.image;
        if let Ok(region) = Region::new(compositor) {
            for r in cv.blur_rects {
                region.add(r.x, r.y, r.w, r.h);
            }
            parent.set_input_region(Some(region.wl_region()));
        }
        surface.set_buffer_scale(scale);
        surface.damage_buffer(0, 0, w, h);
        if buffer.attach_to(surface).is_ok() {
            surface.commit();
            self.layer.commit();
            self.painted = Some(key);
        }
    }
}

impl ShellApp {
    pub(super) fn sync_widget(&mut self) {
        let bar_enabled = self.status_items.contains(&Item::Codex);
        let changed_codex = self
            .usage
            .codex
            .update(bar_enabled || self.widgets.codex_center || self.widgets.codex_desktop);
        if bar_enabled && changed_codex {
            if let Some(popup) = self.popup.as_mut().filter(|p| p.kind == PopupKind::Codex) {
                popup.dirty = true;
            }
            for bar in self.bars.values_mut() {
                bar.dirty = true;
            }
        }
        let codex_card = self.widgets.codex_center.then_some(self.usage.codex.card);
        let bar_enabled = self.status_items.contains(&Item::Claude);
        let changed_claude = self
            .usage
            .claude
            .update(bar_enabled || self.widgets.claude_center || self.widgets.claude_desktop);
        if bar_enabled && changed_claude {
            if let Some(popup) = self.popup.as_mut().filter(|p| p.kind == PopupKind::Claude) {
                popup.dirty = true;
            }
            for bar in self.bars.values_mut() {
                bar.dirty = true;
            }
        }
        let claude_card = self.widgets.claude_center.then_some(self.usage.claude.card);
        let changed = self.weather.update(
            if self.widgets.weather_center || self.widgets.weather_desktop {
                &self.widgets.city
            } else {
                ""
            },
        );
        let center_card = if self.widgets.weather_center {
            self.weather.card.clone()
        } else {
            None
        };
        if changed
            || self.center.weather.is_some() != center_card.is_some()
            || self.center.codex != codex_card
            || self.center.claude != claude_card
        {
            self.center.codex = codex_card;
            self.center.claude = claude_card;
            self.center.weather = center_card;
            if let Some(p) = self.popup.as_mut().filter(|p| p.kind == PopupKind::Center) {
                p.dirty = true;
            }
        }
        let enabled = |kind: Kind| match kind {
            Kind::Calendar => self.widgets.desktop,
            Kind::Codex => self.widgets.codex_desktop,
            Kind::Claude => self.widgets.claude_desktop,
            Kind::Weather => self.widgets.weather_desktop && self.weather.card.is_some(),
        };
        self.desktop_widgets
            .retain(|(id, kind), _| enabled(*kind) && self.bars.contains_key(id));
        for kind in [Kind::Calendar, Kind::Weather, Kind::Codex, Kind::Claude] {
            if !enabled(kind) {
                continue;
            }
            let (width, height) = kind.size();
            for (&id, bar) in self.bars.iter().filter(|(_, bar)| bar.configured) {
                let Some(info) = self.outputs.info(&bar.output) else {
                    continue;
                };
                let Some((w, h)) = info.logical_size else {
                    continue;
                };
                let limit = ((w - width).max(0), (h - bar.h - height - 90).max(0));
                let scale = bar.scale.ceil().clamp(1., 4.) as i32;
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    self.desktop_widgets.entry((id, kind))
                {
                    let layer = self.layer_shell.create_layer_surface(
                        &self.qh,
                        self.compositor.create_surface(&self.qh),
                        Layer::Bottom,
                        Some(match kind {
                            Kind::Calendar => "ferron-calendar",
                            Kind::Weather => "ferron-weather",
                            Kind::Codex => "ferron-codex",
                            Kind::Claude => "ferron-claude",
                        }),
                        Some(&bar.output),
                    );
                    layer.set_anchor(Anchor::TOP | Anchor::LEFT);
                    layer.set_size(width as u32, height as u32);
                    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                    let parent = layer.wl_surface();
                    let (preview, image) =
                        self.subsurfaces.create_subsurface(parent.clone(), &self.qh);
                    let viewport = self
                        .viewporter
                        .as_ref()
                        .map(|v| v.get_viewport(parent, &self.qh, ()));
                    let mut widget = DesktopWidget {
                        kind,
                        preview,
                        image,
                        viewport,
                        layer,
                        configured: false,
                        position_file: position_file(
                            kind,
                            info.name.as_deref().unwrap_or("default"),
                        ),
                        position: (0, 0),
                        limit,
                        grab: None,
                        painted: None,
                    };
                    let (x, y) = std::fs::read(&widget.position_file)
                        .or_else(|_| {
                            std::fs::read(
                                crate::bar::preferences::path()
                                    .with_file_name(format!("{}-position.json", kind.name())),
                            )
                        })
                        .ok()
                        .and_then(|data| serde_json::from_slice(&data).ok())
                        .unwrap_or((
                            if kind == Kind::Claude && self.widgets.codex_desktop {
                                24 + WIDTH + 16
                            } else { 24 },
                            if matches!(kind, Kind::Codex | Kind::Claude) {
                                24 + i32::from(self.widgets.desktop) * (HEIGHT + 16)
                                    + i32::from(self.widgets.weather_desktop)
                                        * (weather::HEIGHT + 16)
                            } else if kind == Kind::Weather && self.widgets.desktop {
                                246
                            } else {
                                24
                            },
                        ));
                    widget.move_to(x, y);
                    entry.insert(widget);
                }
                if let Some(widget) = self.desktop_widgets.get_mut(&(id, kind)) {
                    if widget.limit != limit {
                        widget.limit = limit;
                        widget.move_to(widget.position.0, widget.position.1);
                    }
                    widget.paint(
                        &mut self.fonts,
                        self.theme,
                        scale,
                        &self.compositor,
                        &self.shm,
                        &self.weather,
                        &self.usage.codex,
                        &self.usage.claude,
                    );
                }
            }
        }
    }
}

#[test]
fn drag_is_independent_of_pointer_event_count() {
    let origin = (300, 200);
    let grab = (50., 40.);
    let limit = (800, 500);
    for _ in 0..20 {
        assert_eq!(drag_position(origin, grab, (60., 35.), limit), (310, 195));
    }
    assert_eq!(drag_position(origin, grab, (-400., 800.), limit), (0, 500));
    assert_eq!(drag_position(origin, grab, grab, limit), origin);
}
