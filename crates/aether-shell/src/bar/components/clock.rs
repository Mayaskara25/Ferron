use chrono::Local;

use aether_ui::font::Fonts;
use aether_ui::gfx::{Canvas, Color};

pub fn draw(cv: &mut Canvas<'_>, fonts: &mut Fonts, right_x: i32, bar_h: i32, scale: f32) -> i32 {
    let font_px = (14.0 * scale).round().clamp(8.0, 256.0) as u16;
    let date_time = date_time();
    let (text_w, _) = fonts.measure(font_px, &date_time);

    let cap_h = fonts.cap_height(font_px);
    let baseline_y = ((bar_h as f32 + cap_h) * 0.5).round() as i32;

    let start_x = right_x - text_w;

    fonts.draw(cv, start_x, baseline_y, font_px, Color::WHITE, &date_time);

    text_w
}

pub fn measure(fonts: &mut Fonts, scale: f32) -> i32 {
    let font_px = (14.0 * scale).round().clamp(8.0, 256.0) as u16;
    fonts.measure(font_px, &date_time()).0
}

fn date_time() -> String {
    Local::now().format("%a %b %d %H:%M").to_string()
}
