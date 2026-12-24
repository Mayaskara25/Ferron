use ferron_themes::ThemeKind;
use ferron_ui::font::Fonts;
use ferron_ui::gfx::{Canvas, Color, Rect, SvgCache};
use ferron_ui::glass::{GlassStyle, draw_glass};

use super::components::settings::draw_tinted_svg;
use super::global_menu::MenuItem;

const CHECK: &str = r#"<svg viewBox="0 0 12 12" xmlns="http://www.w3.org/2000/svg"><path d="M2 6.5 4.6 9 10 3" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
const BACK: &str = r#"<svg viewBox="0 0 12 12" xmlns="http://www.w3.org/2000/svg"><path d="M8 2 4 6 8 10" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
const NEXT: &str = r#"<svg viewBox="0 0 12 12" xmlns="http://www.w3.org/2000/svg"><path d="M4 2 8 6 4 10" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
const INNER_PAD_Y: f32 = 6.0;
const INNER_PAD_X: f32 = 10.0;
const ROW_H: f32 = 26.0;
const SEP_H: f32 = 9.0;
const MIN_WIDTH: f32 = 190.0;
const MAX_WIDTH: f32 = 340.0;
const OUTER_PAD: f32 = 4.0;

pub fn top_margin_for_bar() -> i32 {
    0
}

fn black_blur(cv: &mut Canvas<'_>, rect: Rect, radius: f32) {
    let mut style = GlassStyle::dark();
    style.shadow_blur = 4.0;
    style.shadow_offset_y = 1.0;
    draw_glass(cv, rect, radius, &style);
}

fn white_blur(cv: &mut Canvas<'_>, rect: Rect, radius: f32) {
    let mut style = GlassStyle::light();
    style.shadow_blur = 4.0;
    style.shadow_offset_y = 1.0;
    draw_glass(cv, rect, radius, &style);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupHit {
    Back,
    Item(usize),
}

pub fn logical_size(
    fonts: &mut Fonts,
    items: &[MenuItem],
    has_back: bool,
    density: f32,
) -> (i32, i32) {
    let font_px = 13u16;
    let mut max_row_w = 0i32;

    if has_back {
        let (bw, _) = fonts.measure_styled(true, font_px, "Back");
        max_row_w = max_row_w.max(bw + 16 + 24);
    }

    for item in items {
        if item.separator {
            continue;
        }
        let (lw, _) = fonts.measure(font_px, &item.label);
        let right_extra = if !item.children.is_empty() {
            18
        } else if !item.shortcut.is_empty() {
            fonts.measure(12, &item.shortcut).0 + 22
        } else {
            0
        };
        max_row_w = max_row_w.max(18 + lw + right_extra);
    }

    let inner_w = ((max_row_w as f32) + INNER_PAD_X * 2.0 + 16.0).clamp(MIN_WIDTH, MAX_WIDTH);

    let mut inner_h = INNER_PAD_Y * 2.0;
    if has_back {
        inner_h += ROW_H + SEP_H;
    }
    if items.is_empty() {
        inner_h += ROW_H;
    } else {
        for item in items {
            inner_h += if item.separator { SEP_H } else { ROW_H };
        }
    }

    let density = density.clamp(0.5, 1.0);
    let w = ((inner_w + OUTER_PAD * 2.0) * density).ceil() as i32;
    let h = ((inner_h + OUTER_PAD * 2.0) * density).ceil() as i32;
    (w, h)
}

pub fn density_to_fit(width: i32, height: i32, max_width: i32, max_height: i32) -> f32 {
    ((max_width as f32 / width.max(1) as f32).min(max_height as f32 / height.max(1) as f32))
        .clamp(0.5, 1.0)
}

pub fn hit_test(
    x: f64,
    y: f64,
    logical_w: i32,
    logical_h: i32,
    items: &[MenuItem],
    has_back: bool,
    density: f32,
) -> Option<PopupHit> {
    let density = density.clamp(0.5, 1.0) as f64;
    let outer_pad = OUTER_PAD as f64 * density;
    let inner_pad_y = INNER_PAD_Y as f64 * density;
    let row_h = ROW_H as f64 * density;
    let sep_h = SEP_H as f64 * density;

    if x < outer_pad
        || x >= logical_w as f64 - outer_pad
        || y < outer_pad + inner_pad_y
        || y >= logical_h as f64 - outer_pad - inner_pad_y
    {
        return None;
    }

    let mut cur_y = outer_pad + inner_pad_y;
    if has_back {
        if y >= cur_y && y < cur_y + row_h {
            return Some(PopupHit::Back);
        }
        cur_y += row_h + sep_h;
    }

    for (idx, item) in items.iter().enumerate() {
        let item_height = if item.separator { sep_h } else { row_h };
        if y >= cur_y && y < cur_y + item_height {
            if item.separator || !item.enabled {
                return None;
            }
            return Some(PopupHit::Item(idx));
        }
        cur_y += item_height;
    }

    None
}

pub fn draw(
    cv: &mut Canvas<'_>,
    svgs: &mut SvgCache,
    fonts: &mut Fonts,
    items: &[MenuItem],
    has_back: bool,
    hovered: Option<PopupHit>,
    scale: f32,
    density: f32,
    theme: ThemeKind,
) {
    let scale = scale * density.clamp(0.5, 1.0);
    let pad = (OUTER_PAD * scale).round() as i32;
    let card = Rect::new(pad, pad, (cv.w - pad * 2).max(1), (cv.h - pad * 2).max(1));
    let (text_color, muted_text_color, separator_color) = match theme {
        ThemeKind::Black => {
            black_blur(cv, card, 10.0 * scale);
            (
                Color::WHITE,
                Color::rgba(255, 255, 255, 115),
                Color::rgba(255, 255, 255, 28),
            )
        }
        ThemeKind::White => {
            white_blur(cv, card, 10.0 * scale);
            (
                Color::rgb(24, 27, 33),
                Color::rgba(24, 27, 33, 150),
                Color::rgba(24, 27, 33, 38),
            )
        }
    };
    let pad_x = (INNER_PAD_X * scale).round() as i32;
    let pad_y = (INNER_PAD_Y * scale).round() as i32;
    let row_h = (ROW_H * scale).round() as i32;
    let sep_h = (SEP_H * scale).round() as i32;
    let font_px = (13.0 * scale).round().clamp(8.0, 256.0) as u16;
    let small_px = (12.0 * scale).round().clamp(8.0, 256.0) as u16;
    let cap_h = fonts.cap_height(font_px);
    let icon_size = (12.0 * scale).round() as i32;
    let icon_offset = (row_h - icon_size) / 2;
    let check_col = (16.0 * scale).round() as i32;
    let inset_x = (6.0 * scale).round() as i32;

    let mut cur_y = card.y + pad_y;

    if has_back {
        let is_hover = hovered == Some(PopupHit::Back);
        if is_hover {
            cv.fill_rounded_rect(
                Rect::new(card.x + inset_x, cur_y, card.w - inset_x * 2, row_h),
                6.0 * scale,
                Color::rgba(59, 130, 246, 200),
            );
        }
        let baseline = cur_y + ((row_h as f32 + cap_h) * 0.5).round() as i32;
        draw_tinted_svg(
            cv,
            svgs,
            BACK,
            card.x + pad_x,
            cur_y + icon_offset,
            icon_size,
            text_color,
        );
        fonts.draw_styled(
            cv,
            card.x + pad_x + check_col,
            baseline,
            true,
            font_px,
            text_color,
            "Back",
        );
        cur_y += row_h;

        let sep_y = cur_y + sep_h / 2;
        cv.fill_rect(
            Rect::new(card.x + pad_x, sep_y, card.w - pad_x * 2, 1),
            separator_color,
        );
        cur_y += sep_h;
    }

    if items.is_empty() {
        let baseline = cur_y + ((row_h as f32 + cap_h) * 0.5).round() as i32;
        fonts.draw(
            cv,
            card.x + pad_x,
            baseline,
            font_px,
            muted_text_color,
            "No menu items",
        );
        return;
    }

    for (idx, item) in items.iter().enumerate() {
        if item.separator {
            let sep_y = cur_y + sep_h / 2;
            cv.fill_rect(
                Rect::new(card.x + pad_x, sep_y, card.w - pad_x * 2, 1),
                separator_color,
            );
            cur_y += sep_h;
            continue;
        }

        let is_hover = item.enabled && hovered == Some(PopupHit::Item(idx));
        if is_hover {
            cv.fill_rounded_rect(
                Rect::new(card.x + inset_x, cur_y, card.w - inset_x * 2, row_h),
                6.0 * scale,
                Color::rgba(59, 130, 246, 200),
            );
        }

        let text_color = if !item.enabled {
            muted_text_color
        } else {
            text_color
        };
        let baseline = cur_y + ((row_h as f32 + cap_h) * 0.5).round() as i32;
        let text_x = card.x + pad_x + check_col;

        if item.checked == Some(true) {
            draw_tinted_svg(
                cv,
                svgs,
                CHECK,
                card.x + pad_x,
                cur_y + icon_offset,
                icon_size,
                text_color,
            );
        }

        fonts.draw(cv, text_x, baseline, font_px, text_color, &item.label);

        if !item.children.is_empty() {
            draw_tinted_svg(
                cv,
                svgs,
                NEXT,
                card.x + card.w - pad_x - icon_size,
                cur_y + icon_offset,
                icon_size,
                text_color,
            );
        } else if !item.shortcut.is_empty() {
            let (sw, _) = fonts.measure(small_px, &item.shortcut);
            let sc_color = if is_hover {
                text_color
            } else {
                muted_text_color
            };
            fonts.draw(
                cv,
                card.x + card.w - pad_x - sw,
                baseline,
                small_px,
                sc_color,
                &item.shortcut,
            );
        }

        cur_y += row_h;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_symbols_render_distinct_shapes_without_fonts() {
        let mut cache = SvgCache::default();
        for size in [6, 12, 24] {
            let shapes = [CHECK, BACK, NEXT].map(|icon| {
                let mut pixels = vec![0; (size * size) as usize];
                let mut canvas = Canvas::new(&mut pixels, size, size);
                draw_tinted_svg(&mut canvas, &mut cache, icon, 0, 0, size, Color::WHITE);
                assert!(pixels.iter().any(|&p| p != 0));
                pixels
            });
            assert_ne!(shapes[0], shapes[1]);
            assert_ne!(shapes[0], shapes[2]);
            assert_ne!(shapes[1], shapes[2]);
        }
    }

    #[test]
    fn popup_uses_zero_top_margin() {
        assert_eq!(top_margin_for_bar(), 0);
    }

    #[test]
    fn popup_density_keeps_menus_inside_small_outputs() {
        assert_eq!(density_to_fit(300, 200, 250, 150), 0.75);
        assert_eq!(density_to_fit(200, 100, 250, 150), 1.0);
    }

    #[test]
    fn popup_uses_light_surface_for_white_theme() {
        fn center_pixel(theme: ThemeKind) -> u32 {
            let (width, height) = (240, 100);
            let mut pixels = vec![0; width * height];
            let mut canvas = Canvas::new(&mut pixels, width as i32, height as i32);
            canvas.clear(Color::TRANSPARENT);
            draw(
                &mut canvas,
                &mut SvgCache::default(),
                &mut Fonts::new(),
                &[],
                false,
                None,
                1.0,
                1.0,
                theme,
            );
            pixels[(height / 2 * width + width / 2) as usize]
        }

        let black = center_pixel(ThemeKind::Black);
        let white = center_pixel(ThemeKind::White);
        let black_r = (black >> 16) & 0xFF;
        let white_r = (white >> 16) & 0xFF;
        assert!(
            white_r > black_r,
            "white theme popup should render lighter than black theme"
        );
    }
}
