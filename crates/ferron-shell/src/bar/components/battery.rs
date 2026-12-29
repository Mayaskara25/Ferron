use std::time::Duration;

use crate::clients::battery::BatteryClient;
use calloop::channel::Sender;
use ferron_services::services::battery::model::{BatteryInfo, BatteryState};
use ferron_themes::ThemeKind;
use ferron_themes::assets;
use ferron_ui::font::Fonts;
use ferron_ui::gfx::Rect;
use ferron_ui::gfx::{Canvas, Color, SvgCache};
use ferron_ui::white_blur;

use crate::bar::components::utils::black_blur;

const REFRESH_INTERVAL: Duration = Duration::from_secs(5);
const RECONNECT_INTERVAL: Duration = Duration::from_secs(5);

// Compare bands, not exact samples: polling can skip a percentage point.
fn alert(
    previous: Option<&BatteryInfo>,
    info: &BatteryInfo,
) -> Option<(&'static str, &'static str)> {
    if !info.present || !(0.0..=100.0).contains(&info.percentage) {
        return None;
    }
    let prev = previous.filter(|p| p.present);
    match info.state {
        BatteryState::Discharging
            if info.percentage <= 20.0
                && prev.is_none_or(|p| {
                    p.percentage > 20.0 || p.state != BatteryState::Discharging
                }) =>
        {
            Some(("battery-low", "Low battery"))
        }
        BatteryState::Charging
            if info.percentage >= 80.0
                && prev.map_or(info.percentage < 81.0, |p| p.percentage < 80.0) =>
        {
            Some(("battery-good-charging", "Battery reached 80%"))
        }
        _ => None,
    }
}

fn notify_threshold(previous: Option<&BatteryInfo>, info: &BatteryInfo) {
    let Some((icon, title)) = alert(previous, info) else {
        return;
    };
    let message = if info.state == BatteryState::Charging {
        format!(
            "Charging · {:.0}% full. You can unplug the charger.",
            info.percentage
        )
    } else {
        format!("{:.0}% remaining. Connect your charger.", info.percentage)
    };
    tokio::task::spawn_blocking(move || {
        let _ = std::process::Command::new("notify-send")
            .args(["-a", "Ferron", "-i", icon, title, &message])
            .status();
    });
}

pub async fn battery_service(tx: Sender<Option<BatteryInfo>>) {
    let mut last: Option<BatteryInfo> = None;

    loop {
        let client = match BatteryClient::connect().await {
            Ok(client) => client,
            Err(error) => {
                eprintln!("Ferron battery: connection failed: {error}");
                tokio::time::sleep(RECONNECT_INTERVAL).await;
                continue;
            }
        };
        loop {
            match client.get_battery().await {
                Ok(info) => {
                    if last.as_ref() != Some(&info) {
                        notify_threshold(last.as_ref(), &info);
                        last = Some(info.clone());

                        if tx.send(Some(info)).is_err() {
                            return;
                        }
                    }
                }

                Err(error) => {
                    eprintln!("Ferron battery: read failed: {error}");
                    tokio::time::sleep(RECONNECT_INTERVAL).await;
                    break;
                }
            }

            tokio::time::sleep(REFRESH_INTERVAL).await;
        }
    }
}

fn battery_level_icon(percentage: f64) -> &'static str {
    if percentage >= 90.0 {
        assets::BATTERY_FULL
    } else if percentage >= 70.0 {
        assets::BATTERY_75
    } else if percentage >= 30.0 {
        assets::BATTERY_HALF
    } else if percentage >= 15.0 {
        assets::BATTERY_LOW
    } else {
        assets::BATTERY_EMPTY
    }
}

fn battery_icons(info: Option<&BatteryInfo>) -> (&'static str, Option<&'static str>) {
    match info {
        Some(info) if info.present => (
            battery_level_icon(info.percentage),
            matches!(info.state, BatteryState::Charging).then_some(assets::BATTERY_CHARGING),
        ),
        _ => (assets::BATTERY_EMPTY, None),
    }
}

/// Whether the machine is known to have no battery, as opposed to not known yet.
fn is_absent(info: Option<&BatteryInfo>) -> bool {
    info.is_some_and(|info| !info.present)
}

pub fn icon_size(scale: f32) -> i32 {
    (26.0 * scale).round().max(1.0) as i32
}

/// Width of the battery item, or 0 if there is no battery to show.
pub fn content_width(fonts: &mut Fonts, info: Option<&BatteryInfo>, scale: f32) -> i32 {
    if is_absent(info) {
        return 0;
    }

    let percentage = match info {
        Some(info) if info.present => format!("{:.0}%", info.percentage),
        _ => "--".to_string(),
    };
    let icon_sz = icon_size(scale);
    let gap = (5.0 * scale).round() as i32;
    let font_px = (14.0 * scale).round().clamp(8.0, 256.0) as u16;
    let (text_w, _) = fonts.measure(font_px, &percentage);
    icon_sz + gap + text_w
}

pub fn draw(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    svgs: &mut SvgCache,
    info: Option<&BatteryInfo>,
    right_x: i32,
    bar_h: i32,
    scale: f32,
) {
    if is_absent(info) {
        return;
    }

    let (icon, charging_icon, percentage) = match info {
        Some(info) if info.present => {
            let (icon, charging_icon) = battery_icons(Some(info));
            (icon, charging_icon, format!("{:.0}%", info.percentage))
        }
        _ => (assets::BATTERY_EMPTY, None, "--".to_string()),
    };

    let icon_sz = icon_size(scale);
    let gap = (5.0 * scale).round() as i32;
    let font_px = (14.0 * scale).round().clamp(8.0, 256.0) as u16;

    let (text_w, _) = fonts.measure(font_px, &percentage);
    let total_w = icon_sz + gap + text_w;
    let start_x = right_x - total_w;

    let icon_y = (bar_h - icon_sz) / 2;
    if let Some(pixels) =
        svgs.get_or_render(icon, assets::svg_data(icon), icon_sz as u32, icon_sz as u32)
    {
        cv.blit_premul(start_x, icon_y, icon_sz, icon_sz, pixels);
    }
    if let Some(charging_icon) = charging_icon {
        if let Some(pixels) = svgs.get_or_render(
            charging_icon,
            assets::svg_data(charging_icon),
            icon_sz as u32,
            icon_sz as u32,
        ) {
            cv.blit_premul(start_x, icon_y, icon_sz, icon_sz, pixels);
        }
    }

    let cap_h = fonts.cap_height(font_px);
    let baseline_y = ((bar_h as f32 + cap_h) * 0.5).round() as i32;
    fonts.draw(
        cv,
        start_x + icon_sz + gap,
        baseline_y,
        font_px,
        Color::WHITE,
        &percentage,
    );
}

const STATUS_OUTER_PAD: f32 = 4.0;

pub fn status_popup_size() -> (i32, i32) {
    (272, 140)
}

pub fn status_popup_top_margin() -> i32 {
    0
}

const SETTINGS_Y: i32 = 100;

pub fn settings_at(x: f64, y: f64) -> bool {
    let (w, h) = status_popup_size();
    (9.0..(w - 9) as f64).contains(&x) && (SETTINGS_Y as f64..(h - 9) as f64).contains(&y)
}

pub fn draw_status(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    info: Option<&BatteryInfo>,
    scale: f32,
    theme: ThemeKind,
    hovered: bool,
) {
    let px = |n: i32| (n as f32 * scale).round() as i32;
    let pad = (STATUS_OUTER_PAD * scale).round() as i32;
    let card = Rect::new(pad, pad, cv.w - pad * 2, cv.h - pad * 2);
    let (text, muted, line, accent) = match theme {
        ThemeKind::Black => {
            black_blur(cv, card, 15.0 * scale);
            (
                Color::WHITE,
                Color::rgba(255, 255, 255, 188),
                Color::rgba(255, 255, 255, 46),
                Color::rgb(62, 211, 105),
            )
        }
        ThemeKind::White => {
            white_blur(cv, card, 15.0 * scale);
            (
                Color::rgb(24, 27, 33),
                Color::rgba(24, 27, 33, 175),
                Color::rgba(24, 27, 33, 38),
                Color::rgb(28, 163, 80),
            )
        }
    };
    let left = px(19);
    let width = cv.w - 2 * left;
    let (percentage, status, detail) = battery_status_lines(info);
    let title = px(14) as u16;
    let body = px(13) as u16;
    let percent_width = fonts.measure_styled(true, title, &percentage).0;
    fonts.draw_styled(cv, left, px(29), true, title, text, "Battery");
    fonts.draw_styled(
        cv,
        left + width - percent_width,
        px(29),
        true,
        title,
        text,
        &percentage,
    );

    let track = Rect::new(left, px(40), width, px(6));
    cv.fill_rounded_rect(track, 3.0 * scale, line);
    if let Some(data) = info.filter(|data| data.present) {
        let fill = (width as f64 * data.percentage.clamp(0., 100.) / 100.).round() as i32;
        let low = data.percentage <= 20.
            && matches!(data.state, BatteryState::Discharging | BatteryState::Empty);
        if fill > 0 {
            cv.fill_rounded_rect(
                Rect::new(left, track.y, fill, track.h),
                3.0 * scale,
                if low { Color::rgb(248, 72, 68) } else { accent },
            );
        }
    }
    let source = match info.map(|data| &data.state) {
        Some(BatteryState::Discharging | BatteryState::PendingDischarge) => "Power Source: Battery",
        Some(BatteryState::Charging | BatteryState::PendingCharge) => "Power Adapter · Charging",
        _ => status,
    };
    fonts.draw(cv, left, px(65), body, text, source);
    fonts.draw(cv, left, px(84), body, muted, &detail);
    cv.fill_rect(Rect::new(left, px(95), width, px(1)), line);
    if hovered {
        cv.fill_rounded_rect(
            Rect::new(
                px(9),
                px(SETTINGS_Y),
                cv.w - 2 * px(9),
                cv.h - px(9 + SETTINGS_Y),
            ),
            8. * scale,
            Color::rgb(40, 118, 236),
        );
    }
    fonts.draw(
        cv,
        left,
        px(120),
        body,
        if hovered { Color::WHITE } else { text },
        "Battery Settings…",
    );
}

pub fn battery_status_lines(info: Option<&BatteryInfo>) -> (String, &'static str, String) {
    match info.filter(|info| info.present) {
        Some(info) => {
            let status = match info.state {
                BatteryState::Charging | BatteryState::PendingCharge => "Charging",
                BatteryState::Discharging | BatteryState::PendingDischarge => "On battery",
                BatteryState::Empty => "Empty",
                BatteryState::FullyCharged => "Fully charged",
                BatteryState::Unknown => "Status unavailable",
            };

            let detail = match info.state {
                BatteryState::Charging | BatteryState::PendingCharge if info.time_to_full > 0 => {
                    format!("Time to full · {}", format_duration(info.time_to_full))
                }
                BatteryState::Discharging | BatteryState::PendingDischarge
                    if info.time_to_empty > 0 =>
                {
                    format!("Time remaining · {}", format_duration(info.time_to_empty))
                }
                _ => format!("Capacity · {:.0}%", info.capacity),
            };

            (format!("{:.0}%", info.percentage), status, detail)
        }
        None => (
            "--".to_string(),
            "No battery detected",
            "Battery information unavailable".to_string(),
        ),
    }
}

fn format_duration(seconds: i64) -> String {
    let minutes = (seconds.max(0) + 59) / 60;

    if minutes >= 60 {
        format!("{}h {:02}m", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charge_notifications_follow_direction_and_thresholds() {
        let sample = |percentage, state| BatteryInfo {
            present: true,
            percentage,
            state,
            ..Default::default()
        };
        let discharge = |p| sample(p, BatteryState::Discharging);
        let charge = |p| sample(p, BatteryState::Charging);
        assert!(alert(Some(&discharge(21.)), &discharge(20.)).is_some());
        assert!(alert(Some(&discharge(21.)), &discharge(19.)).is_some());
        assert!(alert(Some(&discharge(20.)), &discharge(19.)).is_none());
        assert!(alert(Some(&charge(19.)), &charge(20.)).is_none());
        assert!(alert(Some(&charge(79.)), &charge(80.)).is_some());
        assert!(alert(Some(&charge(79.)), &charge(81.)).is_some());
        assert!(alert(Some(&charge(80.)), &charge(81.)).is_none());
        assert!(alert(None, &charge(94.)).is_none());
        assert!(alert(None, &BatteryInfo::default()).is_none());
    }

    #[test]
    fn status_card_renders_charge_and_limits_settings_hit_area() {
        let mut fonts = Fonts::new();
        let (w, h) = status_popup_size();
        let info = BatteryInfo {
            present: true,
            percentage: 15.,
            state: BatteryState::Discharging,
            ..Default::default()
        };
        for theme in [ThemeKind::Black, ThemeKind::White] {
            let mut pixels = vec![0; (w * h) as usize];
            let mut cv = Canvas::new(&mut pixels, w, h);
            draw_status(&mut cv, &mut fonts, Some(&info), 1., theme, true);
            assert_eq!(cv.buf[(43 * w + 30) as usize] & 0xffffff, 0xf84844);
            assert_ne!(cv.buf[(43 * w + 100) as usize] & 0xffffff, 0xf84844);
        }
        assert!(settings_at(25., 117.));
        assert!(!settings_at(25., 84.));
        assert!(!settings_at(2., 117.));
    }

    #[test]
    fn status_popup_shows_battery_details() {
        let info = BatteryInfo {
            present: true,
            percentage: 80.0,
            capacity: 96.0,
            voltage: 12.0,
            energy: 40.0,
            energy_full: 50.0,
            energy_full_design: 50.0,
            energy_rate: 10.0,
            time_to_empty: 3660,
            time_to_full: 0,
            charge_cycles: 10,
            state: BatteryState::Discharging,
            vendor: String::new(),
            model: String::new(),
            technology: 0,
        };

        assert_eq!(
            battery_status_lines(Some(&info)),
            (
                "80%".to_string(),
                "On battery",
                "Time remaining · 1h 01m".to_string(),
            )
        );
    }

    #[test]
    fn status_popup_reports_unavailable_battery_data() {
        assert_eq!(
            battery_status_lines(None),
            (
                "--".to_string(),
                "No battery detected",
                "Battery information unavailable".to_string(),
            )
        );
    }

    #[test]
    fn bundled_battery_svgs_render_with_resvg() {
        let icons = [
            assets::BATTERY_EMPTY,
            assets::BATTERY_LOW,
            assets::BATTERY_HALF,
            assets::BATTERY_75,
            assets::BATTERY_FULL,
            assets::BATTERY_CHARGING,
        ];

        let mut cache = SvgCache::default();
        for asset in icons {
            let px = cache.get_or_render(asset, assets::svg_data(asset), 18, 18);
            assert!(px.is_some(), "ferron-ui could not render {asset}");
            let px = px.unwrap();
            let non_zero = px.iter().filter(|&&p| (p >> 24) > 0).count();
            assert!(
                non_zero > 0,
                "ferron-ui rendered all-transparent for {asset}"
            );
        }
    }

    #[test]
    fn battery_icons_match_the_available_level_assets() {
        for (percentage, expected) in [
            (10.0, assets::BATTERY_EMPTY),
            (20.0, assets::BATTERY_LOW),
            (40.0, assets::BATTERY_HALF),
            (60.0, assets::BATTERY_HALF),
            (80.0, assets::BATTERY_75),
            (100.0, assets::BATTERY_FULL),
        ] {
            assert_eq!(battery_level_icon(percentage), expected);
        }
    }

    #[test]
    fn charging_keeps_level_icon_and_adds_charging_overlay() {
        let mut info = BatteryInfo {
            present: true,
            percentage: 80.0,
            capacity: 100.0,
            voltage: 12.0,
            energy: 40.0,
            energy_full: 50.0,
            energy_full_design: 50.0,
            energy_rate: 10.0,
            time_to_empty: 0,
            time_to_full: 3600,
            charge_cycles: 10,
            state: BatteryState::Charging,
            vendor: String::new(),
            model: String::new(),
            technology: 0,
        };
        assert_eq!(
            battery_icons(Some(&info)),
            (assets::BATTERY_75, Some(assets::BATTERY_CHARGING))
        );

        info.state = BatteryState::Discharging;
        assert_eq!(battery_icons(Some(&info)), (assets::BATTERY_75, None));
    }

    #[test]
    fn charging_bolt_stays_visible_over_a_full_battery() {
        let (w, h) = (100, 28);
        let mut buf = vec![0u32; (w * h) as usize];
        let mut cv = Canvas::new(&mut buf, w, h);
        let mut fonts = Fonts::new();
        let mut svgs = SvgCache::default();
        let info = BatteryInfo {
            present: true,
            percentage: 100.0,
            capacity: 100.0,
            voltage: 12.0,
            energy: 50.0,
            energy_full: 50.0,
            energy_full_design: 50.0,
            energy_rate: 10.0,
            time_to_empty: 0,
            time_to_full: 0,
            charge_cycles: 10,
            state: BatteryState::Charging,
            vendor: String::new(),
            model: String::new(),
            technology: 0,
        };

        draw(&mut cv, &mut fonts, &mut svgs, Some(&info), w - 4, h, 1.0);

        let accent_pixels = buf
            .iter()
            .filter(|&&pixel| {
                let red = (pixel >> 16) & 0xFF;
                let green = (pixel >> 8) & 0xFF;
                let blue = pixel & 0xFF;
                red > 220 && (150..=230).contains(&green) && blue < 80
            })
            .count();

        assert!(
            accent_pixels > 0,
            "expected the charging bolt to contrast with the full battery fill"
        );
    }
}
