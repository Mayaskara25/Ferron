use crate::gfx::{Canvas, Color, Rect, clamp_radius, rect_center_half, rounded_rect_sdf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassMode {
    Light,
    Dark,
}

/// What sits behind a glass overlay surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassBackdrop {
    /// Floating over the desktop wallpaper: airy translucent glass.
    #[default]
    Desktop,
    /// Floating over an open application window: higher opacity for legibility.
    Window,
}

impl GlassMode {
    pub const fn style(self) -> GlassStyle {
        match self {
            Self::Light => GlassStyle::light(),
            Self::Dark => GlassStyle::dark(),
        }
    }

    pub const fn text_color(self) -> Color {
        match self {
            Self::Light => Color::rgb(22, 24, 29),
            Self::Dark => Color::rgb(244, 245, 247),
        }
    }

    pub const fn muted_text_color(self) -> Color {
        match self {
            Self::Light => Color::rgb(96, 102, 114),
            Self::Dark => Color::rgb(164, 170, 180),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassStyle {
    pub fill_top: Color,
    pub fill_bottom: Color,
    pub rim_top: Color,
    pub rim_side: Color,
    pub rim_bottom: Color,
    pub rim_width: f32,
    pub outer_border: Color,
    pub shadow_color: Color,
    pub shadow_blur: f32,
    pub shadow_offset_y: f32,
    pub blur: bool,
}

impl GlassStyle {
    /// Clean milky-white frosted glass preset (light mode).
    pub const fn light() -> Self {
        Self {
            fill_top: Color::rgba(246, 249, 255, 108),
            fill_bottom: Color::rgba(232, 238, 248, 96),
            rim_top: Color::rgba(255, 255, 255, 215),
            rim_side: Color::rgba(255, 255, 255, 110),
            rim_bottom: Color::rgba(255, 255, 255, 150),
            rim_width: 1.5,
            outer_border: Color::rgba(15, 23, 42, 32),
            shadow_color: Color::rgba(0, 0, 0, 26),
            shadow_blur: 10.0,
            shadow_offset_y: 3.0,
            blur: true,
        }
    }

    /// Clean deep-black frosted glass preset (dark mode).
    pub const fn dark() -> Self {
        Self {
            fill_top: Color::rgba(12, 14, 18, 96),
            fill_bottom: Color::rgba(8, 9, 13, 112),
            rim_top: Color::rgba(255, 255, 255, 86),
            rim_side: Color::rgba(255, 255, 255, 38),
            rim_bottom: Color::rgba(255, 255, 255, 52),
            rim_width: 1.5,
            outer_border: Color::rgba(0, 0, 0, 56),
            shadow_color: Color::rgba(0, 0, 0, 64),
            shadow_blur: 12.0,
            shadow_offset_y: 4.0,
            blur: true,
        }
    }

    /// Adapts glass opacity for the backdrop behind the surface.
    ///
    /// Over an open application window, raises fill opacity so text and controls
    /// stay legible while keeping the surface translucent (never solid).
    pub const fn for_backdrop(mut self, backdrop: GlassBackdrop) -> Self {
        if matches!(backdrop, GlassBackdrop::Desktop) {
            return self;
        }
        let is_light =
            (self.fill_top.r() as u16 + self.fill_top.g() as u16 + self.fill_top.b() as u16) > 384;
        let (min_top, min_bottom) = if is_light { (216, 226) } else { (196, 210) };
        self.fill_top = min_alpha(self.fill_top, min_top);
        self.fill_bottom = min_alpha(self.fill_bottom, min_bottom);
        self.rim_top = add_alpha(self.rim_top, 24);
        self.rim_side = add_alpha(self.rim_side, 18);
        self.rim_bottom = add_alpha(self.rim_bottom, 18);
        self
    }

    /// Disables the drop shadow (useful for full-bleed edge-to-edge bars).
    pub const fn without_shadow(mut self) -> Self {
        self.shadow_blur = 0.0;
        self.shadow_offset_y = 0.0;
        self
    }
}

const fn min_alpha(color: Color, min_a: u8) -> Color {
    let a = color.a() as u8;
    let a = if a < min_a { min_a } else { a };
    Color::rgba(color.r() as u8, color.g() as u8, color.b() as u8, a)
}

const fn add_alpha(color: Color, delta: u8) -> Color {
    let a = (color.a() as u8).saturating_add(delta);
    Color::rgba(color.r() as u8, color.g() as u8, color.b() as u8, a)
}

/// Renders a plain transparent compositor-blurred region with a subtle tint (no glass rim/shadow).
pub fn transparent_blur(cv: &mut Canvas<'_>, rect: Rect, radius: f32, tint: Color) {
    if rect.empty() {
        return;
    }
    let r = clamp_radius(rect, radius);
    cv.add_blur_rounded_rect(rect, r);
    if tint.a() > 0 {
        cv.fill_rounded_rect(rect, r, tint);
    }
}

/// Renders a clean light-mode frosted white glass surface and registers its compositor blur region.
pub fn white_blur(cv: &mut Canvas<'_>, rect: Rect, radius: f32) {
    draw_glass(cv, rect, radius, &GlassStyle::light());
}

/// Renders a clean dark-mode frosted black glass surface and registers its compositor blur region.
pub fn dark_blur(cv: &mut Canvas<'_>, rect: Rect, radius: f32) {
    draw_glass(cv, rect, radius, &GlassStyle::dark());
}

/// Renders a frosted glass surface matching `mode` and registers its compositor blur region.
pub fn glass(cv: &mut Canvas<'_>, rect: Rect, radius: f32, mode: GlassMode) {
    draw_glass(cv, rect, radius, &mode.style());
}

/// Renders a frosted glass panel with soft outer shadow, translucent vertical tint,
/// directional specular inner rim, and optional compositor blur registration.
pub fn draw_glass(cv: &mut Canvas<'_>, rect: Rect, radius: f32, style: &GlassStyle) {
    if rect.empty() {
        return;
    }

    let style = style.for_backdrop(cv.glass_backdrop);
    let r = clamp_radius(rect, radius);
    let scale = cv.scale.max(1.0);

    if style.blur {
        cv.add_blur_rounded_rect(rect, r);
    }

    let has_outer_margin =
        rect.x > 0 || rect.y > 0 || rect.x + rect.w < cv.w || rect.y + rect.h < cv.h;
    if has_outer_margin && style.shadow_blur > 0.0 && style.shadow_color.a() > 0 {
        draw_rounded_shadow(
            cv,
            rect,
            r,
            style.shadow_color,
            style.shadow_blur * scale,
            style.shadow_offset_y * scale,
        );
    }

    let x0 = rect.x.max(0);
    let y0 = rect.y.max(0);
    let x1 = (rect.x + rect.w).min(cv.w);
    let y1 = (rect.y + rect.h).min(cv.h);
    let (cx, cy, hw, hh) = rect_center_half(rect);
    let rim_w = (style.rim_width * scale).max(1.25);
    let outer_w = (0.9 * scale).max(0.75);
    let inv_h = 1.0 / (rect.h.max(1) as f32);

    for y in y0..y1 {
        let py = y as f32 + 0.5;
        let ty = ((py - rect.y as f32) * inv_h).clamp(0.0, 1.0);
        let fill = style.fill_top.lerp(style.fill_bottom, ty);

        // Specular glass rim is strongest along the top and softly present on sides/bottom.
        let rim_color = if ty < 0.5 {
            style.rim_top.lerp(style.rim_side, ty * 2.0)
        } else {
            style.rim_side.lerp(style.rim_bottom, (ty - 0.5) * 2.0)
        };

        for x in x0..x1 {
            let px = x as f32 + 0.5;
            let d = if r > 0.5 {
                rounded_rect_sdf(px, py, cx, cy, hw, hh, r)
            } else {
                let dx = (px - cx).abs() - hw;
                let dy = (py - cy).abs() - hh;
                dx.max(dy)
            };

            let inside_cov = smoothstep(0.6, -0.6, d);
            if inside_cov <= 0.0 {
                continue;
            }

            // Compose fill + smooth inner rim + subtle outer hairline into a single premultiplied
            // pixel before applying outer-edge anti-aliasing once, preventing double-alpha artifacts.
            let mut src_a = fill.a() as f32 / 255.0;
            let mut src_r = (fill.r() as f32 / 255.0) * src_a;
            let mut src_g = (fill.g() as f32 / 255.0) * src_a;
            let mut src_b = (fill.b() as f32 / 255.0) * src_a;

            if rim_color.a() > 0 && d > -(rim_w + 0.75) {
                let rim_t = smoothstep(-rim_w - 0.5, -0.35 * scale, d);
                if rim_t > 0.0 {
                    let ra = (rim_color.a() as f32 / 255.0) * rim_t;
                    let rr = (rim_color.r() as f32 / 255.0) * ra;
                    let rg = (rim_color.g() as f32 / 255.0) * ra;
                    let rb = (rim_color.b() as f32 / 255.0) * ra;
                    let inv = 1.0 - ra;
                    src_a = ra + src_a * inv;
                    src_r = rr + src_r * inv;
                    src_g = rg + src_g * inv;
                    src_b = rb + src_b * inv;
                }
            }

            if style.outer_border.a() > 0 && d > -(outer_w + 0.75) {
                let edge_in = smoothstep(-outer_w - 0.5, -0.25, d);
                let edge_out = smoothstep(0.55, -0.35, d);
                let bt = edge_in * edge_out;
                if bt > 0.0 {
                    let ba = (style.outer_border.a() as f32 / 255.0) * bt;
                    let br = (style.outer_border.r() as f32 / 255.0) * ba;
                    let bg = (style.outer_border.g() as f32 / 255.0) * ba;
                    let bb = (style.outer_border.b() as f32 / 255.0) * ba;
                    let inv = 1.0 - ba;
                    src_a = ba + src_a * inv;
                    src_r = br + src_r * inv;
                    src_g = bg + src_g * inv;
                    src_b = bb + src_b * inv;
                }
            }

            let a = (src_a * inside_cov * 255.0).round().clamp(0.0, 255.0) as u32;
            if a > 0 {
                let pr = (src_r * inside_cov * 255.0).round().clamp(0.0, a as f32) as u32;
                let pg = (src_g * inside_cov * 255.0).round().clamp(0.0, a as f32) as u32;
                let pb = (src_b * inside_cov * 255.0).round().clamp(0.0, a as f32) as u32;
                cv.blend_premul(x, y, (a << 24) | (pr << 16) | (pg << 8) | pb);
            }
        }
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn draw_rounded_shadow(
    cv: &mut Canvas<'_>,
    rect: Rect,
    radius: f32,
    color: Color,
    blur_px: f32,
    offset_y: f32,
) {
    let pad = (blur_px * 2.0).ceil() as i32;
    let x0 = (rect.x - pad).max(0);
    let y0 = ((rect.y as f32 + offset_y).floor() as i32 - pad).max(0);
    let x1 = (rect.x + rect.w + pad).min(cv.w);
    let y1 = ((rect.y as f32 + offset_y).ceil() as i32 + rect.h + pad).min(cv.h);

    let (cx, cy, hw, hh) = rect_center_half(rect);
    let cy = cy + offset_y;
    let inv_sigma = 1.0 / blur_px.max(1.0);

    for y in y0..y1 {
        let py = y as f32 + 0.5;
        for x in x0..x1 {
            let px = x as f32 + 0.5;
            let d = rounded_rect_sdf(px, py, cx, cy, hw, hh, radius);
            if d <= -0.5 {
                continue;
            }
            let t = ((d + 0.5) * inv_sigma).max(0.0);
            let falloff = (-t * t * 1.35).exp();
            if falloff > 0.01 {
                cv.blend_cov_f(x, y, color, falloff);
            }
        }
    }
}

impl<'a> Canvas<'a> {
    /// Draws a plain transparent compositor-blurred region with an optional subtle tint.
    pub fn transparent_blur(&mut self, rect: Rect, radius: f32, tint: Color) {
        transparent_blur(self, rect, radius, tint);
    }

    /// Draws a white frosted-glass card/panel and registers its compositor blur region.
    pub fn white_blur(&mut self, rect: Rect, radius: f32) {
        white_blur(self, rect, radius);
    }

    /// Draws a dark (black) frosted-glass card/panel and registers its compositor blur region.
    pub fn dark_blur(&mut self, rect: Rect, radius: f32) {
        dark_blur(self, rect, radius);
    }

    /// Draws a frosted-glass card/panel in `mode` and registers its compositor blur region.
    pub fn glass(&mut self, rect: Rect, radius: f32, mode: GlassMode) {
        glass(self, rect, radius, mode);
    }

    /// Draws a custom-styled frosted-glass card/panel and registers its compositor blur region.
    pub fn draw_glass(&mut self, rect: Rect, radius: f32, style: &GlassStyle) {
        draw_glass(self, rect, radius, style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_and_dark_blur_render_translucent_cards_with_blur_regions() {
        let (w, h) = (160, 100);
        let card = Rect::new(20, 16, 120, 68);

        let mut light_buf = vec![0u32; (w * h) as usize];
        let mut light_cv = Canvas::with_scale(&mut light_buf, w, h, 2.0);
        light_cv.white_blur(card, 24.0);
        assert!(!light_cv.blur_rects.is_empty());

        let center = light_buf[(50 * w + 80) as usize];
        let a = (center >> 24) & 0xFF;
        let r = (center >> 16) & 0xFF;
        assert!(
            a > 40 && a < 120,
            "expected translucent light fill, got alpha {a}"
        );
        assert!(r > 40, "expected white-tinted premul pixel, got r={r}");
        // Rounded corner pixel outside the radius should not be opaque card fill.
        let corner = light_buf[(16 * w + 20) as usize];
        assert!(((corner >> 24) & 0xFF) < 60);

        let mut dark_buf = vec![0u32; (w * h) as usize];
        let mut dark_cv = Canvas::with_scale(&mut dark_buf, w, h, 2.0);
        dark_cv.dark_blur(card, 24.0);
        assert!(!dark_cv.blur_rects.is_empty());

        let dark_center = dark_buf[(50 * w + 80) as usize];
        let da = (dark_center >> 24) & 0xFF;
        let dr = (dark_center >> 16) & 0xFF;
        assert!(
            da > 40 && da < 120,
            "expected translucent dark fill, got alpha {da}"
        );
        assert!(dr < 30, "expected dark-tinted premul pixel, got r={dr}");
    }

    #[test]
    fn glass_mode_provides_contrasting_text_colors() {
        assert!(GlassMode::Light.text_color().r() < 50);
        assert!(GlassMode::Dark.text_color().r() > 220);
    }

    #[test]
    fn window_backdrop_raises_opacity_while_staying_translucent() {
        for mode in [GlassMode::Dark, GlassMode::Light] {
            let desktop = mode.style().for_backdrop(GlassBackdrop::Desktop);
            let window = mode.style().for_backdrop(GlassBackdrop::Window);
            assert!(window.fill_top.a() > desktop.fill_top.a());
            assert!(window.fill_bottom.a() > desktop.fill_bottom.a());
            assert!(window.fill_top.a() < 255);
            assert!(window.fill_bottom.a() < 255);
        }
    }
}
