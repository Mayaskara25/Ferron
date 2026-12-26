use super::*;
use cpui::{Context, Offscreen, Theme};
use service::{AdapterInfo, friendly_error, is_mac_like_name, parse_managed_objects};
use std::collections::HashMap;
use zbus::{
    fdo::ManagedObjects,
    names::OwnedInterfaceName,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Str},
};

fn str_val(s: &str) -> OwnedValue {
    OwnedValue::from(Str::from(s))
}

fn path_val(p: &str) -> OwnedValue {
    OwnedValue::from(ObjectPath::try_from(p).unwrap())
}

#[test]
fn parses_and_sorts_managed_objects() {
    let mut objects: ManagedObjects = HashMap::new();

    let mut adapter_props = HashMap::new();
    adapter_props.insert("Alias".into(), str_val("Ferron Laptop"));
    adapter_props.insert("Address".into(), str_val("AA:BB:CC:DD:EE:FF"));
    adapter_props.insert("Powered".into(), OwnedValue::from(true));
    adapter_props.insert("Discoverable".into(), OwnedValue::from(false));
    adapter_props.insert("Discovering".into(), OwnedValue::from(true));
    let mut adapter_ifaces = HashMap::new();
    adapter_ifaces.insert(
        OwnedInterfaceName::try_from("org.bluez.Adapter1").unwrap(),
        adapter_props,
    );
    objects.insert(
        OwnedObjectPath::try_from("/org/bluez/hci0").unwrap(),
        adapter_ifaces,
    );

    // Connected headphones with battery
    let mut hp_props = HashMap::new();
    hp_props.insert("Adapter".into(), path_val("/org/bluez/hci0"));
    hp_props.insert("Address".into(), str_val("11:22:33:44:55:66"));
    hp_props.insert("Name".into(), str_val("Studio Headphones"));
    hp_props.insert("Alias".into(), str_val("Studio Headphones"));
    hp_props.insert("Icon".into(), str_val("audio-headphones"));
    hp_props.insert("Paired".into(), OwnedValue::from(true));
    hp_props.insert("Trusted".into(), OwnedValue::from(true));
    hp_props.insert("Connected".into(), OwnedValue::from(true));
    let mut hp_bat = HashMap::new();
    hp_bat.insert("Percentage".into(), OwnedValue::from(82u8));
    let mut hp_ifaces = HashMap::new();
    hp_ifaces.insert(
        OwnedInterfaceName::try_from("org.bluez.Device1").unwrap(),
        hp_props,
    );
    hp_ifaces.insert(
        OwnedInterfaceName::try_from("org.bluez.Battery1").unwrap(),
        hp_bat,
    );
    objects.insert(
        OwnedObjectPath::try_from("/org/bluez/hci0/dev_11_22_33_44_55_66").unwrap(),
        hp_ifaces,
    );

    // Nearby unnamed stronger RSSI
    let mut unnamed_props = HashMap::new();
    unnamed_props.insert("Adapter".into(), path_val("/org/bluez/hci0"));
    unnamed_props.insert("Address".into(), str_val("22:33:44:55:66:77"));
    unnamed_props.insert("Alias".into(), str_val("22-33-44-55-66-77"));
    unnamed_props.insert("Paired".into(), OwnedValue::from(false));
    unnamed_props.insert("Connected".into(), OwnedValue::from(false));
    unnamed_props.insert("RSSI".into(), OwnedValue::from(-40i16));
    let mut unnamed_ifaces = HashMap::new();
    unnamed_ifaces.insert(
        OwnedInterfaceName::try_from("org.bluez.Device1").unwrap(),
        unnamed_props,
    );
    objects.insert(
        OwnedObjectPath::try_from("/org/bluez/hci0/dev_22_33_44_55_66_77").unwrap(),
        unnamed_ifaces,
    );

    // Nearby named weaker RSSI (should come BEFORE unnamed!)
    let mut named_props = HashMap::new();
    named_props.insert("Adapter".into(), path_val("/org/bluez/hci0"));
    named_props.insert("Address".into(), str_val("33:44:55:66:77:88"));
    named_props.insert("Name".into(), str_val("Keychron K2"));
    named_props.insert("Alias".into(), str_val("Keychron K2"));
    named_props.insert("Icon".into(), str_val("input-keyboard"));
    named_props.insert("Paired".into(), OwnedValue::from(false));
    named_props.insert("Connected".into(), OwnedValue::from(false));
    named_props.insert("RSSI".into(), OwnedValue::from(-72i16));
    let mut named_ifaces = HashMap::new();
    named_ifaces.insert(
        OwnedInterfaceName::try_from("org.bluez.Device1").unwrap(),
        named_props,
    );
    objects.insert(
        OwnedObjectPath::try_from("/org/bluez/hci0/dev_33_44_55_66_77_88").unwrap(),
        named_ifaces,
    );

    let snap = parse_managed_objects(&objects);
    let adapter = snap.adapter.unwrap();
    assert_eq!(adapter.alias, "Ferron Laptop");
    assert!(adapter.powered);
    assert!(adapter.discovering);

    assert_eq!(snap.devices.len(), 3);
    assert_eq!(snap.devices[0].name, "Studio Headphones");
    assert_eq!(snap.devices[0].battery, Some(82));
    assert!(snap.devices[0].connected);

    assert_eq!(snap.devices[1].name, "Keychron K2");
    assert!(snap.devices[1].named);

    assert!(!snap.devices[2].named);
    assert_eq!(snap.devices[2].rssi, Some(-40));
}

#[test]
fn detects_mac_like_aliases_and_friendly_errors() {
    assert!(is_mac_like_name("AA-BB-CC-DD-EE-FF", "aa:bb:cc:dd:ee:ff"));
    assert!(!is_mac_like_name("Sony WH-1000XM5", "aa:bb:cc:dd:ee:ff"));

    assert!(friendly_error("org.freedesktop.DBus.Error.ServiceUnknown").contains("BlueZ"));
    assert!(friendly_error("org.bluez.Error.NotReady").contains("hardware switch"));
    assert!(friendly_error("org.bluez.Error.AuthenticationFailed").contains("Pairing"));
    assert!(friendly_error("br-connection-page-timeout").contains("in range"));
    assert!(friendly_error("br-connection-profile-unavailable").contains("PipeWire"));
}

#[test]
fn bluetooth_layout_in_both_themes() {
    for (theme, width, height) in [(Theme::light(), 920, 640), (Theme::dark(), 680, 440)] {
        let mut app = crate::Settings::default();
        app.page = crate::sidebar::Page::Bluetooth;
        app.bluetooth.started = true;
        app.bluetooth.state = Some(Snapshot {
            adapter: Some(AdapterInfo {
                path: "/org/bluez/hci0".into(),
                alias: "Ferron Laptop".into(),
                address: "AA:BB:CC:DD:EE:FF".into(),
                powered: true,
                discoverable: false,
                discovering: true,
            }),
            devices: vec![
                BluetoothDevice {
                    path: "/org/bluez/hci0/dev_11_22_33_44_55_66".into(),
                    address: "11:22:33:44:55:66".into(),
                    name: "Studio Headphones".into(),
                    named: true,
                    icon: Some("audio-headphones".into()),
                    paired: true,
                    trusted: true,
                    connected: true,
                    rssi: Some(-48),
                    battery: Some(76),
                },
                BluetoothDevice {
                    path: "/org/bluez/hci0/dev_AA_BB_CC_11_22_33".into(),
                    address: "AA:BB:CC:11:22:33".into(),
                    name: "MX Master 3S".into(),
                    named: true,
                    icon: Some("input-mouse".into()),
                    paired: true,
                    trusted: true,
                    connected: false,
                    rssi: None,
                    battery: None,
                },
                BluetoothDevice {
                    path: "/org/bluez/hci0/dev_99_88_77_66_55_44".into(),
                    address: "99:88:77:66:55:44".into(),
                    name: "Keychron Q1".into(),
                    named: true,
                    icon: Some("input-keyboard".into()),
                    paired: false,
                    trusted: false,
                    connected: false,
                    rssi: Some(-61),
                    battery: None,
                },
            ],
        });
        app.bluetooth.expanded = Some("/org/bluez/hci0/dev_11_22_33_44_55_66".into());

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
        app.bluetooth.leave();
        assert!(!app.bluetooth.started);
        assert!(app.bluetooth.expanded.is_none());
    }
}
