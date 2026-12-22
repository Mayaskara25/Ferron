use super::*;
use cpui::{Context, Offscreen, Theme};
#[test]
fn wifi_layout_in_both_themes() {
    for (theme, width, height) in [(Theme::light(), 920, 640), (Theme::dark(), 680, 440)] {
        let mut app = crate::Settings::default();
        app.wifi.refresh = Some(Instant::now() + Duration::from_secs(60));
        app.wifi.state = Some(Snapshot {
            enabled: true,
            connected: Some(service::ConnectedNetwork {
                ssid: "Studio".into(),
                interface: "wlan0".into(),
                bssid: "00:00:00:00:00:00".into(),
                strength: 86,
                ip4_address: "192.0.2.1".into(),
                ip6_address: "2001:db8::1".into(),
                password: String::new(),
                qr_payload: String::new(),
            }),
            networks: [
                "Studio",
                "Guest network",
                "Conference room",
                "A very long network name that should not push the buttons outside the window",
                "Library",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, name)| WifiNetwork {
                ssid: name.into(),
                uuid: None,
                strength: 90 - i as u8 * 12,
                is_saved: i == 1,
                requires_password: i != 2,
            })
            .collect(),
            warning: None,
        });
        let mut target = Offscreen::new_transparent(width as f32, height as f32, 1.).unwrap();
        let mut ctx = Context::new(theme);
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        let pixels = &target.snapshot().pixels;
        if let Ok(dir) = std::env::var("SETTINGS_PREVIEW_DIR") {
            let mut data = format!("P6\n{width} {height}\n255\n").into_bytes();
            for px in pixels {
                data.extend_from_slice(&px.to_be_bytes()[1..]);
            }
            std::fs::write(format!("{dir}/wifi-{width}.ppm"), data).unwrap();
        }
        assert_ne!(
            pixels[(height - 8) * width + 12],
            pixels[(height - 8) * width + width - 12]
        );
        app.wifi.details = true;
        app.wifi.share = Some(details::Share::new(
            "example".into(),
            "WIFI:S:Studio;T:WPA;P:example;;".into(),
        ));
        ctx.frame(&mut target, &mut app);
        app.wifi.leave();
        assert!(app.wifi.share.is_none());
    }
}
