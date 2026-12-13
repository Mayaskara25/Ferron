use std::time::Duration;

use aether_services::services::battery::model::{BatteryInfo, BatteryState};
use aether_settings::clients::battery::BatteryClient;
use aether_themes::ThemeKind;
use aether_themes::assets;
use aether_ui::font::Fonts;
use aether_ui::gfx::Rect;
use aether_ui::gfx::{Canvas, Color, SvgCache};
use aether_ui::glass::{GlassStyle, draw_glass};
use calloop::channel::Sender;
pub fn spawn_listener(tx: Sender<Option<BatteryInfo>>) {
    std::thread::Builder::new()
        .name("aether-battery".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("failed to create battery runtime");

            runtime.block_on(async move {
                let mut last: Option<BatteryInfo> = None;
                loop {
                    let client = match BatteryClient::connect().await {
                        Ok(client) => client,
                        Err(error) => {
                            eprintln!("Aether battery: connection failed: {error}");
                            tokio::time::sleep(Duration::from_secs(5)).await;
                            continue;
                        }
                    };
                    loop {
                        match client.get_battery().await {
                            Ok(info) => {
                                if last.as_ref() != Some(&info) {
                                    last = Some(info.clone());
                                    if tx.send(Some(info)).is_err() {
                                        return;
                                    }
                                }
                            }
                            Err(error) => {
                                eprintln!("Aether battery: read failed: {error}");
                                tokio::time::sleep(Duration::from_secs(5)).await;
                                break;
                            }
                        }
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                }
            });
        })
        .expect("failed to spawn battery listener thread");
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

pub fn content_width(fonts: &mut Fonts, info: Option<&BatteryInfo>, scale: f32) -> i32 {
    let percentage = match info {
        Some(info) if info.present => format!("{:.0}%", info.percentage),
        _ => "--".to_string(),
    };
    let icon_sz = (26.0 * scale).round().max(1.0) as i32;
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
    let (icon, charging_icon, percentage) = match info {
        Some(info) if info.present => {
            let (icon, charging_icon) = battery_icons(Some(info));
            (icon, charging_icon, format!("{:.0}%", info.percentage))
        }
        _ => (assets::BATTERY_EMPTY, None, "--".to_string()),
    };

    let icon_sz = (26.0 * scale).round().max(1.0) as i32;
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
    (240, 126 + STATUS_OUTER_PAD as i32 * 2)
}

pub fn status_popup_top_margin() -> i32 {
    0
}

fn black_blur(cv: &mut Canvas<'_>, rect: Rect, radius: f32) {
    let mut style = GlassStyle::dark();
    style.shadow_blur = 4.0;
    style.shadow_offset_y = 1.0;
    draw_glass(cv, rect, radius, &style);
}

fn white_blur(cv: &mut Canvas<'_>, rect: Rect, radius: f32) {
    let mut style = GlassStyle::light();
    style.shadow_blur = 4.0;
    style.shadow_offset_y = 1.0;
    draw_glass(cv, rect, radius, &style);
}

pub fn draw_status(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    info: Option<&BatteryInfo>,
    scale: f32,
    theme: ThemeKind,
) {
    let pad = (STATUS_OUTER_PAD * scale).round() as i32;
    let card = Rect::new(pad, pad, (cv.w - pad * 2).max(1), (cv.h - pad * 2).max(1));

    let (text, muted, separator) = match theme {
        ThemeKind::Black => {
            black_blur(cv, card, 10.0 * scale);
            (
                Color::WHITE,
                Color::rgba(255, 255, 255, 190),
                Color::rgba(255, 255, 255, 80),
            )
        }
        ThemeKind::White => {
            white_blur(cv, card, 10.0 * scale);
            (
                Color::rgb(24, 27, 33),
                Color::rgba(24, 27, 33, 155),
                Color::rgba(24, 27, 33, 42),
            )
        }
    };

    let pad_x = (16.0 * scale).round() as i32;
    let title_px = (13.0 * scale).round().clamp(8.0, 256.0) as u16;
    let value_px = (22.0 * scale).round().clamp(8.0, 256.0) as u16;
    let detail_px = (12.0 * scale).round().clamp(8.0, 256.0) as u16;

    let title_y = card.y + (20.0 * scale).round() as i32;
    let value_y = card.y + (54.0 * scale).round() as i32;

    fonts.draw_styled(cv, card.x + pad_x, title_y, true, title_px, text, "Battery");

    let (percentage, status, detail) = battery_status_lines(info);

    fonts.draw_styled(
        cv,
        card.x + pad_x,
        value_y,
        true,
        value_px,
        text,
        &percentage,
    );

    fonts.draw(
        cv,
        card.x + (105.0 * scale).round() as i32,
        value_y,
        title_px,
        muted,
        status,
    );

    let separator_y = card.y + (72.0 * scale).round() as i32;

    cv.fill_rect(
        Rect::new(card.x + pad_x, separator_y, card.w - pad_x * 2, 1),
        separator,
    );

    let detail_y = card.y + (98.0 * scale).round() as i32;

    fonts.draw(cv, card.x + pad_x, detail_y, detail_px, muted, &detail);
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
            assert!(px.is_some(), "aether-ui could not render {asset}");
            let px = px.unwrap();
            let non_zero = px.iter().filter(|&&p| (p >> 24) > 0).count();
            assert!(
                non_zero > 0,
                "aether-ui rendered all-transparent for {asset}"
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

    #[test]
    fn battery_listener_sends_initial_update() {
        let (tx, rx) = calloop::channel::channel();
        spawn_listener(tx);
        let mut el = calloop::EventLoop::try_new().unwrap();
        let mut got = None;
        el.handle()
            .insert_source(rx, |ev, _, state: &mut Option<Option<BatteryInfo>>| {
                if let calloop::channel::Event::Msg(info) = ev {
                    *state = Some(info);
                }
            })
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while got.is_none() && std::time::Instant::now() < deadline {
            el.dispatch(Some(Duration::from_millis(50)), &mut got)
                .unwrap();
        }
        eprintln!("battery_listener received: {got:?}");
        assert!(got.is_some(), "expected battery update within 2s");
    }
}
