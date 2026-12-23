use ferron_services::services::audio::volume::AudioState;
use ferron_themes::{ThemeKind, assets};
use ferron_ui::{
    component::slider,
    font::Fonts,
    gfx::{Canvas, Color, Rect, SvgCache},
    glass::GlassMode,
};

use crate::{
    bar::components::wifi::{self, WifiInfo},
    clients::media::MediaInfo,
};

const POPUP_OUTER_PAD: i32 = 4;

const CONTROL_X: i32 = 16;
const CONTROL_Y: i32 = 16;
const CONTROL_WIDTH: i32 = 166;
const CONTROL_TILE_HEIGHT: i32 = 60;
const DISPLAY_X: i32 = CONTROL_X;
const DISPLAY_WIDTH: i32 = 2 * CONTROL_WIDTH + 8;
const DISPLAY_Y: i32 = CONTROL_Y + 3 * (CONTROL_TILE_HEIGHT + 8);
const DISPLAY_HEIGHT: i32 = 70;
const SOUND_Y: i32 = DISPLAY_Y + DISPLAY_HEIGHT + 8;
const MEDIA_X: i32 = DISPLAY_X;
const MEDIA_WIDTH: i32 = DISPLAY_WIDTH;
const MEDIA_Y: i32 = SOUND_Y + DISPLAY_HEIGHT + 8;
const MEDIA_HEIGHT: i32 = 112;
const MEDIA_PLAY_CENTER_X: i32 = MEDIA_WIDTH / 2;
const MEDIA_PREVIOUS_CENTER_X: i32 = MEDIA_PLAY_CENTER_X - 58;
const MEDIA_NEXT_CENTER_X: i32 = MEDIA_PLAY_CENTER_X + 58;
const MEDIA_CONTROL_CENTER_Y: i32 = 86;
const MEDIA_CONTROL_HIT_WIDTH: i32 = 42;

pub fn draw(cv: &mut Canvas<'_>, svgs: &mut SvgCache, right_x: i32, bar_h: i32, scale: f32) {
    let icon_sz = (18.0 * scale).round().max(1.0) as i32;

    let x = right_x - icon_sz;
    let y = (bar_h - icon_sz) / 2;

    let icon = assets::SETTINGS;

    if let Some(pixels) =
        svgs.get_or_render(icon, assets::svg_data(icon), icon_sz as u32, icon_sz as u32)
    {
        cv.blit_premul(x, y, icon_sz, icon_sz, pixels);
    }
}

pub fn popup_size(media_available: bool) -> (i32, i32) {
    (
        DISPLAY_WIDTH + 2 * DISPLAY_X,
        if media_available {
            MEDIA_Y + MEDIA_HEIGHT + 16
        } else {
            SOUND_Y + DISPLAY_HEIGHT + 16
        },
    )
}

fn tile_at(x: f64, y: f64, col: i32, row: i32) -> bool {
    let left = (CONTROL_X + col * (CONTROL_WIDTH + 8)) as f64;
    let top = (CONTROL_Y + row * (CONTROL_TILE_HEIGHT + 8)) as f64;
    (left..left + CONTROL_WIDTH as f64).contains(&x)
        && (top..top + CONTROL_TILE_HEIGHT as f64).contains(&y)
}
pub fn wifi_toggle_at(x: f64, y: f64) -> bool {
    tile_at(x, y, 0, 0)
}
pub fn bluetooth_toggle_at(x: f64, y: f64) -> bool {
    tile_at(x, y, 1, 0)
}
pub fn do_not_disturb_toggle_at(x: f64, y: f64) -> bool {
    tile_at(x, y, 0, 1)
}
pub fn screen_record_toggle_at(x: f64, y: f64) -> bool {
    tile_at(x, y, 1, 1)
}
pub fn full_screen_record_at(x: f64, y: f64) -> bool {
    tile_at(x, y, 0, 2)
}
pub fn region_record_at(x: f64, y: f64) -> bool {
    tile_at(x, y, 1, 2)
}
pub fn theme_toggle_at(x: f64, y: f64) -> bool {
    tile_at(x, y, 0, 2)
}
pub fn tiling_toggle_at(x: f64, y: f64) -> bool {
    tile_at(x, y, 1, 2)
}

/// Returns the brightness slider bounds in popup coordinates.
pub fn brightness_slider_bounds(scale: f32) -> Rect {
    Rect::new(
        ((DISPLAY_X + 12) as f32 * scale).round() as i32,
        ((DISPLAY_Y + 34) as f32 * scale).round() as i32,
        ((DISPLAY_WIDTH - 24) as f32 * scale).round() as i32,
        (24.0 * scale).round() as i32,
    )
}

/// Returns the volume slider bounds in popup coordinates.
pub fn volume_slider_bounds(scale: f32) -> Rect {
    Rect::new(
        ((DISPLAY_X + 12) as f32 * scale).round() as i32,
        ((SOUND_Y + 34) as f32 * scale).round() as i32,
        ((DISPLAY_WIDTH - 24) as f32 * scale).round() as i32,
        (24.0 * scale).round() as i32,
    )
}

/// Convert pointer position into a percentage.
fn slider_percent_at(x: f64, y: f64, bounds: Rect, scale: f32) -> Option<u8> {
    let x = x * scale.max(1.0) as f64;
    let y = y * scale.max(1.0) as f64;
    if x < bounds.x as f64
        || x >= (bounds.x + bounds.w) as f64
        || y < bounds.y as f64
        || y >= (bounds.y + bounds.h) as f64
    {
        return None;
    }

    Some(slider::value_from_x(bounds, x, scale))
}

pub fn brightness_at(x: f64, y: f64, scale: f32) -> Option<u8> {
    slider_percent_at(x, y, brightness_slider_bounds(scale), scale)
}

pub fn volume_at(x: f64, y: f64, scale: f32) -> Option<u8> {
    slider_percent_at(x, y, volume_slider_bounds(scale), scale)
}

pub fn brightness_from_x(x: f64, scale: f32) -> u8 {
    slider::value_from_x(
        brightness_slider_bounds(scale),
        x * scale.max(1.0) as f64,
        scale,
    )
}

pub fn volume_from_x(x: f64, scale: f32) -> u8 {
    slider::value_from_x(
        volume_slider_bounds(scale),
        x * scale.max(1.0) as f64,
        scale,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaControl {
    Previous,
    PlayPause,
    Next,
}

pub fn media_control_at(x: f64, y: f64, scale: f32) -> Option<MediaControl> {
    let scale = scale.max(1.0);
    let x = x * scale as f64;
    let y = y * scale as f64;

    let card_x = (MEDIA_X as f32 * scale).round() as f64;
    let card_y = (MEDIA_Y as f32 * scale).round() as f64;

    let control_y = card_y + ((MEDIA_CONTROL_CENTER_Y - 20) as f32 * scale) as f64;
    let control_bottom = card_y + ((MEDIA_CONTROL_CENTER_Y + 20) as f32 * scale) as f64;

    if y < control_y || y >= control_bottom {
        return None;
    }

    let half_width = (MEDIA_CONTROL_HIT_WIDTH as f32 * scale / 2.0) as f64;
    let previous_x = card_x + (MEDIA_PREVIOUS_CENTER_X as f32 * scale) as f64;
    let play_x = card_x + (MEDIA_PLAY_CENTER_X as f32 * scale) as f64;
    let next_x = card_x + (MEDIA_NEXT_CENTER_X as f32 * scale) as f64;

    if (previous_x - half_width..previous_x + half_width).contains(&x) {
        Some(MediaControl::Previous)
    } else if (play_x - half_width..play_x + half_width).contains(&x) {
        Some(MediaControl::PlayPause)
    } else if (next_x - half_width..next_x + half_width).contains(&x) {
        Some(MediaControl::Next)
    } else {
        None
    }
}

pub fn draw_popup(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    theme: ThemeKind,
    wifi_info: Option<&WifiInfo>,
    enabled_override: Option<bool>,
    brightness_percent: Option<u8>,
    audio_state: Option<&AudioState>,
    media_info: Option<&MediaInfo>,
    media_artwork: Option<&super::media::MediaArtwork>,
    state: super::quick::State,
    scale: f32,
) {
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let dark = theme == ThemeKind::Black;
    let text = if dark {
        Color::WHITE
    } else {
        Color::rgb(24, 27, 33)
    };
    let muted = if dark {
        Color::rgba(255, 255, 255, 185)
    } else {
        Color::rgba(24, 27, 33, 170)
    };
    let pad = px(POPUP_OUTER_PAD);
    let bounds = Rect::new(pad, pad, cv.w - 2 * pad, cv.h - 2 * pad);
    cv.glass(bounds, 22. * scale, glass_mode(theme));
    let wifi_on = enabled_override.unwrap_or_else(|| wifi_info.is_some_and(|w| w.enabled));
    let ssid = wifi_info
        .and_then(|i| i.connected.as_ref())
        .map(|n| n.ssid.as_str())
        .unwrap_or("Not connected");
    let blue = Color::rgb(35, 126, 250);
    let purple = Color::rgb(133, 91, 224);
    let red = Color::rgb(233, 55, 77);
    let off = if dark {
        Color::rgba(255, 255, 255, 30)
    } else {
        Color::rgba(24, 27, 33, 22)
    };
    let mut tile = |col: i32,
                    row: i32,
                    icon: &'static str,
                    title: &str,
                    detail: &str,
                    accent: Option<Color>| {
        let x = px(CONTROL_X + col * (CONTROL_WIDTH + 8));
        let y = px(CONTROL_Y + row * (CONTROL_TILE_HEIGHT + 8));
        let card = Rect::new(x, y, px(CONTROL_WIDTH), px(CONTROL_TILE_HEIGHT));
        draw_control_card(cv, theme, card, scale);
        let sz = px(34);
        let cy = y + card.h / 2;
        cv.fill_rounded_rect(
            Rect::new(x + px(10), cy - sz / 2, sz, sz),
            sz as f32 / 2.,
            accent.unwrap_or(off),
        );
        let icon_size = px(20);
        draw_tinted_svg(
            cv,
            svgs,
            icon,
            x + px(10) + (sz - icon_size) / 2,
            cy - icon_size / 2,
            icon_size,
            if accent.is_some() { Color::WHITE } else { text },
        );
        let left = x + px(53);
        let width = card.w - px(61);
        for (label, bold, size, baseline, color) in
            [(title, true, 13, 24, text), (detail, false, 12, 42, muted)]
        {
            let font = px(size) as u16;
            let label = fit(fonts, label, bold, font, width);
            fonts.draw_styled(cv, left, y + px(baseline), bold, font, color, &label);
        }
    };
    tile(
        0,
        0,
        wifi::wifi_icon(wifi_info),
        "Wi-Fi",
        if wifi_on { ssid } else { "Off" },
        wifi_on.then_some(blue),
    );
    tile(
        1,
        0,
        assets::BLUETOOTH,
        "Bluetooth",
        match state.bluetooth {
            Some(true) => "On",
            Some(false) => "Off",
            None => "Unavailable",
        },
        (state.bluetooth == Some(true)).then_some(blue),
    );
    tile(
        0,
        1,
        MOON,
        "Do Not Disturb",
        if state.quiet { "On" } else { "Off" },
        state.quiet.then_some(purple),
    );
    tile(
        1,
        1,
        if state.recording { STOP } else { RECORD },
        "Screen Record",
        if state.stopping {
            "Saving…"
        } else if state.recording {
            "Stop recording"
        } else if state.record_options {
            "Choose area"
        } else {
            "Start recording"
        },
        state.recording.then_some(red),
    );
    if state.record_options {
        tile(
            0,
            2,
            FULL_SCREEN,
            "Full Screen",
            "Record display",
            Some(red),
        );
        tile(
            1,
            2,
            SELECT_REGION,
            "Select Region",
            "Drag to select",
            Some(red),
        );
    } else {
        tile(
            0,
            2,
            APPEARANCE,
            "Appearance",
            if dark { "Dark" } else { "Light" },
            Some(Color::rgb(94, 101, 124)),
        );
        let (window_title, window_detail, window_icon) = window_control(state.floating);
        tile(
            1,
            2,
            window_icon,
            window_title,
            window_detail,
            state.floating.map(|_| blue),
        );
    }
    for (y, label, value, icon, slider_bounds) in [
        (
            DISPLAY_Y,
            "Display",
            brightness_percent,
            assets::BRIGHTNESS,
            brightness_slider_bounds(scale),
        ),
        (
            SOUND_Y,
            "Sound",
            audio_state.map(|s| s.volume_percent),
            if audio_state.is_some_and(|s| s.muted) {
                assets::MUTE
            } else {
                assets::VOLUME_FULL
            },
            volume_slider_bounds(scale),
        ),
    ] {
        let card = Rect::new(px(DISPLAY_X), px(y), px(DISPLAY_WIDTH), px(DISPLAY_HEIGHT));
        draw_control_card(cv, theme, card, scale);
        fonts.draw_styled(
            cv,
            card.x + px(14),
            card.y + px(23),
            true,
            px(14) as u16,
            text,
            label,
        );
        let detail = match value {
            None => "Unavailable".to_owned(),
            Some(_) if icon == assets::MUTE => "Muted".to_owned(),
            Some(n) => format!("{n}%"),
        };
        let font = px(12) as u16;
        let left = card.x + card.w - px(14) - fonts.measure(font, &detail).0;
        fonts.draw(cv, left, card.y + px(23), font, muted, &detail);
        if let Some(n) = value {
            slider::draw(cv, svgs, slider_bounds, n, icon, theme, scale);
        }
    }
    if media_info.is_some_and(MediaInfo::is_active) {
        draw_media_card(
            cv,
            fonts,
            svgs,
            theme,
            media_info,
            media_artwork,
            text,
            muted,
            scale,
        );
    }
}

const MOON: &str = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path d="M21 14A9 9 0 0 1 10 3a9.2 9.2 0 1 0 11 11Z"/></svg>"#;
const RECORD: &str = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><circle cx="12" cy="12" r="10" stroke="black" stroke-width="2" fill="none"/><circle cx="12" cy="12" r="6"/></svg>"#;
const STOP: &str = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><rect x="5" y="5" width="14" height="14" rx="3"/></svg>"#;
const APPEARANCE: &str = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><circle cx="12" cy="12" r="10" stroke="black" stroke-width="2" fill="none"/><path d="M12 2a10 10 0 0 1 0 20Z"/></svg>"#;
const FLOAT: &str = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path d="M5 15H3V4H16V6M8 10H21V20H8Z" stroke="black" stroke-width="2" stroke-linejoin="round" fill="none"/></svg>"#;
const TILE: &str = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path d="M2 3H11V21H2Z M13 3H22V11H13Z M13 13H22V21H13Z"/></svg>"#;
const FULL_SCREEN: &str = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><rect x="3" y="4" width="18" height="14" rx="2" fill="none" stroke="black" stroke-width="2"/><path d="M8 21h8M12 18v3" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;
const SELECT_REGION: &str = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path d="M8 3H5a2 2 0 0 0-2 2v3m13-5h3a2 2 0 0 1 2 2v3M3 16v3a2 2 0 0 0 2 2h3m8 0h3a2 2 0 0 0 2-2v-3" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;
const NOTE: &str = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path d="M9 5L21 2V16C21 20 14 21 14 17C14 15 16 14 19 14V7L11 9V19C11 23 4 24 4 20C4 18 6 17 9 17Z"/></svg>"#;

fn fit(fonts: &mut Fonts, label: &str, bold: bool, size: u16, width: i32) -> String {
    let mut s: String = label
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(128)
        .collect();
    if fonts.measure_styled(bold, size, &s).0 > width {
        let room = width - fonts.measure_styled(bold, size, "…").0;
        while !s.is_empty() && fonts.measure_styled(bold, size, &s).0 > room {
            s.pop();
        }
        s.push('…');
    }
    s
}

fn draw_control_card(cv: &mut Canvas<'_>, theme: ThemeKind, bounds: Rect, scale: f32) {
    cv.glass(bounds, 14. * scale, glass_mode(theme));
}

fn glass_mode(theme: ThemeKind) -> GlassMode {
    match theme {
        ThemeKind::Black => GlassMode::Dark,
        ThemeKind::White => GlassMode::Light,
    }
}

fn window_control(floating: Option<bool>) -> (&'static str, &'static str, &'static str) {
    match floating {
        Some(true) => ("Floating", "Click to tile", TILE),
        Some(false) => ("Tiled", "Click to float", FLOAT),
        None => ("Window", "No focused window", TILE),
    }
}

fn draw_media_card(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    theme: ThemeKind,
    media: Option<&MediaInfo>,
    artwork: Option<&super::media::MediaArtwork>,
    text: Color,
    muted: Color,
    scale: f32,
) {
    let card = Rect::new(
        (MEDIA_X as f32 * scale).round() as i32,
        (MEDIA_Y as f32 * scale).round() as i32,
        (MEDIA_WIDTH as f32 * scale).round() as i32,
        (MEDIA_HEIGHT as f32 * scale).round() as i32,
    );

    draw_control_card(cv, theme, card, scale);

    let px = |v: i32| (v as f32 * scale).round() as i32;
    let size = px(48);
    let ax = card.x + px(14);
    let ay = card.y + px(12);
    if let Some(cover) = artwork {
        draw_media_artwork(cv, cover, ax, ay, size, 10. * scale);
    } else {
        cv.fill_rounded_rect(
            Rect::new(ax, ay, size, size),
            10. * scale,
            Color::rgba(130, 135, 155, 60),
        );
        draw_tinted_svg(cv, svgs, NOTE, ax + px(12), ay + px(12), px(24), text);
    }
    let title = media
        .map(|m| m.title.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("Now Playing");
    let artist = media
        .and_then(|m| {
            [m.artist.as_str(), m.album.as_str(), m.player.as_str()]
                .into_iter()
                .find(|s| !s.trim().is_empty())
        })
        .unwrap_or("Unknown artist");
    for (label, bold, font, baseline, color) in
        [(title, true, 16, 32, text), (artist, false, 13, 51, muted)]
    {
        let size = px(font) as u16;
        let fitted = fit(fonts, label, bold, size, card.w - px(90));
        fonts.draw_styled(
            cv,
            card.x + px(75),
            card.y + px(baseline),
            bold,
            size,
            color,
            &fitted,
        );
    }
    let active = media.is_some_and(MediaInfo::is_active);
    let playing = media.is_some_and(MediaInfo::is_playing);
    if active {
        cv.fill_rounded_rect(
            Rect::new(
                card.x + px(MEDIA_PLAY_CENTER_X - 18),
                card.y + px(MEDIA_CONTROL_CENTER_Y - 18),
                px(36),
                px(36),
            ),
            px(18) as f32,
            Color::rgba(130, 135, 155, 54),
        );
        let icon_size = (20.0 * scale).round().max(1.0) as i32;

        let icon_y =
            card.y + (MEDIA_CONTROL_CENTER_Y as f32 * scale).round() as i32 - icon_size / 2;

        draw_tinted_svg(
            cv,
            svgs,
            assets::MEDIA_FAST_BACKWARD,
            card.x + (MEDIA_PREVIOUS_CENTER_X as f32 * scale).round() as i32 - icon_size / 2,
            icon_y,
            icon_size,
            text,
        );

        draw_tinted_svg(
            cv,
            svgs,
            if playing {
                assets::MEDIA_PAUSE
            } else {
                assets::MEDIA_PLAY
            },
            card.x + (MEDIA_PLAY_CENTER_X as f32 * scale).round() as i32 - icon_size / 2,
            icon_y,
            icon_size,
            text,
        );

        draw_tinted_svg(
            cv,
            svgs,
            assets::MEDIA_FAST_FORWARD,
            card.x + (MEDIA_NEXT_CENTER_X as f32 * scale).round() as i32 - icon_size / 2,
            icon_y,
            icon_size,
            text,
        );
    }
}

fn draw_tinted_svg(
    cv: &mut Canvas<'_>,
    svgs: &mut SvgCache,
    icon: &'static str,
    x: i32,
    y: i32,
    size: i32,
    color: Color,
) {
    let Some(pixels) = svgs.get_or_render(
        icon,
        if icon.starts_with("<svg") {
            icon.as_bytes()
        } else {
            assets::svg_data(icon)
        },
        size as u32,
        size as u32,
    ) else {
        return;
    };

    for (index, &pixel) in pixels.iter().enumerate() {
        let alpha = ((pixel >> 24) & 0xFF) as u8;
        if alpha == 0 {
            continue;
        }

        let tinted = Color::rgba(color.r() as u8, color.g() as u8, color.b() as u8, alpha);
        cv.blend_premul(
            x + (index % size as usize) as i32,
            y + (index / size as usize) as i32,
            tinted.premul(),
        );
    }
}

pub fn draw_media_artwork(
    cv: &mut Canvas<'_>,
    artwork: &super::media::MediaArtwork,
    x: i32,
    y: i32,
    size: i32,
    radius: f32,
) {
    let source_size = artwork.size as usize;
    if source_size == 0 || artwork.pixels.len() != source_size * source_size || size <= 0 {
        return;
    }

    let radius = radius.max(0.0).min(size as f32 * 0.5);
    let corner_radius_sq = radius * radius;
    for dy in 0..size {
        for dx in 0..size {
            let near_left = dx as f32 + 0.5 < radius;
            let near_right = size as f32 - dx as f32 - 0.5 < radius;
            let near_top = dy as f32 + 0.5 < radius;
            let near_bottom = size as f32 - dy as f32 - 0.5 < radius;
            if (near_left || near_right) && (near_top || near_bottom) {
                let cx = if near_left {
                    radius
                } else {
                    size as f32 - radius
                };
                let cy = if near_top {
                    radius
                } else {
                    size as f32 - radius
                };
                let dx = dx as f32 + 0.5 - cx;
                let dy = dy as f32 + 0.5 - cy;
                if dx * dx + dy * dy > corner_radius_sq {
                    continue;
                }
            }

            let source_x = (dx as usize * source_size / size as usize).min(source_size - 1);
            let source_y = (dy as usize * source_size / size as usize).min(source_size - 1);
            let pixel = artwork.pixels[source_y * source_size + source_x];
            cv.blend_premul(x + dx, y + dy, pixel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_control_center() {
        let (w, h) = popup_size(true);
        let track = MediaInfo {
            title: "Northern Lights • A Long Summer Evening (Live)".into(),
            artist: "The Coastline".into(),
            playback_status: crate::clients::media::PlaybackStatus::Playing,
            ..Default::default()
        };
        for theme in ThemeKind::ALL {
            let mut pixels = vec![0xff777777; (w * h) as usize];
            let state = super::super::quick::State {
                quiet: true,
                bluetooth: Some(true),
                floating: Some(false),
                recording: theme == ThemeKind::White,
                record_options: theme == ThemeKind::Black,
                ..Default::default()
            };
            draw_popup(
                &mut Canvas::new(&mut pixels, w, h),
                &mut Fonts::new(),
                &mut SvgCache::default(),
                theme,
                None,
                Some(true),
                Some(63),
                Some(&AudioState {
                    volume_percent: 42,
                    muted: false,
                }),
                Some(&track),
                None,
                state,
                1.,
            );
            assert_ne!(pixels[(h * w / 2 + w / 2) as usize], 0xff777777);
            if let Ok(dir) = std::env::var("FERRON_PANEL_PREVIEW") {
                image::RgbImage::from_fn(w as u32, h as u32, |x, y| {
                    let [_, r, g, b] = pixels[(y * w as u32 + x) as usize].to_be_bytes();
                    image::Rgb([r, g, b])
                })
                .save(std::path::Path::new(&dir).join(format!("{}.png", theme.name())))
                .unwrap();
            }
        }
    }

    #[test]
    fn quick_tiles_have_distinct_hit_areas() {
        let controls: [fn(f64, f64) -> bool; 6] = [
            wifi_toggle_at,
            bluetooth_toggle_at,
            do_not_disturb_toggle_at,
            screen_record_toggle_at,
            theme_toggle_at,
            tiling_toggle_at,
        ];
        for (index, control) in controls.iter().enumerate() {
            let x = 99. + (index % 2) as f64 * 174.;
            let y = 46. + (index / 2) as f64 * 68.;
            assert!(control(x, y));
            assert_eq!(controls.iter().filter(|hit| hit(x, y)).count(), 1);
            assert!(!control(186., y));
        }
    }

    #[test]
    fn recording_choices_reuse_the_bottom_tiles() {
        assert!(full_screen_record_at(99.0, 182.0));
        assert!(region_record_at(273.0, 182.0));
        assert!(!full_screen_record_at(183.0, 182.0));
        assert!(!region_record_at(15.0, 182.0));
    }

    #[test]
    fn window_tile_text_reflects_the_current_layout_and_action() {
        assert_eq!(
            window_control(Some(false)),
            ("Tiled", "Click to float", FLOAT)
        );
        assert_eq!(
            window_control(Some(true)),
            ("Floating", "Click to tile", TILE)
        );
        assert_eq!(window_control(None), ("Window", "No focused window", TILE));
    }

    #[test]
    fn wifi_toggle_hit_area_matches_the_control_tile() {
        assert!(wifi_toggle_at(16.0, 16.0));
        assert!(wifi_toggle_at(181.0, 75.0));
        assert!(!wifi_toggle_at(11.0, 10.0));
        assert!(!wifi_toggle_at(182.0, 75.0));
        assert!(!wifi_toggle_at(16.0, 76.0));
    }

    #[test]
    fn slider_hit_tests_map_to_the_visible_fill_track() {
        let bounds = brightness_slider_bounds(1.0);
        let value_x = bounds.x + 32 + (bounds.w - 41) / 2;
        assert_eq!(
            brightness_at(value_x as f64, bounds.y as f64, 1.0),
            Some(50)
        );
        assert_eq!(brightness_at(1.0, 1.0, 1.0), None);
        assert_eq!(
            volume_at(
                (volume_slider_bounds(1.0).x + volume_slider_bounds(1.0).w) as f64 - 1.0,
                volume_slider_bounds(1.0).y as f64,
                1.0
            ),
            Some(100)
        );
    }

    #[test]
    fn slider_hit_tests_handle_scaled_pointer_coordinates() {
        let bounds = brightness_slider_bounds(1.5);
        let value_x = bounds.x + 48 + (bounds.w - 62) / 2;
        assert_eq!(
            brightness_at(value_x as f64 / 1.5, bounds.y as f64 / 1.5, 1.5),
            Some(50)
        );
    }

    #[test]
    fn media_controls_hit_the_drawn_button_centers() {
        assert_eq!(
            media_control_at(128.0, 462.0, 1.0),
            Some(MediaControl::Previous)
        );
        assert_eq!(
            media_control_at(186.0, 462.0, 1.0),
            Some(MediaControl::PlayPause)
        );
        assert_eq!(
            media_control_at(244.0, 462.0, 1.0),
            Some(MediaControl::Next)
        );
        assert_eq!(media_control_at(186.0, 430.0, 1.0), None);
    }

    #[test]
    fn media_card_fits_inside_the_settings_popup() {
        let (_, popup_height) = popup_size(true);
        assert!(MEDIA_Y + MEDIA_HEIGHT <= popup_height - POPUP_OUTER_PAD);
    }

    #[test]
    fn settings_popup_shows_media_card_for_paused_track_but_not_stopped_track() {
        let mut fonts = Fonts::new();
        let mut svgs = SvgCache::default();

        let paused = MediaInfo {
            playback_status: crate::clients::media::PlaybackStatus::Paused,
            title: "Paused track".to_string(),
            ..MediaInfo::default()
        };
        let stopped = MediaInfo {
            playback_status: crate::clients::media::PlaybackStatus::Stopped,
            title: "Stopped track".to_string(),
            ..MediaInfo::default()
        };

        let (paused_width, paused_height) = popup_size(paused.is_active());
        let mut paused_pixels = vec![0; (paused_width * paused_height) as usize];
        let mut paused_canvas = Canvas::new(&mut paused_pixels, paused_width, paused_height);
        draw_popup(
            &mut paused_canvas,
            &mut fonts,
            &mut svgs,
            ThemeKind::Black,
            None,
            None,
            None,
            None,
            Some(&paused),
            None,
            Default::default(),
            1.0,
        );

        let (stopped_width, stopped_height) = popup_size(stopped.is_active());
        let mut stopped_pixels = vec![0; (stopped_width * stopped_height) as usize];
        let mut stopped_canvas = Canvas::new(&mut stopped_pixels, stopped_width, stopped_height);
        draw_popup(
            &mut stopped_canvas,
            &mut fonts,
            &mut svgs,
            ThemeKind::Black,
            None,
            None,
            None,
            None,
            Some(&stopped),
            None,
            Default::default(),
            1.0,
        );

        assert_eq!(popup_size(true), (372, 504));
        assert_eq!(popup_size(false), (372, 384));
        assert!(
            paused_canvas.blur_rects.len() > stopped_canvas.blur_rects.len(),
            "paused media card should register its own blur region"
        );
    }

    #[test]
    fn media_card_draws_visible_fallback_without_track_metadata() {
        let (width, height) = popup_size(true);
        let mut pixels = vec![0; (width * height) as usize];
        let mut canvas = Canvas::new(&mut pixels, width, height);
        let mut fonts = Fonts::new();
        let mut svgs = SvgCache::default();

        draw_media_card(
            &mut canvas,
            &mut fonts,
            &mut svgs,
            ThemeKind::Black,
            None,
            None,
            Color::WHITE,
            Color::rgba(255, 255, 255, 190),
            1.0,
        );

        let card_pixel =
            canvas.buf[((MEDIA_Y + MEDIA_HEIGHT / 2) * width + MEDIA_X + MEDIA_WIDTH / 2) as usize];
        assert_ne!(card_pixel >> 24, 0, "media card background is visible");
        assert!(
            !canvas.blur_rects.is_empty(),
            "media card requests compositor blur"
        );
    }

    #[test]
    fn media_card_renders_loaded_cover_art() {
        let (width, height) = popup_size(true);
        let mut pixels = vec![0; (width * height) as usize];
        let artwork = super::super::media::MediaArtwork {
            size: 1,
            pixels: std::sync::Arc::new(vec![0xffff_0000]),
        };
        let mut canvas = Canvas::new(&mut pixels, width, height);

        draw_media_artwork(&mut canvas, &artwork, 20, 20, 20, 5.0);

        assert_eq!(canvas.buf[(30 * width + 30) as usize], 0xffff_0000);
        assert_eq!(canvas.buf[(20 * width + 20) as usize], 0);
    }

    #[test]
    fn media_controls_hit_the_drawn_button_centers_at_scaled_size() {
        assert_eq!(
            media_control_at(128.0, 462.0, 1.5),
            Some(MediaControl::Previous)
        );
        assert_eq!(
            media_control_at(186.0, 462.0, 1.5),
            Some(MediaControl::PlayPause)
        );
        assert_eq!(
            media_control_at(244.0, 462.0, 1.5),
            Some(MediaControl::Next)
        );
    }
}
