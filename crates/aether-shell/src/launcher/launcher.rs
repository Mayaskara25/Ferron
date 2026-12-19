use aether_themes::{ThemeKind, assets};
use aether_ui::{
    font::Fonts,
    gfx::{Canvas, Color, Rect, SvgCache},
};

use super::icons::AppIconCache;
use crate::bar::components::utils::{black_blur, white_blur};
use crate::clients::applications::ApplicationInfo;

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
    applications: &[ApplicationInfo],
    selected_index: usize,
    search_status: Option<&str>,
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
    let panel_visible = !query.trim().is_empty();
    let result_start = selected_index.saturating_sub(MAX_VISIBLE_RESULTS - 1);
    let result_end = applications
        .len()
        .min(result_start.saturating_add(MAX_VISIBLE_RESULTS));
    let visible_results = result_end.saturating_sub(result_start);
    let status_row = panel_visible && applications.is_empty();
    let footer_row = panel_visible && !applications.is_empty() && search_status.is_some();
    let result_rows = if status_row { 1 } else { visible_results };
    let panel_h = if panel_visible {
        let total_rows = result_rows + if footer_row { 1 } else { 0 };
        ((RESULTS_PADDING * 2 + RESULTS_ROW_HEIGHT * total_rows as i32) as f32 * scale).round()
            as i32
    } else {
        0
    };
    let max_panel_h = ((RESULTS_PADDING * 2 + RESULTS_ROW_HEIGHT * MAX_VISIBLE_RESULTS as i32)
        as f32
        * scale)
        .round() as i32;
    // Keep the search header vertically anchored so typing never shifts the input bar.
    let y = ((cv.h - (bar_h + max_panel_h)) / 2).max((24.0 * scale).round() as i32);

    let container_w = bar_w.min((cv.w - OUTER_PAD * 2).max(0));
    if panel_visible {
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
        let placeholder = "Search applications, files and more...";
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
        let input_action_gap = (INPUT_ACTION_GAP as f32 * scale).round() as i32;
        let action_icon_size = (24.0 * scale).round().max(1.0) as i32;
        let action_icons = [
            assets::MEDIA_FILE,
            assets::MEDIA_FOLDER,
            assets::MEDIA_COPY,
            assets::MEDIA_APPS,
        ];

        for (index, icon) in action_icons.into_iter().enumerate() {
            let item_progress =
                (actions_progress * ACTION_COUNT as f32 - index as f32).clamp(0.0, 1.0);
            if item_progress == 0.0 {
                continue;
            }
            let button_size = (action_size as f32 * item_progress).round().max(1.0) as i32;
            let button_center_x = x
                + bar_w
                + input_action_gap
                + index as i32 * (action_size + action_gap)
                + (action_size as f32 * item_progress / 2.0).round() as i32;
            let button_center_y = y + bar_h / 2;
            let button_x = button_center_x - button_size / 2;
            let button_y = button_center_y - button_size / 2;
            let button = Rect::new(button_x, button_y, button_size, button_size);

            launcher_blur(cv, button, button_size as f32 / 2.0, theme);

            let icon_size = (action_icon_size as f32 * item_progress).round().max(1.0) as i32;
            let icon_x = button_center_x - icon_size / 2;
            let icon_y = button_center_y - icon_size / 2;
            if let Some(pixels) = svg.get_or_render(
                icon,
                assets::svg_data(icon),
                icon_size as u32,
                icon_size as u32,
            ) {
                cv.blit_premul(icon_x, icon_y, icon_size, icon_size, pixels);
            }
        }
    }

    if panel_visible {
        let panel_w = container_w;
        let panel_x = x;
        let panel_y = y + bar_h;

        if status_row {
            let message = search_status.unwrap_or("No matching applications");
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
            let icon_size = (26.0 * scale).round() as i32;
            let name_font = (14.0 * scale).round().clamp(8.0, 256.0) as u16;
            let subtitle_font = (11.0 * scale).round().clamp(8.0, 256.0) as u16;
            let row_x = panel_x + padding;
            let row_width = (panel_w - padding * 2).max(0);

            for (visible_index, application_index) in (result_start..result_end).enumerate() {
                let application = &applications[application_index];
                let row_y = panel_y + padding + visible_index as i32 * row_height;
                let selected = application_index == selected_index;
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

                let icon_x = row_x + (8.0 * scale).round() as i32;
                let icon_y = row_y + (row_height - icon_size) / 2;
                let icon_radius = (7.0 * scale).round();
                if let Some(pixels) =
                    app_icons.get_or_load(&application.id, icon_size as u32, icon_radius)
                {
                    cv.blit_premul(icon_x, icon_y, icon_size, icon_size, pixels);
                } else {
                    let icon_color = application_icon_color(&application.id);
                    cv.fill_rounded_rect(
                        Rect::new(icon_x, icon_y, icon_size, icon_size),
                        icon_radius,
                        icon_color,
                    );
                    let initial = application
                        .name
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
                    &application.name,
                    text_width,
                );

                let subtitle = if application.description.trim().is_empty() {
                    application.executable.as_str()
                } else {
                    application.description.as_str()
                };
                let subtitle_baseline = row_y + (row_height / 2) + (13.0 * scale).round() as i32;
                draw_truncated(
                    cv,
                    fonts,
                    text_x,
                    subtitle_baseline,
                    subtitle_font,
                    muted_color,
                    subtitle,
                    text_width,
                );

                if has_open_action {
                    let open_text = "Open";
                    let open_font = (11.0 * scale).round().clamp(8.0, 256.0) as u16;
                    let open_text_width = fonts.measure_styled(false, open_font, open_text).0;
                    let open_x = panel_x + panel_w - padding - open_text_width;
                    let open_y =
                        row_y + (row_height / 2) + fonts.cap_height(open_font).round() as i32 / 2;
                    fonts.draw(cv, open_x, open_y, open_font, muted_color, open_text);
                }
            }

            if footer_row {
                let message = search_status.unwrap_or_default();
                let font_px = (11.0 * scale).round().clamp(8.0, 256.0) as u16;
                let footer_y = panel_y
                    + padding
                    + visible_results as i32 * row_height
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
    let max_width = max_width.max(0);
    let mut visible = String::new();
    for character in text.chars() {
        let mut candidate = visible.clone();
        candidate.push(character);
        if fonts.measure_styled(false, font_px, &candidate).0 > max_width {
            break;
        }
        visible.push(character);
    }
    if visible.len() < text.len() && max_width > 0 {
        while !visible.is_empty()
            && fonts
                .measure_styled(false, font_px, &format!("{visible}..."))
                .0
                > max_width
        {
            visible.pop();
        }
        visible.push_str("...");
    }
    fonts.draw(cv, x, baseline_y, font_px, color, &visible);
}
