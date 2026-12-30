pub(super) use ferron_weather_widget::*;

#[cfg(test)]
mod tests {
    use super::super::{Canvas, Fonts, ThemeKind, center, widget_settings};
    use super::*;
    use std::sync::Arc;

    #[test]
    fn old_preferences_do_not_start_weather() {
        let settings: widget_settings::Widgets =
            serde_json::from_str(r#"{"desktop":true,"center":true}"#).unwrap();
        let mut weather = Weather::default();
        assert!(!settings.codex_center && !settings.codex_desktop);
        assert!(!weather.update(&settings.city));
        assert!(weather.card.is_none());
    }

    #[test]
    fn weather_uses_full_row_below_calendar() {
        let mut center = center::Center::default();
        center.weather = Some(Arc::new(Card::loading("Test")));
        let mut pixels = vec![0; 464 * 480];
        let mut canvas = Canvas::new(&mut pixels, 464, 480);
        center.draw(&mut canvas, &mut Fonts::new(), ThemeKind::Black);
        assert!(canvas.blur_rects.iter().any(|r| r.w == WIDTH && r.x == 14));
        assert!(center.scrollable());

        // Codex and Calendar share the row above Weather.
        center.codex = Some(Default::default());
        let mut pixels = vec![0; 464 * 840];
        let mut canvas = Canvas::new(&mut pixels, 464, 840);
        center.draw(&mut canvas, &mut Fonts::new(), ThemeKind::Black);
        let panel = |x, width| {
            canvas
                .blur_rects
                .iter()
                .find(|r| r.x == x && r.w == width)
                .unwrap()
                .y
        };
        assert_eq!(panel(14, 212), panel(238, 212));
        assert!(panel(14, WIDTH) > panel(14, 212));
        assert!(!center.scrollable());
    }
}
