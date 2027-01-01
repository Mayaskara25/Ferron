use super::*;
use crate::extension_host::Frame;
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

/// Saved by extension id.
#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct WidgetLayout {
    order: Vec<String>,
    align: HashMap<String, Alignment>,
}

/// The format used while the widgets were part of the shell.
#[derive(serde::Deserialize)]
struct LegacyLayout {
    calendar: Alignment,
    codex: Option<Alignment>,
    claude: Option<Alignment>,
    weather_first: bool,
    codex_first: bool,
}

#[derive(Clone, Copy)]
struct Drag {
    id: &'static str,
    start: (i32, i32),
    delta: (i32, i32),
}

const GAP: i32 = 12;

impl WidgetLayout {
    fn path() -> std::path::PathBuf {
        crate::bar::preferences::path().with_file_name("widget-layout.json")
    }

    fn load() -> Self {
        std::fs::read(Self::path())
            .ok()
            .and_then(|data| Self::parse(&data))
            .unwrap_or_default()
    }

    fn parse(data: &[u8]) -> Option<Self> {
        let Ok(old) = serde_json::from_slice::<LegacyLayout>(data) else {
            return serde_json::from_slice(data).ok();
        };
        let mut order = vec!["calendar-widget", "codex-widget", "claude-widget"];
        // In a row, the card on the left comes first.
        if old.codex_first || old.codex == Some(Alignment::Left) {
            order.swap(0, 1);
        }
        order.insert(if old.weather_first { 0 } else { 3 }, "weather-widget");
        let align = [
            ("calendar-widget", Some(old.calendar)),
            ("codex-widget", old.codex),
            ("claude-widget", old.claude),
        ];
        Some(Self {
            order: order.into_iter().map(String::from).collect(),
            align: align
                .into_iter()
                .filter_map(|(id, a)| Some((id.to_owned(), a?)))
                .collect(),
        })
    }

    /// New cards go below the ones that were arranged before.
    fn sort(&self, cards: &mut [Card]) {
        let rank = |id: &str| {
            self.order
                .iter()
                .position(|o| o == id)
                .unwrap_or(usize::MAX)
        };
        cards.sort_by_key(|card| (rank(card.id), card.id));
    }

    /// Two neighbours share a row if they fit. Returns the total height.
    fn pack(&self, cards: &mut [Card], width: i32) -> i32 {
        let mut y = 0;
        let mut i = 0;
        while i < cards.len() {
            let w = cards[i].frame.width.min(width);
            let mut height = cards[i].frame.height;
            let mut x = self
                .align
                .get(cards[i].id)
                .copied()
                .unwrap_or(Alignment::Center)
                .offset(width - w);
            let next = cards.get(i + 1).map(|c| (c.frame.width, c.frame.height));
            let pair = next.filter(|(next, _)| w + GAP + next <= width);
            if let Some((next_w, next_h)) = pair {
                x = 0;
                height = height.max(next_h);
                cards[i + 1].rect = Rect::new(width - next_w, y, next_w, next_h);
            }
            cards[i].rect = Rect::new(x, y, w, cards[i].frame.height);
            y += height + GAP;
            i += 1 + usize::from(pair.is_some());
        }
        (y - GAP).max(0)
    }

    /// Dropping a card on another one swaps them. Otherwise it moves to the
    /// top or bottom, or changes sides in its own row.
    fn place(&mut self, drag: Drag, cards: &[Card], width: i32) {
        let Some(from) = cards.iter().position(|c| c.id == drag.id) else {
            return;
        };
        let rect = cards[from].rect;
        let (x, y) = (
            rect.x + drag.delta.0 + rect.w / 2,
            rect.y + drag.delta.1 + rect.h / 2,
        );
        let mut order: Vec<&str> = cards.iter().map(|c| c.id).collect();
        let bottom = cards.iter().map(|c| c.rect.y + c.rect.h).max().unwrap_or(0);
        let target = cards.iter().position(|c| {
            (c.rect.x..c.rect.x + c.rect.w).contains(&x)
                && (c.rect.y..c.rect.y + c.rect.h).contains(&y)
        });
        match target {
            Some(to) if to != from => order.swap(from, to),
            _ if y < 0 => {
                let id = order.remove(from);
                order.insert(0, id);
            }
            _ if y > bottom => {
                let id = order.remove(from);
                order.push(id);
            }
            _ => {
                let room = width - rect.w;
                if drag.delta.0.abs() >= 4 && room > 0 {
                    let next = Alignment::snap((rect.x + drag.delta.0).clamp(0, room), room);
                    self.align.insert(drag.id.into(), next);
                }
            }
        }
        // Remember the position of cards that are currently hidden.
        let hidden = self.order.iter().filter(|id| !order.contains(&id.as_str()));
        self.order = order
            .iter()
            .map(|id| id.to_string())
            .chain(hidden.cloned())
            .collect();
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

/// An extension card and its place in the widget area.
#[derive(Clone)]
pub(super) struct Card {
    pub(super) id: &'static str,
    pub(super) frame: Arc<Frame>,
    rect: Rect,
}

impl Card {
    pub(super) fn new(id: &'static str, frame: Arc<Frame>) -> Self {
        Self {
            id,
            frame,
            rect: Rect::default(),
        }
    }
}

#[derive(Default)]
pub(super) struct Center {
    cards: Vec<Card>,
    editing: bool,
    lift: Option<Instant>,
    layout: WidgetLayout,
    drag: Option<Drag>,
    width: i32,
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
    MoveWidget(&'static str),
    Close,
    Clear,
    Toggle(String),
    Remove(u32),
}

/// Widest card. Extensions may draw narrower ones on small outputs.
pub(super) const CARD_WIDTH: i32 = 436;

/// Small cards share the height of a month grid so that rows line up.
pub(super) fn card_height() -> i32 {
    use chrono::Datelike;
    let today = Local::now().date_naive();
    let first = today.with_day(1).unwrap_or(today);
    let next = first + chrono::Months::new(1);
    let days = (next - first).num_days() as u32;
    let rows = (first.weekday().num_days_from_monday() + days).div_ceil(7);
    62 + rows as i32 * 24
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
        let w = bar.w.min(CARD_WIDTH + 28);
        let x = bar.w - w;
        self.show_popup(id, 0, PopupKind::Center, (w, height), x, 1.);
        self.center = Center {
            layout: WidgetLayout::load(),
            slide: Some(Instant::now()),
            ..Default::default()
        };
        ferron_notifications::set_center_open(true);
        // Show cached cards at once. The requests refresh them.
        self.sync_widget();
        self.request_extensions();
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
    /// Returns true if the cards look different.
    pub(super) fn set_cards(&mut self, cards: Vec<Card>) -> bool {
        let same = self.cards.len() == cards.len()
            && cards.iter().all(|card| {
                self.cards
                    .iter()
                    .any(|old| old.id == card.id && Arc::ptr_eq(&old.frame, &card.frame))
            });
        if !same {
            self.cards = cards;
        }
        !same
    }

    fn close(&mut self) {
        if !self.closing {
            self.slide = Some(Instant::now());
            self.closing = true;
        }
    }

    #[cfg(test)]
    pub(super) fn scrollable(&self) -> bool {
        !self.cards.is_empty() && self.limit > 0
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
                    self.layout.place(drag, &self.cards, self.width);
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
                    Action::MoveWidget(id) => {
                        self.drag = Some(Drag {
                            id,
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
        let pad_left = (w - (CARD_WIDTH + 28)).max(0);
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
        let has_widgets = show_footer && !self.cards.is_empty();
        if !has_widgets {
            self.editing = false;
            self.drag = None;
        }
        self.width = width;
        self.layout.sort(&mut self.cards);
        let height = if has_widgets {
            self.layout.pack(&mut self.cards, width)
        } else {
            0
        };
        let history_height = total.max(76);
        // With widgets, scroll the entire stack. Otherwise preserve the normal history viewport.
        let footer = if show_footer { 58 } else { 0 };
        self.limit = (HEADER + history_height + height + footer - h).max(0);
        self.scroll = self.scroll.clamp(0, self.limit);
        let bottom = HEADER + history_height - self.scroll;
        if show_footer {
            let lift = if self.editing {
                progress(self.lift)
            } else {
                1. - progress(self.lift)
            };
            let top = bottom + 12 - (lift * 5.).round() as i32;
            let mut cards = if has_widgets {
                self.cards.clone()
            } else {
                vec![]
            };
            // Paint the dragged card last without changing the stack or scroll range until release.
            if let Some(drag) = self.drag {
                if let Some(index) = cards.iter().position(|card| card.id == drag.id) {
                    let card = cards.remove(index);
                    cards.push(card);
                } else {
                    self.drag = None;
                }
            }
            for card in cards {
                let Rect {
                    x: col,
                    y: row,
                    w: cw,
                    h: ch,
                } = card.rect;
                let active = self.drag.filter(|drag| drag.id == card.id);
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
                        .push((Rect::new(cx, cy, cw, ch), Action::MoveWidget(card.id)));
                }
                card.frame.draw(cv, cx, cy);
            }
            let left = x + (width - 212) / 2;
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

#[cfg(test)]
mod tests {
    use super::*;
    use ferron_services::services::notifications::{Notification, model::Store};

    fn card(id: &'static str, width: i32, height: i32) -> Card {
        Card::new(id, Arc::new(Frame::solid(width, height, Color::rgb(250, 60, 60))))
    }
    fn small(id: &'static str) -> Card {
        card(id, 212, 182)
    }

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
    fn cards_sit_below_notifications() {
        let mut fonts = Fonts::new();
        let mut center = Center {
            cards: vec![small("calendar-widget")],
            ..Default::default()
        };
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
    fn edit_mode_snaps_single_cards_and_scrolls_only_for_overflow() {
        let mut fonts = Fonts::new();
        let mut store = Store::default();
        store.keep_history = true;
        for (id, name) in [(1, "Editor"), (2, "Browser"), (3, "Mail")] {
            push(&mut store, id, name, false);
        }
        let mut center = Center {
            groups: group(&store.history),
            cards: vec![small("a-widget")],
            editing: true,
            ..Default::default()
        };
        let mut pixels = vec![0; 408 * 500];
        let mut cv = Canvas::new(&mut pixels, 408, 500);
        center.draw(&mut cv, &mut fonts, ThemeKind::Black);
        assert!(center.scrollable());
        center.scroll = center.limit;
        for (offset, expected) in [(10, 14), (82, 98), (160, 182)] {
            let align = Alignment::snap(offset, 168);
            center.layout.align.insert("a-widget".into(), align);
            center.draw(&mut cv, &mut fonts, ThemeKind::Black);
            assert!(center.hits.iter().any(|(r, a)| matches!(a, Action::MoveWidget(_))
                && r.x == expected
                && r.y + r.h < 500));
        }
        assert!(center.set_cards(vec![]));
        center.draw(&mut cv, &mut fonts, ThemeKind::Black);
        assert!(!center.scrollable());
        assert_eq!((center.scroll, center.limit), (0, 0));
    }

    #[test]
    fn cards_pair_up_without_overlap() {
        let layout = WidgetLayout::default();
        let mut cards = vec![
            small("a-widget"),
            small("b-widget"),
            card("c-widget", 436, 168),
            small("d-widget"),
        ];
        assert_eq!(layout.pack(&mut cards, 436), 182 + 12 + 168 + 12 + 182);
        let rects: Vec<_> = cards.iter().map(|c| (c.rect.x, c.rect.y)).collect();
        assert_eq!(rects, [(0, 0), (224, 0), (0, 194), (112, 374)]);
        // A narrow output stacks them.
        assert_eq!(layout.pack(&mut cards[..2], 300), 182 * 2 + 12);
    }

    #[test]
    fn dragging_swaps_moves_and_aligns() {
        let mut layout = WidgetLayout::default();
        layout.order = vec!["hidden-widget".into()];
        let mut cards = vec![small("a-widget"), small("b-widget"), card("c-widget", 436, 168)];
        let mut drop = |id, delta, cards: &mut Vec<Card>| {
            layout.sort(cards);
            layout.pack(cards, 436);
            layout.place(
                Drag {
                    id,
                    start: (0, 0),
                    delta,
                },
                cards,
                436,
            );
            layout.sort(cards);
            layout.pack(cards, 436);
            cards.iter().map(|c| c.id).collect::<Vec<_>>()
        };
        assert_eq!(drop("a-widget", (220, 0), &mut cards), ["b-widget", "a-widget", "c-widget"]);
        assert_eq!(drop("c-widget", (0, -400), &mut cards), ["c-widget", "b-widget", "a-widget"]);
        assert_eq!(drop("c-widget", (0, 400), &mut cards), ["b-widget", "a-widget", "c-widget"]);
        cards.retain(|c| c.id == "a-widget");
        drop("a-widget", (200, 0), &mut cards);
        assert_eq!(cards[0].rect.x, 224);
        assert!(layout.order.contains(&"hidden-widget".into()));
        let data = serde_json::to_vec(&layout).unwrap();
        assert_eq!(WidgetLayout::parse(&data).unwrap(), layout);
    }

    #[test]
    fn old_layout_keeps_its_arrangement() {
        let layout = WidgetLayout::parse(
            br#"{"calendar":"Right","codex":"Left","claude":null,"weather_first":true,"codex_first":false}"#,
        )
        .unwrap();
        assert_eq!(
            layout.order,
            ["weather-widget", "codex-widget", "calendar-widget", "claude-widget"]
        );
        assert_eq!(layout.align["calendar-widget"], Alignment::Right);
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
        let mut center = Center::default();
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
            for backdrop in [ferron_ui::GlassBackdrop::Desktop, ferron_ui::GlassBackdrop::Window] {
                let mut center = Center::default();
                let mut pixels = vec![0; 408 * 300];
                let mut cv = Canvas::new(&mut pixels, 408, 300);
                cv.set_glass_backdrop(backdrop);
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
