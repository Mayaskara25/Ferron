use std::collections::HashMap;
use std::process::Command;

use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Format;

use crate::gfx::{Canvas, Color};

pub struct Glyph {
    pub w: i32,
    pub h: i32,
    pub left: i32,
    pub top: i32,
    pub adv: f32,
    pub cov: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Face {
    #[default]
    Regular,
    Bold,
    Mono,
}

impl From<bool> for Face {
    fn from(bold: bool) -> Self {
        if bold { Self::Bold } else { Self::Regular }
    }
}

pub struct Fonts {
    regular_data: Option<FontRef<'static>>,
    bold_data: Option<FontRef<'static>>,
    scale_ctx: ScaleContext,
    cache: HashMap<(Face, u16, char), Option<Glyph>>,
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

impl Fonts {
    pub fn new() -> Self {
        // Share font bytes and stable Swash cache keys across all canvases.
        static REGULAR: std::sync::OnceLock<Option<FontRef<'static>>> = std::sync::OnceLock::new();
        static BOLD: std::sync::OnceLock<Option<FontRef<'static>>> = std::sync::OnceLock::new();
        let regular_data = *REGULAR.get_or_init(|| {
            ["sans-serif:weight=medium", "sans-serif", "DejaVu Sans"]
                .into_iter()
                .find_map(load_valid_font)
        });
        let bold_data = *BOLD.get_or_init(|| {
            ["sans-serif:weight=bold", "DejaVu Sans:bold"]
                .into_iter()
                .find_map(load_valid_font)
                .or(regular_data)
        });

        Self {
            regular_data,
            bold_data,
            scale_ctx: ScaleContext::new(),
            cache: HashMap::new(),
        }
    }

    fn face(&self, face: Face) -> Option<FontRef<'static>> {
        // Only a few surfaces show code, so the font is loaded on first use.
        static MONO: std::sync::OnceLock<Option<FontRef<'static>>> = std::sync::OnceLock::new();
        match face {
            Face::Regular => self.regular_data,
            Face::Bold => self.bold_data.or(self.regular_data),
            Face::Mono => MONO
                .get_or_init(|| {
                    ["monospace", "DejaVu Sans Mono"].into_iter().find_map(load_valid_font)
                })
                .or(self.regular_data),
        }
    }

    pub fn has_font(&self) -> bool {
        self.face(Face::Regular).is_some()
    }

    fn glyph(&mut self, face: Face, px: u16, ch: char) -> Option<&Glyph> {
        let key = (face, px, ch);
        if !self.cache.contains_key(&key) {
            let g = self.rasterize(face, px, ch);
            // Titles and search queries can introduce new characters indefinitely.
            if self.cache.len() >= 2048 {
                self.cache.clear();
            }
            self.cache.insert(key, g);
        }
        self.cache.get(&key).and_then(|g| g.as_ref())
    }

    fn rasterize(&mut self, face: Face, px: u16, ch: char) -> Option<Glyph> {
        let mut font = self.face(face)?;
        let mut gid = font.charmap().map(ch);
        if gid == 0 && face == Face::Mono {
            font = self.face(Face::Regular)?;
            gid = font.charmap().map(ch);
        }
        // Fontconfig can select the same variable font file for both faces.
        let coords = if face == Face::Bold {
            font.variations().normalized_coords([("wght", 700.0)]).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let adv = font.glyph_metrics(&coords).scale(px as f32).advance_width(gid);

        let mut scaler = self
            .scale_ctx
            .builder(font)
            .normalized_coords(&coords)
            .size(px as f32)
            .hint(true)
            .build();

        let Some(image) = Render::new(&[Source::Outline])
            .format(Format::Alpha)
            .render(&mut scaler, gid)
        else {
            return Some(Glyph {
                w: 0,
                h: 0,
                left: 0,
                top: 0,
                adv,
                cov: Vec::new(),
            });
        };

        let w = image.placement.width as i32;
        let h = image.placement.height as i32;
        if w <= 0 || h <= 0 {
            return Some(Glyph {
                w: 0,
                h: 0,
                left: 0,
                top: 0,
                adv,
                cov: Vec::new(),
            });
        }

        // Apply mild gamma boost so thin anti-aliased light-on-dark stems stay crisp.
        let cov = image
            .data
            .into_iter()
            .map(|a| {
                if a == 0 || a == 255 {
                    a
                } else {
                    ((a as f32 / 255.0).powf(0.82) * 255.0).round() as u8
                }
            })
            .collect();

        Some(Glyph {
            w,
            h,
            left: image.placement.left,
            top: image.placement.top,
            adv,
            cov,
        })
    }

    pub fn measure(&mut self, px: u16, text: &str) -> (i32, i32) {
        self.measure_styled(Face::Regular, px, text)
    }

    pub fn measure_styled(&mut self, face: impl Into<Face>, px: u16, text: &str) -> (i32, i32) {
        let face = face.into();
        let Some(font) = self.face(face) else {
            return (0, px as i32);
        };
        let metrics = font.metrics(&[]).scale(px as f32);
        let mut width = 0.0f32;
        for ch in text.chars() {
            if let Some(g) = self.glyph(face, px, ch) {
                width += g.adv;
            }
        }
        (
            width.ceil() as i32,
            (metrics.ascent + metrics.descent).ceil() as i32,
        )
    }

    pub fn cap_height(&self, px: u16) -> f32 {
        self.face(Face::Regular)
            .map(|f| {
                let m = f.metrics(&[]).scale(px as f32);
                if m.cap_height > 0.0 {
                    m.cap_height
                } else {
                    m.ascent * 0.72
                }
            })
            .unwrap_or(px as f32 * 0.72)
    }

    pub fn draw(
        &mut self,
        cv: &mut Canvas<'_>,
        x: i32,
        baseline_y: i32,
        px: u16,
        color: Color,
        text: &str,
    ) {
        self.draw_styled(cv, x, baseline_y, Face::Regular, px, color, text);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_styled(
        &mut self,
        cv: &mut Canvas<'_>,
        x: i32,
        baseline_y: i32,
        face: impl Into<Face>,
        px: u16,
        color: Color,
        text: &str,
    ) {
        let face = face.into();
        let mut pen_x = x as f32;
        for ch in text.chars() {
            let Some(g) = self.glyph(face, px, ch) else {
                continue;
            };
            let gx = pen_x.round() as i32 + g.left;
            let gy = baseline_y - g.top;
            let w = g.w;
            let h = g.h;
            for row in 0..h {
                for col in 0..w {
                    let a = g.cov[(row * w + col) as usize];
                    if a > 0 {
                        cv.blend_cov(gx + col, gy + row, color, a);
                    }
                }
            }
            pen_x += g.adv;
        }
    }
}

fn load_valid_font(pattern: &str) -> Option<FontRef<'static>> {
    let bytes = load_fc_font(pattern)?;
    FontRef::from_index(&bytes, 0)?;
    FontRef::from_index(Box::leak(bytes.into_boxed_slice()), 0)
}

fn load_fc_font(pattern: &str) -> Option<Vec<u8>> {
    let out = Command::new("fc-match")
        .args(["-f", "%{file}", pattern])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() {
        return None;
    }
    std::fs::read(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_cache_stays_bounded_across_changing_titles() {
        let mut fonts = Fonts::new();
        // Missing characters are cached too, even without installed fonts.
        fonts.regular_data = None;
        for ch in ('a'..).take(5000) {
            fonts.glyph(Face::Regular, 14, ch);
            assert!(fonts.cache.len() <= 2048);
        }
        assert!(!fonts.cache.is_empty());
    }
}
