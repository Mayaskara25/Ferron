//! Connects extension frames to the bar, its dropdown and the widget cards.
use super::*;
use crate::{
    bar::preferences::Item,
    extension,
    extension_host::{Event, Request, Surface},
};
use std::collections::HashSet;

/// Cards of a closed Notification Center refresh every 30 seconds.
const HIDDEN_TICKS: u32 = 15;
const POPUP_WIDTH: i32 = 480;

impl ShellApp {
    fn extension_request(&self, id: &str, surface: Surface, scale: f32, height: i32) -> Request {
        let width = match surface {
            Surface::Bar => 0,
            Surface::Popup => POPUP_WIDTH,
            Surface::Card => center::CARD_WIDTH,
        };
        Request {
            surface,
            scale,
            dark: self.theme == ThemeKind::Black,
            window: surface == Surface::Popup
                && self.popup_backdrop() == ferron_ui::GlassBackdrop::Window,
            width,
            height,
            settings: self
                .widgets
                .0
                .get(id)
                .map(|placement| placement.settings.clone())
                .unwrap_or_default(),
        }
    }

    /// Asks every visible extension for a frame and stops the others.
    pub(super) fn request_extensions(&mut self) {
        self.extension_tick = self.extension_tick.wrapping_add(1);
        let mut active = HashSet::new();
        let mut wanted: Vec<(&'static str, Request)> = vec![];
        let scales: Vec<f32> = self
            .bars
            .values()
            .filter(|bar| bar.configured)
            .map(|bar| bar.scale.max(1.) as f32)
            .collect();
        for item in &self.status_items {
            let Item::Extension(id) = *item else { continue };
            active.insert(id);
            for &scale in &scales {
                let height = topbar::BAR_HEIGHT as i32;
                wanted.push((id, self.extension_request(id, Surface::Bar, scale, height)));
            }
        }
        let open = self
            .popup
            .as_ref()
            .filter(|p| p.kind == PopupKind::Center)
            .map(|p| (p.scale.max(1.) as f32, p.w - 28));
        let height = center::card_height();
        for (id, placement) in &self.widgets.0 {
            if !placement.desktop && !placement.center {
                continue;
            }
            let Some(id) = extension::intern(id) else {
                continue;
            };
            active.insert(id);
            if placement.desktop {
                for &scale in &scales {
                    let scale = scale.ceil().clamp(1., 4.);
                    wanted.push((id, self.extension_request(id, Surface::Card, scale, height)));
                }
            }
            if placement.center {
                if let Some((scale, width)) = open {
                    let mut request = self.extension_request(id, Surface::Card, scale, height);
                    request.width = request.width.min(width);
                    wanted.push((id, request));
                } else if self.extension_tick % HIDDEN_TICKS == 1 {
                    for &scale in &scales {
                        wanted.push((id, self.extension_request(id, Surface::Card, scale, height)));
                    }
                }
            }
        }
        self.extensions.retain(&active);
        for (id, request) in wanted {
            self.extensions.request(id, request);
        }
        if let Some((bar_id, id)) = self.extension_popup() {
            self.request_popup(bar_id, id);
        }
    }

    fn extension_popup(&self) -> Option<(u32, &'static str)> {
        self.popup.as_ref().and_then(|p| match p.kind {
            PopupKind::Extension(id) => Some((p.bar_id, id)),
            _ => None,
        })
    }

    /// Size of the cached dropdown, if it matches the current theme.
    pub(super) fn popup_size(&self, bar_id: u32, id: &str) -> Option<(i32, i32)> {
        let scale = self.bars.get(&bar_id)?.scale.max(1.) as f32;
        let frame = self.extensions.frame(id, Surface::Popup, scale)?;
        (frame.dark == (self.theme == ThemeKind::Black))
            .then_some((frame.width, frame.height))
    }

    pub(super) fn request_popup(&mut self, bar_id: u32, id: &'static str) {
        let Some(bar) = self.bars.get(&bar_id) else {
            return;
        };
        let request =
            self.extension_request(id, Surface::Popup, bar.scale.max(1.) as f32, POPUP_WIDTH);
        self.extensions.request(id, request);
    }

    pub(super) fn extension_event(&mut self, event: Event) {
        let Some((id, surface)) = self.extensions.receive(event) else {
            return;
        };
        match surface {
            Surface::Bar => {
                for bar in self.bars.values_mut().filter(|bar| bar.configured) {
                    bar.dirty = true;
                }
            }
            Surface::Card => self.sync_widget(),
            Surface::Popup => {
                let Some((bar_id, open)) = self.extension_popup() else {
                    return;
                };
                let size = self.popup_size(bar_id, id);
                if open != id {
                    return;
                }
                if let (Some(popup), Some((width, height))) = (self.popup.as_mut(), size) {
                    if (popup.w, popup.h) != (width, height) {
                        popup.w = width;
                        popup.h = height;
                        popup.drawn_hash = 0;
                        popup.layer.set_size(width as u32, height as u32);
                        popup.layer.commit();
                    }
                    popup.dirty = true;
                }
            }
        }
    }
}

const REMOVE_HEIGHT: i32 = 44;
pub(super) const LOADING_SIZE: (i32, i32) = (POPUP_WIDTH, 44);
pub(super) const REMOVE_ONLY: (i32, i32) = (200, REMOVE_HEIGHT);

pub(super) fn remove_at(w: i32, h: i32, (x, y): (f64, f64)) -> bool {
    (4.0..(w - 4) as f64).contains(&x)
        && ((h - REMOVE_HEIGHT + 4) as f64..(h - 4) as f64).contains(&y)
}

pub(super) fn draw_remove(
    cv: &mut ferron_ui::gfx::Canvas<'_>,
    fonts: &mut ferron_ui::font::Fonts,
    theme: ThemeKind,
    scale: f32,
    hovered: bool,
) {
    use ferron_ui::gfx::Rect;
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let top = cv.h - px(REMOVE_HEIGHT);
    let rect = Rect::new(px(4), top + px(4), cv.w - px(8), px(REMOVE_HEIGHT - 8));
    let color = if hovered {
        cv.fill_rounded_rect(rect, 12. * scale, Color::rgb(190, 48, 55));
        Color::WHITE
    } else if theme == ThemeKind::Black {
        crate::bar::components::utils::black_blur(cv, rect, 12. * scale);
        Color::WHITE
    } else {
        ferron_ui::white_blur(cv, rect, 12. * scale);
        Color::rgb(24, 27, 33)
    };
    fonts.draw(
        cv,
        px(18),
        top + px(27),
        px(13) as u16,
        color,
        "Remove from topbar",
    );
}

impl ShellApp {
    pub(super) fn remove_topbar_extension(&mut self, id: &'static str) {
        use crate::bar::preferences;
        let result = preferences::load().and_then(|mut prefs| {
            prefs.items.retain(|item| *item != Item::Extension(id));
            preferences::save(&prefs)?;
            Ok(prefs)
        });
        match result {
            Ok(prefs) => {
                self.close_popup();
                self.status_items = prefs.items;
                self.show_app_menu = prefs.show_app_menu;
                self.bar_hovered = HoverTarget::None;
                self.request_extensions();
                self.mark_all_dirty();
            }
            Err(error) => eprintln!("Ferron: cannot remove {id} from topbar: {error}"),
        }
    }
}

#[test]
fn removal_only_hits_the_action_row() {
    let (w, h) = REMOVE_ONLY;
    assert!(remove_at(w, h, (25., 20.)));
    assert!(!remove_at(w, h, (25., 0.)));
    assert!(!remove_at(w, h, (1., 20.)));
    assert!(!remove_at(w, h, (w as f64, 20.)));
}
