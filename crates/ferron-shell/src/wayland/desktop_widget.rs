use super::*;
use crate::extension_host::Frame;
use std::sync::Arc;

const MARGIN: i32 = 24;
const GAP: i32 = 16;

pub(super) struct DesktopWidget {
    size: (i32, i32),
    pub layer: LayerSurface,
    pub configured: bool,
    position_file: std::path::PathBuf,
    position: (i32, i32),
    limit: (i32, i32),
    grab: Option<(f64, f64)>,
    preview: wayland_client::protocol::wl_subsurface::WlSubsurface,
    image: wl_surface::WlSurface,
    viewport: Option<WpViewport>,
    painted: Option<Arc<Frame>>,
}

/// Positions keep the file names used before widgets became extensions.
fn short(id: &str) -> &str {
    id.trim_end_matches("-widget")
}

fn position_file(id: &str, name: &str) -> std::path::PathBuf {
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
    crate::bar::preferences::path().with_file_name(format!("{}-position-{key}.json", short(id)))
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
                    eprintln!("Could not save widget position: {e}");
                }
            }
            _ => {}
        }
    }

    fn paint(
        &mut self,
        frame: &Arc<Frame>,
        scale: i32,
        compositor: &CompositorState,
        shm: &Shm,
    ) {
        let (width, height) = self.size;
        let same = self.painted.as_ref().is_some_and(|p| Arc::ptr_eq(p, frame));
        if !self.configured || same {
            return;
        }
        // Widgets change rarely. Release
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
        frame.draw(&mut cv, 0, 0);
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
            self.painted = Some(frame.clone());
        }
    }
}

impl ShellApp {
    /// Shows the latest frames on the desktop and in the Notification Center.
    pub(super) fn sync_widget(&mut self) {
        if let Some(popup) = self.popup.as_mut().filter(|p| p.kind == PopupKind::Center) {
            let cards = self
                .widgets
                .0
                .iter()
                .filter(|(_, placement)| placement.center)
                .filter_map(|(id, _)| {
                    let id = crate::extension::intern(id)?;
                    let frame = self.extensions.frame(id, Surface::Card, popup.scale.max(1.) as f32)?;
                    Some(center::Card::new(id, frame.clone()))
                })
                .collect();
            popup.dirty |= self.center.set_cards(cards);
        }
        let mut shown = std::collections::HashSet::new();
        for (&output, bar) in self.bars.iter().filter(|(_, bar)| bar.configured) {
            let Some(info) = self.outputs.info(&bar.output) else {
                continue;
            };
            let Some((w, h)) = info.logical_size else {
                continue;
            };
            let scale = bar.scale.ceil().clamp(1., 4.) as i32;
            // New widgets start in a column and continue beside it.
            let room = h - bar.h - 90;
            let (mut x, mut y, mut column) = (MARGIN, MARGIN, 0);
            for (id, _) in self.widgets.0.iter().filter(|(_, p)| p.desktop) {
                let Some(id) = crate::extension::intern(id) else {
                    continue;
                };
                let Some(frame) = self.extensions.frame(id, Surface::Card, scale as f32) else {
                    // Keep its place, so the layout does not depend on which one draws first.
                    y += center::card_height() + GAP;
                    continue;
                };
                let size = (frame.width, frame.height);
                shown.insert((output, id));
                if y > MARGIN && y + size.1 > room {
                    (x, y, column) = (x + column + GAP, MARGIN, 0);
                }
                let start = (x, y);
                y += size.1 + GAP;
                column = column.max(size.0);
                let limit = ((w - size.0).max(0), (room - size.1).max(0));
                // A surface keeps its size, so a resized card gets a new one.
                if self
                    .desktop_widgets
                    .get(&(output, id))
                    .is_some_and(|widget| widget.size != size)
                {
                    self.desktop_widgets.remove(&(output, id));
                }
                let widget = self.desktop_widgets.entry((output, id)).or_insert_with(|| {
                    let layer = self.layer_shell.create_layer_surface(
                        &self.qh,
                        self.compositor.create_surface(&self.qh),
                        Layer::Bottom,
                        Some(format!("ferron-{}", short(id))),
                        Some(&bar.output),
                    );
                    layer.set_anchor(Anchor::TOP | Anchor::LEFT);
                    layer.set_size(size.0 as u32, size.1 as u32);
                    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                    let parent = layer.wl_surface();
                    let (preview, image) =
                        self.subsurfaces.create_subsurface(parent.clone(), &self.qh);
                    let viewport = self
                        .viewporter
                        .as_ref()
                        .map(|v| v.get_viewport(parent, &self.qh, ()));
                    let mut widget = DesktopWidget {
                        size,
                        preview,
                        image,
                        viewport,
                        layer,
                        configured: false,
                        position_file: position_file(
                            id,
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
                                    .with_file_name(format!("{}-position.json", short(id))),
                            )
                        })
                        .ok()
                        .and_then(|data| serde_json::from_slice(&data).ok())
                        .unwrap_or(start);
                    widget.move_to(x, y);
                    widget
                });
                if widget.limit != limit {
                    widget.limit = limit;
                    widget.move_to(widget.position.0, widget.position.1);
                }
                widget.paint(frame, scale, &self.compositor, &self.shm);
            }
        }
        self.desktop_widgets.retain(|key, _| shown.contains(key));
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
