use ferron_ui::{
    GlassStyle, draw_glass,
    gfx::{Canvas, Rect},
};

pub fn black_blur(cv: &mut Canvas<'_>, rect: Rect, radius: f32) {
    let mut style = GlassStyle::dark();
    style.shadow_blur = 4.0;
    style.shadow_offset_y = 1.0;
    draw_glass(cv, rect, radius, &style);
}

pub fn white_blur(cv: &mut Canvas<'_>, rect: Rect, radius: f32) {
    let mut style = GlassStyle::light();
    style.shadow_blur = 4.0;
    style.shadow_offset_y = 1.0;
    draw_glass(cv, rect, radius, &style);
}
