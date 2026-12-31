use ferron_services::services::battery::model::BatteryInfo;
use ferron_themes::ThemeKind;
use ferron_ui::font::Fonts;
use ferron_ui::gfx::{Canvas, Color, Rect, SvgCache};

use crate::bar::components::wifi::WifiInfo;
use crate::bar::components::{battery, clock, ferron, settings, wifi};

use super::global_menu::GlobalMenuSnapshot;

pub const BAR_HEIGHT: u32 = 28;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HoverTarget {
    #[default]
    None,
    Logo,
    Menu(usize),
    Tray(usize),
    Battery,
    Codex,
    Claude,
    Usage,
    Wifi,
    Settings,
    Clock,
}

use super::preferences::Item;

#[derive(Clone, Copy)]
pub struct Layout<'a> {
    pub items: &'a [Item],
    pub tray_count: usize,
}

pub(crate) static AGENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct Slots {
    eye: Rect,
    cpu: Rect,
    ram: Rect,
    codex: Rect,
    claude: Rect,
    wifi: Rect,
    battery: Rect,
    settings: Rect,
    tray: Vec<Rect>,
    left: i32,
}

impl Layout<'_> {
    fn bounds(self, w: i32, h: i32, clock: i32, battery: i32, scale: f32) -> Slots {
        let px = |n: i32| (n as f32 * scale).round() as i32;
        let hidden = Rect::new(0, 0, 0, h);
        let mut slots = Slots {
            eye: hidden,
            cpu: hidden,
            ram: hidden,
            codex: hidden,
            claude: hidden,
            wifi: hidden,
            battery: hidden,
            settings: hidden,
            tray: vec![],
            left: w - px(12) - clock,
        };
        if AGENT.load(std::sync::atomic::Ordering::Relaxed) {
            slots.left -= px(34);
            slots.eye = Rect::new(slots.left, (h - px(18)) / 2, px(18), px(18));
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
                Item::Cpu | Item::Ram => px(61),
                Item::Codex | Item::Claude => px(24),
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
                Item::Cpu => slots.cpu = rect,
                Item::Ram => slots.ram = rect,
                Item::Codex => slots.codex = rect,
                Item::Claude => slots.claude = rect,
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
    let padding = (12.0 * scale).round() as i32;
    let spacing = (16.0 * scale).round() as i32;
    let logo_sz = (16.0 * scale).round().max(1.0) as i32;

    let clock_width = clock::measure(fonts, scale);
    let battery_width = battery::content_width(fonts, battery_info, scale);
    let left = layout
        .bounds(bar_width, bar_height, clock_width, battery_width, scale)
        .left;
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
        HoverTarget::Usage => {
            let (left, right) = match (slots.cpu, slots.ram) {
                (cpu, ram) if cpu.w > 0 && ram.w > 0 => {
                    (cpu.x.min(ram.x), (cpu.x + cpu.w).max(ram.x + ram.w))
                }
                (cpu, _) if cpu.w > 0 => (cpu.x, cpu.x + cpu.w),
                (_, ram) if ram.w > 0 => (ram.x, ram.x + ram.w),
                _ => return None,
            };
            let span = right - left;
            (Rect::new(left, 0, span, physical_height), span)
        }
        HoverTarget::Codex => (slots.codex, slots.codex.w),
        HoverTarget::Claude => (slots.claude, slots.claude.w),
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
        cpu,
        ram,
        codex,
        claude,
        wifi: wifi_bounds,
        battery: battery_bounds,
        settings: settings_bounds,
        tray: icons,
        ..
    } = layout.bounds(bar_width, bar_height, clock_width, battery_width, scale);

    if x >= (bar_width - clock_width - (20.0 * scale).round() as i32) as f64 {
        return HoverTarget::Clock;
    }
    if [cpu, ram]
        .iter()
        .any(|r| x >= r.x as f64 && x < (r.x + r.w) as f64)
    {
        return HoverTarget::Usage;
    }
    if let Some(index) = icons
        .iter()
        .position(|r| x >= r.x as f64 && x < (r.x + r.w) as f64)
    {
        return HoverTarget::Tray(index);
    }
    if x >= claude.x as f64 && x < (claude.x + claude.w) as f64 {
        HoverTarget::Claude
    } else if x >= codex.x as f64 && x < (codex.x + codex.w) as f64 {
        HoverTarget::Codex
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
    wifi_info: Option<&WifiInfo>,
    ethernet: bool,
    battery_info: Option<&BatteryInfo>,
    menu: &GlobalMenuSnapshot,
    tray: &[super::tray::Item],
    items: &[Item],
    usage: &super::usage::Usage,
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

    let layout = Layout {
        items,
        tray_count: tray.len(),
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
        cpu,
        ram,
        codex,
        claude,
        eye,
        ..
    } = layout.bounds(cv.w, cv.h, clock_width, battery_width, scale);

    if hovered == HoverTarget::Usage || open_menu == HoverTarget::Usage {
        let alpha = if open_menu == HoverTarget::Usage {
            48
        } else {
            28
        };
        let inset = (4.0 * scale).round() as i32;
        for rect in [cpu, ram] {
            if rect.w > 0 {
                cv.fill_rounded_rect(
                    Rect::new(rect.x - inset, pill_y, rect.w + inset * 2, pill_h),
                    6.0 * scale,
                    Color::rgba(255, 255, 255, alpha),
                );
            }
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
    usage.cpu.draw(cv, fonts, cpu, "CPU");
    usage.ram.draw(cv, fonts, ram, "RAM");
    ferron_codex_topbar::draw_bar(&usage.codex.card, cv, svgs, codex);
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
        HoverTarget::Codex => Some(codex),
        HoverTarget::Claude => Some(claude),
        HoverTarget::Battery => Some(battery_bounds),
        HoverTarget::Settings => Some(settings_bounds),
        _ => None,
    };

    if let Some(bounds) = hovered_bounds.filter(|r| r.w > 0) {
        cv.fill_rounded_rect(
            hover_rect(bounds),
            8.0 * scale,
            Color::rgba(255, 255, 255, 28),
        );
    }

    for (idx, bounds) in icons.into_iter().enumerate() {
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
    // Extensions may draw their own colors directly. Tint only the bar frame,
    // leaving shared SVGs, popup buffers and the recording indicator intact.
    composite_bar(cv, black, theme);
    ferron_claude_topbar::draw_bar(&usage.claude.card, cv, svgs, claude);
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
    fn codex_respects_order_and_clock_space() {
        let slots = Layout {
            items: &[Item::Network, Item::Codex, Item::Controls],
            tray_count: 0,
        }
        .bounds(800, 28, 120, 60, 1.);
        assert!(slots.wifi.x + slots.wifi.w < slots.codex.x);
        assert!(slots.codex.x + slots.codex.w < slots.settings.x);
        assert!(slots.settings.x + slots.settings.w < 800 - 120);
    }

    #[test]
    fn codex_hit_and_dropdown_follow_the_ring() {
        let mut fonts = Fonts::new();
        let layout = Layout {
            items: &[Item::Codex, Item::Cpu, Item::Ram],
            tray_count: 0,
        };
        for scale in [1., 1.25, 2.] {
            let w = (1200. * scale) as i32;
            let h = (28. * scale) as i32;
            let slot = layout
                .bounds(w, h, clock::measure(&mut fonts, scale), 0, scale)
                .codex;
            let x = slot.x + slot.w / 2;
            assert_eq!(
                hover_target(
                    x as f64,
                    10.,
                    w,
                    h,
                    &mut fonts,
                    None,
                    &GlobalMenuSnapshot::default(),
                    layout,
                    scale
                ),
                HoverTarget::Codex
            );
            let width = crate::bar::codex::POPUP_SIZE.0;
            let anchor = status_anchor_logical_x(
                HoverTarget::Codex,
                1200,
                28,
                &mut fonts,
                None,
                layout,
                width,
                scale,
            )
            .unwrap();
            assert_eq!(anchor + width / 2, (x as f32 / scale).round() as i32);
        }
    }

    #[test]
    fn claude_badge_has_its_own_hit_target_beside_codex() {
        let mut fonts = Fonts::new();
        let layout = Layout {
            items: &[Item::Claude, Item::Codex, Item::Ram],
            tray_count: 0,
        };
        for scale in [1., 1.25, 2.] {
            let (w, h) = ((1200. * scale) as i32, (28. * scale) as i32);
            let slots = layout.bounds(w, h, clock::measure(&mut fonts, scale), 0, scale);
            let slot = slots.claude;
            assert!(slot.x + slot.w < slots.codex.x);
            let x = slot.x + slot.w / 2;
            assert_eq!(
                hover_target(x as f64, 10., w, h, &mut fonts, None,
                    &GlobalMenuSnapshot::default(), layout, scale),
                HoverTarget::Claude
            );
            let width = crate::bar::claude::POPUP_SIZE.0;
            let anchor = status_anchor_logical_x(HoverTarget::Claude,1200,28,
                &mut fonts,None,layout,width,scale).unwrap();
            assert_eq!(anchor + width / 2, (x as f32 / scale).round() as i32);
            let mut buf = vec![0; (w * h) as usize];
            let mut cv = Canvas::with_scale(&mut buf,w,h,scale);
            ferron_claude_topbar::draw_bar(&Default::default(), &mut cv,
                &mut SvgCache::icon_masks(), slot);
            assert!(buf.contains(&crate::bar::claude::ORANGE.0));
            assert!(buf.iter().any(|p| p & 0xff > 190));
        }
    }

    #[test]
    fn monitor_targets_only_visible_meters() {
        let mut fonts = Fonts::new();
        for items in [
            &[Item::Cpu][..],
            &[Item::Ram],
            &[Item::Ram, Item::Network, Item::Cpu],
            &[],
        ] {
            let layout = Layout {
                items,
                tray_count: 0,
            };
            for scale in [1., 1.25, 2.] {
                let w = (1200. * scale) as i32;
                let h = (28. * scale) as i32;
                let slots = layout.bounds(w, h, clock::measure(&mut fonts, scale), 0, scale);
                let anchor = status_anchor_logical_x(
                    HoverTarget::Usage,
                    1200,
                    28,
                    &mut fonts,
                    None,
                    layout,
                    320,
                    scale,
                );
                assert_eq!(anchor.is_some(), !items.is_empty());
                for (slot, expected) in [
                    (slots.cpu, HoverTarget::Usage),
                    (slots.ram, HoverTarget::Usage),
                    (slots.wifi, HoverTarget::Wifi),
                ] {
                    if slot.w == 0 {
                        continue;
                    }
                    let x = slot.x + slot.w / 2;
                    assert_eq!(
                        hover_target(
                            x as f64,
                            10.,
                            w,
                            h,
                            &mut fonts,
                            None,
                            &GlobalMenuSnapshot::default(),
                            layout,
                            scale
                        ),
                        expected
                    );
                    if expected == HoverTarget::Usage {
                        let left = anchor.unwrap() as f32;
                        assert!((left..=left + 320.).contains(&(x as f32 / scale)));
                    }
                }
            }
        }
    }

    #[test]
    fn custom_order_and_hidden_icons() {
        let slots = Layout {
            items: &[Item::Controls, Item::Tray, Item::Network],
            tray_count: 2,
        }
        .bounds(800, 28, 120, 60, 1.);
        assert_eq!(slots.battery.w, 0);
        assert!(slots.settings.x < slots.tray[0].x && slots.tray[1].x < slots.wifi.x);
        assert_eq!(slots.left, slots.settings.x);
        assert_eq!(
            Layout {
                items: &[],
                tray_count: 5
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
}
