//! Ferron addition to rf-gpui. Wayland owns positioning outside the source window.
use super::Globals;
use cosmic_text::{Attrs, Buffer, Color, FontSystem, Metrics, Shaping, SwashCache, Wrap};
use gpui::FileDragPaths;
use std::{cell::RefCell, io::Write, os::fd::AsFd};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};
use wayland_client::{
    Proxy,
    protocol::{wl_buffer::WlBuffer, wl_shm, wl_surface::WlSurface},
};

pub(super) struct DragIcon {
    pub surface: WlSurface,
    buffer: WlBuffer,
}

impl Drop for DragIcon {
    fn drop(&mut self) {
        self.surface.destroy();
        self.buffer.destroy();
    }
}

impl DragIcon {
    pub fn new(globals: &Globals, files: &FileDragPaths) -> Option<Self> {
        let (path, folder) = files.entries().first()?;
        let name = path.file_name()?.to_string_lossy();
        let scale = if globals.compositor.version() >= 3 {
            2
        } else {
            1
        };
        let mut pixels = preview(&name, *folder, files.entries().len(), scale)?;
        let (w, h) = (pixels.width() as i32, pixels.height() as i32);
        // tiny-skia stores premultiplied RGBA. wl_shm ARGB is native-endian.
        for pixel in pixels.data_mut().chunks_exact_mut(4) {
            let argb = u32::from_be_bytes([pixel[3], pixel[0], pixel[1], pixel[2]]);
            pixel.copy_from_slice(&argb.to_ne_bytes());
        }
        let mut file = tempfile::tempfile().ok()?;
        file.write_all(pixels.data()).ok()?;
        let qh = &globals.qh;
        let pool = globals.shm.create_pool(file.as_fd(), w * h * 4, qh, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, qh, ());
        pool.destroy();
        let surface = globals.compositor.create_surface(qh, ());
        if scale > 1 {
            surface.set_buffer_scale(scale);
        }
        Some(Self { surface, buffer })
    }

    // Commit only after start_drag has assigned the drag-and-drop icon role.
    pub fn show(&self) {
        self.surface.attach(Some(&self.buffer), 0, 0);
        self.surface.damage(0, 0, i32::MAX, i32::MAX);
        self.surface.commit();
    }

    // GPUI restores the original drag view over the source window. Keep the
    // surface role and buffer so leaving that window can map this icon again.
    pub fn hide(&self) {
        self.surface.attach(None, 0, 0);
        self.surface.commit();
    }
}

fn rounded(image: &mut Pixmap, rect: [f32; 4], r: f32, rgba: [u8; 4], scale: f32) {
    let [x, y, w, h] = rect;
    let (right, bottom) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(right - r, y);
    pb.quad_to(right, y, right, y + r);
    pb.line_to(right, bottom - r);
    pb.quad_to(right, bottom, right - r, bottom);
    pb.line_to(x + r, bottom);
    pb.quad_to(x, bottom, x, bottom - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    let mut paint = Paint::default();
    let [red, green, blue, alpha] = rgba;
    paint.set_color_rgba8(red, green, blue, alpha);
    if let Some(path) = pb.finish() {
        image.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::from_scale(scale, scale),
            None,
        );
    }
}

fn label(name: &str, count: usize) -> String {
    let clean: String = name
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let mut text = if clean.chars().count() > 28 {
        let suffix = clean
            .char_indices()
            .rev()
            .nth(7)
            .map_or(0, |(index, _)| index);
        format!(
            "{}…{}",
            clean.chars().take(17).collect::<String>(),
            &clean[suffix..]
        )
    } else {
        clean
    };
    if count > 1 {
        text = format!("{count} items  ·  {text}");
    }
    text
}

fn preview(name: &str, folder: bool, count: usize, scale: i32) -> Option<Pixmap> {
    // Avoid scanning system fonts for each pointer movement or drag.
    thread_local! {
        static FONTS: RefCell<FontSystem> = RefCell::new(FontSystem::new());
    }
    FONTS.with(|fonts| {
        let mut fonts = fonts.borrow_mut();
        let s = scale as f32;
        let mut buf = Buffer::new(&mut fonts, Metrics::new(13. * s, 20. * s));
        let mut text = buf.borrow_with(&mut fonts);
        text.set_size(Some(252. * s), Some(20. * s));
        text.set_wrap(Wrap::None);
        text.set_text(&label(name, count), &Attrs::new(), Shaping::Advanced, None);
        let width = text.layout_runs().next()?.line_w.min(252. * s);
        let w = (width / s).ceil() + 50.;
        let mut image = Pixmap::new(((w + 16.) * s) as u32, (54. * s) as u32)?;
        // Transparent top-left padding leaves the actual pointer tip unobscured.
        rounded(&mut image, [9., 13., w + 2., 37.], 12., [0, 0, 0, 62], s);
        rounded(&mut image, [10., 11., w, 36.], 11., [31, 34, 42, 242], s);
        if folder {
            rounded(&mut image, [19., 20., 10., 8.], 2., [60, 145, 235, 255], s);
            rounded(
                &mut image,
                [19., 23., 21., 14.],
                3.,
                [108, 202, 255, 255],
                s,
            );
        } else {
            rounded(
                &mut image,
                [22., 19., 15., 20.],
                2.,
                [223, 237, 255, 255],
                s,
            );
            for y in [25., 29., 33.] {
                rounded(&mut image, [25., y, 9., 1.], 0.5, [62, 112, 193, 255], s);
            }
        }
        let mut paint = Paint::default();
        text.draw(
            &mut SwashCache::new(),
            Color::rgb(255, 255, 255),
            |x, y, w, h, c| {
                let left = 47. * s + x as f32;
                if left < 44. * s || left + w as f32 > width + 49. * s {
                    return;
                }
                if let Some(r) = Rect::from_xywh(left, 19. * s + y as f32, w as f32, h as f32) {
                    paint.set_color_rgba8(c.r(), c.g(), c.b(), c.a());
                    image.fill_rect(r, &paint, Transform::identity(), None);
                }
            },
        );
        Some(image)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_keep_the_extension_and_selection_count() {
        assert_eq!(label("one\nfile", 1), "one file");
        let text = label(&format!("{}.pdf", "α".repeat(40)), 3);
        assert!(text.starts_with("3 items") && text.ends_with(".pdf") && text.contains('…'));
    }
}
