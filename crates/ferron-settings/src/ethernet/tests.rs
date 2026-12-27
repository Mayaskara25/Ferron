use super::*;
use cpui::{Context, Offscreen, Theme};
use service::{
    SavedIpv4, SavedProfile, SettingsMap, device_state_label, friendly_error,
    parse_ethernet_profile, patch_ipv4_settings,
};
use std::{collections::HashMap, net::Ipv4Addr};
use zbus::zvariant::{OwnedValue, Str};

#[test]
fn validates_ipv4_forms() {
    let valid_manual = Ipv4Form {
        method: Ipv4Method::Manual,
        address: "192.168.10.42".into(),
        prefix: "24".into(),
        gateway: "192.168.10.1".into(),
        dns: "1.1.1.1, 8.8.8.8".into(),
        autoconnect: true,
    };
    let payload = validate_ipv4_form(&valid_manual).unwrap();
    assert_eq!(payload.method, Ipv4Method::Manual);
    assert_eq!(payload.address, Some(Ipv4Addr::new(192, 168, 10, 42)));
    assert_eq!(payload.prefix, Some(24));
    assert_eq!(payload.gateway, Some(Ipv4Addr::new(192, 168, 10, 1)));
    assert_eq!(
        payload.dns,
        vec![Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)]
    );

    // Inline CIDR shorthand in address field
    let inline_cidr = Ipv4Form {
        method: Ipv4Method::Manual,
        address: "10.0.0.5/16".into(),
        prefix: String::new(),
        gateway: String::new(),
        dns: String::new(),
        autoconnect: false,
    };
    let payload = validate_ipv4_form(&inline_cidr).unwrap();
    assert_eq!(payload.address, Some(Ipv4Addr::new(10, 0, 0, 5)));
    assert_eq!(payload.prefix, Some(16));
    assert_eq!(payload.gateway, None);
    assert!(!payload.autoconnect);

    // Rejects invalid IP, invalid prefix, invalid DNS
    assert!(
        validate_ipv4_form(&Ipv4Form {
            method: Ipv4Method::Manual,
            address: "999.1.1.1".into(),
            prefix: "24".into(),
            gateway: String::new(),
            dns: String::new(),
            autoconnect: true,
        })
        .is_err()
    );
    assert!(
        validate_ipv4_form(&Ipv4Form {
            method: Ipv4Method::Manual,
            address: "192.168.1.5".into(),
            prefix: "33".into(),
            gateway: String::new(),
            dns: String::new(),
            autoconnect: true,
        })
        .is_err()
    );
    assert!(
        validate_ipv4_form(&Ipv4Form {
            method: Ipv4Method::Auto,
            address: String::new(),
            prefix: String::new(),
            gateway: String::new(),
            dns: "not-an-ip".into(),
            autoconnect: true,
        })
        .is_err()
    );
}

#[test]
fn patches_and_roundtrips_nm_settings_map() {
    let mut settings: SettingsMap = HashMap::new();
    let mut conn = HashMap::new();
    conn.insert("id".into(), OwnedValue::from(Str::from("Office LAN")));
    conn.insert("uuid".into(), OwnedValue::from(Str::from("1234-5678")));
    conn.insert("type".into(), OwnedValue::from(Str::from("802-3-ethernet")));
    conn.insert("autoconnect".into(), OwnedValue::from(true));
    settings.insert("connection".into(), conn);

    let payload = validate_ipv4_form(&Ipv4Form {
        method: Ipv4Method::Manual,
        address: "192.168.50.10".into(),
        prefix: "24".into(),
        gateway: "192.168.50.1".into(),
        dns: "9.9.9.9".into(),
        autoconnect: false,
    })
    .unwrap();

    patch_ipv4_settings(&mut settings, &payload).unwrap();

    let parsed = parse_ethernet_profile("/org/freedesktop/NetworkManager/Settings/1", &settings)
        .expect("should parse ethernet profile");
    assert_eq!(parsed.name, "Office LAN");
    assert!(!parsed.autoconnect);
    assert_eq!(parsed.ipv4.method, Ipv4Method::Manual);
    assert_eq!(parsed.ipv4.address, "192.168.50.10");
    assert_eq!(parsed.ipv4.prefix, 24);
    assert_eq!(parsed.ipv4.gateway, "192.168.50.1");
    assert_eq!(parsed.ipv4.dns, vec!["9.9.9.9".to_string()]);

    // Switch back to DHCP
    let dhcp_payload = validate_ipv4_form(&Ipv4Form {
        method: Ipv4Method::Auto,
        address: String::new(),
        prefix: String::new(),
        gateway: String::new(),
        dns: String::new(),
        autoconnect: true,
    })
    .unwrap();
    patch_ipv4_settings(&mut settings, &dhcp_payload).unwrap();

    let parsed = parse_ethernet_profile("/org/freedesktop/NetworkManager/Settings/1", &settings)
        .unwrap();
    assert!(parsed.autoconnect);
    assert_eq!(parsed.ipv4.method, Ipv4Method::Auto);
    assert!(parsed.ipv4.address.is_empty());
    assert!(parsed.ipv4.dns.is_empty());
}

#[test]
fn formats_speeds_states_and_errors() {
    assert_eq!(format_speed(0), "—");
    assert_eq!(format_speed(100), "100 Mbps");
    assert_eq!(format_speed(1000), "1 Gbps");
    assert_eq!(format_speed(2500), "2500 Mbps");
    assert_eq!(format_speed(10000), "10 Gbps");

    assert_eq!(device_state_label(100, true), "Connected");
    assert_eq!(device_state_label(30, true), "Disconnected");
    assert_eq!(device_state_label(30, false), "Cable unplugged");
    assert_eq!(device_state_label(20, false), "Cable unplugged");

    assert!(friendly_error("ServiceUnknown").contains("NetworkManager"));
}

#[test]
fn ethernet_layout_in_both_themes() {
    let profile = SavedProfile {
        path: "/org/freedesktop/NetworkManager/Settings/1".into(),
        name: "Wired connection 1".into(),
        interface_name: Some("enp3s0".into()),
        autoconnect: true,
        ipv4: SavedIpv4 {
            method: Ipv4Method::Auto,
            address: "192.168.1.42".into(),
            prefix: 24,
            gateway: "192.168.1.1".into(),
            dns: vec!["1.1.1.1".into()],
        },
    };

    for (theme, width, height) in [(Theme::light(), 920, 640), (Theme::dark(), 680, 440)] {
        let mut app = crate::Settings::default();
        app.page = crate::sidebar::Page::Ethernet;
        app.ethernet.started = true;
        app.ethernet.state = Some(Snapshot {
            devices: vec![WiredDevice {
                path: "/org/freedesktop/NetworkManager/Devices/2".into(),
                interface: "enp3s0".into(),
                state: 100,
                carrier: true,
                speed_mbps: 1000,
                hw_address: "AA:BB:CC:DD:EE:FF".into(),
                active_connection_name: Some("Wired connection 1".into()),
                active_profile_path: Some(profile.path.clone()),
                ip4_address: "192.168.1.42".into(),
                ip4_cidr: "192.168.1.42/24".into(),
                ip4_gateway: "192.168.1.1".into(),
                ip4_dns: vec!["1.1.1.1".into(), "8.8.8.8".into()],
                ip6_address: "2001:db8::42/64".into(),
                profiles: vec![profile.clone()],
            }],
        });
        app.ethernet.editor = Some(Ipv4Editor {
            device_path: "/org/freedesktop/NetworkManager/Devices/2".into(),
            connection_path: profile.path.clone(),
            form: Ipv4Form {
                method: Ipv4Method::Manual,
                address: "192.168.1.50".into(),
                prefix: "24".into(),
                gateway: "192.168.1.1".into(),
                dns: "1.1.1.1".into(),
                autoconnect: true,
            },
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
        app.ethernet.leave();
        assert!(!app.ethernet.started);
        assert!(app.ethernet.editor.is_none());
    }
}
