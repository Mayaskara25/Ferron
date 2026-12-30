use super::desktop_widget::Kind;
use super::*;
use crate::bar::codex;
use chrono::{DateTime, Local};
use ferron_notifications::center_text::{CenterText, Line};
use ferron_services::services::notifications::model::HistoryItem;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const ROW: i32 = 94;
const HEADER: i32 = 52;
// Feather locally so the wallpaper and input region remain clear between controls.
fn shadow(cv: &mut Canvas<'_>, rect: Rect, spread: f32, opacity: f32) {
    let cx = rect.x as f32 + rect.w as f32 * 0.5;
    let cy = rect.y as f32 + rect.h as f32 * 0.5 + 2. * cv.scale;
    let half = (rect.w - rect.h).max(0) as f32 * 0.5;
    let radius = rect.h as f32 * 0.5 + spread * cv.scale;
    for y in ((cy - radius) as i32).max(0)..((cy + radius).ceil() as i32).min(cv.h) {
        let dy = (y as f32 + 0.5 - cy) / radius;
        for x in
            ((cx - half - radius) as i32).max(0)..((cx + half + radius).ceil() as i32).min(cv.w)
        {
            let dx = ((x as f32 + 0.5 - cx).abs() - half).max(0.) / radius;
            let falloff = (1. - dx * dx - dy * dy).max(0.);
            let edge = (x + 1).min(cv.w - x).min(y + 1).min(cv.h - y) as f32;
            let fade = (edge / (10. * cv.scale)).min(1.);
            let alpha = (opacity * falloff * falloff * fade).round() as u32;
            cv.blend_premul(x, y, alpha << 24);
        }
    }
}

// Symmetric round-ended strokes, independent of font bearings and fractional scaling.
fn close_mark(cv: &mut Canvas<'_>, bounds: Rect, color: Color, opacity: f32) {
    let cx = bounds.x as f32 + bounds.w as f32 * 0.5;
    let cy = bounds.y as f32 + bounds.h as f32 * 0.5;
    let arm = 3.6 * cv.scale;
    for y in bounds.y..bounds.y + bounds.h {
        for x in bounds.x..bounds.x + bounds.w {
            let dx = (x as f32 + 0.5 - cx).abs();
            let dy = (y as f32 + 0.5 - cy).abs();
            let t = ((dx + dy) * 0.5).min(arm);
            let coverage = (0.75 * cv.scale + 0.5 - (dx - t).hypot(dy - t)).clamp(0., 1.);
            cv.blend_premul(
                x,
                y,
                color.alpha((opacity * coverage).round() as u8).premul(),
            );
        }
    }
}

type Group = Vec<Arc<HistoryItem>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Alignment {
    Left,
    Center,
    #[default]
    Right,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct WidgetLayout {
    calendar: Alignment,
    codex: Option<Alignment>,
    weather_first: bool,
    codex_first: bool,
}

#[derive(Clone, Copy)]
struct Drag {
    kind: Kind,
    start: (i32, i32),
    delta: (i32, i32),
    column: i32,
}

impl WidgetLayout {
    fn path() -> std::path::PathBuf {
        crate::bar::preferences::path().with_file_name("widget-layout.json")
    }

    fn load() -> Self {
        std::fs::read(Self::path())
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_else(|| {
                let calendar =
                    std::fs::read(Self::path().with_file_name("calendar-alignment.json"))
                        .ok()
                        .and_then(|data| serde_json::from_slice(&data).ok())
                        .unwrap_or_default();
                Self {
                    calendar,
                    ..Default::default()
                }
            })
    }

    fn place(&mut self, drag: Drag, room: i32, both: bool, weather: bool) {
        let (dx, dy) = drag.delta;
        if weather && dy.abs() > 60 {
            self.weather_first = if drag.kind == Kind::Weather {
                dy < 0
            } else {
                dy > 0
            };
        }
        if drag.kind == Kind::Weather {
            return;
        }
        if both && !weather && dy.abs() > 60 {
            self.codex_first = if drag.kind == Kind::Codex {
                dy < 0
            } else {
                dy > 0
            };
        }
        if dx.abs() < 4 || room == 0 {
            return;
        }
        let next = Alignment::snap((drag.column + dx).clamp(0, room), room);
        let opposite = match next {
            Alignment::Left => Alignment::Right,
            Alignment::Right => Alignment::Left,
            Alignment::Center => Alignment::Center,
        };
        if drag.kind == Kind::Calendar {
            self.calendar = next;
            if both && next != Alignment::Center {
                self.codex = Some(opposite);
            }
        } else {
            self.codex = Some(next);
            if both && next != Alignment::Center {
                self.calendar = opposite;
            }
        }
    }

    fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, serde_json::to_vec(self)?)
    }
}

impl Alignment {
    fn snap(offset: i32, room: i32) -> Self {
        if offset < room / 4 {
            Self::Left
        } else if offset > room * 3 / 4 {
            Self::Right
        } else {
            Self::Center
        }
    }
    fn offset(self, room: i32) -> i32 {
        match self {
            Self::Left => 0,
            Self::Center => room / 2,
            Self::Right => room,
        }
    }
}

#[derive(Default)]
pub(super) struct Center {
    pub(super) calendar_hidden: bool,
    pub(super) codex: Option<codex::Card>,
    pub(super) weather: Option<Arc<weather::Card>>,
    editing: bool,
    lift: Option<Instant>,
    layout: WidgetLayout,
    drag: Option<Drag>,
    room: i32,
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
    EditWidgets,
    Gallery,
    MoveWidget(Kind, i32),
    Close,
    Clear,
    Toggle(String),
    Remove(u32),
}

pub(super) use ferron_calendar_widget::Calendar;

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
        let w = bar.w.min(weather::WIDTH + 28 + SCRIM_FADE_LEFT);
        let x = bar.w - w;
        self.show_popup(id, 0, PopupKind::Center, (w, height), x, 1.);
        self.center = Center {
            calendar_hidden: !self.widgets.center,
            codex: self.widgets.codex_center.then_some(self.usage.codex.card),
            weather: if self.widgets.weather_center {
                self.weather.card.clone()
            } else {
                None
            },
            layout: WidgetLayout::load(),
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
        for t in [&mut c.slide, &mut c.drop_start, &mut c.lift] {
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

    pub(super) fn scrollable(&self) -> bool {
        (!self.calendar_hidden || self.weather.is_some() || self.codex.is_some()) && self.limit > 0
    }

    pub(super) fn handles(&self, event: &PointerEvent) -> bool {
        match &event.kind {
            PointerEventKind::Axis { .. } => self.limit > 0 && self.drag.is_none(),
            PointerEventKind::Press {
                button: BTN_LEFT, ..
            } => true,
            PointerEventKind::Motion { .. }
            | PointerEventKind::Release {
                button: BTN_LEFT, ..
            } => self.drag.is_some(),
            _ => false,
        }
    }

    pub(super) fn pointer(&mut self, event: &PointerEvent) {
        match &event.kind {
            PointerEventKind::Motion { .. } => {
                if let Some(drag) = &mut self.drag {
                    drag.delta = (
                        event.position.0.round() as i32 - drag.start.0,
                        event.position.1.round() as i32 - drag.start.1,
                    );
                }
            }
            PointerEventKind::Release {
                button: BTN_LEFT, ..
            } => {
                if let Some(drag) = self.drag.take() {
                    self.layout.place(
                        drag,
                        self.room,
                        !self.calendar_hidden && self.codex.is_some(),
                        self.weather.is_some(),
                    );
                    if let Err(e) = self.layout.save() {
                        eprintln!("Could not save widget layout: {e}");
                    }
                }
            }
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
                    Action::MoveWidget(kind, column) => {
                        self.drag = Some(Drag {
                            kind,
                            column,
                            start: (x, y),
                            delta: (0, 0),
                        })
                    }
                    Action::EditWidgets => {
                        self.editing = !self.editing;
                        self.lift = Some(Instant::now());
                        self.drag = None;
                        if self.editing {
                            self.scroll = self.limit;
                        }
                    }
                    Action::Gallery => {
                        self.close();
                        global_menu::trigger_action(global_menu::MenuAction::IpcSpawn(vec![
                            "ferron-settings".into(),
                            "--widgets".into(),
                        ]));
                    }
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
                    action @ (Action::Clear | Action::Remove(_)) => {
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
        let pad_left = (w - (weather::WIDTH + 28)).max(0);
        let slide = progress(self.slide);
        let x = pad_left
            + 14
            + ((if self.closing { slide } else { 1. - slide }) * w as f32).round() as i32;
        let width = w - pad_left - 28;
        let dark = theme == ThemeKind::Black;
        let fg = if dark {
            Color::WHITE
        } else {
            Color::rgb(24, 26, 34)
        };
        let glass_style = if dark {
            ferron_ui::GlassMode::Dark
        } else {
            ferron_ui::GlassMode::Light
        }
        .style()
        .for_backdrop(cv.glass_backdrop);
        let panel = glass_style.fill_top;

        let border = glass_style.rim_side;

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
        let show_footer = h >= 320 && width >= 212;
        let has_calendar = show_footer && !self.calendar_hidden;
        let has_weather = show_footer && self.weather.is_some();
        let has_codex = show_footer && self.codex.is_some();
        let has_widgets = has_calendar || has_weather || has_codex;
        let calendar = Calendar::current();
        let calendar_height = if has_calendar { calendar.height() } else { 0 };
        self.room = (width - 212).max(0);
        if !has_widgets {
            self.editing = false;
            self.drag = None;
        }
        let offset = self.layout.calendar.offset(self.room);
        let column = self
            .layout
            .codex
            .map(|a| a.offset(self.room))
            .unwrap_or_else(|| {
                if has_calendar {
                    self.room - offset
                } else {
                    self.room / 2
                }
            });
        let paired = has_calendar && has_codex && (offset - column).abs() >= codex::WIDTH + 12;
        let stacked = has_calendar && has_codex && !paired;
        let step = calendar.height() + 12;
        let small_height = if stacked {
            calendar_height + step
        } else if has_codex {
            calendar.height()
        } else {
            calendar_height
        };
        let weather_height = if has_weather { weather::HEIGHT } else { 0 };
        let gap = if has_weather && small_height > 0 {
            12
        } else {
            0
        };
        let height = small_height + weather_height + gap;
        let small_top = if self.layout.weather_first {
            weather_height + gap
        } else {
            0
        };
        let weather_top = if self.layout.weather_first {
            0
        } else {
            small_height + gap
        };
        let history_height = total.max(76);
        // With widgets, scroll the entire stack. Otherwise preserve the normal history viewport.
        let footer = if show_footer { 58 } else { 0 };
        self.limit = (HEADER + history_height + height + footer - h).max(0);
        self.scroll = self.scroll.clamp(0, self.limit);
        let bottom = HEADER + history_height - self.scroll;
        if cv.glass_backdrop == ferron_ui::GlassBackdrop::Window {
            let content_bottom = (bottom + height + footer).clamp(HEADER + 76, h);
            let scrim_tint = if dark {
                Color::rgba(14, 16, 22, 130)
            } else {
                Color::rgba(244, 247, 253, 164)
            };
            let scrim_left = (x - SCRIM_FADE_LEFT - 14).max(0);
            let scrim_bottom = (content_bottom + 44).min(h);
            draw_feathered_scrim(
                cv,
                px(scrim_left),
                px(scrim_bottom),
                px(12),
                px(SCRIM_FADE_LEFT),
                if scrim_bottom < h { px(80) } else { 0 },
                scrim_tint,
            );
        }
        if show_footer {
            let left = x + offset;
            let lift = if self.editing {
                progress(self.lift)
            } else {
                1. - progress(self.lift)
            };
            let top = bottom + 12 - (lift * 5.).round() as i32;
            let mut cards = [
                (
                    Kind::Calendar,
                    has_calendar,
                    offset,
                    small_top
                        + if stacked && self.layout.codex_first {
                            step
                        } else {
                            0
                        },
                    212,
                    calendar_height,
                ),
                (
                    Kind::Codex,
                    has_codex,
                    column,
                    small_top
                        + if stacked && !self.layout.codex_first {
                            step
                        } else {
                            0
                        },
                    codex::WIDTH,
                    calendar.height(),
                ),
                (
                    Kind::Weather,
                    has_weather,
                    0,
                    weather_top,
                    width,
                    weather_height,
                ),
            ];
            // Paint the dragged card last without changing the stack or scroll range until release.
            if let Some(drag) = self.drag {
                if let Some(index) = cards
                    .iter()
                    .position(|&(kind, visible, ..)| kind == drag.kind && visible)
                {
                    cards.swap(index, 2);
                } else {
                    self.drag = None;
                }
            }
            for (kind, visible, col, row, cw, ch) in cards {
                if !visible {
                    continue;
                }
                let active = self.drag.filter(|drag| drag.kind == kind);
                let (dx, dy) = active.map_or((0, 0), |drag| drag.delta);
                let cx = x + (col + dx).clamp(0, width - cw);
                let cy = top + (row + dy).clamp(0, height - ch);
                if cy >= h || cy + ch <= 0 {
                    continue;
                }
                if self.editing {
                    let ink = if active.is_some() {
                        Color::rgb(103, 189, 255)
                    } else {
                        Color::rgba(92, 163, 255, 210)
                    };
                    cv.fill_rounded_rect(
                        box_at(cx - 2, cy + 3, cw + 4, ch + 4),
                        22. * s,
                        Color::rgba(0, 0, 0, 85),
                    );
                    cv.stroke_rounded_rect(
                        box_at(cx - 4, cy - 4, cw + 8, ch + 8),
                        23. * s,
                        2. * s,
                        ink,
                    );
                    self.hits
                        .push((Rect::new(cx, cy, cw, ch), Action::MoveWidget(kind, col)));
                }
                match kind {
                    Kind::Calendar => calendar.draw(cv, fonts, theme, cx, cy),
                    Kind::Codex => {
                        if let Some(card) = &self.codex {
                            card.draw(cv, fonts, theme, cx, cy, ch);
                        }
                    }
                    Kind::Weather => {
                        if let Some(card) = &self.weather {
                            card.draw(cv, fonts, cx, cy, cw);
                        }
                    }
                }
            }
            let left = if has_weather || has_codex || !has_calendar {
                x + (width - 212) / 2
            } else {
                left
            };
            let y = bottom + height + 22;
            if y < h {
                let mut button = |left: i32, w: i32, title: &str, action: Action| {
                    let rect = box_at(left, y, w, 28);
                    shadow(cv, rect, 12., 96.);
                    cv.add_blur_rounded_rect(rect, 14. * s);
                    cv.fill_rounded_rect(
                        rect,
                        14. * s,
                        if dark {
                            Color::rgba(32, 32, 34, 220)
                        } else {
                            Color::rgba(255, 255, 255, 220)
                        },
                    );
                    cv.stroke_rounded_rect(rect, 14. * s, s, border);
                    let size = px(12) as u16;
                    let tw = fonts.measure_styled(true, size, title).0;
                    fonts.draw_styled(
                        cv,
                        rect.x + (rect.w - tw) / 2,
                        px(y + 18),
                        true,
                        size,
                        fg,
                        title,
                    );
                    self.hits.push((Rect::new(left, y, w, 28), action));
                };
                if !has_widgets {
                    button(left + 24, 164, "Add Widgets…", Action::Gallery);
                } else if self.editing {
                    button(left, 128, "Add Widgets…", Action::Gallery);
                    button(left + 136, 76, "Done", Action::EditWidgets);
                } else {
                    button(left + 48, 116, "Edit Widgets", Action::EditWidgets);
                }
            }
        }
        let h = if has_widgets { h } else { h - footer };
        let empty = "No Recent Notifications";
        let empty_x = x
            + (width
                - (fonts.measure_styled(true, px(16) as u16, empty).0 as f32 / s).round() as i32)
                / 2;
        let title = "Notification Center";
        let title_space = width - if self.groups.is_empty() { 40 } else { 106 };
        let title_width = fonts
            .measure_styled(true, px(19) as u16, title)
            .0
            .min(px(title_space));
        shadow(
            cv,
            Rect::new(px(x + 3), px(15), title_width, px(20)),
            15.,
            92.,
        );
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
            label(cv, x + 3, 32 + dy, 19, true, color, title, title_space);
        }
        if !self.groups.is_empty() {
            let r = box_at(x + width - 100, 12, 68, 26);
            shadow(cv, r, 10., 92.);
            cv.add_blur_rounded_rect(r, 13. * s);
            cv.fill_rounded_rect(r, 13. * s, button_bg);
            cv.stroke_rounded_rect(r, 13. * s, s, border);
            label(cv, x + width - 89, 29, 12, false, fg, "Clear All", 54);
            self.hits
                .push((Rect::new(x + width - 100, 12, 68, 26), Action::Clear));
        }
        let close = box_at(x + width - 26, 12, 26, 26);
        shadow(cv, close, 10., 104.);
        cv.add_blur_rounded_rect(close, 13. * s);
        cv.fill_rounded_rect(close, 13. * s, button_bg);
        cv.stroke_rounded_rect(close, 13. * s, s, border);
        close_mark(cv, close, fg, 245.);
        self.hits
            .push((Rect::new(x + width - 28, 10, 30, 30), Action::Close));
        if self.groups.is_empty() {
            if self.scroll > 16 {
                return;
            }
            shadow(
                cv,
                box_at(empty_x, HEADER + 29, width - 2 * (empty_x - x), 18),
                24.,
                106.,
            );
            label(
                cv,
                empty_x,
                HEADER + 45,
                16,
                true,
                Color::rgba(0, 0, 0, 165),
                empty,
                width,
            );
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
                close_mark(cv, box_at(x + width - 32, y, 32, 34), fg, 165.);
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

const SCRIM_FADE_LEFT: i32 = 64;

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Draws a borderless, content-sized frosted scrim that feathers smoothly to
/// transparent along its top, left, and (when not reaching the screen bottom)
/// bottom edges.
fn draw_feathered_scrim(
    cv: &mut Canvas<'_>,
    left: i32,
    bottom: i32,
    fade_top: i32,
    fade_left: i32,
    fade_bottom: i32,
    tint: Color,
) {
    let x0 = left.clamp(0, cv.w);
    let y1 = bottom.clamp(0, cv.h);
    if x0 >= cv.w || y1 <= 0 || tint.a() == 0 {
        return;
    }

    let blur_x = (x0 + fade_left / 2).min(cv.w);
    let blur_y0 = (fade_top / 2).min(y1);
    let blur_y1 = (y1 - fade_bottom / 2).max(blur_y0);
    if blur_x < cv.w && blur_y1 > blur_y0 {
        let radius = (32.0 * cv.scale.max(1.0)).round();
        cv.add_blur_rounded_rect(
            Rect::new(blur_x, blur_y0, cv.w - blur_x, blur_y1 - blur_y0),
            radius,
        );
    }

    let r = tint.r() as f32;
    let g = tint.g() as f32;
    let b = tint.b() as f32;
    let peak_a = tint.a() as f32;
    let w = cv.w as usize;

    for y in 0..y1 {
        let ft = if fade_top > 0 && y < fade_top {
            smoothstep(y as f32 / fade_top as f32)
        } else {
            1.0
        };
        let fy = if fade_bottom > 0 && y > y1 - fade_bottom {
            smoothstep((y1 - y) as f32 / fade_bottom as f32)
        } else {
            1.0
        };
        let v = ft * fy;
        if v <= 0.0 {
            continue;
        }
        let row = y as usize * w;
        for x in x0..cv.w {
            let fx = if fade_left > 0 && x < x0 + fade_left {
                smoothstep((x - x0) as f32 / fade_left as f32)
            } else {
                1.0
            };
            let a = (peak_a * fx * v).round() as u32;
            if a == 0 {
                continue;
            }
            let pr = ((r * a as f32) / 255.0).round() as u32;
            let pg = ((g * a as f32) / 255.0).round() as u32;
            let pb = ((b * a as f32) / 255.0).round() as u32;
            cv.buf[row + x as usize] = (a << 24) | (pr << 16) | (pg << 8) | pb;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferron_services::services::notifications::{Notification, model::Store};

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
        assert!(
            cv.blur_rects
                .iter()
                .any(|r| r.y > HEADER + 44 && r.w == 212 && r.h >= 118 && r.y + r.h <= 640)
        );
        let button = center
            .hits
            .iter()
            .find(|(_, a)| matches!(a, Action::EditWidgets))
            .unwrap()
            .0;
        assert!(button.y > HEADER + 76 + 158 && button.y + button.h <= 640);
        assert!(
            cv.buf
                .iter()
                .any(|&pixel| (pixel >> 16) & 255 > 230 && pixel & 255 < 90)
        );
    }

    #[test]
    fn edit_mode_snaps_calendar_and_scrolls_only_for_overflow() {
        let mut fonts = Fonts::new();
        let mut store = Store::default();
        store.keep_history = true;
        for (id, name) in [(1, "Editor"), (2, "Browser"), (3, "Mail")] {
            push(&mut store, id, name, false);
        }
        let mut center = Center {
            groups: group(&store.history),
            editing: true,
            ..Default::default()
        };
        let mut pixels = vec![0; 408 * 500];
        let mut cv = Canvas::new(&mut pixels, 408, 500);
        center.draw(&mut cv, &mut fonts, ThemeKind::Black);
        assert!(center.scrollable());
        center.scroll = center.limit;
        for (offset, expected) in [(10, 14), (82, 98), (160, 182)] {
            center.layout.calendar = Alignment::snap(offset, 168);
            center.draw(&mut cv, &mut fonts, ThemeKind::Black);
            assert!(center.hits.iter().any(|(r, a)| matches!(
                a,
                Action::MoveWidget(Kind::Calendar, _)
            ) && r.x == expected
                && r.y + r.h < 500));
        }
        center.calendar_hidden = true;
        center.draw(&mut cv, &mut fonts, ThemeKind::Black);
        assert!(!center.scrollable());
        assert_eq!((center.scroll, center.limit), (0, 0));
    }

    #[test]
    fn editing_lifts_every_card_even_without_calendar() {
        let mut fonts = Fonts::new();
        let mut pixels = vec![0; 464 * 840];
        let mut cv = Canvas::new(&mut pixels, 464, 840);
        for calendar_hidden in [false, true] {
            let mut center = Center {
                calendar_hidden,
                codex: Some(Default::default()),
                weather: Some(Arc::new(weather::Card::loading("Test"))),
                ..Default::default()
            };
            center.draw(&mut cv, &mut fonts, ThemeKind::Black);
            assert!(
                center
                    .hits
                    .iter()
                    .any(|(_, a)| matches!(a, Action::EditWidgets))
            );
            assert!(
                !center
                    .hits
                    .iter()
                    .any(|(_, a)| matches!(a, Action::MoveWidget(..)))
            );
            center.editing = true;
            center.draw(&mut cv, &mut fonts, ThemeKind::Black);
            let card = |kind| {
                center.hits.iter().find_map(|(r, a)| {
                    matches!(a,Action::MoveWidget(k,_) if *k==kind).then_some(*r)
                })
            };
            let codex = card(Kind::Codex).unwrap();
            assert_eq!(codex.y, HEADER + 76 + 12 - 5);
            assert_eq!(card(Kind::Weather).unwrap().y, codex.y + codex.h + 12);
            if calendar_hidden {
                assert!(card(Kind::Calendar).is_none());
            } else {
                let calendar = card(Kind::Calendar).unwrap();
                assert_eq!(calendar.y, codex.y);
                assert_eq!(calendar.x, codex.x + codex.w + 12);
            }
        }
    }

    #[test]
    fn dragging_either_small_card_swaps_sides_and_weather_moves_between_rows() {
        let mut layout = WidgetLayout::default();
        let drag = |kind, column, delta| Drag {
            kind,
            column,
            start: (0, 0),
            delta,
        };
        layout.place(drag(Kind::Codex, 0, (220, 0)), 224, true, true);
        assert_eq!(layout.calendar, Alignment::Left);
        assert_eq!(layout.codex, Some(Alignment::Right));
        layout.place(drag(Kind::Calendar, 0, (224, 0)), 224, true, true);
        assert_eq!(layout.calendar, Alignment::Right);
        assert_eq!(layout.codex, Some(Alignment::Left));
        layout.place(drag(Kind::Weather, 0, (0, -160)), 224, true, true);
        assert!(layout.weather_first);
        layout.place(drag(Kind::Weather, 0, (0, 160)), 224, true, true);
        assert!(!layout.weather_first);
    }

    #[test]
    fn close_mark_is_centered_at_fractional_scales() {
        for side in [26, 33, 39, 52] {
            let mut pixels = vec![0; side * side];
            let mut cv =
                Canvas::with_scale(&mut pixels, side as i32, side as i32, side as f32 / 26.);
            close_mark(
                &mut cv,
                Rect::new(0, 0, side as i32, side as i32),
                Color::WHITE,
                255.,
            );
            assert!(pixels.iter().any(|&p| p != 0));
            for row in pixels.chunks_exact(side) {
                assert!(row.iter().eq(row.iter().rev()));
            }
            assert!(pixels.iter().eq(pixels.iter().rev()));
        }
    }

    #[test]
    fn gallery_stays_available_without_calendar() {
        let mut fonts = Fonts::new();
        let mut center = Center {
            calendar_hidden: true,
            ..Default::default()
        };
        let mut pixels = vec![0; 408 * 640];
        let mut cv = Canvas::new(&mut pixels, 408, 640);
        center.draw(&mut cv, &mut fonts, ThemeKind::White);
        assert!(
            center
                .hits
                .iter()
                .any(|(_, action)| matches!(action, Action::Gallery))
        );
        assert!(!center.scrollable());
        assert!(!cv.blur_rects.iter().any(|r| r.w == 212));
        let (button, _) = center
            .hits
            .iter()
            .find(|(_, a)| matches!(a, Action::Gallery))
            .unwrap();
        assert_eq!(button.x * 2 + button.w, 408);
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

    #[test]
    fn feathered_scrim_fades_smoothly_at_left_and_bottom_edges() {
        let (w, h) = (320, 400);
        let mut buf = vec![0u32; (w * h) as usize];
        let mut cv = Canvas::new(&mut buf, w, h);
        draw_feathered_scrim(&mut cv, 40, 260, 12, 64, 80, Color::rgba(14, 16, 22, 130));
        assert!(!cv.blur_rects.is_empty());

        assert_eq!(cv.buf[(100 * w + 10) as usize] >> 24, 0);
        assert_eq!(cv.buf[(320 * w + 280) as usize] >> 24, 0);

        let interior_a = cv.buf[(100 * w + 280) as usize] >> 24;
        assert_eq!(interior_a, 130);

        let left_mid_a = cv.buf[(100 * w + 72) as usize] >> 24;
        let bottom_mid_a = cv.buf[(220 * w + 280) as usize] >> 24;
        assert!(left_mid_a > 0 && left_mid_a < interior_a);
        assert!(bottom_mid_a > 0 && bottom_mid_a < interior_a);
    }
}
