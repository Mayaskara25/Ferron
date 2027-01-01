use ferron_services::services::battery::model::BatteryInfo;
use ferron_themes::ThemeKind;
use ferron_ui::font::Fonts;
use ferron_ui::gfx::{Canvas, Color, Rect, SvgCache};

use crate::bar::components::wifi::WifiInfo;
use crate::bar::components::{battery, clock, ferron, settings, wifi};

use super::global_menu::GlobalMenuSnapshot;
use crate::extension_host::Frame;

pub const BAR_HEIGHT: u32 = 28;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HoverTarget {
    #[default]
    None,
    Logo,
    Menu(usize),
    Tray(usize),
    Battery,
    Extension(&'static str),
    Wifi,
    Settings,
    Ai,
    Island,
    Clock,
}

use super::preferences::Item;
use crate::dynamic_island::Placement;

#[derive(Clone, Copy)]
pub struct Layout<'a> {
    pub items: &'a [Item],
    pub tray_count: usize,
    /// Logical widths of the extensions that have a picture.
    pub extensions: &'a [(&'static str, i32)],
    pub ai: Placement,
    pub show_app_menu: bool,
}

pub(crate) static AGENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct Slots {
    eye: Rect,
    ai: Rect,
    island: Rect,
    extensions: Vec<(&'static str, Rect)>,
    wifi: Rect,
    battery: Rect,
    settings: Rect,
    tray: Vec<Rect>,
    left: i32,
    /// Where application menus must end.
    menu_right: i32,
}

impl Layout<'_> {
    fn bounds(self, w: i32, h: i32, clock: i32, battery: i32, scale: f32) -> Slots {
        let px = |n: i32| (n as f32 * scale).round() as i32;
        let hidden = Rect::new(0, 0, 0, h);
        let mut slots = Slots {
            eye: hidden,
            ai: hidden,
            island: hidden,
            extensions: vec![],
            wifi: hidden,
            battery: hidden,
            settings: hidden,
            tray: vec![],
            left: w - px(12) - clock,
            menu_right: 0,
        };
        if AGENT.load(std::sync::atomic::Ordering::Relaxed) {
            slots.left -= px(34);
            slots.eye = Rect::new(slots.left, (h - px(18)) / 2, px(18), px(18));
        }
        if self.ai == Placement::Button {
            slots.left -= px(34);
            slots.ai = Rect::new(slots.left, 0, px(18), h);
        }
        let mut next = None;
        for &item in self.items.iter().rev() {
            let gap = match (item, next) {
                (Item::Battery, Some(Item::Controls)) => 8,
                (Item::Tray, Some(_)) => 9,
                _ => 16,
            };
            let right = slots.left - px(gap);
            let room = (right - px(48)).max(0);
            let step = px(26).max(1);
            let width = match item {
                Item::Extension(id) => self
                    .extensions
                    .iter()
                    .find(|(other, _)| *other == id)
                    .map_or(0, |(_, width)| px(*width)),
                Item::Network => px(18),
                Item::Battery => battery,
                Item::Controls => px(14),
                Item::Tray => self.tray_count.min((room / step) as usize) as i32 * step,
            };
            if width <= 0 || width > room {
                continue;
            }
            slots.left = right - width;
            let rect = Rect::new(slots.left, 0, width, h);
            match item {
                Item::Extension(id) => slots.extensions.push((id, rect)),
                Item::Network => slots.wifi = rect,
                Item::Battery => slots.battery = rect,
                Item::Controls => slots.settings = rect,
                Item::Tray => {
                    slots.tray = (0..width / step)
                        .map(|i| Rect::new(rect.x + i * step, 0, step, h))
                        .collect()
                }
            }
            next = Some(item);
        }
        slots.menu_right = slots.left - px(16);
        if self.ai == Placement::Island {
            let width = px(120);
            let island = Rect::new((w - width) / 2, 0, width, h - px(3));
            // Status icons and the logo win on crowded or narrow screens.
            if island.x >= px(48) && island.x + width + px(12) <= slots.left {
                slots.menu_right = island.x - px(12);
                slots.island = island;
            }
        }
        slots
    }
}

pub fn menu_item_bounds(
    bar_width: i32,
    bar_height: i32,
    fonts: &mut Fonts,
    battery_info: Option<&BatteryInfo>,
    menu: &GlobalMenuSnapshot,
    layout: Layout<'_>,
    scale: f32,
) -> Vec<(usize, Rect)> {
    if !layout.show_app_menu {
        return Vec::new();
    }
    let padding = (12.0 * scale).round() as i32;
    let logo_sz = (16.0 * scale).round().max(1.0) as i32;

    let clock_width = clock::measure(fonts, scale);
    let battery_width = battery::content_width(fonts, battery_info, scale);
    let menu_right = layout
        .bounds(bar_width, bar_height, clock_width, battery_width, scale)
        .menu_right;
    let max_right = menu_right.max(padding + logo_sz);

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
    layout: Layout<'_>,
    scale: f32,
) -> Option<i32> {
    menu_item_bounds(
        bar_phys_w,
        bar_phys_h,
        fonts,
        battery_info,
        menu,
        layout,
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
    layout: Layout<'_>,
    popup_width: i32,
    scale: f32,
) -> i32 {
    let physical_width = (bar_width as f32 * scale).round() as i32;
    let physical_height = (bar_height as f32 * scale).round() as i32;
    let clock_width = clock::measure(fonts, scale);
    let battery_width = battery::content_width(fonts, battery_info, scale);
    let wifi_bounds = layout
        .bounds(
            physical_width,
            physical_height,
            clock_width,
            battery_width,
            scale,
        )
        .wifi;
    let center = (wifi_bounds.x + wifi_bounds.w / 2) as f32 / scale.max(1.0);
    (center.round() as i32 - popup_width / 2).clamp(4, (bar_width - popup_width).max(4))
}

pub fn status_anchor_logical_x(
    target: HoverTarget,
    bar_width: i32,
    bar_height: i32,
    fonts: &mut Fonts,
    battery_info: Option<&BatteryInfo>,
    layout: Layout<'_>,
    popup_width: i32,
    scale: f32,
) -> Option<i32> {
    let physical_width = (bar_width as f32 * scale).round() as i32;
    let physical_height = (bar_height as f32 * scale).round() as i32;
    let clock_width = clock::measure(fonts, scale);
    let battery_width = battery::content_width(fonts, battery_info, scale);
    let slots = layout.bounds(
        physical_width,
        physical_height,
        clock_width,
        battery_width,
        scale,
    );
    let (slot, icon) = match target {
        HoverTarget::Extension(id) => {
            let (_, slot) = *slots.extensions.iter().find(|(other, _)| *other == id)?;
            (slot, slot.w)
        }
        HoverTarget::Battery => (slots.battery, battery::icon_size(scale)),
        _ => return None,
    };
    if slot.w == 0 {
        return None;
    }
    let center = (slot.x as f32 + icon as f32 / 2.) / scale;
    Some((center.round() as i32 - popup_width / 2).clamp(0, (bar_width - popup_width).max(0)))
}

pub fn settings_anchor_logical_x(
    bar_width: i32,
    bar_height: i32,
    fonts: &mut Fonts,
    battery_info: Option<&BatteryInfo>,
    layout: Layout<'_>,
    popup_width: i32,
    scale: f32,
) -> i32 {
    let physical_width = (bar_width as f32 * scale).round() as i32;
    let physical_height = (bar_height as f32 * scale).round() as i32;
    let clock_width = clock::measure(fonts, scale);
    let battery_width = battery::content_width(fonts, battery_info, scale);
    let settings_bounds = layout
        .bounds(
            physical_width,
            physical_height,
            clock_width,
            battery_width,
            scale,
        )
        .settings;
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
    layout: Layout<'_>,
    scale: f32,
) -> HoverTarget {
    if x < 0.0 || x >= bar_width as f64 || y < 0.0 || y >= bar_height as f64 {
        return HoverTarget::None;
    }

    if x < (36. * scale).round() as f64 {
        return HoverTarget::Logo;
    }

    for (idx, rect) in menu_item_bounds(
        bar_width,
        bar_height,
        fonts,
        battery_info,
        menu,
        layout,
        scale,
    ) {
        if x >= rect.x as f64 && x < (rect.x + rect.w) as f64 {
            return HoverTarget::Menu(idx);
        }
    }

    let clock_width = clock::measure(fonts, scale);
    let battery_width = battery::content_width(fonts, battery_info, scale);

    let Slots {
        extensions,
        wifi: wifi_bounds,
        battery: battery_bounds,
        settings: settings_bounds,
        tray: icons,
        ai: ai_bounds,
        island,
        ..
    } = layout.bounds(bar_width, bar_height, clock_width, battery_width, scale);

    if x >= (bar_width - clock_width - (20.0 * scale).round() as i32) as f64 {
        return HoverTarget::Clock;
    }
    if let Some((id, _)) = extensions
        .iter()
        .find(|(_, r)| x >= r.x as f64 && x < (r.x + r.w) as f64)
    {
        return HoverTarget::Extension(id);
    }
    if let Some(index) = icons
        .iter()
        .position(|r| x >= r.x as f64 && x < (r.x + r.w) as f64)
    {
        return HoverTarget::Tray(index);
    }
    if x >= ai_bounds.x as f64 && x < (ai_bounds.x + ai_bounds.w) as f64 {
        HoverTarget::Ai
    } else if x >= island.x as f64 && x < (island.x + island.w) as f64 {
        HoverTarget::Island
    } else if x >= wifi_bounds.x as f64 && x < (wifi_bounds.x + wifi_bounds.w) as f64 {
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
    color_svgs: &mut SvgCache,
    wifi_info: Option<&WifiInfo>,
    ethernet: bool,
    battery_info: Option<&BatteryInfo>,
    menu: &GlobalMenuSnapshot,
    tray: &[super::tray::Item],
    items: &[Item],
    frames: &[(&'static str, &Frame)],
    ai: Placement,
    show_app_menu: bool,
    open_menu: HoverTarget,
    scale: f32,
    hovered: HoverTarget,
    recording: bool,
    black: bool,
    theme: ThemeKind,
) {

    let padding = (12.0 * scale).round() as i32;
    let logo_sz = (16.0 * scale).round().max(1.0) as i32;

    // LEFT SECTION: Ferron logo + Global Menu
    let logo_right = padding + logo_sz;
    if hovered == HoverTarget::Logo || open_menu == HoverTarget::Logo {
        let inset = (3. * scale).round() as i32;
        cv.fill_rounded_rect(
            Rect::new(
                (4. * scale).round() as i32,
                inset,
                (32. * scale).round() as i32,
                cv.h - 2 * inset,
            ),
            7. * scale,
            Color::rgba(
                255,
                255,
                255,
                if open_menu == HoverTarget::Logo {
                    56
                } else {
                    30
                },
            ),
        );
    }
    ferron::draw(cv, svgs, logo_right, cv.h, scale);

    let widths: Vec<_> = frames.iter().map(|(id, f)| (*id, f.width)).collect();
    let layout = Layout {
        items,
        tray_count: tray.len(),
        extensions: &widths,
        ai,
        show_app_menu,
    };
    let menu_bounds = menu_item_bounds(cv.w, cv.h, fonts, battery_info, menu, layout, scale);
    let font_px = (13.0 * scale).round().clamp(8.0, 256.0) as u16;
    let cap_h = fonts.cap_height(font_px);
    let baseline_y = ((cv.h as f32 + cap_h) * 0.5).round() as i32;
    let pill_pad_x = (8.0 * scale).round() as i32;
    let pill_y = (4.0 * scale).round() as i32;
    let pill_h = cv.h - pill_y * 2;

    for (idx, rect) in menu_bounds {
        let is_open = open_menu == HoverTarget::Menu(idx);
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

    // RIGHT SECTION: Clock, Wi-Fi, battery, settings

    let clock_width = clock::draw(cv, fonts, cv.w - padding, cv.h, scale);

    let battery_width = battery::content_width(fonts, battery_info, scale);

    let Slots {
        wifi: wifi_bounds,
        battery: battery_bounds,
        settings: settings_bounds,
        tray: icons,
        extensions,
        eye,
        ai: ai_bounds,
        island,
        ..
    } = layout.bounds(cv.w, cv.h, clock_width, battery_width, scale);

    for &(id, rect) in &extensions {
        let target = HoverTarget::Extension(id);
        if hovered == target || open_menu == target {
            let alpha = if open_menu == target { 48 } else { 28 };
            let inset = (4.0 * scale).round() as i32;
            cv.fill_rounded_rect(
                Rect::new(rect.x - inset, pill_y, rect.w + inset * 2, pill_h),
                6.0 * scale,
                Color::rgba(255, 255, 255, alpha),
            );
        }
    }

    const EYE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
        <path d="M1.5 12Q12 -4 22.5 12Q12 28 1.5 12Z" fill="none" stroke="white" stroke-width="2"/>
        <circle cx="12" cy="12" r="3.5" fill="white"/></svg>"#;
    if eye.w > 0 {
        if let Some(pixels) = svgs.get_or_render("agent-eye", EYE, eye.w as u32, eye.h as u32) {
            cv.blit_premul(eye.x, eye.y, eye.w, eye.h, pixels);
        }
    }
    let draw_extensions = |cv: &mut Canvas<'_>, tint: bool| {
        for (id, slot) in &extensions {
            if let Some((_, frame)) = frames.iter().find(|(other, f)| other == id && f.tint == tint)
            {
                frame.draw_physical(cv, slot.x, slot.y);
            }
        }
    };
    draw_extensions(cv, true);
    let settings_size = (18.0 * scale).round() as i32;
    let settings_right = settings_bounds.x + settings_bounds.w;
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
        HoverTarget::Clock => Some(Rect::new(
            cv.w - padding - clock_width,
            0,
            clock_width,
            cv.h,
        )),
        HoverTarget::Wifi => Some(wifi_bounds),
        HoverTarget::Battery => Some(battery_bounds),
        HoverTarget::Settings => Some(settings_bounds),
        HoverTarget::Ai => Some(ai_bounds),
        _ => None,
    };

    if let Some(bounds) = hovered_bounds.filter(|r| r.w > 0) {
        cv.fill_rounded_rect(
            hover_rect(bounds),
            8.0 * scale,
            Color::rgba(255, 255, 255, 28),
        );
    }

    for (idx, bounds) in icons.iter().enumerate() {
        if hovered == HoverTarget::Tray(idx) {
            let inset = (3.0 * scale).round() as i32;
            cv.fill_rounded_rect(
                Rect::new(bounds.x, inset, bounds.w, cv.h - 2 * inset),
                7.0 * scale,
                Color::rgba(255, 255, 255, 36),
            );
        }
    }
    if wifi_bounds.w > 0 {
        wifi::draw(cv, svgs, wifi_right, cv.h, scale, wifi_info, ethernet);
    }

    // Battery
    if battery_bounds.w > 0 {
        battery::draw(cv, fonts, svgs, battery_info, battery_right, cv.h, scale);
    }

    // Settings
    if settings_bounds.w > 0 {
        settings::draw(cv, svgs, settings_right, cv.h, scale);
    }
    // Tint only the bar frame, leaving shared SVGs, popup buffers, colored
    // extensions and the recording indicator intact.
    composite_bar(cv, black, theme);
    // StatusNotifier artwork, fallback initials and badges carry their own colors.
    for (item, bounds) in tray.iter().zip(icons) {
        item.draw(cv, fonts, bounds, scale);
    }
    draw_extensions(cv, false);
    if island.w > 0 {
        draw_island(cv, island, 11. * scale);
    }
    const ORB: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
        <defs>
            <linearGradient id="a" x1="0" y1="0" x2="1" y2="1">
                <stop offset="0" stop-color="#36d6ff"/><stop offset=".5" stop-color="#6a5cff"/>
                <stop offset="1" stop-color="#ff4fa3"/>
            </linearGradient>
            <radialGradient id="b" cx=".38" cy=".32" r=".5">
                <stop offset="0" stop-color="#fff" stop-opacity=".9"/>
                <stop offset="1" stop-color="#fff" stop-opacity="0"/>
            </radialGradient>
        </defs>
        <circle cx="12" cy="12" r="10.5" fill="url(#a)"/>
        <circle cx="12" cy="12" r="10.5" fill="url(#b)"/></svg>"##;
    if ai_bounds.w > 0 {
        let size = ai_bounds.w;
        if let Some(pixels) = color_svgs.get_or_render("ai-orb", ORB, size as u32, size as u32) {
            cv.blit_premul(ai_bounds.x, (cv.h - size) / 2, size, size, pixels);
        }
    }
    if recording {
        let settings_right = if settings_bounds.w > 0 {
            settings_right
        } else {
            padding + logo_sz
        };
        let size = (8.0 * scale).round() as i32;
        cv.fill_rounded_rect(
            Rect::new(
                settings_right - size / 2,
                cv.h / 2 - settings_size / 2,
                size,
                size,
            ),
            size as f32 / 2.0,
            Color::rgb(255, 65, 75),
        );
    }
}

/// Attached to the top of the monitor, so only the bottom corners are rounded.
fn draw_island(cv: &mut Canvas<'_>, island: Rect, radius: f32) {
    // The top corners fall outside the canvas and are clipped.
    let above = radius.ceil() as i32;
    let shape = Rect::new(island.x, island.y - above, island.w, island.h + above);
    cv.fill_rounded_rect(shape, radius, Color::rgb(0, 0, 0));
}

fn composite_bar(cv: &mut Canvas<'_>, black: bool, theme: ThemeKind) {
    if cv.w <= 0 || cv.h <= 0 {
        return;
    }
    cv.add_blur_rounded_rect(Rect::new(0, 0, cv.w, cv.h), 0.);
    let style = settings::glass_mode(theme).style().without_shadow();
    // Keep the wallpaper-driven icon contrast when the theme and wallpaper differ.
    let soften = black == (theme == ThemeKind::Black);
    for (y, row) in cv.buf.chunks_exact_mut(cv.w as usize).enumerate() {
        let t = (y as f32 + 0.5) / cv.h as f32;
        let mut fill = style.fill_top.lerp(style.fill_bottom, t);
        if soften {
            fill = fill.alpha((fill.a() / 2) as u8);
        }
        tint_foreground(row, black, fill);
    }
}

fn tint_foreground(pixels: &mut [u32], black: bool, fill: Color) {
    let bg = Color(fill.premul());
    for pixel in pixels {
        let coverage = *pixel >> 24;
        if coverage == 0 {
            *pixel = bg.0;
            continue;
        }
        // Composite the antialiased icon mask over the glass, keeping both alphas.
        let ink = if black { 0 } else { coverage };
        let behind = |channel| (channel * (255 - coverage) + 127) / 255;
        *pixel = ((coverage + behind(bg.a())) << 24)
            | ((ink + behind(bg.r())) << 16)
            | ((ink + behind(bg.g())) << 8)
            | (ink + behind(bg.b()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn layout(tray_count: usize) -> Layout<'static> {
        Layout {
            items: &super::super::preferences::DEFAULT,
            tray_count,
            extensions: &[],
            ai: Placement::Hidden,
            show_app_menu: true,
        }
    }

    #[test]
    fn glass_bar_keeps_opaque_icons_and_a_translucent_gradient() {
        for theme in [ThemeKind::Black, ThemeKind::White] {
            for black in [true, false] {
                let mut buf = [0; 28 * 40];
                buf[1] = 0xff00ff00;
                let mut cv = Canvas::new(&mut buf, 40, 28);
                composite_bar(&mut cv, black, theme);
                assert!(!cv.blur_rects.is_empty());
                assert_ne!(buf[0], buf[27 * 40]);
                assert!((40..120).contains(&(buf[0] >> 24)));
                assert_eq!(buf[1], if black { 0xff000000 } else { 0xffffffff });
            }
        }
    }

    #[test]
    fn icons_and_extensions_share_coverage_in_both_colors() {
        let mut pixels = [0, 0xff000000, 0xff00ff00, 0x80008000, 0xffffffff];
        let mut dark = pixels;
        tint_foreground(&mut dark, true, Color::TRANSPARENT);
        assert_eq!(dark, [0, 0xff000000, 0xff000000, 0x80000000, 0xff000000]);
        tint_foreground(&mut pixels, false, Color::TRANSPARENT);
        assert_eq!(pixels, [0, 0xffffffff, 0xffffffff, 0x80808080, 0xffffffff]);
    }

    #[test]
    fn small_svg_preserves_partial_edge_coverage() {
        let mut cache = SvgCache::icon_masks();
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><circle cx="4" cy="4" r="3.4"/></svg>"#;
        let mut pixels = cache.get_or_render("circle",svg,8,8).unwrap().to_vec();
        let mut white = pixels.clone();
        tint_foreground(&mut pixels, true, Color::TRANSPARENT);
        tint_foreground(&mut white, false, Color::TRANSPARENT);
        assert!(pixels.iter().any(|p| (19..255).contains(&(p >> 24))));
        for (black, light) in pixels.iter().zip(white) {
            assert_eq!(black >> 24, light >> 24);
            assert_eq!(black & 0xffffff, 0);
        }
    }

    #[test]
    fn extensions_follow_order_and_have_their_own_targets() {
        const A: Item = Item::Extension("a-topbar");
        const B: Item = Item::Extension("b-topbar");
        const MISSING: Item = Item::Extension("missing-topbar");
        let mut fonts = Fonts::new();
        let layout = Layout {
            items: &[Item::Network, A, MISSING, B, Item::Controls],
            tray_count: 0,
            extensions: &[("b-topbar", 24), ("a-topbar", 61)],
            ai: Placement::Hidden,
            show_app_menu: true,
        };
        for scale in [1., 1.25, 2.] {
            let (w, h) = ((1200. * scale) as i32, (28. * scale) as i32);
            let clock = clock::measure(&mut fonts, scale);
            let slots = layout.bounds(w, h, clock, 0, scale);
            // Slots are laid out from the right.
            let [(b_id, b), (a_id, a)] = slots.extensions[..] else {
                panic!("Uninstalled extensions take no space");
            };
            assert_eq!((a_id, b_id), ("a-topbar", "b-topbar"));
            assert!(slots.wifi.x + slots.wifi.w < a.x && a.x + a.w < b.x);
            assert!(b.x + b.w < slots.settings.x && slots.settings.x < w - clock);
            for (id, slot) in [(a_id, a), (b_id, b)] {
                let x = slot.x + slot.w / 2;
                let menu = GlobalMenuSnapshot::default();
                let hit =
                    hover_target(x as f64, 10., w, h, &mut fonts, None, &menu, layout, scale);
                assert_eq!(hit, HoverTarget::Extension(id));
                let anchor =
                    status_anchor_logical_x(hit, 1200, 28, &mut fonts, None, layout, 320, scale)
                        .unwrap() as f32;
                assert!((anchor..=anchor + 320.).contains(&(x as f32 / scale)));
            }
            let missing = HoverTarget::Extension("missing-topbar");
            assert_eq!(
                status_anchor_logical_x(missing, 1200, 28, &mut fonts, None, layout, 320, scale),
                None
            );
        }
    }

    #[test]
    fn custom_order_and_hidden_icons() {
        let slots = Layout {
            items: &[Item::Controls, Item::Tray, Item::Network],
            tray_count: 2,
            extensions: &[],
            ai: Placement::Hidden,
            show_app_menu: true,
        }
        .bounds(800, 28, 120, 60, 1.);
        assert_eq!(slots.battery.w, 0);
        assert!(slots.settings.x < slots.tray[0].x && slots.tray[1].x < slots.wifi.x);
        assert_eq!(slots.left, slots.settings.x);
        assert_eq!(
            Layout {
                items: &[],
                tray_count: 5,
                extensions: &[],
                ai: Placement::Hidden,
                show_app_menu: true,
            }
            .bounds(800, 28, 120, 60, 1.)
            .left,
            668
        );
    }

    #[test]
    fn logo_is_independent_of_application_menu() {
        let mut fonts = Fonts::new();
        for scale in [1., 1.25, 2.] {
            let hit = |x: f32, fonts: &mut Fonts| {
                hover_target(
                    (x * scale) as f64,
                    10.,
                    1600,
                    (28. * scale) as i32,
                    fonts,
                    None,
                    &GlobalMenuSnapshot::default(),
                    layout(0),
                    scale,
                )
            };
            assert_eq!(hit(20., &mut fonts), HoverTarget::Logo);
            assert_eq!(hit(48., &mut fonts), HoverTarget::Menu(0));
        }
    }

    #[test]
    fn clock_is_clickable_at_each_output_scale() {
        let mut fonts = Fonts::new();
        for scale in [1., 1.25, 2.] {
            let w = (1000. * scale) as i32;
            let x = w - clock::measure(&mut fonts, scale) / 2;
            assert_eq!(
                hover_target(
                    x as f64,
                    10.,
                    w,
                    (28. * scale) as i32,
                    &mut fonts,
                    None,
                    &GlobalMenuSnapshot::default(),
                    layout(0),
                    scale
                ),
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
            let Slots { wifi, .. } = layout(0).bounds(w, h, clock, battery, scale);
            for (idx, r) in layout(3)
                .bounds(w, h, clock, battery, scale)
                .tray
                .iter()
                .enumerate()
            {
                assert_eq!(
                    hover_target(
                        (r.x + r.w / 2) as f64,
                        10.,
                        w,
                        h,
                        &mut fonts,
                        None,
                        &GlobalMenuSnapshot::default(),
                        layout(3),
                        scale
                    ),
                    HoverTarget::Tray(idx)
                );
            }
            assert!(
                layout(usize::MAX)
                    .bounds(w, h, clock, battery, scale)
                    .tray
                    .iter()
                    .all(|r| r.x >= 0 && r.x + r.w < wifi.x)
            );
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
            let Slots {
                wifi,
                battery,
                settings,
                ..
            } = layout(0).bounds(w, h, clock, width, scale);
            assert_eq!(battery.w, 0);
            assert_eq!(wifi.x + wifi.w + spacing, settings.x);

            // Unknown is not the same as missing.
            assert!(battery::content_width(&mut fonts, None, scale) > 0);
        }
    }

    #[test]
    fn battery_popup_tracks_svg_center_after_reordering() {
        let mut fonts = Fonts::new();
        let width = battery::status_popup_size().0;
        for scale in [1., 1.25, 1.5, 2.] {
            for layout in [
                layout(2),
                Layout {
                    items: &[Item::Battery, Item::Tray, Item::Network],
                    tray_count: 3,
                    extensions: &[],
                    ai: Placement::Hidden,
                    show_app_menu: true,
                },
            ] {
                let clock = clock::measure(&mut fonts, scale);
                let battery_w = battery::content_width(&mut fonts, None, scale);
                let slot = layout
                    .bounds(
                        (1200. * scale) as i32,
                        (28. * scale) as i32,
                        clock,
                        battery_w,
                        scale,
                    )
                    .battery;
                let x = status_anchor_logical_x(
                    HoverTarget::Battery,
                    1200,
                    28,
                    &mut fonts,
                    None,
                    layout,
                    width,
                    scale,
                )
                .unwrap();
                assert!(((x + width / 2) as f32 - slot.x as f32 / scale - 13.).abs() < 1.);
            }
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
            let Slots {
                wifi: wifi_bounds, ..
            } = layout(0).bounds(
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
                layout(0),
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
            let Slots {
                settings: settings_bounds,
                ..
            } = layout(0).bounds(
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
                layout(0),
                popup_width,
                scale,
            );

            assert_eq!(popup_x + popup_width / 2, expected_center);
        }
    }

    fn with_ai(ai: Placement, tray_count: usize) -> Layout<'static> {
        Layout { ai, ..layout(tray_count) }
    }

    #[test]
    fn hiding_app_menu_clears_menu_bounds() {
        let mut fonts = Fonts::new();
        let menu = GlobalMenuSnapshot::default();
        assert!(!menu_item_bounds(1200, 28, &mut fonts, None, &menu, layout(0), 1.).is_empty());
        let hidden = Layout {
            show_app_menu: false,
            ..layout(0)
        };
        assert!(menu_item_bounds(1200, 28, &mut fonts, None, &menu, hidden, 1.).is_empty());
    }

    #[test]
    fn ai_button_sits_between_status_icons_and_clock() {
        for scale in [1., 1.25, 2.] {
            let mut fonts = Fonts::new();
            let (w, h) = ((1200. * scale) as i32, (28. * scale) as i32);
            let clock = clock::measure(&mut fonts, scale);
            let layout = with_ai(Placement::Button, 2);
            let slots = layout.bounds(w, h, clock, 0, scale);
            assert_eq!(slots.island.w, 0);
            assert!(slots.settings.x + slots.settings.w < slots.ai.x);
            assert!(slots.ai.x + slots.ai.w < w - clock);
            let x = (slots.ai.x + slots.ai.w / 2) as f64;
            let menu = GlobalMenuSnapshot::default();
            let mut hit = |layout| {
                hover_target(x, 10., w, h, &mut fonts, None, &menu, layout, scale)
            };
            assert_eq!(hit(layout), HoverTarget::Ai);
            assert_ne!(hit(with_ai(Placement::Hidden, 2)), HoverTarget::Ai);
        }
    }

    #[test]
    fn island_is_centered_and_replaces_the_button() {
        for scale in [1., 1.25, 2.] {
            let (w, h) = ((1200. * scale) as i32, (28. * scale) as i32);
            let clock = (120. * scale) as i32;
            let slots = with_ai(Placement::Island, 0).bounds(w, h, clock, 0, scale);
            assert_eq!(slots.ai.w, 0);
            assert!((slots.island.x * 2 + slots.island.w - w).abs() <= 1);
            assert!(slots.menu_right < slots.island.x);
            assert_eq!(slots.island.y, 0);
            let menu = GlobalMenuSnapshot::default();
            let hit = hover_target((w / 2) as f64, 10., w, h, &mut Fonts::new(), None, &menu,
                with_ai(Placement::Island, 0), scale);
            assert_eq!(hit, HoverTarget::Island);

            let mut buf = vec![0; (w * h) as usize];
            draw_island(&mut Canvas::new(&mut buf, w, h), slots.island, 11. * scale);
            let r = slots.island;
            let alpha = |x: i32, y: i32| buf[(y * w + x) as usize] >> 24;
            for x in [r.x, r.x + r.w - 1] {
                assert_eq!(alpha(x, 0), 255);
                assert_eq!(alpha(x, r.h - 1), 0);
            }
            assert_eq!(alpha(r.x + r.w / 2, r.h - 1), 255);
            assert_eq!(alpha(r.x + r.w / 2, r.h), 0);
        }
    }

    #[test]
    fn island_yields_to_status_icons_and_narrow_screens() {
        let hidden = with_ai(Placement::Hidden, 20).bounds(1200, 28, 120, 60, 1.);
        let crowded = with_ai(Placement::Island, 20).bounds(1200, 28, 120, 60, 1.);
        assert_eq!(crowded.island.w, 0);
        assert_eq!(crowded.menu_right, hidden.menu_right);
        let narrow = with_ai(Placement::Island, 0).bounds(200, 28, 20, 0, 1.);
        assert_eq!(narrow.island.w, 0);
    }

    #[test]
    fn menus_stop_before_the_island() {
        let mut fonts = Fonts::new();
        let mut menu = GlobalMenuSnapshot::default();
        let item = menu.menus[0].clone();
        menu.menus = vec![item; 40];
        let mut last = |ai| {
            let bounds =
                menu_item_bounds(1200, 28, &mut fonts, None, &menu, with_ai(ai, 0), 1.);
            bounds.last().map(|(_, r)| r.x + r.w).unwrap()
        };
        assert!(last(Placement::Hidden) > 540);
        assert!(last(Placement::Island) <= 528);
    }
}
