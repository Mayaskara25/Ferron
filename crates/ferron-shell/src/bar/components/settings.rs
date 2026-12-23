use ferron_services::services::audio::volume::AudioState;
use ferron_themes::{ThemeKind, assets};
use ferron_ui::{
    component::slider,
    font::Fonts,
    gfx::{Canvas, Color, Rect, SvgCache},
    white_blur,
};

use crate::{
    bar::components::{
        utils::black_blur,
        wifi::{self, WifiInfo},
    },
    clients::media::MediaInfo,
};

const POPUP_OUTER_PAD: i32 = 4;

const CONTROL_X: i32 = 12;
const CONTROL_Y: i32 = 10;
const CONTROL_WIDTH: i32 = 136;
const CONTROL_HEIGHT: i32 = 144;

const WIFI_TILE_Y: i32 = 10;
const BLUETOOTH_TILE_Y: i32 = 92;
const CONTROL_TILE_HEIGHT: i32 = 82;

const DISPLAY_X: i32 = 12;
const DISPLAY_Y: i32 = 182;
const DISPLAY_WIDTH: i32 = 296;
const DISPLAY_HEIGHT: i32 = 76;

const SOUND_X: i32 = 12;
const SOUND_Y: i32 = 268;
const SOUND_WIDTH: i32 = 296;
const SOUND_HEIGHT: i32 = 76;

const DND_X: i32 = 156;
const DND_Y: i32 = 10;
const DND_WIDTH: i32 = 152;
const DND_HEIGHT: i32 = 72;

const MEDIA_X: i32 = 12;
const MEDIA_Y: i32 = 352;
const MEDIA_WIDTH: i32 = 296;
const MEDIA_HEIGHT: i32 = 72;

const MEDIA_PREVIOUS_CENTER_X: i32 = 204;
const MEDIA_PLAY_CENTER_X: i32 = 240;
const MEDIA_NEXT_CENTER_X: i32 = 276;
const MEDIA_CONTROL_CENTER_Y: i32 = 36;
const MEDIA_CONTROL_HIT_WIDTH: i32 = 28;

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
    if media_available {
        (320, 436)
    } else {
        (320, 352)
    }
}

pub fn wifi_toggle_at(x: f64, y: f64) -> bool {
    x >= CONTROL_X as f64
        && x < (CONTROL_X + CONTROL_WIDTH) as f64
        && y >= WIFI_TILE_Y as f64
        && y < (WIFI_TILE_Y + CONTROL_TILE_HEIGHT) as f64
}

pub fn bluetooth_toggle_at(x: f64, y: f64) -> bool {
    x >= CONTROL_X as f64
        && x < (CONTROL_X + CONTROL_WIDTH) as f64
        && y >= BLUETOOTH_TILE_Y as f64
        && y < (BLUETOOTH_TILE_Y + CONTROL_TILE_HEIGHT) as f64
}

pub fn do_not_disturb_toggle_at(x: f64, y: f64) -> bool {
    x >= DND_X as f64
        && x < (DND_X + DND_WIDTH) as f64
        && y >= DND_Y as f64
        && y < (DND_Y + DND_HEIGHT) as f64
}
/// Returns the brightness slider bounds in popup coordinates.
pub fn brightness_slider_bounds(scale: f32) -> Rect {
    Rect::new(
        ((DISPLAY_X + 12) as f32 * scale).round() as i32,
        ((DISPLAY_Y + 39) as f32 * scale).round() as i32,
        ((DISPLAY_WIDTH - 24) as f32 * scale).round() as i32,
        (24.0 * scale).round() as i32,
    )
}

/// Returns the volume slider bounds in popup coordinates.
pub fn volume_slider_bounds(scale: f32) -> Rect {
    Rect::new(
        ((SOUND_X + 12) as f32 * scale).round() as i32,
        ((SOUND_Y + 39) as f32 * scale).round() as i32,
        ((SOUND_WIDTH - 24) as f32 * scale).round() as i32,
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

    let control_y = card_y + (20.0 * scale) as f64;
    let control_bottom = card_y + (52.0 * scale) as f64;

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
    do_not_disturb_enabled: bool,
    scale: f32,
) {
    let pad = (POPUP_OUTER_PAD as f32 * scale).round() as i32;

    let card = Rect::new(pad, pad, (cv.w - 2 * pad).max(1), (cv.h - 2 * pad).max(1));

    // Main popup background.
    let (text, muted) = match theme {
        ThemeKind::Black => {
            black_blur(cv, card, 10.0 * scale);
            (Color::WHITE, Color::rgba(255, 255, 255, 190))
        }
        ThemeKind::White => {
            white_blur(cv, card, 10.0 * scale);
            (Color::rgb(24, 27, 33), Color::rgba(24, 27, 33, 155))
        }
    };
    let enabled = enabled_override.unwrap_or_else(|| wifi_info.is_some_and(|info| info.enabled));

    let connected_ssid = enabled
        .then(|| wifi_info.and_then(|info| info.connected.as_ref()))
        .flatten()
        .map(|network| network.ssid.as_str());

    // --------------------------------------------------
    // WI-FI + BLUETOOTH SHARED CONTAINER
    // --------------------------------------------------

    let control_group = Rect::new(
        (CONTROL_X as f32 * scale).round() as i32,
        (CONTROL_Y as f32 * scale).round() as i32,
        (CONTROL_WIDTH as f32 * scale).round() as i32,
        (CONTROL_HEIGHT as f32 * scale).round() as i32,
    );

    draw_control_card(cv, theme, control_group, scale);

    let icon_size = (30.0 * scale).round() as i32;
    let svg_size = (20.0 * scale).round().max(1.0) as i32;

    let title_px = (13.0 * scale).round().clamp(8.0, 256.0) as u16;
    let detail_px = (11.0 * scale).round().clamp(8.0, 256.0) as u16;

    let icon_x = control_group.x + (10.0 * scale).round() as i32;
    let text_x = control_group.x + (50.0 * scale).round() as i32;

    // --------------------------------------------------
    // WI-FI
    // --------------------------------------------------

    let wifi_tile_y = (WIFI_TILE_Y as f32 * scale).round() as i32;

    let wifi_icon_y = wifi_tile_y + (CONTROL_TILE_HEIGHT as f32 * scale).round() as i32 / 2
        - icon_size / 2
        - (8.0 * scale).round() as i32;

    cv.fill_rounded_rect(
        Rect::new(icon_x, wifi_icon_y, icon_size, icon_size),
        icon_size as f32 / 2.0,
        if enabled {
            Color::rgba(45, 130, 255, 255)
        } else {
            Color::rgba(255, 255, 255, 28)
        },
    );

    let wifi_svg = wifi::wifi_icon(wifi_info);

    if let Some(pixels) = svgs.get_or_render(
        wifi_svg,
        assets::svg_data(wifi_svg),
        svg_size as u32,
        svg_size as u32,
    ) {
        cv.blit_premul(
            icon_x + (icon_size - svg_size) / 2,
            wifi_icon_y + (icon_size - svg_size) / 2,
            svg_size,
            svg_size,
            pixels,
        );
    }

    fonts.draw_styled(
        cv,
        text_x,
        wifi_tile_y + (29.0 * scale).round() as i32,
        true,
        title_px,
        text,
        "Wi-Fi",
    );

    let network_label = connected_ssid.unwrap_or("Not connected");
    let network_label: String = network_label.chars().take(12).collect();

    fonts.draw(
        cv,
        text_x,
        wifi_tile_y + (42.0 * scale).round() as i32,
        detail_px,
        muted,
        &network_label,
    );

    // --------------------------------------------------
    // BLUETOOTH
    // --------------------------------------------------

    let bluetooth_enabled = false;

    let bt_tile_y = (BLUETOOTH_TILE_Y as f32 * scale).round() as i32;

    let bt_icon_y = bt_tile_y + (CONTROL_TILE_HEIGHT as f32 * scale).round() as i32 / 2
        - icon_size / 2
        - (8.0 * scale).round() as i32;

    cv.fill_rounded_rect(
        Rect::new(icon_x, bt_icon_y, icon_size, icon_size),
        icon_size as f32 / 2.0,
        if bluetooth_enabled {
            Color::rgba(45, 130, 255, 255)
        } else {
            Color::rgba(255, 255, 255, 28)
        },
    );

    let bt_icon = assets::BLUETOOTH;

    if let Some(pixels) = svgs.get_or_render(
        bt_icon,
        assets::svg_data(bt_icon),
        svg_size as u32,
        svg_size as u32,
    ) {
        cv.blit_premul(
            icon_x + (icon_size - svg_size) / 2,
            bt_icon_y + (icon_size - svg_size) / 2,
            svg_size,
            svg_size,
            pixels,
        );
    }

    fonts.draw_styled(
        cv,
        text_x,
        bt_tile_y + (29.0 * scale).round() as i32,
        true,
        title_px,
        text,
        "Bluetooth",
    );

    fonts.draw(
        cv,
        text_x,
        bt_tile_y + (42.0 * scale).round() as i32,
        detail_px,
        muted,
        if bluetooth_enabled {
            "Enabled"
        } else {
            "Disabled"
        },
    );

    // --------------------------------------------------
    // DO NOT DISTURB
    // --------------------------------------------------

    let dnd_tile = Rect::new(
        (DND_X as f32 * scale).round() as i32,
        (DND_Y as f32 * scale).round() as i32,
        (DND_WIDTH as f32 * scale).round() as i32,
        (DND_HEIGHT as f32 * scale).round() as i32,
    );

    draw_control_card(cv, theme, dnd_tile, scale);

    // Icon positioning: left side, moved slightly upward.
    let dnd_icon_size = (30.0 * scale).round() as i32;
    let dnd_icon_x = dnd_tile.x + (10.0 * scale).round() as i32;
    let dnd_icon_y = dnd_tile.y + (23.0 * scale).round() as i32;

    cv.fill_rounded_rect(
        Rect::new(dnd_icon_x, dnd_icon_y, dnd_icon_size, dnd_icon_size),
        dnd_icon_size as f32 / 2.0,
        if do_not_disturb_enabled {
            Color::rgba(130, 105, 190, 255)
        } else {
            Color::rgba(255, 255, 255, 28)
        },
    );

    // Moon symbol.
    fonts.draw_styled(
        cv,
        dnd_icon_x + (8.0 * scale).round() as i32,
        dnd_icon_y + (21.0 * scale).round() as i32,
        true,
        (17.0 * scale).round().clamp(8.0, 256.0) as u16,
        Color::WHITE,
        "Z",
    );

    // Text positioning: vertically centered and aligned.
    let dnd_text_x = dnd_tile.x + (50.0 * scale).round() as i32;

    let dnd_title_font = (13.0 * scale).round().clamp(8.0, 256.0) as u16;
    let dnd_detail_font = (11.0 * scale).round().clamp(8.0, 256.0) as u16;

    fonts.draw_styled(
        cv,
        dnd_text_x,
        dnd_tile.y + (28.0 * scale).round() as i32,
        true,
        dnd_title_font,
        text,
        "Do Not",
    );

    fonts.draw_styled(
        cv,
        dnd_text_x,
        dnd_tile.y + (43.0 * scale).round() as i32,
        true,
        dnd_title_font,
        text,
        "Disturb",
    );

    fonts.draw(
        cv,
        dnd_text_x,
        dnd_tile.y + (58.0 * scale).round() as i32,
        dnd_detail_font,
        muted,
        if do_not_disturb_enabled { "On" } else { "Off" },
    );

    // --------------------------------------------------
    // DISPLAY / BRIGHTNESS
    // --------------------------------------------------

    let display_tile = Rect::new(
        (DISPLAY_X as f32 * scale).round() as i32,
        (DISPLAY_Y as f32 * scale).round() as i32,
        (DISPLAY_WIDTH as f32 * scale).round() as i32,
        (DISPLAY_HEIGHT as f32 * scale).round() as i32,
    );

    draw_control_card(cv, theme, display_tile, scale);

    let section_title_px = (12.0 * scale).round().clamp(8.0, 256.0) as u16;
    let detail_px = (11.0 * scale).round().clamp(8.0, 256.0) as u16;

    let display_x = display_tile.x + (12.0 * scale).round() as i32;
    let display_y = display_tile.y + (24.0 * scale).round() as i32;

    fonts.draw_styled(
        cv,
        display_x,
        display_y,
        true,
        section_title_px,
        text,
        "Display",
    );

    let brightness_bounds = brightness_slider_bounds(scale);

    if let Some(percent) = brightness_percent {
        slider::draw(
            cv,
            svgs,
            brightness_bounds,
            percent,
            assets::BRIGHTNESS,
            theme,
            scale,
        );
    } else {
        fonts.draw(
            cv,
            display_x,
            display_y + (17.0 * scale).round() as i32,
            detail_px,
            muted,
            "Brightness unavailable",
        );
    }

    // --------------------------------------------------
    // SOUND / VOLUME
    // --------------------------------------------------

    let sound_tile = Rect::new(
        (SOUND_X as f32 * scale).round() as i32,
        (SOUND_Y as f32 * scale).round() as i32,
        (SOUND_WIDTH as f32 * scale).round() as i32,
        (SOUND_HEIGHT as f32 * scale).round() as i32,
    );

    draw_control_card(cv, theme, sound_tile, scale);

    let sound_x = sound_tile.x + (12.0 * scale).round() as i32;
    let sound_y = sound_tile.y + (24.0 * scale).round() as i32;

    let sound_title = if audio_state.is_some_and(|state| state.muted) {
        "Sound (Muted)"
    } else {
        "Sound"
    };

    fonts.draw_styled(
        cv,
        sound_x,
        sound_y,
        true,
        section_title_px,
        text,
        sound_title,
    );

    let volume_bounds = volume_slider_bounds(scale);

    if let Some(state) = audio_state {
        slider::draw(
            cv,
            svgs,
            volume_bounds,
            state.volume_percent,
            assets::VOLUME_FULL,
            theme,
            scale,
        );
    } else {
        fonts.draw(
            cv,
            sound_x,
            sound_y + (17.0 * scale).round() as i32,
            detail_px,
            muted,
            "Audio unavailable",
        );
    }

    // --------------------------------------------------
    // NOW PLAYING
    // --------------------------------------------------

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
fn draw_control_card(cv: &mut Canvas<'_>, theme: ThemeKind, bounds: Rect, scale: f32) {
    match theme {
        ThemeKind::Black => black_blur(cv, bounds, 12.0 * scale),
        ThemeKind::White => white_blur(cv, bounds, 12.0 * scale),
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

    let title_px = (12.0 * scale).round().clamp(8.0, 256.0) as u16;
    let detail_px = (10.0 * scale).round().clamp(8.0, 256.0) as u16;
    let art_size = (46.0 * scale).round() as i32;
    let art_x = card.x + (10.0 * scale).round() as i32;
    let art_y = card.y + (12.0 * scale).round() as i32;

    if let Some(artwork) = artwork {
        draw_media_artwork(cv, artwork, art_x, art_y, art_size, 5.0 * scale);
    } else {
        cv.fill_rounded_rect(
            Rect::new(art_x, art_y, art_size, art_size),
            5.0 * scale,
            match theme {
                ThemeKind::Black => Color::rgba(255, 255, 255, 24),
                ThemeKind::White => Color::rgba(0, 0, 0, 18),
            },
        );
        fonts.draw_styled(
            cv,
            art_x + (14.0 * scale).round() as i32,
            art_y + (30.0 * scale).round() as i32,
            true,
            (20.0 * scale).round().clamp(8.0, 256.0) as u16,
            muted,
            "♪",
        );
    }

    let text_x = card.x + (66.0 * scale).round() as i32;
    let title_y = card.y + (30.0 * scale).round() as i32;
    let artist_y = card.y + (47.0 * scale).round() as i32;

    let (title, artist, album, active, playing) = match media {
        Some(info) => (
            if info.title.is_empty() {
                if info.player.is_empty() {
                    "Unknown track"
                } else {
                    info.player.as_str()
                }
            } else {
                info.title.as_str()
            },
            info.artist.as_str(),
            info.album.as_str(),
            info.is_active(),
            info.is_playing(),
        ),
        _ => ("Not Playing", "No active media player", "", false, false),
    };

    let title: String = title.chars().take(18).collect();
    let subtitle = match (artist.is_empty(), album.is_empty()) {
        (true, _) => "Unknown artist".to_string(),
        (false, true) => artist.to_string(),
        (false, false) => format!("{artist} – {album}"),
    };
    let subtitle: String = subtitle.chars().take(22).collect();

    fonts.draw_styled(cv, text_x, title_y, true, title_px, text, &title);

    fonts.draw(cv, text_x, artist_y, detail_px, muted, &subtitle);

    if active {
        let icon_size = (18.0 * scale).round().max(1.0) as i32;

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
    let Some(pixels) = svgs.get_or_render(icon, assets::svg_data(icon), size as u32, size as u32)
    else {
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
    fn wifi_toggle_hit_area_matches_the_control_tile() {
        assert!(wifi_toggle_at(12.0, 10.0));
        assert!(wifi_toggle_at(147.0, 91.0));
        assert!(!wifi_toggle_at(11.0, 10.0));
        assert!(!wifi_toggle_at(148.0, 91.0));
        assert!(!wifi_toggle_at(12.0, 92.0));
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
            media_control_at(216.0, 388.0, 1.0),
            Some(MediaControl::Previous)
        );
        assert_eq!(
            media_control_at(252.0, 388.0, 1.0),
            Some(MediaControl::PlayPause)
        );
        assert_eq!(
            media_control_at(288.0, 388.0, 1.0),
            Some(MediaControl::Next)
        );
        assert_eq!(media_control_at(252.0, 368.0, 1.0), None);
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
            false,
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
            false,
            1.0,
        );

        assert_eq!(popup_size(true), (320, 436));
        assert_eq!(popup_size(false), (320, 352));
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
            media_control_at(216.0, 388.0, 1.5),
            Some(MediaControl::Previous)
        );
        assert_eq!(
            media_control_at(252.0, 388.0, 1.5),
            Some(MediaControl::PlayPause)
        );
        assert_eq!(
            media_control_at(288.0, 388.0, 1.5),
            Some(MediaControl::Next)
        );
    }
}
