use std::collections::HashMap;

use resvg::{tiny_skia, usvg};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Color(pub u32);

impl Color {
    pub const TRANSPARENT: Self = Self(0x0000_0000);
    pub const WHITE: Self = Self(0xFFFF_FFFF);
    pub const BLACK: Self = Self(0xFF00_0000);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
    }

    pub const fn a(self) -> u32 {
        (self.0 >> 24) & 0xFF
    }

    pub const fn r(self) -> u32 {
        (self.0 >> 16) & 0xFF
    }

    pub const fn g(self) -> u32 {
        (self.0 >> 8) & 0xFF
    }

    pub const fn b(self) -> u32 {
        self.0 & 0xFF
    }

    pub fn alpha(self, a: u8) -> Self {
        Self((self.0 & 0x00FF_FFFF) | ((a as u32) << 24))
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let ch = |shift: u32| -> u32 {
            let a = ((self.0 >> shift) & 0xFF) as f32;
            let b = ((other.0 >> shift) & 0xFF) as f32;
            (a + (b - a) * t).round().clamp(0.0, 255.0) as u32
        };
        Self((ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0))
    }

    pub fn premul(self) -> u32 {
        let a = self.a();
        if a == 255 {
            return self.0;
        }
        if a == 0 {
            return 0;
        }
        let r = (self.r() * a + 127) / 255;
        let g = (self.g() * a + 127) / 255;
        let b = (self.b() * a + 127) / 255;
        (a << 24) | (r << 16) | (g << 8) | b
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn inset(self, d: i32) -> Self {
        Self::new(
            self.x + d,
            self.y + d,
            (self.w - 2 * d).max(0),
            (self.h - 2 * d).max(0),
        )
    }

    pub fn empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }
}

#[derive(Default)]
pub struct SvgCache {
    mask: bool,
    entries: HashMap<(&'static str, u32, u32), Vec<u32>>,
}

impl SvgCache {
    /// Cache smooth white alpha masks for small monochrome icons.
    pub fn icon_masks() -> Self {
        Self { mask: true, ..Self::default() }
    }

    pub fn get_or_render(
        &mut self,
        key: &'static str,
        svg: &[u8],
        w: u32,
        h: u32,
    ) -> Option<&[u32]> {
        if w == 0 || h == 0 {
            return None;
        }
        let cache_key = (key, w, h);
        if !self.entries.contains_key(&cache_key) {
            let pixels = if self.mask {
                let width = w.checked_mul(4)?;
                let large = render_svg_argb_premul(svg, width, h.checked_mul(4)?)?;
                let mut mask = Vec::with_capacity(large.len() / 16);
                for rows in large.chunks_exact(width as usize * 4) {
                    for x in (0..width as usize).step_by(4) {
                        let mut alpha = 0;
                        for row in rows.chunks_exact(width as usize) {
                            alpha += row[x..x+4].iter().map(|p| p >> 24).sum::<u32>();
                        }
                        mask.push(((alpha + 8) / 16) * 0x01010101);
                    }
                }
                mask
            } else {
                render_svg_argb_premul(svg, w, h)?
            };
            self.entries.insert(cache_key, pixels);
        }
        self.entries.get(&cache_key).map(|v| v.as_slice())
    }
}

fn render_svg_argb_premul(svg: &[u8], w: u32, h: u32) -> Option<Vec<u32>> {
    render_svg_argb_premul_fit(svg, w, h, false)
}

/// Renders an SVG into a premultiplied ARGB buffer using cover scaling (`max(sx, sy)`).
pub fn render_svg_cover_argb_premul(svg: &[u8], w: u32, h: u32) -> Option<Vec<u32>> {
    render_svg_argb_premul_fit(svg, w, h, true)
}

fn render_svg_argb_premul_fit(svg: &[u8], w: u32, h: u32, cover: bool) -> Option<Vec<u32>> {
    let opt = usvg::Options::default();
    let tree = usvg::Tree::from_data(svg, &opt).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    let size = tree.size();
    let sx = w as f32 / size.width();
    let sy = h as f32 / size.height();
    let scale = if cover { sx.max(sy) } else { sx.min(sy) };
    let tx = (w as f32 - size.width() * scale) * 0.5;
    let ty = (h as f32 - size.height() * scale) * 0.5;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // tiny_skia stores premultiplied RGBA bytes; convert to premultiplied ARGB u32 for wl_shm.
    let out = pixmap
        .data()
        .chunks_exact(4)
        .map(|px| {
            let r = px[0] as u32;
            let g = px[1] as u32;
            let b = px[2] as u32;
            let a = px[3] as u32;
            (a << 24) | (r << 16) | (g << 8) | b
        })
        .collect();
    Some(out)
}

/// Applies an anti-aliased rounded-rectangle alpha mask to a premultiplied ARGB buffer in place.
pub fn clip_premul_rounded(pixels: &mut [u32], w: u32, h: u32, radius: f32) {
    if w == 0 || h == 0 || radius <= 0.0 || pixels.len() < (w as usize * h as usize) {
        return;
    }
    let rect = Rect::new(0, 0, w as i32, h as i32);
    let r = clamp_radius(rect, radius);
    let (cx, cy, hw, hh) = rect_center_half(rect);
    for y in 0..h {
        let py = y as f32 + 0.5;
        for x in 0..w {
            let px = x as f32 + 0.5;
            let d = rounded_rect_sdf(px, py, cx, cy, hw, hh, r);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov >= 1.0 {
                continue;
            }
            let idx = (y * w + x) as usize;
            if cov <= 0.0 {
                pixels[idx] = 0;
            } else {
                let p = pixels[idx];
                let a = (((p >> 24) & 0xFF) as f32 * cov).round() as u32;
                let pr = (((p >> 16) & 0xFF) as f32 * cov).round() as u32;
                let pg = (((p >> 8) & 0xFF) as f32 * cov).round() as u32;
                let pb = ((p & 0xFF) as f32 * cov).round() as u32;
                pixels[idx] = (a << 24) | (pr << 16) | (pg << 8) | pb;
            }
        }
    }
}

pub struct Canvas<'a> {
    pub buf: &'a mut [u32],
    pub w: i32,
    pub h: i32,
    /// Display scale factor (physical px / logical px), used to convert blur regions to logical space.
    pub scale: f32,
    /// Logical-pixel regions where the compositor should apply background blur.
    pub blur_rects: Vec<Rect>,
    /// Backdrop behind this canvas surface, used by glass helpers to adapt opacity.
    pub glass_backdrop: crate::glass::GlassBackdrop,
}

impl<'a> Canvas<'a> {
    pub fn new(buf: &'a mut [u32], w: i32, h: i32) -> Self {
        Self {
            buf,
            w,
            h,
            scale: 1.0,
            blur_rects: Vec::new(),
            glass_backdrop: crate::glass::GlassBackdrop::Desktop,
        }
    }

    pub fn with_scale(buf: &'a mut [u32], w: i32, h: i32, scale: f32) -> Self {
        Self {
            buf,
            w,
            h,
            scale: scale.max(1.0),
            blur_rects: Vec::new(),
            glass_backdrop: crate::glass::GlassBackdrop::Desktop,
        }
    }

    pub fn set_glass_backdrop(&mut self, backdrop: crate::glass::GlassBackdrop) {
        self.glass_backdrop = backdrop;
    }

    pub fn clear(&mut self, color: Color) {
        self.buf.fill(color.premul());
    }

    #[inline]
    pub fn blend_premul(&mut self, x: i32, y: i32, src: u32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let sa = (src >> 24) & 0xFF;
        if sa == 0 {
            return;
        }
        let idx = (y * self.w + x) as usize;
        if sa == 255 {
            self.buf[idx] = src;
            return;
        }
        let dst = self.buf[idx];
        let inv = 255 - sa;
        let a = sa + ((dst >> 24) & 0xFF) * inv / 255;
        let r = ((src >> 16) & 0xFF) + ((dst >> 16) & 0xFF) * inv / 255;
        let g = ((src >> 8) & 0xFF) + ((dst >> 8) & 0xFF) * inv / 255;
        let b = (src & 0xFF) + (dst & 0xFF) * inv / 255;
        self.buf[idx] = (a.min(255) << 24) | (r.min(255) << 16) | (g.min(255) << 8) | b.min(255);
    }

    #[inline]
    pub fn blend_cov(&mut self, x: i32, y: i32, color: Color, cov: u8) {
        if cov == 0 {
            return;
        }
        let a = (color.a() * cov as u32 + 127) / 255;
        if a == 0 {
            return;
        }
        let r = (color.r() * a + 127) / 255;
        let g = (color.g() * a + 127) / 255;
        let b = (color.b() * a + 127) / 255;
        self.blend_premul(x, y, (a << 24) | (r << 16) | (g << 8) | b);
    }

    #[inline]
    pub fn blend_cov_f(&mut self, x: i32, y: i32, color: Color, cov: f32) {
        if cov <= 0.0 {
            return;
        }
        let c = (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.blend_cov(x, y, color, c);
    }

    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        let x0 = rect.x.max(0);
        let y0 = rect.y.max(0);
        let x1 = (rect.x + rect.w).min(self.w);
        let y1 = (rect.y + rect.h).min(self.h);
        let premul = color.premul();
        for y in y0..y1 {
            for x in x0..x1 {
                self.blend_premul(x, y, premul);
            }
        }
    }

    /// Draws an anti-aliased rounded rectangle using signed distance coverage.
    pub fn fill_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        if rect.empty() || color.a() == 0 {
            return;
        }
        let r = clamp_radius(rect, radius);
        if r <= 0.5 {
            self.fill_rect(rect, color);
            return;
        }

        let x0 = rect.x.max(0);
        let y0 = rect.y.max(0);
        let x1 = (rect.x + rect.w).min(self.w);
        let y1 = (rect.y + rect.h).min(self.h);
        let (cx, cy, hw, hh) = rect_center_half(rect);

        for y in y0..y1 {
            let py = y as f32 + 0.5;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let d = rounded_rect_sdf(px, py, cx, cy, hw, hh, r);
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_cov_f(x, y, color, cov);
                }
            }
        }
    }

    /// Draws an anti-aliased rounded rectangle border along the inside edge of `rect`.
    pub fn stroke_rounded_rect(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        if rect.empty() || color.a() == 0 || width <= 0.0 {
            return;
        }
        let r = clamp_radius(rect, radius);
        let x0 = rect.x.max(0);
        let y0 = rect.y.max(0);
        let x1 = (rect.x + rect.w).min(self.w);
        let y1 = (rect.y + rect.h).min(self.h);
        let (cx, cy, hw, hh) = rect_center_half(rect);

        for y in y0..y1 {
            let py = y as f32 + 0.5;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let d = if r > 0.5 {
                    rounded_rect_sdf(px, py, cx, cy, hw, hh, r)
                } else {
                    let dx = (px - cx).abs() - hw;
                    let dy = (py - cy).abs() - hh;
                    dx.max(dy)
                };
                if d > 0.5 || d < -(width + 0.5) {
                    continue;
                }
                let outer = (0.5 - d).clamp(0.0, 1.0);
                let inner = (d + width + 0.5).clamp(0.0, 1.0);
                let cov = outer * inner;
                if cov > 0.0 {
                    self.blend_cov_f(x, y, color, cov);
                }
            }
        }
    }

    /// Registers a rounded rectangle (in physical canvas coordinates) as a compositor blur region.
    ///
    /// Wayland `wl_region` is rectangular, so rounded corners are approximated in 2-logical-px bands
    /// to prevent square blur bleed outside the rounded corners.
    pub fn add_blur_rounded_rect(&mut self, rect: Rect, radius: f32) {
        if rect.empty() {
            return;
        }
        let s = self.scale.max(1.0);
        let lx = (rect.x as f32 / s).round() as i32;
        let ly = (rect.y as f32 / s).round() as i32;
        let lw = (rect.w as f32 / s).round() as i32;
        let lh = (rect.h as f32 / s).round() as i32;
        if lw <= 0 || lh <= 0 {
            return;
        }
        let lr = (radius / s).min(lw as f32 * 0.5).min(lh as f32 * 0.5);
        if lr < 2.0 {
            self.blur_rects.push(Rect::new(lx, ly, lw, lh));
            return;
        }

        let r_i = lr.floor() as i32;
        let mid_y = ly + r_i;
        let mid_h = (lh - 2 * r_i).max(0);
        if mid_h > 0 {
            self.blur_rects.push(Rect::new(lx, mid_y, lw, mid_h));
        }

        let step = 1;
        let mut dy = 0;
        while dy < r_i {
            let band_h = (r_i - dy).min(step);
            // Sample the outer edge of this 1-px band so the rectangular blur region never pokes past the curved border.
            let y_off = (lr - dy as f32).min(lr);
            let dx = (lr - (lr * lr - y_off * y_off).max(0.0).sqrt()).ceil() as i32;
            let bw = (lw - 2 * dx).max(0);
            if bw > 0 {
                self.blur_rects
                    .push(Rect::new(lx + dx, ly + dy, bw, band_h));
                self.blur_rects
                    .push(Rect::new(lx + dx, ly + lh - dy - band_h, bw, band_h));
            }
            dy += band_h;
        }
    }

    pub fn blit_premul(&mut self, x: i32, y: i32, w: i32, h: i32, pixels: &[u32]) {
        for row in 0..h {
            for col in 0..w {
                let src = pixels[(row * w + col) as usize];
                self.blend_premul(x + col, y + row, src);
            }
        }
    }
}

#[inline]
pub(crate) fn clamp_radius(rect: Rect, radius: f32) -> f32 {
    radius
        .max(0.0)
        .min(rect.w as f32 * 0.5)
        .min(rect.h as f32 * 0.5)
}

#[inline]
pub(crate) fn rect_center_half(rect: Rect) -> (f32, f32, f32, f32) {
    let hw = rect.w as f32 * 0.5;
    let hh = rect.h as f32 * 0.5;
    (rect.x as f32 + hw, rect.y as f32 + hh, hw, hh)
}

#[inline]
pub(crate) fn rounded_rect_sdf(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    hw: f32,
    hh: f32,
    r: f32,
) -> f32 {
    let dx = (px - cx).abs() - (hw - r);
    let dy = (py - cy).abs() - (hh - r);
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
}
