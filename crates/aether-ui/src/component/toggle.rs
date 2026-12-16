
use aether_themes::ThemeKind;

use crate::gfx::{Canvas, Color, Rect};

pub fn draw(
    cv: &mut Canvas<'_>,
    bounds: Rect,
    enabled: bool,
    theme: ThemeKind,
    scale: f32,
) {
    let active = Color::rgb(45, 130, 255);

    let inactive = match theme {
        ThemeKind::Black => Color::rgba(255, 255, 255, 70),
        ThemeKind::White => Color::rgba(24, 27, 33, 54),
    };

    // Toggle track.
    cv.fill_rounded_rect(
        bounds,
        bounds.h as f32 / 2.0,
        if enabled { active } else { inactive },
    );

    // Toggle knob.
    let inset = (2.0 * scale).round() as i32;
    let knob_size = (bounds.h - inset * 2).max(1);

    let knob_x = if enabled {
        bounds.x + bounds.w - inset - knob_size
    } else {
        bounds.x + inset
    };

    let knob = Rect::new(
        knob_x,
        bounds.y + inset,
        knob_size,
        knob_size,
    );

    cv.fill_rounded_rect(
        knob,
        knob_size as f32 / 2.0,
        Color::WHITE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabled_toggle_draws_blue_track_and_white_knob() {
        let (width, height) = (48, 28);
        let mut pixels = vec![0; (width * height) as usize];
        let mut canvas = Canvas::new(&mut pixels, width, height);

        draw(
            &mut canvas,
            Rect::new(4, 4, 36, 20),
            true,
            ThemeKind::Black,
            1.0,
        );

        let track = pixels[(14 * width + 8) as usize];

        assert_eq!((track >> 16) & 0xFF, 45);
        assert_eq!((track >> 8) & 0xFF, 130);
        assert_eq!(track & 0xFF, 255);

        let knob = pixels[(14 * width + 27) as usize];

        assert_eq!(knob, Color::WHITE.premul());
    }

    #[test]
    fn disabled_toggle_draws_theme_appropriate_track_and_left_knob() {
        let (width, height) = (48, 28);
        let mut pixels = vec![0; (width * height) as usize];
        let mut canvas = Canvas::new(&mut pixels, width, height);

        draw(
            &mut canvas,
            Rect::new(4, 4, 36, 20),
            false,
            ThemeKind::White,
            1.0,
        );

        let track = pixels[(14 * width + 35) as usize];

        assert_ne!(track, 0);

        let knob = pixels[(14 * width + 13) as usize];

        assert_eq!(knob, Color::WHITE.premul());
    }
}
