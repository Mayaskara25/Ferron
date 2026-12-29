use super::*;
use center::Calendar;

const WIDTH: i32 = 212;
const HEIGHT: i32 = 206;

pub(super) struct DesktopWidget {
    pub layer: LayerSurface,
    pub configured: bool,
    output_id: u32,
    pool: SlotPool,
    position: (i32, i32),
    limit: (i32, i32),
    grab: Option<(f64, f64)>,
    painted: Option<(widget_settings::Month, ThemeKind, i32)>,
}

fn position_file() -> std::path::PathBuf {
    crate::bar::preferences::path().with_file_name("calendar-position.json")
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
                if let Some((x, y)) = self.grab {
                    self.move_to(
                        self.position.0 + (event.position.0 - x).round() as i32,
                        self.position.1 + (event.position.1 - y).round() as i32,
                    );
                }
            }
            PointerEventKind::Release {
                button: BTN_LEFT, ..
            } if self.grab.take().is_some() => {
                if let Err(e) = std::fs::write(
                    position_file(),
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
        let surface = self.layer.wl_surface();
        if let Ok(region) = Region::new(compositor) {
            for r in cv.blur_rects {
                region.add(r.x, r.y, r.w, r.h);
            }
            surface.set_input_region(Some(region.wl_region()));
        }
        surface.set_buffer_scale(scale);
        surface.damage_buffer(0, 0, w, h);
        if buffer.attach_to(surface).is_ok() {
            self.layer.commit();
            self.painted = Some(key);
        }
    }
}

impl ShellApp {
    pub(super) fn sync_widget(&mut self) {
        if !self.widgets.desktop {
            self.desktop_widget = None;
            return;
        }
        let Some((&id, bar)) = self
            .bars
            .iter()
            .filter(|(_, bar)| bar.configured)
            .min_by_key(|(id, _)| **id)
        else {
            self.desktop_widget = None;
            return;
        };
        let Some((w, h)) = self
            .outputs
            .info(&bar.output)
            .and_then(|info| info.logical_size)
        else {
            return;
        };
        let limit = ((w - WIDTH).max(0), (h - bar.h - HEIGHT - 90).max(0));
        let scale = bar.scale.ceil().clamp(1., 4.) as i32;
        if self
            .desktop_widget
            .as_ref()
            .is_none_or(|widget| widget.output_id != id)
        {
            let Ok(pool) = SlotPool::new((WIDTH * HEIGHT * scale * scale * 4) as usize, &self.shm)
            else {
                return;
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
            let mut widget = DesktopWidget {
                layer,
                configured: false,
                output_id: id,
                pool,
                position: (0, 0),
                limit,
                grab: None,
                painted: None,
            };
            let (x, y) = std::fs::read(position_file())
                .ok()
                .and_then(|data| serde_json::from_slice(&data).ok())
                .unwrap_or((24, 24));
            widget.move_to(x, y);
            self.desktop_widget = Some(widget);
        }
        if let Some(widget) = &mut self.desktop_widget {
            if widget.limit != limit {
                widget.limit = limit;
                widget.move_to(widget.position.0, widget.position.1);
            }
            widget.paint(&mut self.fonts, self.theme, scale, &self.compositor);
        }
    }
}
