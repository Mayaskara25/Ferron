use super::*;
use chrono::{DateTime, Datelike, Local};
use ferron_notifications::center_text::{CenterText, Line};
use ferron_services::services::notifications::model::HistoryItem;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const ROW: i32 = 94;
const HEADER: i32 = 52;
type Group = Vec<Arc<HistoryItem>>;

#[derive(Default)]
pub(super) struct Center {
    groups: Vec<Group>,
    text: Option<CenterText>,
    expanded: Option<String>,
    slide: Option<Instant>,
    closing: bool,
    drop_start: Option<Instant>,
    scroll: i32,
    limit: i32,
    hits: Vec<(Rect, Action)>,
}

#[derive(Clone)]
enum Action {
    Close,
    Clear,
    Toggle(String),
    Remove(u32),
}

fn progress(start: Option<Instant>) -> f32 {
    start.map_or(1., |t| {
        1. - (1. - (t.elapsed().as_secs_f32() / 0.22).min(1.)).powi(3)
    })
}

fn group(items: &[Arc<HistoryItem>]) -> Vec<Group> {
    let mut groups: Vec<Group> = vec![];
    for item in items {
        if let Some(group) = groups.iter_mut().find(|g| g[0].sender == item.sender) {
            group.push(item.clone());
        } else {
            groups.push(vec![item.clone()]);
        }
    }
    groups
}

impl ShellApp {
    pub(super) fn toggle_center(&mut self, id: u32) {
        if self
            .popup
            .as_ref()
            .is_some_and(|p| p.kind == PopupKind::Center && p.bar_id == id)
        {
            self.center.close();
            return;
        }
        self.close_popup();
        let Some(bar) = self.bars.get(&id) else {
            return;
        };
        let height = self
            .outputs
            .info(&bar.output)
            .and_then(|o| o.logical_size)
            .map_or(700, |(_, h)| h - bar.h - 84)
            .clamp(154, 1100);
        let w = bar.w.min(408);
        let x = bar.w - w;
        self.show_popup(id, 0, PopupKind::Center, (w, height), x, 1.);
        self.center = Center {
            slide: Some(Instant::now()),
            ..Default::default()
        };
        ferron_notifications::set_center_open(true);
    }

    pub(super) fn tick_center(&mut self, timeout: &mut Option<Duration>) {
        let Some(p) = self.popup.as_mut().filter(|p| p.kind == PopupKind::Center) else {
            return;
        };
        let c = &mut self.center;
        if c.closing && progress(c.slide) >= 1. {
            self.close_popup();
            return;
        }
        if let Some(shared) = ferron_notifications::center_store() {
            let store = shared.lock().unwrap();
            let count: usize = c.groups.iter().map(Vec::len).sum();
            if count != store.history.len()
                || store
                    .history
                    .first()
                    .is_some_and(|first| !Arc::ptr_eq(first, &c.groups[0][0]))
            {
                c.groups = group(&store.history);
                p.dirty = true;
            }
        }
        let mut moving = false;
        for t in [&mut c.slide, &mut c.drop_start] {
            if t.is_some() {
                p.dirty = true;
                if progress(*t) >= 1. {
                    *t = None;
                } else {
                    moving = true
                }
            }
        }
        let interval = Duration::from_millis(if moving { 16 } else { 300 });
        *timeout = Some(timeout.unwrap_or(interval).min(interval));
    }
}

impl Center {
    fn close(&mut self) {
        if !self.closing {
            self.slide = Some(Instant::now());
            self.closing = true;
        }
    }

    pub(super) fn pointer(&mut self, event: &PointerEvent) {
        match &event.kind {
            PointerEventKind::Axis { vertical, .. } => {
                let delta = if vertical.value120 != 0 {
                    vertical.value120.saturating_mul(ROW) / 120
                } else {
                    (vertical.absolute * 2.).round() as i32
                };
                self.scroll = self.scroll.saturating_add(delta).clamp(0, self.limit);
            }
            PointerEventKind::Press {
                button: BTN_LEFT, ..
            } => {
                let (x, y) = (event.position.0 as i32, event.position.1 as i32);
                let Some((_, action)) =
                    self.hits.iter().rev().find(|(r, _)| {
                        (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y)
                    })
                else {
                    return;
                };
                match action.clone() {
                    Action::Close => self.close(),
                    Action::Toggle(name) => {
                        self.expanded = (self.expanded.as_ref() != Some(&name)).then_some(name);
                        self.drop_start = Some(Instant::now());
                        if let Some(sender) = &self.expanded {
                            self.scroll = self
                                .groups
                                .iter()
                                .take_while(|g| &g[0].sender != sender)
                                .map(|g| ROW + if g.len() > 1 { 12 } else { 0 })
                                .sum();
                        }
                    }
                    action => {
                        if let Some(shared) = ferron_notifications::center_store() {
                            shared
                                .lock()
                                .unwrap()
                                .history
                                .retain(|item| matches!(action,Action::Remove(id) if id!=item.id));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn draw(&mut self, cv: &mut Canvas<'_>, fonts: &mut Fonts, theme: ThemeKind) {
        let s = cv.scale;
        let px = |n: i32| (n as f32 * s).round() as i32;
        let w = (cv.w as f32 / s).round() as i32;
        let h = (cv.h as f32 / s).round() as i32;
        let slide = progress(self.slide);
        let x = 14 + ((if self.closing { slide } else { 1. - slide }) * w as f32).round() as i32;
        let width = w - 28;
        let dark = theme == ThemeKind::Black;
        let fg = if dark {
            Color::WHITE
        } else {
            Color::rgb(24, 26, 34)
        };
        let panel = if dark {
            Color::rgba(9, 11, 17, 102)
        } else {
            Color::rgba(253, 254, 255, 132)
        };

        let border = if dark {
            Color::rgba(255, 255, 255, 35)
        } else {
            Color::rgba(255, 255, 255, 100)
        };

        let button_bg = if dark {
            Color::rgba(0, 0, 0, 86)
        } else {
            Color::rgba(255, 255, 255, 120)
        };
        let box_at = |x, y, w, h| Rect::new(px(x), px(y), px(w), px(h));
        self.hits.clear();
        let expanded = |g: &Group| g.len() > 1 && Some(&g[0].sender) == self.expanded.as_ref();
        let total: i32 = self
            .groups
            .iter()
            .map(|g| {
                if expanded(g) {
                    ROW * g.len() as i32
                } else {
                    ROW + if g.len() > 1 { 12 } else { 0 }
                }
            })
            .sum();
        let h = if h >= 418 && width >= 236 {
            let today = Local::now().date_naive();
            let first = today.with_day(1).unwrap();
            let offset = first.weekday().num_days_from_monday();
            let days = (first.checked_add_months(chrono::Months::new(1)).unwrap() - first)
                .num_days() as u32;
            let rows = (offset + days).div_ceil(7) as i32;
            let height = 76 + rows * 30;
            let bottom = (HEADER + total.max(76)).min(h - height - 20);
            let panel_width = width.min(264);
            let left = x + width - panel_width;
            let top = bottom + 12;
            let rect = box_at(left, top, panel_width, height);
            cv.add_blur_rounded_rect(rect, 24. * s);
            cv.fill_rounded_rect(
                rect,
                24. * s,
                if dark {
                    Color::rgba(34, 34, 36, 228)
                } else {
                    Color::rgba(255, 255, 255, 224)
                },
            );
            let red = Color::rgb(246, 55, 65);
            let muted = if dark {
                Color::rgb(174, 174, 182)
            } else {
                Color::rgb(96, 96, 106)
            };
            let month = today.format("%B").to_string().to_uppercase();
            fonts.draw_styled(
                cv,
                px(left + 19),
                px(top + 27),
                true,
                px(14) as u16,
                red,
                &month,
            );
            let center = |col: i32| left + 10 + (panel_width - 20) * (2 * col + 1) / 14;
            let mut cell = |col: i32, y: i32, text: &str, active: bool| {
                let cx = px(center(col));
                if active {
                    cv.fill_rounded_rect(
                        Rect::new(cx - px(14), px(y - 14), px(28), px(28)),
                        14. * s,
                        red,
                    );
                }
                let color = if active {
                    Color::WHITE
                } else if col >= 5 {
                    muted
                } else {
                    fg
                };
                let size = px(15) as u16;
                let tw = fonts.measure_styled(true, size, text).0;
                fonts.draw_styled(cv, cx - tw / 2, px(y + 5), true, size, color, text);
            };
            for (col, name) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
                cell(col as i32, top + 50, name, false);
            }
            for day in 1..=days {
                let index = (offset + day - 1) as i32;
                cell(
                    index % 7,
                    top + 80 + index / 7 * 30,
                    &day.to_string(),
                    day == today.day(),
                );
            }
            bottom
        } else {
            h
        };
        let empty = "No Recent Notifications";
        let empty_x = x
            + (width
                - (fonts.measure_styled(true, px(16) as u16, empty).0 as f32 / s).round() as i32)
                / 2;
        let mut label = |cv: &mut Canvas<'_>, x, y, size, bold, color, text: &str, space| {
            let size = px(size).max(1) as u16;
            let mut line = text.to_string();
            if fonts.measure_styled(bold, size, &line).0 > px(space) {
                let mut end = 0;
                for (i, c) in text.char_indices() {
                    if fonts
                        .measure_styled(bold, size, &text[..i + c.len_utf8()])
                        .0
                        > px(space - 14)
                    {
                        break;
                    }
                    end = i + c.len_utf8();
                }
                line.truncate(end);
                line.push('…');
            }
            fonts.draw_styled(cv, px(x), px(y), bold, size, color, &line);
        };
        for (dy, color) in [(1, Color::rgba(0, 0, 0, 180)), (0, Color::WHITE)] {
            label(
                cv,
                x + 3,
                33 + dy,
                19,
                true,
                color,
                "Notification Center",
                width - 106,
            );
        }
        if !self.groups.is_empty() {
            let r = box_at(x + width - 100, 12, 68, 26);
            cv.add_blur_rounded_rect(r, 13. * s);
            cv.fill_rounded_rect(r, 13. * s, button_bg);
            cv.stroke_rounded_rect(r, 13. * s, s, border);
            label(cv, x + width - 89, 29, 12, false, fg, "Clear All", 54);
            self.hits
                .push((Rect::new(x + width - 100, 12, 68, 26), Action::Clear));
        }
        let close = box_at(x + width - 26, 12, 26, 26);
        cv.add_blur_rounded_rect(close, 13. * s);
        cv.fill_rounded_rect(close, 13. * s, button_bg);
        cv.stroke_rounded_rect(close, 13. * s, s, border);
        label(cv, x + width - 20, 31, 19, false, fg, "×", 22);
        self.hits
            .push((Rect::new(x + width - 28, 10, 30, 30), Action::Close));
        if self.groups.is_empty() {
            self.limit = 0;
            self.scroll = 0;
            // Leave the desktop visible and clickable behind the empty message.
            for (dx, dy, alpha) in [
                (-2, 1, 38),
                (2, 1, 38),
                (0, 3, 45),
                (-1, 0, 65),
                (1, 0, 65),
                (0, 1, 150),
            ] {
                label(
                    cv,
                    empty_x + dx,
                    HEADER + 44 + dy,
                    16,
                    true,
                    Color::rgba(0, 0, 0, alpha),
                    empty,
                    width,
                );
            }
            label(
                cv,
                empty_x,
                HEADER + 44,
                16,
                true,
                Color::WHITE,
                empty,
                width,
            );
            return;
        }
        self.limit = (total + HEADER - h).max(0);
        self.scroll = self.scroll.min(self.limit);
        let mut top = HEADER - self.scroll;
        let drop = progress(self.drop_start);
        for g in &self.groups {
            let open = expanded(g);
            let count = if open { g.len() } else { 1 };
            for i in (0..count).rev() {
                let y = top + (i as f32 * ROW as f32 * drop).round() as i32;
                if y < HEADER - 1 || y + 84 > h {
                    continue;
                }
                let item = &g[i];
                let r = box_at(x, y, width, 84);
                let stacked = g.len() > 1 && !open;
                let depth = if stacked {
                    (g.len() - 1).min(2) as i32
                } else {
                    0
                };
                for j in (1..=6).rev() {
                    cv.fill_rounded_rect(
                        box_at(x - j, y + 3 - j, width + j * 2, 84 + j * 2 + depth * 5),
                        (20 + j) as f32 * s,
                        Color::rgba(0, 0, 0, 3),
                    );
                }
                for j in (1..=depth).rev() {
                    let stack_rect = box_at(x + j * 10, y + j * 6, width - j * 20, 84);

                    let radius = 20.0 * s;

                    cv.add_blur_rounded_rect(stack_rect, radius);

                    cv.fill_rounded_rect(
                        stack_rect,
                        radius,
                        panel.alpha(if j == 2 { 25 } else { 45 }),
                    );
                }
                cv.add_blur_rounded_rect(r, 20. * s);
                cv.fill_rounded_rect(r, 20. * s, panel);
                cv.stroke_rounded_rect(r, 20. * s, s, border);
                if let Some(icon) = &item.icon {
                    let side = px(38);
                    for dy in 0..side {
                        for dx in 0..side {
                            let offset = 4
                                * ((dy as u32 * icon.height / side as u32) * icon.width
                                    + dx as u32 * icon.width / side as u32)
                                    as usize;
                            let p = &icon.rgba[offset..offset + 4];
                            cv.blend_premul(
                                px(x + 15) + dx,
                                px(y + 23) + dy,
                                u32::from_be_bytes([p[3], p[0], p[1], p[2]]),
                            );
                        }
                    }
                }
                let left = x + 66;
                let when = DateTime::<Local>::from(item.received)
                    .format("%-I:%M %p")
                    .to_string();
                let sender = if stacked {
                    format!("{}  ·  {}", item.sender, g.len())
                } else if open && i == 0 {
                    format!("{}  ·  Show less", item.sender)
                } else {
                    item.sender.clone()
                };
                let text = self.text.get_or_insert_with(CenterText::default);
                let mut line = |role, content: &str, x0, top, space, opacity| {
                    let len = px(space).max(1);
                    let pixels = text.line(
                        role,
                        content,
                        s,
                        len as u32,
                        [fg.r() as u8, fg.g() as u8, fg.b() as u8, opacity],
                    );
                    for (i, p) in pixels.chunks_exact(4).enumerate() {
                        if p[3] != 0 {
                            cv.blend_premul(
                                px(x0) + i as i32 % len,
                                px(y + top) + i as i32 / len,
                                u32::from_be_bytes([p[3], p[0], p[1], p[2]]),
                            );
                        }
                    }
                };
                line(Line::Sender, &sender, left, 11, width - 168, 225);
                line(Line::Sender, &when, x + width - 93, 11, 62, 215);
                line(Line::Title, &item.summary, left, 30, width - 80, 255);
                line(Line::Body, &item.body, left, 52, width - 80, 240);
                if g.len() > 1 && i == 0 {
                    self.hits.push((
                        Rect::new(x, y, width, 84 + depth * 6),
                        Action::Toggle(item.sender.clone()),
                    ));
                }
                label(
                    cv,
                    x + width - 25,
                    y + 23,
                    16,
                    false,
                    fg.alpha(165),
                    "×",
                    20,
                );
                self.hits.push((
                    Rect::new(x + width - 32, y, 32, 34),
                    Action::Remove(item.id),
                ));
            }
            top += if open {
                ROW + ((count - 1) as f32 * ROW as f32 * drop).round() as i32
            } else {
                ROW + if g.len() > 1 { 12 } else { 0 }
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferron_services::services::notifications::{model::Store, Notification};

    fn push(store: &mut Store, id: u32, sender: &str, transient: bool) {
        store.replace(Notification {
            id,
            app_name: sender.into(),
            summary: format!("Update {id}"),
            body: "Details".into(),
            icon: None,
            timeout: None,
            default_action: false,
        });
        store.remember(sender, transient);
    }

    #[test]
    fn history_survives_expiry_but_skips_transient_and_replaced_previews() {
        let mut store = Store::default();
        store.keep_history = true;
        for id in 1..=70 {
            push(&mut store, id, "Browser", false);
        }
        push(&mut store, 70, "Editor", false);
        push(&mut store, 71, "Private", true);
        store.items.clear();
        assert_eq!(store.history.len(), 64);
        assert_eq!(store.history[0].sender, "Editor");
        assert_eq!(store.history[1].id, 69);
        store.remove(70);
        assert_eq!(store.history.len(), 63);
    }

    #[test]
    fn calendar_sits_below_notifications() {
        let mut fonts = Fonts::new();
        let mut center = Center::default();
        let mut pixels = vec![0; 408 * 640];
        let mut cv = Canvas::new(&mut pixels, 408, 640);
        center.draw(&mut cv, &mut fonts, ThemeKind::Black);
        assert!(cv
            .blur_rects
            .iter()
            .any(|r| r.y > HEADER + 44 && r.w == 264 && r.h >= 148 && r.y + r.h <= 640));
        assert!(cv.buf.iter().any(|&pixel| (pixel >> 16) & 255 > 230 && pixel & 255 < 90));
    }

    #[test]
    fn empty_message_has_no_panel_and_single_cards_blur() {
        let mut fonts = Fonts::new();
        let mut store = Store::default();
        store.keep_history = true;
        push(&mut store, 1, "Editor", false);
        for theme in [ThemeKind::White, ThemeKind::Black] {
            let mut center = Center::default();
            let mut pixels = vec![0; 408 * 300];
            let mut cv = Canvas::new(&mut pixels, 408, 300);
            center.draw(&mut cv, &mut fonts, theme);
            assert!(cv.blur_rects.iter().all(|r| r.y + r.h <= HEADER));
            assert!(cv.buf[70 * 408..120 * 408].iter().any(|&p| p != 0));
            assert_eq!(cv.buf[90 * 408 + 40], 0);
            center.groups = group(&store.history);
            center.draw(&mut cv, &mut fonts, theme);
            assert!(cv.blur_rects.iter().any(|r| r.y >= HEADER && r.w > 300));
            assert!((1..200).contains(&(cv.buf[90 * 408 + 40] >> 24)));
        }
    }

    #[test]
    fn stacks_preserve_recency_and_expand_into_individual_cards() {
        let mut store = Store::default();
        store.keep_history = true;
        push(&mut store, 1, "Editor", false);
        push(&mut store, 2, "Browser", false);
        push(&mut store, 3, "Editor", false);
        let mut center = Center {
            groups: group(&store.history),
            ..Default::default()
        };
        assert_eq!(center.groups.len(), 2);
        assert_eq!(center.groups[0][1].id, 1);
        let mut fonts = Fonts::new();
        let mut pixels = vec![0; 408 * 640];
        let mut cv = Canvas::new(&mut pixels, 408, 640);
        for (expanded, count) in [(None, 2), (Some("Editor".into()), 3)] {
            center.expanded = expanded;
            center.draw(&mut cv, &mut fonts, ThemeKind::Black);
            assert_eq!(
                center
                    .hits
                    .iter()
                    .filter(|(_, a)| matches!(a, Action::Remove(_)))
                    .count(),
                count
            );
            assert_eq!(cv.buf[630 * 408 + 150], 0);
        }
    }
}
