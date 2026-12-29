use ferron_themes::{ThemeKind, assets};
use ferron_ui::{
    font::Fonts,
    gfx::{Canvas, Color, Rect, SvgCache},
};
use zeroize::{Zeroize, Zeroizing};

use crate::{
    bar::components::{
        settings::{draw_tinted_svg, panel_glass},
        wifi::WifiInfo,
    },
    clients::wifi::WifiNetwork,
};

pub const WIDTH: i32 = 300;
const OUTER_PAD: i32 = 4;
const INNER_PAD_X: i32 = 14;
const HEADER_H: i32 = 44;
const SECTION_H: i32 = 24;
const ROW_H: i32 = 40;
const OTHER_HEADER_H: i32 = 36;
const FOOTER_H: i32 = 40;
const STATUS_H: i32 = 34;
const PROMPT_H: i32 = 104;
const MAX_KNOWN: usize = 3;
const MAX_OTHER: usize = 5;
const MAX_PASSWORD_LEN: usize = 128;

const LOCK_SVG: &str = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><rect x="5" y="11" width="14" height="10" rx="2" fill="black"/><path d="M8 11V8a4 4 0 0 1 8 0v3" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;
const CHEVRON_RIGHT: &str = r#"<svg viewBox="0 0 12 12" xmlns="http://www.w3.org/2000/svg"><path d="M4.5 2.5 8 6l-3.5 3.5" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
const CHEVRON_DOWN: &str = r#"<svg viewBox="0 0 12 12" xmlns="http://www.w3.org/2000/svg"><path d="M2.5 4.5 6 8l3.5-3.5" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    ToggleWifi,
    Disconnect {
        ssid: String,
        uuid: Option<String>,
    },
    Network {
        ssid: String,
        uuid: Option<String>,
        is_saved: bool,
        requires_password: bool,
    },
    ToggleOther,
    SubmitPassword,
    CancelPassword,
    OpenSettings,
}

pub struct PasswordPrompt {
    pub ssid: String,
    pub password: Zeroizing<String>,
    pub error: Option<String>,
}

impl PasswordPrompt {
    pub fn new(ssid: String) -> Self {
        Self {
            ssid,
            password: Zeroizing::new(String::new()),
            error: None,
        }
    }
}

impl Drop for PasswordPrompt {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

#[derive(Default)]
pub struct WifiMenuState {
    pub other_expanded: bool,
    pub prompt: Option<PasswordPrompt>,
    pub busy: Option<String>,
    pub status_message: Option<String>,
    hits: Vec<(Rect, Hit)>,
}

impl WifiMenuState {
    pub fn reset(&mut self) {
        self.prompt = None;
        self.status_message = None;
        self.hits.clear();
    }

    pub fn hit_at(&self, x: f64, y: f64) -> Option<Hit> {
        let (x, y) = (x as i32, y as i32);
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
            .map(|(_, hit)| hit.clone())
    }

    pub fn push_password_char(&mut self, text: &str) -> bool {
        let Some(prompt) = self.prompt.as_mut() else {
            return false;
        };
        if text.is_empty()
            || text.chars().any(char::is_control)
            || prompt.password.len() + text.len() > MAX_PASSWORD_LEN
        {
            return false;
        }
        prompt.password.push_str(text);
        prompt.error = None;
        true
    }

    pub fn pop_password_char(&mut self) -> bool {
        let Some(prompt) = self.prompt.as_mut() else {
            return false;
        };
        let popped = prompt.password.pop().is_some();
        if popped {
            prompt.error = None;
        }
        popped
    }

    pub fn clear_password(&mut self) {
        if let Some(prompt) = self.prompt.as_mut() {
            prompt.password.zeroize();
        }
    }
}

#[derive(Clone, Debug)]
struct MenuRow {
    ssid: String,
    uuid: Option<String>,
    strength: u8,
    connected: bool,
    is_saved: bool,
    requires_password: bool,
}

fn partition_networks(wifi: Option<&WifiInfo>) -> (Vec<MenuRow>, Vec<MenuRow>) {
    let Some(info) = wifi.filter(|w| w.enabled) else {
        return (Vec::new(), Vec::new());
    };

    let mut seen: Vec<MenuRow> = Vec::new();
    let connected_ssid = info.connected.as_ref().map(|c| c.ssid.as_str());

    if let Some(connected) = &info.connected {
        let matching = info.networks.iter().find(|n| n.ssid == connected.ssid);
        seen.push(MenuRow {
            ssid: connected.ssid.clone(),
            uuid: matching.and_then(|n| n.uuid.clone()),
            strength: connected.strength,
            connected: true,
            is_saved: true,
            requires_password: matching.is_some_and(|n| n.requires_password),
        });
    }

    let mut sorted: Vec<&WifiNetwork> = info
        .networks
        .iter()
        .filter(|n| !n.ssid.is_empty() && connected_ssid != Some(n.ssid.as_str()))
        .collect();
    sorted.sort_by(|a, b| b.strength.cmp(&a.strength));

    for network in sorted {
        if seen.iter().any(|row| row.ssid == network.ssid) {
            continue;
        }
        seen.push(MenuRow {
            ssid: network.ssid.clone(),
            uuid: network.uuid.clone(),
            strength: network.strength,
            connected: false,
            is_saved: network.is_saved,
            requires_password: network.requires_password,
        });
    }

    let mut known = Vec::new();
    let mut other = Vec::new();
    for row in seen {
        if row.connected || row.is_saved {
            known.push(row);
        } else {
            other.push(row);
        }
    }
    (known, other)
}

pub fn signal_icon(strength: u8) -> &'static str {
    match strength {
        75..=100 => assets::WIFI_FULL,
        50..=74 => assets::WIFI_HALF,
        25..=49 => assets::WIFI_LOW,
        _ => assets::WIFI_QUARTER,
    }
}

pub fn popup_size(
    wifi: Option<&WifiInfo>,
    enabled_override: Option<bool>,
    state: &WifiMenuState,
) -> (i32, i32) {
    let wifi_on = enabled_override.unwrap_or_else(|| wifi.is_some_and(|w| w.enabled));
    let mut h = OUTER_PAD * 2 + HEADER_H + 1;

    if let Some(_prompt) = &state.prompt {
        h += PROMPT_H + 1;
    } else if !wifi_on {
        h += STATUS_H + 1;
    } else {
        let (known, other) = partition_networks(wifi);
        let known_count = known.len().min(MAX_KNOWN);
        if known_count > 0 {
            h += SECTION_H + known_count as i32 * ROW_H + 6 + 1;
        }
        if !other.is_empty() {
            h += OTHER_HEADER_H;
            if state.other_expanded {
                h += other.len().min(MAX_OTHER) as i32 * ROW_H + 4;
            }
            h += 1;
        } else if known_count == 0 {
            h += STATUS_H + 1;
        }
        if state.status_message.is_some() || state.busy.is_some() {
            h += 24;
        }
    }

    h += FOOTER_H;
    (WIDTH, h)
}

fn fit(fonts: &mut Fonts, label: &str, bold: bool, size: u16, width: i32) -> String {
    let mut s: String = label
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(96)
        .collect();
    if fonts.measure_styled(bold, size, &s).0 > width {
        let room = (width - fonts.measure_styled(bold, size, "…").0).max(0);
        while !s.is_empty() && fonts.measure_styled(bold, size, &s).0 > room {
            s.pop();
        }
        s.truncate(s.trim_end().len());
        s.push('…');
    }
    s
}

#[allow(clippy::too_many_arguments)]
pub fn draw_popup(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    theme: ThemeKind,
    wifi: Option<&WifiInfo>,
    enabled_override: Option<bool>,
    state: &mut WifiMenuState,
    scale: f32,
) {
    state.hits.clear();
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let dark = theme == ThemeKind::Black;

    let text = if dark {
        Color::WHITE
    } else {
        Color::rgb(24, 27, 33)
    };
    let muted = if dark {
        Color::rgba(255, 255, 255, 165)
    } else {
        Color::rgba(24, 27, 33, 145)
    };
    let divider = if dark {
        Color::rgba(255, 255, 255, 36)
    } else {
        Color::rgba(24, 27, 33, 28)
    };
    let circle_off = if dark {
        Color::rgba(255, 255, 255, 30)
    } else {
        Color::rgba(24, 27, 33, 22)
    };
    let blue = Color::rgb(35, 126, 250);
    let red = Color::rgb(233, 55, 77);

    let pad = px(OUTER_PAD);
    let card = Rect::new(pad, pad, (cv.w - 2 * pad).max(1), (cv.h - 2 * pad).max(1));
    panel_glass(cv, card, 14.0 * scale, theme);

    let wifi_on = enabled_override.unwrap_or_else(|| wifi.is_some_and(|w| w.enabled));
    let left_x = card.x + px(INNER_PAD_X);
    let right_x = card.x + card.w - px(INNER_PAD_X);
    let mut y = card.y;

    // Header: Wi-Fi + pill toggle switch
    let header_title_px = px(14).clamp(10, 48) as u16;
    fonts.draw_styled(cv, left_x, y + px(27), true, header_title_px, text, "Wi-Fi");

    let sw_w = px(38);
    let sw_h = px(22);
    let sw_x = right_x - sw_w;
    let sw_y = y + (px(HEADER_H) - sw_h) / 2;
    let sw_bg = if wifi_on { blue } else { circle_off };
    cv.fill_rounded_rect(Rect::new(sw_x, sw_y, sw_w, sw_h), sw_h as f32 / 2.0, sw_bg);
    let knob = px(18);
    let knob_x = if wifi_on {
        sw_x + sw_w - knob - px(2)
    } else {
        sw_x + px(2)
    };
    cv.fill_rounded_rect(
        Rect::new(knob_x, sw_y + px(2), knob, knob),
        knob as f32 / 2.0,
        Color::WHITE,
    );
    state.hits.push((
        Rect::new(OUTER_PAD + WIDTH - 64, OUTER_PAD, 64, HEADER_H),
        Hit::ToggleWifi,
    ));

    y += px(HEADER_H);
    cv.fill_rect(
        Rect::new(left_x, y, card.w - px(INNER_PAD_X * 2), 1),
        divider,
    );
    y += 1;

    let mut logical_y = OUTER_PAD + HEADER_H + 1;

    if let Some(prompt) = &state.prompt {
        let label_px = px(12).clamp(9, 40) as u16;
        let title = fit(
            fonts,
            &format!("Password for {}", prompt.ssid),
            true,
            px(13).clamp(9, 40) as u16,
            card.w - px(INNER_PAD_X * 2),
        );
        fonts.draw_styled(
            cv,
            left_x,
            y + px(22),
            true,
            px(13).clamp(9, 40) as u16,
            text,
            &title,
        );

        let field = Rect::new(left_x, y + px(32), card.w - px(INNER_PAD_X * 2), px(28));
        cv.fill_rounded_rect(
            field,
            7.0 * scale,
            if dark {
                Color::rgba(255, 255, 255, 22)
            } else {
                Color::rgba(255, 255, 255, 190)
            },
        );
        cv.stroke_rounded_rect(field, 7.0 * scale, scale, divider);
        let masked = if prompt.password.is_empty() {
            "Enter password".to_owned()
        } else {
            "•".repeat(prompt.password.chars().count().min(28))
        };
        fonts.draw(
            cv,
            field.x + px(8),
            field.y + px(18),
            label_px,
            if prompt.password.is_empty() {
                muted
            } else {
                text
            },
            &masked,
        );

        if let Some(error) = &prompt.error {
            let err_text = fit(fonts, error, false, px(11).clamp(8, 36) as u16, field.w);
            fonts.draw(
                cv,
                left_x,
                y + px(73),
                px(11).clamp(8, 36) as u16,
                red,
                &err_text,
            );
        }

        let btn_w = px(74);
        let btn_h = px(26);
        let btn_y = y + px(PROMPT_H - 34);
        let cancel_x = right_x - btn_w * 2 - px(8);
        let connect_x = right_x - btn_w;

        cv.fill_rounded_rect(
            Rect::new(cancel_x, btn_y, btn_w, btn_h),
            7.0 * scale,
            circle_off,
        );
        let cancel_tw = fonts.measure(label_px, "Cancel").0;
        fonts.draw(
            cv,
            cancel_x + (btn_w - cancel_tw) / 2,
            btn_y + px(17),
            label_px,
            text,
            "Cancel",
        );

        cv.fill_rounded_rect(Rect::new(connect_x, btn_y, btn_w, btn_h), 7.0 * scale, blue);
        let conn_tw = fonts.measure_styled(true, label_px, "Connect").0;
        fonts.draw_styled(
            cv,
            connect_x + (btn_w - conn_tw) / 2,
            btn_y + px(17),
            true,
            label_px,
            Color::WHITE,
            "Connect",
        );

        let logical_btn_y = logical_y + PROMPT_H - 34;
        let logical_cancel_x = WIDTH - OUTER_PAD - INNER_PAD_X - 74 * 2 - 8;
        let logical_connect_x = WIDTH - OUTER_PAD - INNER_PAD_X - 74;
        state.hits.push((
            Rect::new(logical_cancel_x, logical_btn_y, 74, 26),
            Hit::CancelPassword,
        ));
        state.hits.push((
            Rect::new(logical_connect_x, logical_btn_y, 74, 26),
            Hit::SubmitPassword,
        ));

        y += px(PROMPT_H);
        cv.fill_rect(
            Rect::new(left_x, y, card.w - px(INNER_PAD_X * 2), 1),
            divider,
        );
        y += 1;
    } else if !wifi_on {
        fonts.draw(
            cv,
            left_x,
            y + px(22),
            px(13).clamp(9, 40) as u16,
            muted,
            "Wi-Fi is turned off",
        );
        y += px(STATUS_H);
        cv.fill_rect(
            Rect::new(left_x, y, card.w - px(INNER_PAD_X * 2), 1),
            divider,
        );
        y += 1;
    } else {
        let (known, other) = partition_networks(wifi);
        let section_px = px(11).clamp(8, 36) as u16;
        let row_px = px(13).clamp(9, 40) as u16;

        let known_slice = &known[..known.len().min(MAX_KNOWN)];
        if !known_slice.is_empty() {
            let heading = if known_slice.len() == 1 {
                "Known Network"
            } else {
                "Known Networks"
            };
            fonts.draw_styled(cv, left_x, y + px(17), true, section_px, muted, heading);
            y += px(SECTION_H);
            logical_y += SECTION_H;

            for row in known_slice {
                draw_network_row(
                    cv, fonts, svgs, left_x, right_x, y, row, text, muted, blue, circle_off,
                    row_px, scale,
                );
                let hit = if row.connected {
                    Hit::Disconnect {
                        ssid: row.ssid.clone(),
                        uuid: row.uuid.clone(),
                    }
                } else {
                    Hit::Network {
                        ssid: row.ssid.clone(),
                        uuid: row.uuid.clone(),
                        is_saved: row.is_saved,
                        requires_password: row.requires_password,
                    }
                };
                state.hits.push((
                    Rect::new(OUTER_PAD, logical_y, WIDTH - OUTER_PAD * 2, ROW_H),
                    hit,
                ));
                y += px(ROW_H);
                logical_y += ROW_H;
            }
            y += px(6);
            logical_y += 6;
            cv.fill_rect(
                Rect::new(left_x, y, card.w - px(INNER_PAD_X * 2), 1),
                divider,
            );
            y += 1;
            logical_y += 1;
        }

        if !other.is_empty() {
            fonts.draw_styled(
                cv,
                left_x,
                y + px(22),
                true,
                px(13).clamp(9, 40) as u16,
                muted,
                "Other Networks",
            );
            let chevron = if state.other_expanded {
                CHEVRON_DOWN
            } else {
                CHEVRON_RIGHT
            };
            draw_tinted_svg(
                cv,
                svgs,
                chevron,
                right_x - px(12),
                y + px(12),
                px(12),
                muted,
            );
            state.hits.push((
                Rect::new(OUTER_PAD, logical_y, WIDTH - OUTER_PAD * 2, OTHER_HEADER_H),
                Hit::ToggleOther,
            ));
            y += px(OTHER_HEADER_H);
            logical_y += OTHER_HEADER_H;

            if state.other_expanded {
                for row in other.iter().take(MAX_OTHER) {
                    draw_network_row(
                        cv, fonts, svgs, left_x, right_x, y, row, text, muted, blue, circle_off,
                        row_px, scale,
                    );
                    state.hits.push((
                        Rect::new(OUTER_PAD, logical_y, WIDTH - OUTER_PAD * 2, ROW_H),
                        Hit::Network {
                            ssid: row.ssid.clone(),
                            uuid: row.uuid.clone(),
                            is_saved: row.is_saved,
                            requires_password: row.requires_password,
                        },
                    ));
                    y += px(ROW_H);
                    logical_y += ROW_H;
                }
                y += px(4);
            }
            cv.fill_rect(
                Rect::new(left_x, y, card.w - px(INNER_PAD_X * 2), 1),
                divider,
            );
            y += 1;
        } else if known_slice.is_empty() {
            fonts.draw(
                cv,
                left_x,
                y + px(22),
                px(13).clamp(9, 40) as u16,
                muted,
                "No networks found",
            );
            y += px(STATUS_H);
            cv.fill_rect(
                Rect::new(left_x, y, card.w - px(INNER_PAD_X * 2), 1),
                divider,
            );
            y += 1;
        }

        if let Some(msg) = state.busy.as_deref().or(state.status_message.as_deref()) {
            let line = fit(
                fonts,
                msg,
                false,
                px(11).clamp(8, 36) as u16,
                card.w - px(INNER_PAD_X * 2),
            );
            fonts.draw(
                cv,
                left_x,
                y + px(16),
                px(11).clamp(8, 36) as u16,
                muted,
                &line,
            );
            y += px(24);
        }
    }

    // Footer: Wi-Fi Settings...
    let footer_logical_y = (cv.h as f32 / scale.max(1.0)).round() as i32 - OUTER_PAD - FOOTER_H;
    fonts.draw(
        cv,
        left_x,
        y + px(24),
        px(13).clamp(9, 40) as u16,
        text,
        "Wi-Fi Settings…",
    );
    state.hits.push((
        Rect::new(OUTER_PAD, footer_logical_y, WIDTH - OUTER_PAD * 2, FOOTER_H),
        Hit::OpenSettings,
    ));
}

#[allow(clippy::too_many_arguments)]
fn draw_network_row(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    left_x: i32,
    right_x: i32,
    y: i32,
    row: &MenuRow,
    text: Color,
    muted: Color,
    blue: Color,
    circle_off: Color,
    font_px: u16,
    scale: f32,
) {
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let circle_sz = px(28);
    let cy = y + px(ROW_H) / 2;
    cv.fill_rounded_rect(
        Rect::new(left_x, cy - circle_sz / 2, circle_sz, circle_sz),
        circle_sz as f32 / 2.0,
        if row.connected { blue } else { circle_off },
    );
    let icon = signal_icon(row.strength);
    let icon_sz = px(15);
    let icon_color = if row.connected { Color::WHITE } else { text };
    draw_tinted_svg(
        cv,
        svgs,
        icon,
        left_x + (circle_sz - icon_sz) / 2,
        cy - icon_sz / 2,
        icon_sz,
        icon_color,
    );

    let lock_reserve = if row.requires_password { px(22) } else { 0 };
    let name_x = left_x + circle_sz + px(10);
    let max_name_w = (right_x - name_x - lock_reserve - px(6)).max(40);
    let label = fit(fonts, &row.ssid, row.connected, font_px, max_name_w);
    fonts.draw_styled(cv, name_x, cy + px(5), row.connected, font_px, text, &label);

    if row.requires_password {
        let lock_sz = px(14);
        draw_tinted_svg(
            cv,
            svgs,
            LOCK_SVG,
            right_x - lock_sz,
            cy - lock_sz / 2,
            lock_sz,
            muted,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clients::wifi::ConnectedNetwork;

    fn sample_wifi() -> WifiInfo {
        WifiInfo {
            enabled: true,
            connected: Some(ConnectedNetwork {
                ssid: "HomeNet".into(),
                interface: "wlan0".into(),
                bssid: String::new(),
                strength: 85,
                ip4_address: String::new(),
                ip6_address: String::new(),
                password: String::new(),
                qr_payload: String::new(),
            }),
            networks: vec![
                WifiNetwork {
                    uuid: Some("uuid-home".into()),
                    ssid: "HomeNet".into(),
                    strength: 85,
                    is_saved: true,
                    requires_password: true,
                },
                WifiNetwork {
                    uuid: None,
                    ssid: "CafeGuest".into(),
                    strength: 62,
                    is_saved: false,
                    requires_password: false,
                },
                WifiNetwork {
                    uuid: None,
                    ssid: "Neighbor5G".into(),
                    strength: 40,
                    is_saved: false,
                    requires_password: true,
                },
            ],
        }
    }

    #[test]
    fn partitions_connected_and_other_networks_without_duplicates() {
        let wifi = sample_wifi();
        let (known, other) = partition_networks(Some(&wifi));
        assert_eq!(known.len(), 1);
        assert_eq!(known[0].ssid, "HomeNet");
        assert!(known[0].connected);
        assert_eq!(known[0].uuid.as_deref(), Some("uuid-home"));
        assert_eq!(other.len(), 2);
        assert_eq!(other[0].ssid, "CafeGuest");
        assert_eq!(other[1].ssid, "Neighbor5G");
    }

    #[test]
    fn draws_dropdown_and_records_clickable_hits() {
        let wifi = sample_wifi();
        let mut state = WifiMenuState::default();
        let (w, h) = popup_size(Some(&wifi), None, &state);
        let mut pixels = vec![0; (w * h) as usize];
        draw_popup(
            &mut Canvas::new(&mut pixels, w, h),
            &mut Fonts::new(),
            &mut SvgCache::default(),
            ThemeKind::Black,
            Some(&wifi),
            None,
            &mut state,
            1.0,
        );

        assert!(pixels.iter().any(|&p| p != 0));
        assert!(matches!(
            state.hit_at((WIDTH - 30) as f64, 24.0),
            Some(Hit::ToggleWifi)
        ));
        assert!(matches!(
            state.hit_at(100.0, (h - 20) as f64),
            Some(Hit::OpenSettings)
        ));
        assert!(
            state
                .hits
                .iter()
                .any(|(_, h)| matches!(h, Hit::Disconnect { ssid, .. } if ssid == "HomeNet"))
        );
        assert!(
            state
                .hits
                .iter()
                .any(|(_, h)| matches!(h, Hit::ToggleOther))
        );
    }
}
