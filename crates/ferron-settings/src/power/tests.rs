use super::*;
use cpui::{Context, Offscreen, Theme};
use service::{format_duration, friendly_error, is_laptop_chassis, parse_available_profiles};
use std::collections::HashMap;
use zbus::zvariant::{OwnedValue, Str};

#[test]
fn formats_battery_durations_and_status() {
    assert_eq!(format_duration(0), None);
    assert_eq!(format_duration(-10), None);
    assert_eq!(format_duration(25), Some("< 1 min".into()));
    assert_eq!(format_duration(60 * 45), Some("45 min".into()));
    assert_eq!(format_duration(60 * 120), Some("2h".into()));
    assert_eq!(format_duration(60 * 135), Some("2h 15m".into()));

    let charging = BatteryInfo {
        present: true,
        percentage: 55.0,
        state: BatteryState::Charging,
        time_to_full: 60 * 72,
        ..BatteryInfo::default()
    };
    assert_eq!(
        battery_status_line(&charging, false),
        "Charging · 1h 12m until full"
    );

    let discharging = BatteryInfo {
        present: true,
        percentage: 68.0,
        state: BatteryState::Discharging,
        time_to_empty: 60 * 270,
        ..BatteryInfo::default()
    };
    assert_eq!(
        battery_status_line(&discharging, true),
        "On battery · 4h 30m remaining"
    );

    let full = BatteryInfo {
        present: true,
        percentage: 100.0,
        state: BatteryState::FullyCharged,
        ..BatteryInfo::default()
    };
    assert_eq!(battery_status_line(&full, false), "Fully charged");
}

#[test]
fn parses_power_profiles_and_detects_laptop_chassis() {
    let mut p1 = HashMap::new();
    p1.insert("Profile".into(), OwnedValue::from(Str::from("performance")));
    let mut p2 = HashMap::new();
    p2.insert("Profile".into(), OwnedValue::from(Str::from("power-saver")));
    let mut p3 = HashMap::new();
    p3.insert("Profile".into(), OwnedValue::from(Str::from("balanced")));

    let parsed = parse_available_profiles(&[p1, p2, p3]);
    assert_eq!(
        parsed,
        vec![
            PowerProfileKind::PowerSaver,
            PowerProfileKind::Balanced,
            PowerProfileKind::Performance,
        ]
    );

    assert!(is_laptop_chassis(Some("10\n"), false));
    assert!(is_laptop_chassis(Some("3"), true));
    assert!(!is_laptop_chassis(Some("3"), false));
    assert!(!is_laptop_chassis(None, false));

    assert!(degraded_reason_label("lap-detected").contains("lap"));
    assert!(degraded_reason_label("high-operating-temperature").contains("temperature"));
    assert!(friendly_error("ServiceUnknown").contains("UPower"));
}

#[test]
fn power_layout_in_both_themes_laptop_and_desktop() {
    for (theme, width, height) in [(Theme::light(), 920, 640), (Theme::dark(), 680, 440)] {
        // Laptop with battery & power profiles
        let mut app = crate::Settings::default();
        app.page = crate::sidebar::Page::Power;
        app.power.started = true;
        app.power.stasis_loaded = true;
        app.power.suspend_minutes = 30;
        app.power.low_power_when_idle = true;
        app.power.lid_action = LidAction::Suspend;
        app.power.state = Some(Snapshot {
            on_battery: true,
            battery: BatteryInfo {
                present: true,
                percentage: 74.0,
                state: BatteryState::Discharging,
                time_to_empty: 60 * 225,
                time_to_full: 0,
                capacity: 93.0,
                energy: 42.1,
                energy_full: 56.8,
                energy_full_design: 61.0,
                energy_rate: 11.4,
                charge_cycles: 84,
                vendor: "Sunwoda".into(),
                model: "L20M4P71".into(),
            },
            power_profiles: Some(PowerProfilesInfo {
                service_name: "org.freedesktop.UPower.PowerProfiles".into(),
                active: PowerProfileKind::Balanced,
                available: vec![
                    PowerProfileKind::PowerSaver,
                    PowerProfileKind::Balanced,
                    PowerProfileKind::Performance,
                ],
                performance_degraded: String::new(),
            }),
            is_laptop: true,
        });

        let mut target = Offscreen::new_transparent(width as f32, height as f32, 1.).unwrap();
        let mut ctx = Context::new(theme);
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        let pixels = &target.snapshot().pixels;
        assert_ne!(
            pixels[(height - 8) * width + 12],
            pixels[(height - 8) * width + width - 12]
        );

        // AC-only desktop without power-profiles-daemon
        app.power.state = Some(Snapshot {
            on_battery: false,
            battery: BatteryInfo::default(),
            power_profiles: None,
            is_laptop: false,
        });
        ctx.frame(&mut target, &mut app);

        app.power.leave();
        assert!(!app.power.started);
        assert!(!app.power.stasis_loaded);
    }
}
