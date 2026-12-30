use ferron_services::services::audio::volume::{AudioDevice, AudioDevices, AudioState};
use ferron_themes::{ThemeKind, assets};
use ferron_ui::{
    component::slider,
    font::Fonts,
    gfx::{Canvas, Color, Rect, SvgCache},
    glass::GlassMode,
};

use super::quick::{RecordFps, RecordQuality, RecordResolution};
use crate::{
    bar::components::wifi::{self, WifiInfo},
    clients::{bluetooth::BluetoothState, media::MediaInfo},
};

const POPUP_OUTER_PAD: i32 = 4;

pub const PICKER_SIZE: (i32, i32) = (344, 188);
pub const RECORD_PICKER_SIZE: (i32, i32) = (344, 286);

pub fn picker_size(state: super::quick::State) -> (i32, i32) {
    if state.recorder.is_some() {
        RECORD_PICKER_SIZE
    } else {
        PICKER_SIZE
    }
}
const DISPLAY_X: i32 = 12;
const DISPLAY_WIDTH: i32 = 320;
const DISPLAY_Y: i32 = 178;
const DISPLAY_HEIGHT: i32 = 66;
const SOUND_Y: i32 = DISPLAY_Y + DISPLAY_HEIGHT + 10;
const MEDIA_X: i32 = DISPLAY_X;
const MEDIA_WIDTH: i32 = DISPLAY_WIDTH;
const MEDIA_Y: i32 = SOUND_Y + DISPLAY_HEIGHT + 10;
const MEDIA_HEIGHT: i32 = 70;
const MEDIA_PLAY_CENTER_X: i32 = 260;
const MEDIA_PREVIOUS_CENTER_X: i32 = 222;
const MEDIA_NEXT_CENTER_X: i32 = 298;
const MEDIA_CONTROL_CENTER_Y: i32 = 35;
const MEDIA_CONTROL_HIT_WIDTH: i32 = 36;

pub fn draw(cv: &mut Canvas<'_>, svgs: &mut SvgCache, right_x: i32, bar_h: i32, scale: f32) {
    let icon_sz = (14.0 * scale).round().max(1.0) as i32;

    let x = right_x - icon_sz;
    let y = (bar_h - icon_sz) / 2;

    let icon = assets::MENU_LABEL;
    if let Some(pixels) =
        svgs.get_or_render(icon, assets::svg_data(icon), icon_sz as u32, icon_sz as u32)
    {
        cv.blit_premul(x, y, icon_sz, icon_sz, pixels);
    }
}

const AUDIO_SECTION_H: i32 = 20;
const AUDIO_ROW_H: i32 = 26;
const MAX_AUDIO_DEVICES: usize = 4;
const AUDIO_CHEVRON_RIGHT: &str = r#"<svg viewBox="0 0 12 12" xmlns="http://www.w3.org/2000/svg"><path d="M4.5 2.5 8 6l-3.5 3.5" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
const AUDIO_CHEVRON_DOWN: &str = r#"<svg viewBox="0 0 12 12" xmlns="http://www.w3.org/2000/svg"><path d="M2.5 4.5 6 8l3.5-3.5" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
const AUDIO_CHECK: &str = r#"<svg viewBox="0 0 12 12" xmlns="http://www.w3.org/2000/svg"><path d="M2 6.5 4.6 9 10 3" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub fn audio_devices_extra_height(
    audio_picker_open: bool,
    audio_devices: Option<&AudioDevices>,
) -> i32 {
    if !audio_picker_open {
        return 0;
    }
    let Some(devices) = audio_devices else {
        return AUDIO_ROW_H + 14;
    };
    let mut h = 10;
    let sinks = devices.sinks.len().min(MAX_AUDIO_DEVICES);
    let sources = devices.sources.len().min(MAX_AUDIO_DEVICES);
    if sinks > 0 {
        h += AUDIO_SECTION_H + sinks as i32 * AUDIO_ROW_H;
    }
    if sources > 0 {
        if sinks > 0 {
            h += 6;
        }
        h += AUDIO_SECTION_H + sources as i32 * AUDIO_ROW_H;
    }
    if sinks == 0 && sources == 0 {
        h += AUDIO_ROW_H;
    }
    h + 10
}

pub fn audio_picker_toggle_at(x: f64, y: f64) -> bool {
    hit(x, y, DISPLAY_X, SOUND_Y, DISPLAY_WIDTH, 32)
}

pub fn audio_device_at(
    x: f64,
    y: f64,
    audio_picker_open: bool,
    audio_devices: Option<&AudioDevices>,
) -> Option<u32> {
    if !audio_picker_open {
        return None;
    }
    let devices = audio_devices?;
    if x < (DISPLAY_X + 8) as f64 || x >= (DISPLAY_X + DISPLAY_WIDTH - 8) as f64 {
        return None;
    }
    let mut cur_y = SOUND_Y + DISPLAY_HEIGHT + 10;
    let sinks = &devices.sinks[..devices.sinks.len().min(MAX_AUDIO_DEVICES)];
    if !sinks.is_empty() {
        cur_y += AUDIO_SECTION_H;
        for dev in sinks {
            if (cur_y as f64..(cur_y + AUDIO_ROW_H) as f64).contains(&y) {
                return Some(dev.id);
            }
            cur_y += AUDIO_ROW_H;
        }
    }
    let sources = &devices.sources[..devices.sources.len().min(MAX_AUDIO_DEVICES)];
    if !sources.is_empty() {
        if !sinks.is_empty() {
            cur_y += 6;
        }
        cur_y += AUDIO_SECTION_H;
        for dev in sources {
            if (cur_y as f64..(cur_y + AUDIO_ROW_H) as f64).contains(&y) {
                return Some(dev.id);
            }
            cur_y += AUDIO_ROW_H;
        }
    }
    None
}

pub fn popup_size(media_available: bool) -> (i32, i32) {
    popup_size_with_audio(media_available, false, None)
}

pub fn popup_size_with_audio(
    media_available: bool,
    audio_picker_open: bool,
    audio_devices: Option<&AudioDevices>,
) -> (i32, i32) {
    let extra = audio_devices_extra_height(audio_picker_open, audio_devices);
    let base_h = if media_available {
        MEDIA_Y + MEDIA_HEIGHT + DISPLAY_X
    } else {
        SOUND_Y + DISPLAY_HEIGHT + DISPLAY_X
    };
    (DISPLAY_WIDTH + 2 * DISPLAY_X, base_h + extra)
}

fn hit(x: f64, y: f64, left: i32, top: i32, w: i32, h: i32) -> bool {
    (left as f64..(left + w) as f64).contains(&x) && (top as f64..(top + h) as f64).contains(&y)
}
pub fn wifi_toggle_at(x: f64, y: f64) -> bool {
    hit(x, y, 12, 12, 156, 52)
}
pub fn bluetooth_toggle_at(x: f64, y: f64) -> bool {
    hit(x, y, 12, 64, 156, 52)
}
pub fn screen_record_toggle_at(x: f64, y: f64) -> bool {
    hit(x, y, 12, 116, 156, 52)
}
pub fn do_not_disturb_toggle_at(x: f64, y: f64) -> bool {
    hit(x, y, 176, 12, 156, 74)
}
pub fn theme_toggle_at(x: f64, y: f64) -> bool {
    hit(x, y, 176, 94, 74, 74)
}
pub fn tiling_toggle_at(x: f64, y: f64) -> bool {
    hit(x, y, 258, 94, 74, 74)
}
pub fn full_screen_record_at(x: f64, y: f64) -> bool {
    hit(x, y, 16, 50, 152, 86)
}
pub fn region_record_at(x: f64, y: f64) -> bool {
    hit(x, y, 176, 50, 152, 86)
}
pub fn cancel_record_at(x: f64, y: f64) -> bool {
    hit(x, y, 112, 146, 120, 36)
}
pub fn cancel_record_picker_at(x: f64, y: f64) -> bool {
    hit(x, y, 112, 248, 120, 34)
}
pub fn setup_copy_command_at(x: f64, y: f64) -> bool {
    hit(x, y, 16, 72, 152, 68)
}
pub fn setup_recheck_at(x: f64, y: f64) -> bool {
    hit(x, y, 176, 72, 152, 68)
}

const OPTION_PILL_XS: [i32; 3] = [104, 178, 252];
const OPTION_PILL_W: i32 = 70;
const OPTION_PILL_H: i32 = 24;

fn option_pill_index(x: f64, y: f64, row_y: i32) -> Option<usize> {
    OPTION_PILL_XS
        .iter()
        .position(|&px| hit(x, y, px, row_y, OPTION_PILL_W, OPTION_PILL_H))
}

pub fn record_quality_at(x: f64, y: f64) -> Option<RecordQuality> {
    match option_pill_index(x, y, 154)? {
        0 => Some(RecordQuality::Fast),
        1 => Some(RecordQuality::High),
        2 => Some(RecordQuality::Ultra),
        _ => None,
    }
}

pub fn record_fps_at(x: f64, y: f64) -> Option<RecordFps> {
    match option_pill_index(x, y, 186)? {
        0 => Some(RecordFps::Fps30),
        1 => Some(RecordFps::Fps60),
        2 => Some(RecordFps::Fps120),
        _ => None,
    }
}

pub fn record_resolution_at(x: f64, y: f64) -> Option<RecordResolution> {
    match option_pill_index(x, y, 218)? {
        0 => Some(RecordResolution::Native),
        1 => Some(RecordResolution::P1080),
        2 => Some(RecordResolution::P720),
        _ => None,
    }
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
    media_control_at_offset(x, y, 0, scale)
}

pub fn media_control_at_offset(x: f64, y: f64, y_offset: i32, scale: f32) -> Option<MediaControl> {
    let scale = scale.max(1.0);
    let x = x * scale as f64;
    let y = y * scale as f64;

    let card_x = (MEDIA_X as f32 * scale).round() as f64;
    let card_y = ((MEDIA_Y + y_offset) as f32 * scale).round() as f64;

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

#[allow(clippy::too_many_arguments)]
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
    draw_popup_with_audio(
        cv,
        fonts,
        svgs,
        theme,
        wifi_info,
        enabled_override,
        brightness_percent,
        audio_state,
        None,
        false,
        media_info,
        media_artwork,
        state,
        scale,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_popup_with_audio(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    theme: ThemeKind,
    wifi_info: Option<&WifiInfo>,
    enabled_override: Option<bool>,
    brightness_percent: Option<u8>,
    audio_state: Option<&AudioState>,
    audio_devices: Option<&AudioDevices>,
    audio_picker_open: bool,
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
    panel_glass(cv, bounds, 20. * scale, theme);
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
    let card = |x, y, w, h| Rect::new(px(x), px(y), px(w), px(h));
    let dim_icon = if dark {
        Color::rgba(255, 255, 255, 110)
    } else {
        Color::rgba(24, 27, 33, 100)
    };
    let dim_detail = if dark {
        Color::rgba(255, 255, 255, 115)
    } else {
        Color::rgba(24, 27, 33, 105)
    };
    if state.record_options {
        if state.recorder.is_none() {
            let title = "Screen Recording Setup";
            let font = px(16) as u16;
            let left = (cv.w - fonts.measure_styled(true, font, title).0) / 2;
            fonts.draw_styled(cv, left, px(32), true, font, text, title);

            let subtitle = "Install wf-recorder or wl-screenrec.";
            let sub_font = px(12) as u16;
            let sub_left = (cv.w - fonts.measure(sub_font, subtitle).0) / 2;
            fonts.draw(cv, sub_left, px(55), sub_font, muted, subtitle);

            for (x, label, detail) in [
                (16, "Copy Command", "wl-screenrec"),
                (176, "Check Again", "After installing"),
            ] {
                let rect = card(x, 72, 152, 68);
                draw_control_card(cv, theme, rect, scale);
                let label_font = px(13) as u16;
                let label_left =
                    rect.x + (rect.w - fonts.measure_styled(true, label_font, label).0) / 2;
                fonts.draw_styled(cv, label_left, px(102), true, label_font, text, label);

                let detail_font = px(11) as u16;
                let detail_left = rect.x + (rect.w - fonts.measure(detail_font, detail).0) / 2;
                fonts.draw(cv, detail_left, px(122), detail_font, muted, detail);
            }
            let font = px(13) as u16;
            let left = (cv.w - fonts.measure(font, "Cancel").0) / 2;
            fonts.draw(cv, left, px(171), font, text, "Cancel");
            return;
        }
        let title = "Screen Recording";
        let font = px(16) as u16;
        let left = (cv.w - fonts.measure_styled(true, font, title).0) / 2;
        fonts.draw_styled(cv, left, px(34), true, font, text, title);
        for (x, icon, label, dimmed, hint) in [
            (16, FULL_SCREEN, "Full Screen", false, None),
            (
                176,
                SELECT_REGION,
                "Select Region",
                !state.has_slurp,
                (!state.has_slurp).then_some("Needs slurp"),
            ),
        ] {
            let rect = card(x, 50, 152, 86);
            draw_control_card(cv, theme, rect, scale);
            let fg = if dimmed { dim_icon } else { text };
            draw_tinted_svg(cv, svgs, icon, px(x + 59), px(58), px(32), fg);
            let font = px(14) as u16;
            let left = rect.x + (rect.w - fonts.measure_styled(true, font, label).0) / 2;
            fonts.draw_styled(
                cv,
                left,
                px(if hint.is_some() { 114 } else { 120 }),
                true,
                font,
                fg,
                label,
            );
            if let Some(hint) = hint {
                let hint_font = px(11) as u16;
                let hint_left = rect.x + (rect.w - fonts.measure(hint_font, hint).0) / 2;
                fonts.draw(cv, hint_left, px(129), hint_font, dim_detail, hint);
            }
        }
        draw_control_card(cv, theme, card(16, 146, 312, 102), scale);
        let opts = state.record_settings;
        let option_rows = [
            (
                "Quality",
                154,
                ["Fast", "High", "Ultra"],
                match opts.quality {
                    RecordQuality::Fast => 0,
                    RecordQuality::High => 1,
                    RecordQuality::Ultra => 2,
                },
            ),
            (
                "FPS",
                186,
                ["30", "60", "120"],
                match opts.fps {
                    RecordFps::Fps30 => 0,
                    RecordFps::Fps60 => 1,
                    RecordFps::Fps120 => 2,
                },
            ),
            (
                "Size",
                218,
                ["Native", "1080p", "720p"],
                match opts.resolution {
                    RecordResolution::Native => 0,
                    RecordResolution::P1080 => 1,
                    RecordResolution::P720 => 2,
                },
            ),
        ];
        let row_label_font = px(12) as u16;
        let pill_font = px(11) as u16;
        for (row_label, row_y, labels, selected) in option_rows {
            fonts.draw_styled(
                cv,
                px(28),
                px(row_y + 16),
                true,
                row_label_font,
                muted,
                row_label,
            );
            for (idx, (&pill_x, label)) in OPTION_PILL_XS.iter().zip(labels).enumerate() {
                let pill = card(pill_x, row_y, OPTION_PILL_W, OPTION_PILL_H);
                let active = idx == selected;
                cv.fill_rounded_rect(pill, 7. * scale, if active { blue } else { off });
                let fg = if active { Color::WHITE } else { text };
                let label_left =
                    pill.x + (pill.w - fonts.measure_styled(active, pill_font, label).0) / 2;
                fonts.draw_styled(cv, label_left, px(row_y + 16), active, pill_font, fg, label);
            }
        }
        let font = px(13) as u16;
        let left = (cv.w - fonts.measure(font, "Cancel").0) / 2;
        fonts.draw(cv, left, px(269), font, text, "Cancel");
        return;
    }
    draw_control_card(cv, theme, card(12, 12, 156, 156), scale);
    draw_control_card(cv, theme, card(176, 12, 156, 74), scale);
    let bt = bluetooth_tile(state.bluetooth);
    let recorder_missing = !state.recording && !state.stopping && state.recorder.is_none();
    let rows = [
        (
            12,
            38,
            wifi::wifi_icon(wifi_info),
            "Wi-Fi",
            if wifi_on { ssid } else { "Off" },
            wifi_on.then_some(blue),
            false,
        ),
        (
            12,
            90,
            bt.icon,
            "Bluetooth",
            bt.detail,
            bt.active.then_some(blue),
            bt.dimmed,
        ),
        (
            12,
            142,
            if state.recording { STOP } else { RECORD },
            "Screen Record",
            if state.stopping {
                "Saving…"
            } else if state.recording {
                "Stop recording"
            } else if recorder_missing {
                "Set up"
            } else {
                "Choose area"
            },
            state.recording.then_some(red),
            recorder_missing,
        ),
        (
            176,
            49,
            MOON,
            "Do Not Disturb",
            if state.quiet { "On" } else { "Off" },
            state.quiet.then_some(purple),
            false,
        ),
    ];
    for (x, cy, icon, title, detail, accent, dimmed) in rows {
        cv.fill_rounded_rect(
            card(x + 10, cy - 15, 30, 30),
            15. * scale,
            accent.unwrap_or(off),
        );
        let icon_color = if accent.is_some() {
            Color::WHITE
        } else if dimmed {
            dim_icon
        } else {
            text
        };
        let detail_color = if dimmed { dim_detail } else { muted };
        draw_tinted_svg(cv, svgs, icon, px(x + 16), px(cy - 9), px(18), icon_color);
        let left = px(x + 48);
        let label = fit(fonts, detail, false, px(12) as u16, px(100));
        fonts.draw_styled(cv, left, px(cy - 2), true, px(13) as u16, text, title);
        fonts.draw(cv, left, px(cy + 14), px(12) as u16, detail_color, &label);
    }
    let (mode, _, window_icon) = window_control(state.floating);
    for (x, icon, title, label) in [
        (
            176,
            APPEARANCE,
            "Theme",
            if dark { "Dark" } else { "Light" },
        ),
        (
            258,
            window_icon,
            "Window",
            if state.floating.is_some() {
                mode
            } else {
                "None"
            },
        ),
    ] {
        let bounds = card(x, 94, 74, 74);
        draw_control_card(cv, theme, bounds, scale);
        let floating = x == 258 && state.floating == Some(true);
        if floating {
            cv.fill_rounded_rect(bounds, 12. * scale, Color::rgba(24, 130, 255, 58));
            cv.stroke_rounded_rect(bounds, 12. * scale, scale, blue);
        }
        draw_tinted_svg(cv, svgs, icon, px(x + 25), px(102), px(24), text);
        for (s, bold, baseline, color) in [(title, true, 144, text), (label, false, 159, muted)] {
            let font = px(12) as u16;
            let left = bounds.x + (bounds.w - fonts.measure_styled(bold, font, s).0) / 2;
            fonts.draw_styled(cv, left, px(baseline), bold, font, color, s);
        }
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
        let chevron_reserve = if y == SOUND_Y { px(16) } else { 0 };
        let left = card.x + card.w - px(14) - chevron_reserve - fonts.measure(font, &detail).0;
        fonts.draw(cv, left, card.y + px(23), font, muted, &detail);
        if y == SOUND_Y {
            let chevron = if audio_picker_open {
                AUDIO_CHEVRON_DOWN
            } else {
                AUDIO_CHEVRON_RIGHT
            };
            draw_tinted_svg(
                cv,
                svgs,
                chevron,
                card.x + card.w - px(24),
                card.y + px(13),
                px(12),
                muted,
            );
        }
        if let Some(n) = value {
            slider::draw(cv, svgs, slider_bounds, n, icon, theme, scale);
            if n > 100 && icon != assets::MUTE {
                let mut line = slider_bounds;
                line.h = px(4);
                line.y = slider_bounds.y + (slider_bounds.h - line.h) / 2;
                line.w -= px(21);
                overdrive(cv, line, n);
            }
        }
    }
    let audio_extra = audio_devices_extra_height(audio_picker_open, audio_devices);
    if audio_picker_open {
        draw_audio_device_list(
            cv,
            fonts,
            svgs,
            theme,
            audio_devices,
            audio_extra,
            text,
            muted,
            blue,
            scale,
        );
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
            audio_extra,
            scale,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_audio_device_list(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    theme: ThemeKind,
    audio_devices: Option<&AudioDevices>,
    height: i32,
    text: Color,
    muted: Color,
    blue: Color,
    scale: f32,
) {
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let card = Rect::new(
        px(DISPLAY_X),
        px(SOUND_Y + DISPLAY_HEIGHT + 6),
        px(DISPLAY_WIDTH),
        px((height - 6).max(1)),
    );
    draw_control_card(cv, theme, card, scale);

    let left = card.x + px(12);
    let mut y = card.y + px(8);
    let section_px = px(11).clamp(8, 36) as u16;
    let row_px = px(12).clamp(9, 40) as u16;

    let Some(devices) = audio_devices else {
        fonts.draw(
            cv,
            left,
            y + px(16),
            row_px,
            muted,
            "Loading audio devices…",
        );
        return;
    };

    let draw_section = |cv: &mut Canvas<'_>,
                        fonts: &mut Fonts,
                        svgs: &mut SvgCache,
                        y: &mut i32,
                        title: &str,
                        list: &[AudioDevice]| {
        if list.is_empty() {
            return;
        }
        fonts.draw_styled(cv, left, *y + px(13), true, section_px, muted, title);
        *y += px(AUDIO_SECTION_H);
        for dev in list.iter().take(MAX_AUDIO_DEVICES) {
            if dev.is_default {
                cv.fill_rounded_rect(
                    Rect::new(
                        card.x + px(6),
                        *y + px(1),
                        card.w - px(12),
                        px(AUDIO_ROW_H - 2),
                    ),
                    6.0 * scale,
                    Color::rgba(35, 126, 250, 42),
                );
                draw_tinted_svg(
                    cv,
                    svgs,
                    AUDIO_CHECK,
                    card.x + card.w - px(24),
                    *y + px(7),
                    px(12),
                    blue,
                );
            }
            let label = fit(fonts, &dev.name, dev.is_default, row_px, card.w - px(46));
            fonts.draw_styled(
                cv,
                left,
                *y + px(17),
                dev.is_default,
                row_px,
                if dev.is_default { text } else { muted },
                &label,
            );
            *y += px(AUDIO_ROW_H);
        }
    };

    draw_section(cv, fonts, svgs, &mut y, "Output", &devices.sinks);
    if !devices.sinks.is_empty() && !devices.sources.is_empty() {
        y += px(6);
    }
    draw_section(cv, fonts, svgs, &mut y, "Input", &devices.sources);
    if devices.sinks.is_empty() && devices.sources.is_empty() {
        fonts.draw(
            cv,
            left,
            y + px(16),
            row_px,
            muted,
            "No audio devices found",
        );
    }
}

pub(crate) fn overdrive(cv: &mut Canvas<'_>, track: Rect, value: u8) {
    if value <= 100 {
        return;
    }
    let w = (track.w * i32::from(value - 100) / i32::from(value)).max(track.h);
    cv.fill_rounded_rect(
        Rect::new(track.x + track.w - w, track.y, w, track.h),
        track.h as f32 / 2.,
        Color::rgb(255, 59, 68),
    );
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
        s.truncate(s.trim_end().len());
        s.push('…');
    }
    s
}

fn draw_control_card(cv: &mut Canvas<'_>, theme: ThemeKind, bounds: Rect, scale: f32) {
    let (fill, rim) = match theme {
        ThemeKind::Black => (
            Color::rgba(255, 255, 255, 18),
            Color::rgba(255, 255, 255, 32),
        ),
        ThemeKind::White => (
            Color::rgba(255, 255, 255, 135),
            Color::rgba(255, 255, 255, 192),
        ),
    };
    cv.transparent_blur(bounds, 12. * scale, fill);
    cv.stroke_rounded_rect(bounds, 12. * scale, scale, rim);
}

pub(crate) fn panel_glass(cv: &mut Canvas<'_>, bounds: Rect, radius: f32, theme: ThemeKind) {
    let mut style = glass_mode(theme).style().without_shadow();

    (style.fill_top, style.fill_bottom) = match theme {
        ThemeKind::Black => (Color::rgba(0, 0, 0, 50), Color::rgba(0, 0, 0, 70)),
        ThemeKind::White => (
            Color::rgba(241, 246, 255, 200),
            Color::rgba(222, 232, 246, 202),
        ),
    };

    style.rim_width = 1.0;

    cv.draw_glass(bounds, radius, &style);
}

pub(crate) fn glass_mode(theme: ThemeKind) -> GlassMode {
    match theme {
        ThemeKind::Black => GlassMode::Dark,
        ThemeKind::White => GlassMode::Light,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BluetoothTile {
    icon: &'static str,
    detail: &'static str,
    active: bool,
    dimmed: bool,
}

fn bluetooth_tile(state: BluetoothState) -> BluetoothTile {
    match state {
        BluetoothState::On => BluetoothTile {
            icon: assets::BLUETOOTH,
            detail: "On",
            active: true,
            dimmed: false,
        },
        BluetoothState::Off => BluetoothTile {
            icon: assets::BLUETOOTH_OFF,
            detail: "Off",
            active: false,
            dimmed: false,
        },
        BluetoothState::NoAdapter => BluetoothTile {
            icon: assets::BLUETOOTH_OFF,
            detail: "No adapter",
            active: false,
            dimmed: true,
        },
        BluetoothState::Unavailable => BluetoothTile {
            icon: assets::BLUETOOTH_OFF,
            detail: "Unavailable",
            active: false,
            dimmed: true,
        },
        BluetoothState::Unknown => BluetoothTile {
            icon: assets::BLUETOOTH_OFF,
            detail: "Checking…",
            active: false,
            dimmed: true,
        },
    }
}

fn window_control(floating: Option<bool>) -> (&'static str, &'static str, &'static str) {
    match floating {
        Some(true) => ("Floating", "Click to tile", FLOAT),
        Some(false) => ("Tiled", "Click to float", TILE),
        None => ("Window", "No focused window", TILE),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_media_card(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    theme: ThemeKind,
    media: Option<&MediaInfo>,
    artwork: Option<&super::media::MediaArtwork>,
    text: Color,
    muted: Color,
    y_offset: i32,
    scale: f32,
) {
    let card = Rect::new(
        (MEDIA_X as f32 * scale).round() as i32,
        ((MEDIA_Y + y_offset) as f32 * scale).round() as i32,
        (MEDIA_WIDTH as f32 * scale).round() as i32,
        (MEDIA_HEIGHT as f32 * scale).round() as i32,
    );

    draw_control_card(cv, theme, card, scale);

    let px = |v: i32| (v as f32 * scale).round() as i32;
    let size = px(46);
    let ax = card.x + px(12);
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
        [(title, true, 14, 32, text), (artist, false, 12, 49, muted)]
    {
        let size = px(font) as u16;
        let fitted = fit(fonts, label, bold, size, px(132));
        fonts.draw_styled(
            cv,
            card.x + px(68),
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

pub(crate) fn draw_tinted_svg(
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
    fn top_bar_settings_button_draws_the_menu_label_svg() {
        let mut pixels = vec![0; 24 * 24];
        let mut canvas = Canvas::new(&mut pixels, 24, 24);
        let mut svgs = SvgCache::default();

        draw(&mut canvas, &mut svgs, 24, 24, 1.0);

        assert!(pixels.iter().any(|pixel| *pixel != 0));
    }

    #[test]
    fn bundled_menu_label_svg_renders_visibly() {
        let icon = assets::MENU_LABEL;
        let mut svgs = SvgCache::default();
        let pixels = svgs
            .get_or_render(icon, assets::svg_data(icon), 24, 24)
            .expect("bundled settings SVG should render");

        assert!(pixels.iter().any(|pixel| pixel >> 24 != 0));
    }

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
                bluetooth: BluetoothState::On,
                floating: Some(false),
                recording: theme == ThemeKind::White,
                record_options: false,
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
        for (control, (x, y)) in controls.iter().zip([
            (90., 38.),
            (90., 90.),
            (254., 49.),
            (90., 142.),
            (213., 131.),
            (295., 131.),
        ]) {
            assert!(control(x, y));
            assert_eq!(controls.iter().filter(|hit| hit(x, y)).count(), 1);
            assert!(!control(172., y));
        }
    }
    #[test]
    fn picker_buttons_are_separate() {
        assert!(full_screen_record_at(92., 93.));
        assert!(region_record_at(252., 93.));
        assert!(cancel_record_at(172., 162.));
        assert!(cancel_record_picker_at(172., 265.));
        assert!(!region_record_at(172., 93.));
        assert!(!full_screen_record_at(172., 93.));
        assert_eq!(record_quality_at(139., 166.), Some(RecordQuality::Fast));
        assert_eq!(record_quality_at(213., 166.), Some(RecordQuality::High));
        assert_eq!(record_quality_at(287., 166.), Some(RecordQuality::Ultra));
        assert_eq!(record_fps_at(139., 198.), Some(RecordFps::Fps30));
        assert_eq!(record_fps_at(213., 198.), Some(RecordFps::Fps60));
        assert_eq!(record_fps_at(287., 198.), Some(RecordFps::Fps120));
        assert_eq!(
            record_resolution_at(139., 230.),
            Some(RecordResolution::Native)
        );
        assert_eq!(
            record_resolution_at(213., 230.),
            Some(RecordResolution::P1080)
        );
        assert_eq!(
            record_resolution_at(287., 230.),
            Some(RecordResolution::P720)
        );
    }

    #[test]
    fn setup_prompt_buttons_are_separate() {
        assert!(setup_copy_command_at(92., 106.));
        assert!(setup_recheck_at(252., 106.));
        assert!(cancel_record_at(172., 162.));
        assert!(!setup_copy_command_at(172., 106.));
        assert!(!setup_recheck_at(172., 106.));
        assert!(!setup_copy_command_at(92., 162.));
    }

    #[test]
    fn setup_prompt_renders_when_recorder_missing() {
        let (w, h) = PICKER_SIZE;
        for theme in ThemeKind::ALL {
            let mut pixels = vec![0xff777777; (w * h) as usize];
            let state = super::super::quick::State {
                record_options: true,
                recorder: None,
                ..Default::default()
            };
            draw_popup(
                &mut Canvas::new(&mut pixels, w, h),
                &mut Fonts::new(),
                &mut SvgCache::default(),
                theme,
                None,
                None,
                None,
                None,
                None,
                None,
                state,
                1.,
            );
            assert_ne!(pixels[(h * w / 2 + w / 2) as usize], 0xff777777);
        }
    }

    #[test]
    fn bluetooth_tile_reflects_each_adapter_state() {
        assert_eq!(
            bluetooth_tile(BluetoothState::On),
            BluetoothTile {
                icon: assets::BLUETOOTH,
                detail: "On",
                active: true,
                dimmed: false,
            }
        );
        assert_eq!(
            bluetooth_tile(BluetoothState::Off),
            BluetoothTile {
                icon: assets::BLUETOOTH_OFF,
                detail: "Off",
                active: false,
                dimmed: false,
            }
        );
        assert_eq!(
            bluetooth_tile(BluetoothState::NoAdapter),
            BluetoothTile {
                icon: assets::BLUETOOTH_OFF,
                detail: "No adapter",
                active: false,
                dimmed: true,
            }
        );
        assert_eq!(
            bluetooth_tile(BluetoothState::Unavailable),
            BluetoothTile {
                icon: assets::BLUETOOTH_OFF,
                detail: "Unavailable",
                active: false,
                dimmed: true,
            }
        );
        assert_eq!(
            bluetooth_tile(BluetoothState::Unknown),
            BluetoothTile {
                icon: assets::BLUETOOTH_OFF,
                detail: "Checking…",
                active: false,
                dimmed: true,
            }
        );
    }

    #[test]
    fn audio_picker_expands_size_and_maps_sink_and_source_clicks() {
        let devices = AudioDevices {
            sinks: vec![
                AudioDevice {
                    id: 59,
                    name: "Built-in Audio".into(),
                    is_default: true,
                },
                AudioDevice {
                    id: 62,
                    name: "Headphones".into(),
                    is_default: false,
                },
            ],
            sources: vec![AudioDevice {
                id: 60,
                name: "Microphone".into(),
                is_default: true,
            }],
        };

        assert_eq!(
            popup_size_with_audio(false, false, Some(&devices)),
            popup_size(false)
        );
        let (w, h) = popup_size_with_audio(false, true, Some(&devices));
        assert!(h > popup_size(false).1);

        let mut pixels = vec![0; (w * h) as usize];
        draw_popup_with_audio(
            &mut Canvas::new(&mut pixels, w, h),
            &mut Fonts::new(),
            &mut SvgCache::default(),
            ThemeKind::Black,
            None,
            Some(true),
            Some(50),
            Some(&AudioState {
                volume_percent: 42,
                muted: false,
            }),
            Some(&devices),
            true,
            None,
            None,
            super::super::quick::State::default(),
            1.0,
        );

        assert!(audio_picker_toggle_at(150.0, (SOUND_Y + 16) as f64));
        assert!(!audio_picker_toggle_at(150.0, (SOUND_Y + 46) as f64));

        let sink1_y = (SOUND_Y + DISPLAY_HEIGHT + 10 + AUDIO_SECTION_H + 10) as f64;
        let sink2_y = sink1_y + AUDIO_ROW_H as f64;
        let source1_y = sink2_y + AUDIO_ROW_H as f64 + 6.0 + AUDIO_SECTION_H as f64;
        assert_eq!(
            audio_device_at(100.0, sink1_y, true, Some(&devices)),
            Some(59)
        );
        assert_eq!(
            audio_device_at(100.0, sink2_y, true, Some(&devices)),
            Some(62)
        );
        assert_eq!(
            audio_device_at(100.0, source1_y, true, Some(&devices)),
            Some(60)
        );
        assert_eq!(audio_device_at(100.0, sink1_y, false, Some(&devices)), None);
    }

    #[test]
    fn bluetooth_icons_render_non_empty_pixels() {
        let mut svgs = SvgCache::default();
        for icon in [assets::BLUETOOTH, assets::BLUETOOTH_OFF] {
            let pixels = svgs
                .get_or_render(icon, assets::svg_data(icon), 18, 18)
                .expect("bluetooth icon should render");
            assert!(
                pixels.iter().any(|&pixel| ((pixel >> 24) & 0xFF) != 0),
                "bluetooth icon should have visible pixels: {icon}"
            );
        }
    }

    #[test]
    fn bluetooth_unavailable_states_render_distinctly_from_off() {
        let (w, h) = popup_size(false);
        let render = |bluetooth: BluetoothState| {
            let mut pixels = vec![0xff202020; (w * h) as usize];
            let state = super::super::quick::State {
                bluetooth,
                ..Default::default()
            };
            draw_popup(
                &mut Canvas::new(&mut pixels, w, h),
                &mut Fonts::new(),
                &mut SvgCache::default(),
                ThemeKind::Black,
                None,
                None,
                None,
                None,
                None,
                None,
                state,
                1.0,
            );
            pixels
        };

        let off = render(BluetoothState::Off);
        let no_adapter = render(BluetoothState::NoAdapter);
        let unavailable = render(BluetoothState::Unavailable);
        assert_ne!(off, no_adapter);
        assert_ne!(off, unavailable);
        assert_ne!(no_adapter, unavailable);
    }

    #[test]
    fn window_tile_text_reflects_the_current_layout_and_action() {
        assert_eq!(
            window_control(Some(false)),
            ("Tiled", "Click to float", TILE)
        );
        assert_eq!(
            window_control(Some(true)),
            ("Floating", "Click to tile", FLOAT)
        );
        assert_eq!(window_control(None), ("Window", "No focused window", TILE));
    }

    #[test]
    fn wifi_toggle_hit_area_matches_the_control_tile() {
        assert!(wifi_toggle_at(16.0, 16.0));
        assert!(wifi_toggle_at(167.0, 63.0));
        assert!(!wifi_toggle_at(11.0, 10.0));
        assert!(!wifi_toggle_at(168.0, 63.0));
        assert!(!wifi_toggle_at(16.0, 64.0));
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
            media_control_at(234.0, 365.0, 1.0),
            Some(MediaControl::Previous)
        );
        assert_eq!(
            media_control_at(272.0, 365.0, 1.0),
            Some(MediaControl::PlayPause)
        );
        assert_eq!(
            media_control_at(310.0, 365.0, 1.0),
            Some(MediaControl::Next)
        );
        assert_eq!(media_control_at(272.0, 335.0, 1.0), None);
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

        assert_eq!(popup_size(true), (344, 412));
        assert_eq!(popup_size(false), (344, 332));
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
            0,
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
            media_control_at(234.0, 365.0, 1.5),
            Some(MediaControl::Previous)
        );
        assert_eq!(
            media_control_at(272.0, 365.0, 1.5),
            Some(MediaControl::PlayPause)
        );
        assert_eq!(
            media_control_at(310.0, 365.0, 1.5),
            Some(MediaControl::Next)
        );
    }
}
