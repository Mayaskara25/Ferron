use crate::gfx::{Canvas, Color, Rect, SvgCache};
use ferron_themes::{ThemeKind, assets};

const TRACK_HEIGHT: f32 = 20.0;
const KNOB_SIZE: f32 = 18.0;
const ICON_SIZE: f32 = 14.0;
const ICON_PADDING: f32 = 9.0;

fn slider_geometry(bounds: Rect, scale: f32) -> (i32, i32, i32, i32) {
    let track_height = (TRACK_HEIGHT * scale).round().max(1.0) as i32;
    let knob_size = (KNOB_SIZE * scale).round().max(1.0) as i32;
    let icon_size = (ICON_SIZE * scale).round().max(1.0) as i32;
    let icon_padding = (ICON_PADDING * scale).round() as i32;

    let track_y = bounds.y + (bounds.h - track_height) / 2;
    let half = knob_size / 2;

    // The knob center must remain inside the track.
    let min_center = bounds.x + half;
    let max_center = bounds.x + bounds.w - (knob_size - half);

    // Keep the icon area reserved.
    let start = (bounds.x + icon_padding + icon_size + icon_padding).max(min_center);

    let end = max_center.max(start);

    (track_y, track_height, start, end)
}

pub fn draw(
    cv: &mut Canvas<'_>,
    svgs: &mut SvgCache,
    bounds: Rect,
    value: u8,
    icon: &'static str,
    theme: ThemeKind,
    scale: f32,
) {
    let value = value.min(100);

    let track_height = (TRACK_HEIGHT * scale).round().max(1.0) as i32;
    let knob_size = (KNOB_SIZE * scale).round().max(1.0) as i32;
    let icon_size = (ICON_SIZE * scale).round().max(1.0) as i32;
    let icon_padding = (ICON_PADDING * scale).round() as i32;

    let (track_y, _, start, end) = slider_geometry(bounds, scale);

    let track = Rect::new(bounds.x, track_y, bounds.w, track_height);
    let radius = track_height as f32 / 2.0;

    let (track_color, fill_color, knob_color) = match theme {
        ThemeKind::Black => (
            Color::rgba(255, 255, 255, 55),
            Color::rgba(255, 255, 255, 235),
            Color::WHITE,
        ),
        ThemeKind::White => (
            Color::rgba(24, 27, 33, 45),
            Color::rgb(35, 38, 44),
            Color::WHITE,
        ),
    };

    cv.fill_rounded_rect(track, radius, track_color);

    // Calculate the center, constrained to the inner track edges.
    let knob_center_x = start + (((end - start) as f32 * value as f32 / 100.0).round() as i32);

    let knob_x = knob_center_x - knob_size / 2;
    let knob_y = track.y + (track.h - knob_size) / 2;

    // Fill extends underneath the knob.
    let fill_width = (knob_center_x + knob_size / 2 - track.x).clamp(0, track.w);

    if fill_width > 0 {
        cv.fill_rounded_rect(
            Rect::new(track.x, track.y, fill_width, track.h),
            radius,
            fill_color,
        );
    }

    // Icon.
    if let Some(pixels) = svgs.get_or_render(
        icon,
        assets::svg_data(icon),
        icon_size as u32,
        icon_size as u32,
    ) {
        // The icon always sits over the filled portion of the track.
        let channel = if theme == ThemeKind::White { 255 } else { 20 };
        for (i, pixel) in pixels.iter().enumerate() {
            let alpha = (pixel >> 24) as u8;
            if alpha > 0 {
                cv.blend_premul(
                    track.x + icon_padding + i as i32 % icon_size,
                    track.y + (track.h - icon_size) / 2 + i as i32 / icon_size,
                    Color::rgba(channel, channel, channel, alpha).premul(),
                );
            }
        }
    }

    // Knob: always fully inside the track.
    cv.fill_rounded_rect(
        Rect::new(knob_x, knob_y, knob_size, knob_size),
        knob_size as f32 / 2.0,
        knob_color,
    );
}

pub fn value_from_x(bounds: Rect, x: f64, scale: f32) -> u8 {
    let (_, _, start, end) = slider_geometry(bounds, scale);

    let width = (end - start).max(1) as f64;
    let relative = (x - start as f64).clamp(0.0, width);

    ((relative / width) * 100.0).round().clamp(0.0, 100.0) as u8
}
