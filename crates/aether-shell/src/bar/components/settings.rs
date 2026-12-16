use aether_services::services::audio::volume::AudioState;
use aether_themes::{ThemeKind, assets};
use aether_ui::{
    component::slider,
    font::Fonts,
    gfx::{Canvas, Color, Rect, SvgCache},
    white_blur,
};

use crate::bar::components::{
    utils::black_blur,
    wifi::{self, WifiInfo},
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

pub fn popup_size() -> (i32, i32) {
    (320, 360)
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

pub fn draw_popup(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    theme: ThemeKind,
    wifi_info: Option<&WifiInfo>,
    enabled_override: Option<bool>,
    brightness_percent: Option<u8>,
    audio_state: Option<&AudioState>,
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
}
fn draw_control_card(cv: &mut Canvas<'_>, theme: ThemeKind, bounds: Rect, scale: f32) {
    match theme {
        ThemeKind::Black => black_blur(cv, bounds, 12.0 * scale),
        ThemeKind::White => white_blur(cv, bounds, 12.0 * scale),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_toggle_hit_area_matches_the_control_tile() {
        assert!(wifi_toggle_at(12.0, 10.0));
        assert!(wifi_toggle_at(163.0, 91.0));
        assert!(!wifi_toggle_at(11.0, 10.0));
        assert!(!wifi_toggle_at(164.0, 91.0));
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
}
