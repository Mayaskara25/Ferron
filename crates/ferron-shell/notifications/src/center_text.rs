//! The center uses the banner's font preferences, shaping, and glyph rasterizer.
use crate::{
    config::{self, Font},
    render,
};
use cosmic_text::{
    Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, FontSystem, Shaping, SwashCache,
};

pub enum Line {
    Sender,
    Title,
    Body,
}

pub struct CenterText {
    system: FontSystem,
    cache: SwashCache,
    font: Font,
    pixels: Vec<u8>,
}

impl Default for CenterText {
    fn default() -> Self {
        Self {
            system: FontSystem::new(),
            cache: SwashCache::new(),
            font: config::load().map(|c| c.font).unwrap_or_default(),
            pixels: Vec::new(),
        }
    }
}

impl CenterText {
    /// Return a single ellipsized line as premultiplied RGBA.
    pub fn line(&mut self, role: Line, text: &str, scale: f32, width: u32, ink: [u8; 4]) -> &[u8] {
        let font = &self.font;
        let (metrics, weight) = match role {
            Line::Sender => (font.app_metrics(), font.app_weight.0),
            Line::Title => (font.title_metrics(), font.title_weight.0),
            Line::Body => (font.body_metrics(), font.body_weight.0),
        };
        let metrics = metrics.scale(scale);
        let height = metrics.line_height.ceil().clamp(1., 32. * scale) as u32;
        let mut buffer = Buffer::new(&mut self.system, metrics);
        buffer.set_size(Some(width as f32), None);
        buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
        let attrs = Attrs::new().family(font.family()).weight(weight);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.system, false);
        self.pixels.resize((width * height * 4) as usize, 0);
        self.pixels.fill(0);
        let [r, g, b, a] = ink;
        if let Some(run) = buffer.layout_runs().next() {
            for glyph in run.glyphs {
                let origin = glyph.physical((0., run.line_y), 1.);
                if let Some(image) = self.cache.get_image(&mut self.system, origin.cache_key) {
                    render::blit(
                        &mut self.pixels,
                        width,
                        height,
                        origin.x + image.placement.left,
                        origin.y - image.placement.top,
                        image,
                        Color::rgba(r, g, b, a),
                    );
                }
            }
        }
        &self.pixels
    }
}
