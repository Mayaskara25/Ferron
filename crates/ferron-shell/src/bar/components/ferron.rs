use ferron_themes::assets;
use ferron_ui::gfx::{Canvas, SvgCache};

pub fn draw(cv: &mut Canvas<'_>, svgs: &mut SvgCache, right_x: i32, bar_h: i32, scale: f32) {
    let icon_sz = (16.0 * scale).round().max(1.0) as i32;

    let x = right_x - icon_sz;
    let y = (bar_h - icon_sz) / 2;

    let icon = assets::FERRON;

    if let Some(pixels) =
        svgs.get_or_render(icon, assets::svg_data(icon), icon_sz as u32, icon_sz as u32)
    {
        cv.blit_premul(x, y, icon_sz, icon_sz, pixels);
    }
}
