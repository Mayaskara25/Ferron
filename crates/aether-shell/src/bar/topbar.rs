use aether_services::services::battery::model::BatteryInfo;
use aether_ui::font::Fonts;
use aether_ui::gfx::{Canvas, Color, Rect, SvgCache};

use crate::bar::settings;

use super::global_menu::GlobalMenuSnapshot;
use super::{aether, battery, clock};

pub const BAR_HEIGHT: u32 = 28;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HoverTarget {
    #[default]
    None,
    Menu(usize),
    Battery,
    Settings,
}

fn right_item_bounds(
    bar_width: i32,
    bar_height: i32,
    clock_width: i32,
    battery_width: i32,
    scale: f32,
) -> (Rect, Rect) {
    let padding = (12.0 * scale).round() as i32;
    let spacing = (16.0 * scale).round() as i32;
    let settings_size = (18.0 * scale).round() as i32;
    let settings_right = bar_width - padding - clock_width - spacing;
    let battery_right = settings_right - settings_size - spacing;
    let settings = Rect::new(settings_right - settings_size, 0, settings_size, bar_height);
    let battery = Rect::new(battery_right - battery_width, 0, battery_width, bar_height);
    (battery, settings)
}

pub fn menu_item_bounds(
    bar_width: i32,
    bar_height: i32,
    fonts: &mut Fonts,
    battery_info: Option<&BatteryInfo>,
    menu: &GlobalMenuSnapshot,
    scale: f32,
) -> Vec<(usize, Rect)> {
    let padding = (12.0 * scale).round() as i32;
    let spacing = (16.0 * scale).round() as i32;
    let logo_sz = (16.0 * scale).round().max(1.0) as i32;

    let clock_width = clock::measure(fonts, scale);
    let battery_width = battery::content_width(fonts, battery_info, scale);
    let (battery_bounds, _) =
        right_item_bounds(bar_width, bar_height, clock_width, battery_width, scale);
    let max_right = (battery_bounds.x - spacing).max(padding + logo_sz);

    let font_px = (13.0 * scale).round().clamp(8.0, 256.0) as u16;
    let pill_pad_x = (8.0 * scale).round() as i32;
    let item_gap = (2.0 * scale).round() as i32;

    let mut cur_x = padding + logo_sz + (12.0 * scale).round() as i32;
    let mut out = Vec::new();
    for (idx, item) in menu.menus.iter().enumerate() {
        let bold = idx == 0;
        let (text_w, _) = fonts.measure_styled(bold, font_px, &item.label);
        let box_w = text_w + pill_pad_x * 2;
        if cur_x + box_w > max_right {
            break;
        }
        out.push((idx, Rect::new(cur_x, 0, box_w, bar_height)));
        cur_x += box_w + item_gap;
    }
    out
}

pub fn menu_anchor_logical_x(
    bar_phys_w: i32,
    bar_phys_h: i32,
    fonts: &mut Fonts,
    battery_info: Option<&BatteryInfo>,
    menu: &GlobalMenuSnapshot,
    index: usize,
    scale: f32,
) -> Option<i32> {
    menu_item_bounds(bar_phys_w, bar_phys_h, fonts, battery_info, menu, scale)
        .into_iter()
        .find(|(idx, _)| *idx == index)
        .map(|(_, rect)| ((rect.x as f32 / scale.max(1.0)).round() as i32 - 8).max(4))
}

pub fn battery_anchor_logical_x(
    bar_width: i32,
    bar_height: i32,
    fonts: &mut Fonts,
    battery_info: Option<&BatteryInfo>,
    popup_width: i32,
    scale: f32,
) -> i32 {
    let physical_width = (bar_width as f32 * scale).round() as i32;
    let physical_height = (bar_height as f32 * scale).round() as i32;
    let clock_width = clock::measure(fonts, scale);
    let battery_width = battery::content_width(fonts, battery_info, scale);
    let (battery_bounds, _) = right_item_bounds(
        physical_width,
        physical_height,
        clock_width,
        battery_width,
        scale,
    );
    let right = (battery_bounds.x + battery_bounds.w) as f32 / scale.max(1.0);
    (right.round() as i32 - popup_width + 4).clamp(4, (bar_width - popup_width).max(4))
}

#[allow(clippy::too_many_arguments)]
pub fn hover_target(
    x: f64,
    y: f64,
    bar_width: i32,
    bar_height: i32,
    fonts: &mut Fonts,
    battery_info: Option<&BatteryInfo>,
    menu: &GlobalMenuSnapshot,
    scale: f32,
) -> HoverTarget {
    if x < 0.0 || x >= bar_width as f64 || y < 0.0 || y >= bar_height as f64 {
        return HoverTarget::None;
    }

    for (idx, rect) in menu_item_bounds(bar_width, bar_height, fonts, battery_info, menu, scale) {
        if x >= rect.x as f64 && x < (rect.x + rect.w) as f64 {
            return HoverTarget::Menu(idx);
        }
    }

    let clock_width = clock::measure(fonts, scale);
    let battery_width = battery::content_width(fonts, battery_info, scale);
    let (battery_bounds, settings_bounds) =
        right_item_bounds(bar_width, bar_height, clock_width, battery_width, scale);
    if x >= battery_bounds.x as f64 && x < (battery_bounds.x + battery_bounds.w) as f64 {
        HoverTarget::Battery
    } else if x >= settings_bounds.x as f64 && x < (settings_bounds.x + settings_bounds.w) as f64 {
        HoverTarget::Settings
    } else {
        HoverTarget::None
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    battery_info: Option<&BatteryInfo>,
    menu: &GlobalMenuSnapshot,
    open_menu: Option<usize>,
    scale: f32,
    hovered: HoverTarget,
) {
    cv.transparent_blur(Rect::new(0, 0, cv.w, cv.h), 0.0, Color::rgba(0, 0, 0, 18));

    let padding = (12.0 * scale).round() as i32;
    let spacing = (16.0 * scale).round() as i32;
    let logo_sz = (16.0 * scale).round().max(1.0) as i32;

    // LEFT SECTION: Aether logo + Global Menu
    let logo_right = padding + logo_sz;
    aether::draw(cv, svgs, logo_right, cv.h, scale);

    let menu_bounds = menu_item_bounds(cv.w, cv.h, fonts, battery_info, menu, scale);
    let font_px = (13.0 * scale).round().clamp(8.0, 256.0) as u16;
    let cap_h = fonts.cap_height(font_px);
    let baseline_y = ((cv.h as f32 + cap_h) * 0.5).round() as i32;
    let pill_pad_x = (8.0 * scale).round() as i32;
    let pill_y = (4.0 * scale).round() as i32;
    let pill_h = cv.h - pill_y * 2;

    for (idx, rect) in menu_bounds {
        let is_open = open_menu == Some(idx);
        let is_hover = hovered == HoverTarget::Menu(idx);
        if is_open || is_hover {
            let alpha = if is_open { 48 } else { 28 };
            cv.fill_rounded_rect(
                Rect::new(rect.x, pill_y, rect.w, pill_h),
                6.0 * scale,
                Color::rgba(255, 255, 255, alpha),
            );
        }
        let bold = idx == 0;
        let color = if bold || is_open {
            Color::WHITE
        } else {
            Color::rgba(244, 245, 247, 232)
        };
        if let Some(item) = menu.menus.get(idx) {
            fonts.draw_styled(
                cv,
                rect.x + pill_pad_x,
                baseline_y,
                bold,
                font_px,
                color,
                &item.label,
            );
        }
    }

    // RIGHT SECTION: Clock, settings, battery
    let clock_width = clock::draw(cv, fonts, cv.w - padding, cv.h, scale);

    let settings_right = cv.w - padding - clock_width - spacing;
    let settings_size = (18.0 * scale).round() as i32;
    let battery_right = settings_right - settings_size - spacing;
    let battery_width = battery::content_width(fonts, battery_info, scale);

    let (battery_bounds, settings_bounds) =
        right_item_bounds(cv.w, cv.h, clock_width, battery_width, scale);

    let hover_padding = (6.0 * scale).round() as i32;
    let hover_rect = |bounds: Rect| {
        Rect::new(
            bounds.x - hover_padding,
            (4.0 * scale).round() as i32,
            bounds.w + 2 * hover_padding,
            cv.h - (8.0 * scale).round() as i32,
        )
    };

    let hovered_bounds = match hovered {
        HoverTarget::Battery => Some(battery_bounds),
        HoverTarget::Settings => Some(settings_bounds),
        HoverTarget::Menu(_) | HoverTarget::None => None,
    };

    if let Some(bounds) = hovered_bounds {
        cv.fill_rounded_rect(
            hover_rect(bounds),
            8.0 * scale,
            Color::rgba(255, 255, 255, 28),
        );
    }

    battery::draw(cv, fonts, svgs, battery_info, battery_right, cv.h, scale);

    settings::draw(cv, svgs, settings_right, cv.h, scale);
}

#[cfg(test)]
mod tests {
    use super::*;
    use aether_services::services::battery::model::BatteryState;

    #[test]
    fn battery_icon_click_area_is_not_a_global_menu_item() {
        let mut fonts = Fonts::new();
        let menu = GlobalMenuSnapshot::default();
        let logical_bar_width = 1920;
        let bar_height = BAR_HEIGHT as i32;
        for scale in [1.0, 1.25, 1.5] {
            let bar_width = (logical_bar_width as f32 * scale).round() as i32;
            let physical_bar_height = (bar_height as f32 * scale).round() as i32;
            let battery_width = battery::content_width(&mut fonts, None, scale);
            let clock_width = clock::measure(&mut fonts, scale);
            let (battery_bounds, _) = right_item_bounds(
                bar_width,
                physical_bar_height,
                clock_width,
                battery_width,
                scale,
            );
            let icon_center_x = battery_bounds.x + (13.0 * scale).round() as i32;

            assert_eq!(
                hover_target(
                    icon_center_x as f64,
                    (physical_bar_height / 2) as f64,
                    bar_width,
                    physical_bar_height,
                    &mut fonts,
                    None,
                    &menu,
                    scale,
                ),
                HoverTarget::Battery
            );
        }
    }

    #[test]
    fn battery_popup_anchors_to_indicator_right_edge() {
        let mut fonts = Fonts::new();
        let bar_width = 1920;
        let bar_height = BAR_HEIGHT as i32;
        let popup_width = 240;
        let x = battery_anchor_logical_x(bar_width, bar_height, &mut fonts, None, popup_width, 1.0);
        let battery_width = battery::content_width(&mut fonts, None, 1.0);
        let clock_width = clock::measure(&mut fonts, 1.0);
        let (battery_bounds, _) =
            right_item_bounds(bar_width, bar_height, clock_width, battery_width, 1.0);

        assert_eq!(x + popup_width, battery_bounds.x + battery_bounds.w + 4);
    }

    #[test]
    fn topbar_draws_global_menu_and_battery_pixels() {
        let (w, h) = (1000, BAR_HEIGHT as i32);
        let mut buf = vec![0u32; (w * h) as usize];
        let mut cv = Canvas::new(&mut buf, w, h);
        cv.clear(Color::TRANSPARENT);
        let mut fonts = Fonts::new();
        let mut svgs = SvgCache::default();
        let info = BatteryInfo {
            present: true,
            percentage: 80.0,
            capacity: 100.0,
            voltage: 12.0,
            energy: 40.0,
            energy_full: 50.0,
            energy_full_design: 50.0,
            energy_rate: 10.0,
            time_to_empty: 3600,
            time_to_full: 0,
            charge_cycles: 10,
            state: BatteryState::Discharging,
            vendor: String::new(),
            model: String::new(),
            technology: 0,
        };
        let menu = GlobalMenuSnapshot::default();

        draw(
            &mut cv,
            &mut fonts,
            &mut svgs,
            Some(&info),
            &menu,
            None,
            1.0,
            HoverTarget::None,
        );

        let white_pixels = buf
            .iter()
            .filter(|&&px| {
                let a = (px >> 24) & 0xFF;
                let r = (px >> 16) & 0xFF;
                let g = (px >> 8) & 0xFF;
                let b = px & 0xFF;
                a > 200 && r > 200 && g > 200 && b > 200
            })
            .count();
        assert!(
            white_pixels > 100,
            "expected white global menu + icon + text pixels, got {white_pixels}"
        );
    }
}
