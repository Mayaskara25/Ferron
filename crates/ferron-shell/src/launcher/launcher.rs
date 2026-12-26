use super::calculator::Calculation;
use ferron_themes::{ThemeKind, assets};
use ferron_ui::{
    font::Fonts,
    gfx::{Canvas, Color, Rect, SvgCache},
};
use std::time::Instant;

use super::icons::AppIconCache;
use super::search::{LauncherEntryKind, LauncherItem};
use crate::bar::components::utils::{black_blur, white_blur};

const BAR_WIDTH: i32 = 460;
const INITIAL_BAR_WIDTH: i32 = 620;
const BAR_HEIGHT: i32 = 60;
const ACTION_SIZE: i32 = 56;
const ACTION_GAP: i32 = 12;
const INPUT_ACTION_GAP: i32 = 16;
const ACTION_COUNT: i32 = 4;
const ROW_WIDTH: i32 =
    BAR_WIDTH + INPUT_ACTION_GAP + ACTION_SIZE * ACTION_COUNT + ACTION_GAP * (ACTION_COUNT - 1);
const RESULTS_ROW_HEIGHT: i32 = 42;
const RESULTS_PADDING: i32 = 10;
const MAX_VISIBLE_RESULTS: usize = 6;

use LauncherEntryKind as Kind;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Action(Kind),
    Item(usize),
}

pub fn layout(mode: Option<Kind>) -> (usize, usize) {
    if mode == Some(Kind::Application) {
        (5, 3)
    } else {
        (1, MAX_VISIBLE_RESULTS)
    }
}

const OUTER_PAD: i32 = 4;

fn launcher_blur(cv: &mut Canvas<'_>, rect: Rect, radius: f32, theme: ThemeKind) {
    match theme {
        ThemeKind::Black => black_blur(cv, rect, radius),
        ThemeKind::White => white_blur(cv, rect, radius),
    }
}

pub fn popup_size() -> (i32, i32) {
    (
        ROW_WIDTH + OUTER_PAD * 2,
        BAR_HEIGHT
            + RESULTS_PADDING * 2
            + RESULTS_ROW_HEIGHT * MAX_VISIBLE_RESULTS as i32
            + OUTER_PAD * 2,
    )
}

#[derive(Default)]
pub struct PanelAnimation {
    height: f32,
    from: f32,
    target: i32,
    started: Option<Instant>,
}

impl PanelAnimation {
    pub fn running(&self) -> bool {
        self.started.is_some()
    }
    fn advance(&mut self, target: i32, now: Instant) -> i32 {
        if target != self.target {
            self.from = self.height;
            self.target = target;
            self.started = Some(now);
        }
        if let Some(start) = self.started {
            let t = (now.duration_since(start).as_secs_f32() / 0.145).min(1.);
            self.height = self.from + (target as f32 - self.from) * (1. - (1. - t).powi(3));
            if t >= 1. {
                self.started = None;
            }
        }
        self.height.round() as i32
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svg: &mut SvgCache,
    app_icons: &mut AppIconCache,
    theme: ThemeKind,
    query: &str,
    cursor: usize,
    focused: bool,
    actions_progress: f32,
    items: &[LauncherItem],
    selected_index: usize,
    search_status: Option<&str>,
    waiting_for_results: bool,
    calculation: Option<&Calculation>,
    animation: Option<&mut PanelAnimation>,
    mode: Option<Kind>,
    hover: Option<Kind>,
    result_start: usize,
    hits: &mut Vec<(Rect, Hit)>,
    scale: f32,
) {
    let actions_progress = actions_progress.clamp(0.0, 1.0);
    let bar_w = ((INITIAL_BAR_WIDTH as f32
        + (BAR_WIDTH - INITIAL_BAR_WIDTH) as f32 * actions_progress)
        * scale)
        .round() as i32;
    let bar_h = (BAR_HEIGHT as f32 * scale).round() as i32;
    let row_w = (ROW_WIDTH as f32 * scale).round() as i32;

    let initial_row_w = (INITIAL_BAR_WIDTH as f32 * scale).round() as i32;
    let visible_row_w =
        initial_row_w + ((row_w - initial_row_w) as f32 * actions_progress).round() as i32;
    let x = (cv.w - visible_row_w) / 2;
    hits.clear();
    let panel_visible = mode.is_some()
        || calculation.is_some()
        || (!query.trim().is_empty()
            && (!waiting_for_results
                || !items.is_empty()
                || animation.as_ref().is_some_and(|a| a.target > 0)));
    let (cols, rows) = layout(mode);
    let grid = cols > 1;
    let result_end = items.len().min(result_start + cols * rows);
    let visible_results = result_end.saturating_sub(result_start).div_ceil(cols);
    let status_row = panel_visible && items.is_empty();
    let footer_row = panel_visible && !items.is_empty() && search_status.is_some();
    let result_rows = if status_row {
        1
    } else {
        visible_results * if grid { 2 } else { 1 }
    };
    let panel_h = if panel_visible {
        let total_rows = result_rows + if footer_row { 1 } else { 0 };
        ((RESULTS_PADDING * 2 + RESULTS_ROW_HEIGHT * total_rows as i32) as f32 * scale).round()
            as i32
    } else {
        0
    };
    let target_h = panel_h;
    let panel_h = animation.map_or(target_h, |a| a.advance(target_h, Instant::now()));
    let max_panel_h =
        ((RESULTS_PADDING * 2 + RESULTS_ROW_HEIGHT * MAX_VISIBLE_RESULTS as i32) as f32 * scale)
            .round() as i32;
    // Keep the search header vertically anchored so typing never shifts the input bar.
    let y = ((cv.h - (bar_h + max_panel_h)) / 2).max((24.0 * scale).round() as i32);

    let container_w = bar_w.min((cv.w - OUTER_PAD * 2).max(0));
    if panel_h > 0 {
        let container = Rect::new(x, y, container_w, bar_h + panel_h);
        let container_radius = (20.0 * scale).round();
        launcher_blur(cv, container, container_radius, theme);
        let divider_inset = (14.0 * scale).round() as i32;
        let divider_color = match theme {
            ThemeKind::Black => Color::rgba(255, 255, 255, 26),
            ThemeKind::White => Color::rgba(15, 23, 42, 20),
        };
        cv.fill_rect(
            Rect::new(
                x + divider_inset,
                y + bar_h,
                (container_w - divider_inset * 2).max(0),
                (1.0 * scale).round().max(1.0) as i32,
            ),
            divider_color,
        );
    } else {
        let card = Rect::new(x, y, container_w, bar_h);
        launcher_blur(cv, card, bar_h as f32 / 2.0, theme);
    }

    let (text_color, muted_color, cursor_color) = match theme {
        ThemeKind::Black => (Color::WHITE, Color::rgba(255, 255, 255, 125), Color::WHITE),
        ThemeKind::White => (
            Color::rgb(24, 27, 33),
            Color::rgba(24, 27, 33, 120),
            Color::rgb(24, 27, 33),
        ),
    };

    // Search icon
    // Search SVG
    let icon = assets::MEDIA_SEARCH;
    let icon_size = (22.0 * scale).round().max(1.0) as i32;

    let icon_x = x + (22.0 * scale).round() as i32;
    let icon_y = y + (bar_h - icon_size) / 2;
    if let Some(pixels) = svg.get_or_render(
        icon,
        assets::svg_data(icon),
        icon_size as u32,
        icon_size as u32,
    ) {
        cv.blit_premul(icon_x, icon_y, icon_size, icon_size, pixels);
    }

    // Input text
    let font_px = (19.0 * scale).round().clamp(8.0, 256.0) as u16;

    let text_x = x + (64.0 * scale).round() as i32;
    let text_height = fonts.cap_height(font_px).round() as i32;
    let baseline_y = y + (bar_h + text_height) / 2;
    if query.is_empty() {
        let placeholder = match hover.or(mode) {
            Some(Kind::Application) => "All applications",
            Some(Kind::Folder) => "Recent folders",
            Some(Kind::File) => "Recent files",
            None => "Search applications, files and more...",
        };
        fonts.draw(cv, text_x, baseline_y, font_px, muted_color, placeholder);
    } else {
        fonts.draw(cv, text_x, baseline_y, font_px, text_color, query);
    }

    // Cursor
    if focused && !query.is_empty() {
        let cursor = cursor.min(query.len());
        let cursor = if query.is_char_boundary(cursor) {
            cursor
        } else {
            query
                .char_indices()
                .take_while(|(index, _)| *index < cursor)
                .last()
                .map_or(0, |(index, _)| index)
        };
        let (query_width, _) = fonts.measure_styled(false, font_px, &query[..cursor]);

        let cursor_x = text_x + query_width + (2.0 * scale).round() as i32;

        cv.fill_rounded_rect(
            Rect::new(
                cursor_x,
                y + (bar_h - (26.0 * scale).round() as i32) / 2,
                (2.0 * scale).round().max(1.0) as i32,
                (26.0 * scale).round() as i32,
            ),
            1.0 * scale,
            cursor_color,
        );
    }

    if actions_progress > 0.0 {
        let action_size = (ACTION_SIZE as f32 * scale).round() as i32;
        let action_gap = (ACTION_GAP as f32 * scale).round() as i32;
        let input_gap = (INPUT_ACTION_GAP as f32 * scale).round() as i32;

        let icon_size = (24.0 * scale).round().max(1.0) as i32;

        let start_x = x + bar_w + input_gap;
        let step = action_size + action_gap;

        let actions = [
            (Some(Kind::Application), assets::MEDIA_APPS),
            (Some(Kind::Folder), assets::MEDIA_FOLDER),
            (None, assets::MEDIA_COPY),
            (Some(Kind::File), assets::MEDIA_FILE),
        ];

        for (index, (kind, icon)) in actions.into_iter().enumerate() {
            let index = index as i32;
            let progress = (actions_progress * 4.0 - index as f32).clamp(0.0, 1.0);

            if progress <= 0.0 {
                continue;
            }

            let center_x = start_x + index * step + action_size / 2;

            let center_y = y + bar_h / 2;

            let size = (action_size as f32 * progress).round().max(1.0) as i32;

            let button = Rect::new(center_x - size / 2, center_y - size / 2, size, size);

            launcher_blur(cv, button, size as f32 / 2.0, theme);

            if let Some(kind) = kind {
                hits.push((button, Hit::Action(kind)));
                if hover == Some(kind) || mode == Some(kind) {
                    cv.fill_rounded_rect(button, size as f32 / 2., Color::rgba(80, 150, 245, 65));
                }
            }
            let glyph_size = (icon_size as f32 * progress).round().max(1.0) as i32;

            if let Some(pixels) = svg.get_or_render(
                icon,
                assets::svg_data(icon),
                glyph_size as u32,
                glyph_size as u32,
            ) {
                cv.blit_premul(
                    center_x - glyph_size / 2,
                    center_y - glyph_size / 2,
                    glyph_size,
                    glyph_size,
                    pixels,
                );
            }
        }
    }

    if panel_visible && panel_h > 0 {
        let panel_w = container_w;
        let panel_x = x;
        let panel_y = y + bar_h;

        if status_row && panel_h < target_h / 2 {
            return;
        }
        if let Some(calc) = calculation {
            let (message, hint) = match calc {
                Calculation::Answer(value) => (format!("= {value}"), "Enter to continue"),
                Calculation::Incomplete => ("…".to_owned(), "Calculator"),
                Calculation::Error(message) => (message.to_string(), "Calculator"),
            };
            let baseline = panel_y + panel_h / 2 + (7. * scale) as i32;
            let pad = (20. * scale) as i32;
            let small = (12. * scale) as u16;
            let hint_width = fonts.measure_styled(false, small, hint).0;
            fonts.draw(
                cv,
                panel_x + panel_w - pad - hint_width,
                baseline,
                small,
                muted_color,
                hint,
            );
            draw_truncated(
                cv,
                fonts,
                panel_x + pad,
                baseline,
                (21. * scale) as u16,
                text_color,
                &message,
                panel_w - 3 * pad - hint_width,
            );
        } else if status_row {
            let message = search_status.unwrap_or(match mode {
                Some(Kind::Folder) => "No recent folders",
                Some(Kind::File) => "No recent files",
                Some(Kind::Application) => "No applications available",
                None => "No matches",
            });
            let font_px = (13.0 * scale).round().clamp(8.0, 256.0) as u16;
            let baseline_y = panel_y + panel_h / 2 + fonts.cap_height(font_px).round() as i32 / 2;
            draw_truncated(
                cv,
                fonts,
                panel_x + (RESULTS_PADDING as f32 * scale).round() as i32,
                baseline_y,
                font_px,
                muted_color,
                message,
                panel_w - (RESULTS_PADDING as f32 * scale * 2.0).round() as i32,
            );
        } else {
            let row_height = (RESULTS_ROW_HEIGHT as f32 * scale).round() as i32;
            let padding = (RESULTS_PADDING as f32 * scale).round() as i32;
            let icon_size = (if grid { 40.0 } else { 26.0 } * scale).round() as i32;
            let name_font = (if grid { 12.0 } else { 14.0 } * scale)
                .round()
                .clamp(8.0, 256.0) as u16;
            let subtitle_font = (11.0 * scale).round().clamp(8.0, 256.0) as u16;
            let row_x = panel_x + padding;
            let row_width = (panel_w - padding * 2).max(0);

            for (visible_index, item_index) in (result_start..result_end).enumerate() {
                let item = &items[item_index];
                let row_height = row_height * if grid { 2 } else { 1 };
                let row_width = row_width / cols as i32;
                let row_x = row_x + (visible_index % cols) as i32 * row_width;
                let row_y = panel_y + padding + (visible_index / cols) as i32 * row_height;
                if row_y + row_height > panel_y + panel_h && panel_h < target_h {
                    break;
                }
                hits.push((
                    Rect::new(row_x, row_y, row_width, row_height),
                    Hit::Item(item_index),
                ));
                let selected = item_index == selected_index;
                if selected {
                    let selection_color = match theme {
                        ThemeKind::Black => Color::rgba(255, 255, 255, 28),
                        ThemeKind::White => Color::rgba(25, 30, 40, 20),
                    };
                    cv.fill_rounded_rect(
                        Rect::new(row_x, row_y, row_width, row_height),
                        (9.0 * scale).round(),
                        selection_color,
                    );
                }

                let icon_x = if grid {
                    row_x + (row_width - icon_size) / 2
                } else {
                    row_x + (8.0 * scale).round() as i32
                };
                let icon_y = row_y
                    + if grid {
                        (10. * scale).round() as i32
                    } else {
                        (row_height - icon_size) / 2
                    };
                let icon_radius = (7.0 * scale).round();
                match item.kind {
                    LauncherEntryKind::Application => {
                        if let Some(pixels) = app_icons.get_or_load_with_names(
                            &item.id,
                            &item.icon_names,
                            icon_size as u32,
                            icon_radius,
                        ) {
                            cv.blit_premul(icon_x, icon_y, icon_size, icon_size, pixels);
                        } else {
                            let icon_color = application_icon_color(&item.id);
                            cv.fill_rounded_rect(
                                Rect::new(icon_x, icon_y, icon_size, icon_size),
                                icon_radius,
                                icon_color,
                            );
                            let initial = item
                                .title
                                .chars()
                                .next()
                                .map(|character| character.to_uppercase().collect::<String>())
                                .unwrap_or_else(|| "?".to_owned());
                            let initial_width = fonts.measure_styled(false, name_font, &initial).0;
                            let initial_height = fonts.cap_height(name_font).round() as i32;
                            fonts.draw(
                                cv,
                                icon_x + (icon_size - initial_width) / 2,
                                icon_y + (icon_size + initial_height) / 2,
                                name_font,
                                Color::WHITE,
                                &initial,
                            );
                        }
                    }
                    LauncherEntryKind::Folder | LauncherEntryKind::File => {
                        let badge_bg = match (item.kind, theme) {
                            (LauncherEntryKind::Folder, ThemeKind::Black) => {
                                Color::rgba(96, 165, 250, 48)
                            }
                            (LauncherEntryKind::Folder, ThemeKind::White) => {
                                Color::rgba(37, 99, 235, 32)
                            }
                            (LauncherEntryKind::File, ThemeKind::Black) => {
                                Color::rgba(255, 255, 255, 28)
                            }
                            (LauncherEntryKind::File, ThemeKind::White) => {
                                Color::rgba(15, 23, 42, 20)
                            }
                            _ => Color::TRANSPARENT,
                        };
                        cv.fill_rounded_rect(
                            Rect::new(icon_x, icon_y, icon_size, icon_size),
                            icon_radius,
                            badge_bg,
                        );
                        let svg_key = if item.kind == LauncherEntryKind::Folder {
                            assets::MEDIA_FOLDER
                        } else {
                            assets::MEDIA_FILE
                        };
                        let glyph_size = (16.0 * scale).round().max(1.0) as i32;
                        let glyph_x = icon_x + (icon_size - glyph_size) / 2;
                        let glyph_y = icon_y + (icon_size - glyph_size) / 2;
                        if let Some(pixels) = svg.get_or_render(
                            svg_key,
                            assets::svg_data(svg_key),
                            glyph_size as u32,
                            glyph_size as u32,
                        ) {
                            cv.blit_premul(glyph_x, glyph_y, glyph_size, glyph_size, pixels);
                        }
                    }
                }

                if grid {
                    let max_width = row_width - (10. * scale).round() as i32;
                    let width = fonts
                        .measure_styled(false, name_font, &item.title)
                        .0
                        .min(max_width);
                    draw_truncated(
                        cv,
                        fonts,
                        row_x + (row_width - width) / 2,
                        row_y + (69. * scale).round() as i32,
                        name_font,
                        text_color,
                        &item.title,
                        max_width,
                    );
                    continue;
                }
                let text_x = icon_x + icon_size + (11.0 * scale).round() as i32;
                let has_open_action = selected;
                let open_width = if has_open_action {
                    (70.0 * scale).round() as i32
                } else {
                    0
                };
                let text_width = (panel_x + panel_w - padding - text_x - open_width).max(0);
                let name_baseline = row_y + (row_height / 2) - (2.0 * scale).round() as i32;
                draw_truncated(
                    cv,
                    fonts,
                    text_x,
                    name_baseline,
                    name_font,
                    text_color,
                    &item.title,
                    text_width,
                );

                let subtitle_baseline = row_y + (row_height / 2) + (13.0 * scale).round() as i32;
                draw_truncated(
                    cv,
                    fonts,
                    text_x,
                    subtitle_baseline,
                    subtitle_font,
                    muted_color,
                    &item.subtitle,
                    text_width,
                );
            }

            if footer_row && panel_h >= target_h {
                let message = search_status.unwrap_or_default();
                let font_px = (11.0 * scale).round().clamp(8.0, 256.0) as u16;
                let footer_y = panel_y
                    + padding
                    + result_rows as i32 * row_height
                    + (row_height / 2)
                    + fonts.cap_height(font_px).round() as i32 / 2;
                draw_truncated(
                    cv,
                    fonts,
                    panel_x + padding,
                    footer_y,
                    font_px,
                    muted_color,
                    message,
                    panel_w - padding * 2,
                );
            }
        }
    }
}

fn application_icon_color(id: &str) -> Color {
    const COLORS: [Color; 6] = [
        Color::rgb(72, 112, 190),
        Color::rgb(128, 84, 170),
        Color::rgb(53, 142, 128),
        Color::rgb(189, 111, 58),
        Color::rgb(176, 77, 89),
        Color::rgb(78, 133, 87),
    ];
    let hash = id.bytes().fold(0usize, |value, byte| {
        value.wrapping_mul(31).wrapping_add(byte as usize)
    });
    COLORS[hash % COLORS.len()]
}

fn draw_truncated(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    x: i32,
    baseline_y: i32,
    font_px: u16,
    color: Color,
    text: &str,
    max_width: i32,
) {
    if max_width <= 0 {
        return;
    }
    if fonts.measure_styled(false, font_px, text).0 <= max_width {
        fonts.draw(cv, x, baseline_y, font_px, color, text);
        return;
    }
    // Measure only a logarithmic number of prefixes during animated redraws.
    let mut boundaries: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
    boundaries.push(text.len());
    let available = max_width - fonts.measure_styled(false, font_px, "...").0;
    let end = boundaries
        .partition_point(|&i| fonts.measure_styled(false, font_px, &text[..i]).0 <= available);
    if end > 0 {
        let visible = format!("{}...", &text[..boundaries[end - 1]]);
        fonts.draw(cv, x, baseline_y, font_px, color, &visible);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rapid_edits_resize_from_the_current_height() {
        use std::time::Duration;
        let mut panel = PanelAnimation::default();
        let now = Instant::now();
        assert_eq!(panel.advance(272, now), 0);
        let next = now + Duration::from_millis(45);
        let mid = panel.advance(272, next);
        assert!((62..272).contains(&mid));
        assert_eq!(panel.advance(62, next), mid);
        assert_eq!(panel.advance(62, next + Duration::from_millis(160)), 62);
        assert!(!panel.running());
    }
    #[test]
    fn expanded_grid_exposes_last_app_without_action_targets() {
        let mut pixels = vec![0; 800 * 500];
        let mut canvas = Canvas::with_scale(&mut pixels, 800, 500, 1.);
        let mut item = LauncherItem::from_path(Kind::Application, "Example".into(), None);
        item.id.clear();
        let mut hits = Vec::new();
        draw(
            &mut canvas,
            &mut Fonts::new(),
            &mut SvgCache::default(),
            &mut AppIconCache::default(),
            ThemeKind::Black,
            "",
            0,
            true,
            0.,
            &vec![item; 16],
            15,
            None,
            false,
            None,
            None,
            Some(Kind::Application),
            None,
            5,
            &mut hits,
            1.,
        );
        assert_eq!(hits.len(), 11);
        assert_eq!(hits[0].0.w * 5, INITIAL_BAR_WIDTH - 2 * RESULTS_PADDING);
        assert!(matches!(hits.last().unwrap().1, Hit::Item(15)));
        assert_eq!(hits[0].0.y, hits[4].0.y);
        assert!(hits[5].0.y > hits[4].0.y);
    }
}
