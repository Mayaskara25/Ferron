use super::*;
use center::Calendar;

const WIDTH: i32 = 212;
const HEIGHT: i32 = 206;

pub(super) struct DesktopWidget {
    pub layer: LayerSurface,
    pub configured: bool,
    position_file: std::path::PathBuf,
    pool: SlotPool,
    position: (i32, i32),
    limit: (i32, i32),
    grab: Option<(f64, f64)>,
    preview: wayland_client::protocol::wl_subsurface::WlSubsurface,
    image: wl_surface::WlSurface,
    viewport: Option<WpViewport>,
    painted: Option<(widget_settings::Month, ThemeKind, i32)>,
}

fn position_file(name: &str) -> std::path::PathBuf {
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
    crate::bar::preferences::path().with_file_name(format!("calendar-position-{key}.json"))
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
    ) {
        let calendar = Calendar::current();
        let key = (calendar.0, theme, scale);
        if !self.configured || self.painted == Some(key) {
            return;
        }
        let parent = self.layer.wl_surface();
        if self.painted.is_none() {
            // A transparent parent owns the grab. Only the child moves until drop.
            let (pw, ph) = if let Some(vp) = &self.viewport {
                vp.set_destination(WIDTH, HEIGHT);
                (1, 1)
            } else {
                (WIDTH, HEIGHT)
            };
            let Ok((blank, bytes)) =
                self.pool
                    .create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888)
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
        let (w, h) = (WIDTH * scale, HEIGHT * scale);
        let Ok((buffer, bytes)) = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
        else {
            return;
        };
        // SlotPool returns aligned ARGB8888 pixels, just like the top bar.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast::<u32>(), bytes.len() / 4)
        };
        let mut cv = Canvas::with_scale(pixels, w, h, scale as f32);
        cv.clear(Color::TRANSPARENT);
        calendar.draw(&mut cv, fonts, theme, 0, 0);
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
        self.desktop_widgets
            .retain(|id, _| self.widgets.desktop && self.bars.contains_key(id));
        if !self.widgets.desktop {
            return;
        }
        for (&id, bar) in self.bars.iter().filter(|(_, bar)| bar.configured) {
            let Some(info) = self.outputs.info(&bar.output) else {
                continue;
            };
            let Some((w, h)) = info.logical_size else {
                continue;
            };
            let limit = ((w - WIDTH).max(0), (h - bar.h - HEIGHT - 90).max(0));
            let scale = bar.scale.ceil().clamp(1., 4.) as i32;
            if let std::collections::hash_map::Entry::Vacant(entry) = self.desktop_widgets.entry(id)
            {
                let Ok(pool) = SlotPool::new(
                    (WIDTH * HEIGHT * scale * scale * 4) as usize + 64,
                    &self.shm,
                ) else {
                    continue;
                };
                let layer = self.layer_shell.create_layer_surface(
                    &self.qh,
                    self.compositor.create_surface(&self.qh),
                    Layer::Bottom,
                    Some("ferron-calendar"),
                    Some(&bar.output),
                );
                layer.set_anchor(Anchor::TOP | Anchor::LEFT);
                layer.set_size(WIDTH as u32, HEIGHT as u32);
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                let parent = layer.wl_surface();
                let (preview, image) = self.subsurfaces.create_subsurface(parent.clone(), &self.qh);
                let viewport = self
                    .viewporter
                    .as_ref()
                    .map(|v| v.get_viewport(parent, &self.qh, ()));
                let mut widget = DesktopWidget {
                    preview,
                    image,
                    viewport,
                    layer,
                    configured: false,
                    position_file: position_file(info.name.as_deref().unwrap_or("default")),
                    pool,
                    position: (0, 0),
                    limit,
                    grab: None,
                    painted: None,
                };
                let (x, y) = std::fs::read(&widget.position_file)
                    .or_else(|_| {
                        std::fs::read(
                            crate::bar::preferences::path()
                                .with_file_name("calendar-position.json"),
                        )
                    })
                    .ok()
                    .and_then(|data| serde_json::from_slice(&data).ok())
                    .unwrap_or((24, 24));
                widget.move_to(x, y);
                entry.insert(widget);
            }
            if let Some(widget) = self.desktop_widgets.get_mut(&id) {
                if widget.limit != limit {
                    widget.limit = limit;
                    widget.move_to(widget.position.0, widget.position.1);
                }
                widget.paint(&mut self.fonts, self.theme, scale, &self.compositor);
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
