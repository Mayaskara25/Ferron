use ferron_services::services::battery::model::BatteryInfo;
use ferron_ui::font::Fonts;
use ferron_ui::gfx::{Canvas, Color, Rect, SvgCache};

use crate::bar::components::wifi::WifiInfo;
use crate::bar::components::{ferron, battery, clock, settings, wifi};

use super::global_menu::GlobalMenuSnapshot;

pub const BAR_HEIGHT: u32 = 28;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HoverTarget {
    #[default]
    None,
    Menu(usize),
    Tray(usize),
    Battery,
    Wifi,
    Settings,
    Clock,
}

fn right_item_bounds(
    bar_width: i32,
    bar_height: i32,
    clock_width: i32,
    battery_width: i32,
    scale: f32,
) -> (Rect, Rect, Rect) {
    let padding = (12.0 * scale).round() as i32;
    let spacing = (16.0 * scale).round() as i32;
    let battery_spacing = (8.0 * scale).round() as i32;

    let icon_size = (18.0 * scale).round() as i32;
    let settings_size = (14.0 * scale).round() as i32;

    let settings_right = bar_width - padding - clock_width - spacing;

    let battery_right = settings_right - settings_size
        - if battery_width > 0 {
            battery_spacing
        } else {
            spacing
        };

    let wifi_right = if battery_width > 0 {
        battery_right - battery_width - spacing
    } else {
        battery_right
    };

    let settings = Rect::new(
        settings_right - settings_size,
        0,
        settings_size,
        bar_height,
    );

    let battery = Rect::new(
        battery_right - battery_width,
        0,
        battery_width,
        bar_height,
    );

    let wifi = Rect::new(
        wifi_right - icon_size,
        0,
        icon_size,
        bar_height,
    );

    (wifi, battery, settings)
}

fn tray_bounds(wifi: Rect, count: usize, scale: f32) -> impl Iterator<Item = Rect> {
    let step = (26.0 * scale).round().max(1.) as i32;
    let right = wifi.x - (9.0 * scale).round() as i32;
    let slots = count.min(((right - (48.0 * scale) as i32) / step).max(0) as usize);
    (0..slots).map(move |i| Rect::new(right - (slots - i) as i32 * step, 0, step, wifi.h))
}

pub fn menu_item_bounds(
    bar_width: i32,
    bar_height: i32,
    fonts: &mut Fonts,
    battery_info: Option<&BatteryInfo>,
    menu: &GlobalMenuSnapshot,
    tray_count: usize,
    scale: f32,
) -> Vec<(usize, Rect)> {
    let padding = (12.0 * scale).round() as i32;
    let spacing = (16.0 * scale).round() as i32;
    let logo_sz = (16.0 * scale).round().max(1.0) as i32;

    let clock_width = clock::measure(fonts, scale);
    let battery_width = battery::content_width(fonts, battery_info, scale);
    let (wifi, _, _) = right_item_bounds(bar_width, bar_height, clock_width, battery_width, scale);
    let left = tray_bounds(wifi, tray_count, scale)
        .next()
        .unwrap_or(wifi)
        .x;
    let max_right = (left - spacing).max(padding + logo_sz);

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
    tray_count: usize,
    scale: f32,
) -> Option<i32> {
    menu_item_bounds(
        bar_phys_w,
        bar_phys_h,
        fonts,
        battery_info,
        menu,
        tray_count,
        scale,
    )
    .into_iter()
    .find(|(idx, _)| *idx == index)
    .map(|(_, rect)| ((rect.x as f32 / scale.max(1.0)).round() as i32 - 8).max(4))
}

pub fn wifi_anchor_logical_x(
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
    let (wifi_bounds, _, _) = right_item_bounds(
        physical_width,
        physical_height,
        clock_width,
        battery_width,
        scale,
    );
    let center = (wifi_bounds.x + wifi_bounds.w / 2) as f32 / scale.max(1.0);
    (center.round() as i32 - popup_width / 2).clamp(4, (bar_width - popup_width).max(4))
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
    let (_, battery_bounds, _) = right_item_bounds(
        physical_width,
        physical_height,
        clock_width,
        battery_width,
        scale,
    );
    let right = (battery_bounds.x + battery_bounds.w) as f32 / scale.max(1.0);
    (right.round() as i32 - popup_width + 4).clamp(4, (bar_width - popup_width).max(4))
}

pub fn settings_anchor_logical_x(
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
    let (_, _, settings_bounds) = right_item_bounds(
        physical_width,
        physical_height,
        clock_width,
        battery_width,
        scale,
    );
    let center = (settings_bounds.x + settings_bounds.w / 2) as f32 / scale.max(1.0);
    (center.round() as i32 - popup_width / 2).clamp(4, (bar_width - popup_width).max(4))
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
    tray_count: usize,
    scale: f32,
) -> HoverTarget {
    if x < 0.0 || x >= bar_width as f64 || y < 0.0 || y >= bar_height as f64 {
        return HoverTarget::None;
    }

    for (idx, rect) in menu_item_bounds(
        bar_width,
        bar_height,
        fonts,
        battery_info,
        menu,
        tray_count,
        scale,
    ) {
        if x >= rect.x as f64 && x < (rect.x + rect.w) as f64 {
            return HoverTarget::Menu(idx);
        }
    }

    let clock_width = clock::measure(fonts, scale);
    let battery_width = battery::content_width(fonts, battery_info, scale);

    let (wifi_bounds, battery_bounds, settings_bounds) =
        right_item_bounds(bar_width, bar_height, clock_width, battery_width, scale);

    if x >= (bar_width - clock_width - (20.0 * scale).round() as i32) as f64 {
        return HoverTarget::Clock;
    }
    if let Some(index) = tray_bounds(wifi_bounds, tray_count, scale)
        .position(|r| x >= r.x as f64 && x < (r.x + r.w) as f64)
    {
        return HoverTarget::Tray(index);
    }
    if x >= wifi_bounds.x as f64 && x < (wifi_bounds.x + wifi_bounds.w) as f64 {
        HoverTarget::Wifi
    } else if x >= battery_bounds.x as f64 && x < (battery_bounds.x + battery_bounds.w) as f64 {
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
    wifi_info: Option<&WifiInfo>,
    ethernet: bool,
    battery_info: Option<&BatteryInfo>,
    menu: &GlobalMenuSnapshot,
    tray: &[super::tray::Item],
    open_menu: Option<usize>,
    scale: f32,
    hovered: HoverTarget,
    recording: bool,
) {
    cv.transparent_blur(Rect::new(0, 0, cv.w, cv.h), 0.0, Color::rgba(0, 0, 0, 18));

    let padding = (12.0 * scale).round() as i32;
    let logo_sz = (16.0 * scale).round().max(1.0) as i32;

    // LEFT SECTION: Ferron logo + Global Menu
    let logo_right = padding + logo_sz;
    ferron::draw(cv, svgs, logo_right, cv.h, scale);

    let menu_bounds = menu_item_bounds(cv.w, cv.h, fonts, battery_info, menu, tray.len(), scale);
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
    // RIGHT SECTION: Clock, Wi-Fi, battery, settings

    let clock_width = clock::draw(cv, fonts, cv.w - padding, cv.h, scale);

    let battery_width = battery::content_width(fonts, battery_info, scale);

    let (wifi_bounds, battery_bounds, settings_bounds) =
        right_item_bounds(cv.w, cv.h, clock_width, battery_width, scale);

    let settings_size = (18.0 * scale).round() as i32;
    let settings_right = settings_bounds.x + settings_size;
    let battery_right = battery_bounds.x + battery_bounds.w;

    let wifi_right = wifi_bounds.x + wifi_bounds.w;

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
        HoverTarget::Clock => Some(Rect::new(cv.w - padding - clock_width, 0, clock_width, cv.h)),
        HoverTarget::Wifi => Some(wifi_bounds),
        HoverTarget::Battery => Some(battery_bounds),
        HoverTarget::Settings => Some(settings_bounds),
        _ => None,
    };

    if let Some(bounds) = hovered_bounds {
        cv.fill_rounded_rect(
            hover_rect(bounds),
            8.0 * scale,
            Color::rgba(255, 255, 255, 28),
        );
    }

    for (idx, bounds) in tray_bounds(wifi_bounds, tray.len(), scale).enumerate() {
        if hovered == HoverTarget::Tray(idx) {
            let inset = (3.0 * scale).round() as i32;
            cv.fill_rounded_rect(
                Rect::new(bounds.x, inset, bounds.w, cv.h - 2 * inset),
                7.0 * scale,
                Color::rgba(255, 255, 255, 36),
            );
        }
        tray[idx].draw(cv, fonts, bounds, scale);
    }
    wifi::draw(cv, svgs, wifi_right, cv.h, scale, wifi_info, ethernet);

    // Battery
    battery::draw(cv, fonts, svgs, battery_info, battery_right, cv.h, scale);

    // Settings
    settings::draw(cv, svgs, settings_right, cv.h, scale);
    if recording {
        let size = (8.0 * scale).round() as i32;
        cv.fill_rounded_rect(
            Rect::new(settings_right - size / 2, cv.h / 2 - settings_size / 2, size, size),
            size as f32 / 2.0,
            Color::rgb(255, 65, 75),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_is_clickable_at_each_output_scale() {
        let mut fonts = Fonts::new();
        for scale in [1., 1.25, 2.] {
            let w = (1000. * scale) as i32;
            let x = w - clock::measure(&mut fonts, scale) / 2;
            assert_eq!(
                hover_target(x as f64, 10., w, (28. * scale) as i32, &mut fonts,
                    None, &GlobalMenuSnapshot::default(), 0, scale),
                HoverTarget::Clock
            );
        }
    }

    #[test]
    fn tray_hit_boxes_match_drawn_slots() {
        for scale in [1., 1.25, 2.] {
            let mut fonts = Fonts::new();
            let (w, h) = ((1000. * scale) as i32, (28. * scale) as i32);
            let clock = clock::measure(&mut fonts, scale);
            let battery = battery::content_width(&mut fonts, None, scale);
            let (wifi, _, _) = right_item_bounds(w, h, clock, battery, scale);
            for (idx, r) in tray_bounds(wifi, 3, scale).enumerate() {
                assert_eq!(
                    hover_target(
                        (r.x + r.w / 2) as f64,
                        10.,
                        w,
                        h,
                        &mut fonts,
                        None,
                        &GlobalMenuSnapshot::default(),
                        3,
                        scale
                    ),
                    HoverTarget::Tray(idx)
                );
            }
            assert!(tray_bounds(wifi, usize::MAX, scale).all(|r| r.x >= 0 && r.x + r.w < wifi.x));
        }
    }

    #[test]
    fn missing_battery_leaves_no_gap() {
        let absent = BatteryInfo::default();
        for scale in [1., 1.25, 2.] {
            let mut fonts = Fonts::new();
            let (w, h) = ((1000. * scale) as i32, (28. * scale) as i32);
            let clock = clock::measure(&mut fonts, scale);
            let spacing = (16. * scale).round() as i32;

            let width = battery::content_width(&mut fonts, Some(&absent), scale);
            let (wifi, battery, settings) = right_item_bounds(w, h, clock, width, scale);
            assert_eq!(battery.w, 0);
            assert_eq!(wifi.x + wifi.w + spacing, settings.x);

            // Unknown is not the same as missing.
            assert!(battery::content_width(&mut fonts, None, scale) > 0);
        }
    }

    #[test]
    fn wifi_popup_centers_under_wifi_icon() {
        let bar_width = 1920;
        let bar_height = BAR_HEIGHT as i32;
        let popup_width = 300;

        for scale in [1.0, 1.25, 1.5] {
            let mut fonts = Fonts::new();
            let physical_width = (bar_width as f32 * scale).round() as i32;
            let physical_height = (bar_height as f32 * scale).round() as i32;
            let clock_width = clock::measure(&mut fonts, scale);
            let battery_width = battery::content_width(&mut fonts, None, scale);
            let (wifi_bounds, _, _) = right_item_bounds(
                physical_width,
                physical_height,
                clock_width,
                battery_width,
                scale,
            );
            let expected_center =
                ((wifi_bounds.x + wifi_bounds.w / 2) as f32 / scale).round() as i32;
            let popup_x = wifi_anchor_logical_x(
                bar_width,
                bar_height,
                &mut fonts,
                None,
                popup_width,
                scale,
            );

            assert_eq!(popup_x + popup_width / 2, expected_center);
        }
    }

    #[test]
    fn settings_popup_centers_under_settings_icon() {
        let bar_width = 1920;
        let bar_height = BAR_HEIGHT as i32;
        let popup_width = 240;

        for scale in [1.0, 1.25, 1.5] {
            let mut fonts = Fonts::new();
            let physical_width = (bar_width as f32 * scale).round() as i32;
            let physical_height = (bar_height as f32 * scale).round() as i32;
            let clock_width = clock::measure(&mut fonts, scale);
            let battery_width = battery::content_width(&mut fonts, None, scale);
            let (_, _, settings_bounds) = right_item_bounds(
                physical_width,
                physical_height,
                clock_width,
                battery_width,
                scale,
            );
            let expected_center =
                ((settings_bounds.x + settings_bounds.w / 2) as f32 / scale).round() as i32;
            let popup_x = settings_anchor_logical_x(
                bar_width,
                bar_height,
                &mut fonts,
                None,
                popup_width,
                scale,
            );

            assert_eq!(popup_x + popup_width / 2, expected_center);
        }
    }
}
