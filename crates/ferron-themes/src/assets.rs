pub const FERRON: &str = "assets/icons/ferron.svg";
pub const SIDEBAR_APPEARANCE: &str = "assets/icons/sidebar/appearance.svg";
pub const SIDEBAR_DISPLAY: &str = "assets/icons/sidebar/display.svg";
pub const SIDEBAR_WIFI: &str = "assets/icons/sidebar/wifi.svg";
pub const SIDEBAR_ETHERNET: &str = "assets/icons/sidebar/ethernet.svg";
pub const SIDEBAR_WIFI_MENU: &str = "assets/icons/sidebar/wifi-menu.svg";
pub const SIDEBAR_ETHERNET_MENU: &str = "assets/icons/sidebar/ethernet-menu.svg";
pub const WIFI_FULL: &str = "assets/icons/wifi/wifi-full.svg";
pub const WIFI_HALF: &str = "assets/icons/wifi/wifi-half.svg";
pub const WIFI_LOW: &str = "assets/icons/wifi/wifi-low.svg";
pub const WIFI_QUARTER: &str = "assets/icons/wifi/wifi-quater.svg";
pub const WIFI_BAR_CONNECTED: &str = "assets/icons/wifi/wifi-bar-connected.svg";
pub const WIFI_BAR_DISCONNECTED: &str = "assets/icons/wifi/wifi-bar-disconnected.svg";
pub const ETHERNET_BAR: &str = "assets/icons/ethernet/ethernet-bar.svg";
pub const BATTERY_EMPTY: &str = "assets/icons/battery/battery-empty.svg";
pub const BATTERY_LOW: &str = "assets/icons/battery/battery-low.svg";
pub const BATTERY_HALF: &str = "assets/icons/battery/battery-half.svg";
pub const BATTERY_75: &str = "assets/icons/battery/battery-75.svg";
pub const BATTERY_FULL: &str = "assets/icons/battery/battery-full.svg";
pub const BATTERY_CHARGING: &str = "assets/icons/battery/battery-charging.svg";
pub const SETTINGS: &str = "assets/icons/utils/Settings.svg";
pub const MENU_LABEL: &str = "assets/icons/utils/Menu Label.svg";
pub const BRIGHTNESS: &str = "assets/icons/display/brightness.svg";
pub const VOLUME_FULL: &str = "assets/icons/volume/volume-full.svg";
pub const MUTE: &str = "assets/icons/volume/mute.svg";
pub const BLUETOOTH: &str = "assets/icons/bluetooth/bluetooth.svg";
pub const BLUETOOTH_OFF: &str = "assets/icons/bluetooth/bluetooth-off.svg";
pub const MEDIA_PLAY: &str = "assets/icons/media/play.svg";
pub const MEDIA_PAUSE: &str = "assets/icons/media/pause.svg";
pub const MEDIA_FAST_FORWARD: &str = "assets/icons/media/fast-forward.svg";
pub const MEDIA_SEARCH: &str = "assets/icons/media/search.svg";
pub const MEDIA_FAST_BACKWARD: &str = "assets/icons/media/fast-backward.svg";
pub const MEDIA_FILE: &str = "assets/icons/media/file.svg";
pub const MEDIA_FOLDER: &str = "assets/icons/media/folder.svg";
pub const MEDIA_COPY: &str = "assets/icons/media/copy.svg";
pub const MEDIA_PIN: &str = "assets/icons/media/pin.svg";
pub const MEDIA_TRASH: &str = "assets/icons/media/trash.svg";
pub const MEDIA_APPS: &str = "assets/icons/media/apps.svg";
pub const MEDIA_FINGERPRINT: &str = "assets/icons/media/fingerprint.svg";

pub fn svg_data(path: &str) -> &'static [u8] {
    match path {
        FERRON => include_bytes!("../assets/icons/ferron.svg"),
        SIDEBAR_APPEARANCE => include_bytes!("../assets/icons/sidebar/appearance.svg"),
        SIDEBAR_DISPLAY => include_bytes!("../assets/icons/sidebar/display.svg"),
        SIDEBAR_WIFI => include_bytes!("../assets/icons/sidebar/wifi.svg"),
        SIDEBAR_ETHERNET => include_bytes!("../assets/icons/sidebar/ethernet.svg"),
        SIDEBAR_WIFI_MENU => include_bytes!("../assets/icons/sidebar/wifi-menu.svg"),
        SIDEBAR_ETHERNET_MENU => include_bytes!("../assets/icons/sidebar/ethernet-menu.svg"),
        WIFI_FULL => include_bytes!("../assets/icons/wifi/wifi-full.svg"),
        WIFI_HALF => include_bytes!("../assets/icons/wifi/wifi-half.svg"),
        WIFI_LOW => include_bytes!("../assets/icons/wifi/wifi-low.svg"),
        WIFI_QUARTER => include_bytes!("../assets/icons/wifi/wifi-quater.svg"),
        WIFI_BAR_CONNECTED => include_bytes!("../assets/icons/wifi/wifi-bar-connected.svg"),
        WIFI_BAR_DISCONNECTED => include_bytes!("../assets/icons/wifi/wifi-bar-disconnected.svg"),
        ETHERNET_BAR => include_bytes!("../assets/icons/ethernet/ethernet-bar.svg"),
        BATTERY_EMPTY => include_bytes!("../assets/icons/battery/battery-empty.svg"),
        BATTERY_LOW => include_bytes!("../assets/icons/battery/battery-low.svg"),
        BATTERY_HALF => include_bytes!("../assets/icons/battery/battery-half.svg"),
        BATTERY_75 => include_bytes!("../assets/icons/battery/battery-75.svg"),
        BATTERY_FULL => include_bytes!("../assets/icons/battery/battery-full.svg"),
        BATTERY_CHARGING => include_bytes!("../assets/icons/battery/battery-charging.svg"),
        SETTINGS => include_bytes!("../assets/icons/utils/settings.svg"),
        MENU_LABEL => include_bytes!("../assets/icons/utils/Menu Label.svg"),
        BRIGHTNESS => include_bytes!("../assets/icons/display/brightness.svg"),
        VOLUME_FULL => include_bytes!("../assets/icons/volume/volume-full.svg"),
        MUTE => include_bytes!("../assets/icons/volume/mute.svg"),
        BLUETOOTH => include_bytes!("../assets/icons/bluetooth/bluetooth.svg"),
        BLUETOOTH_OFF => include_bytes!("../assets/icons/bluetooth/bluetooth-off.svg"),
        MEDIA_PLAY => include_bytes!("../assets/icons/media/play.svg"),
        MEDIA_PAUSE => include_bytes!("../assets/icons/media/pause.svg"),
        MEDIA_FAST_FORWARD => include_bytes!("../assets/icons/media/fast-forward.svg"),
        MEDIA_FAST_BACKWARD => include_bytes!("../assets/icons/media/fast-backward.svg"),
        MEDIA_SEARCH => include_bytes!("../assets/icons/media/search.svg"),
        MEDIA_FILE => include_bytes!("../assets/icons/media/file.svg"),
        MEDIA_FOLDER => include_bytes!("../assets/icons/media/folder.svg"),
        MEDIA_COPY => include_bytes!("../assets/icons/media/copy.svg"),
        MEDIA_PIN => include_bytes!("../assets/icons/media/pin.svg"),
        MEDIA_TRASH => include_bytes!("../assets/icons/media/trash.svg"),
        MEDIA_APPS => include_bytes!("../assets/icons/media/apps.svg"),
        MEDIA_FINGERPRINT => include_bytes!("../assets/icons/media/fingerprint.svg"),
        _ => panic!("unknown bundled SVG asset: {path}"),
    }
}

#[cfg(feature = "gpui")]
pub use gpui_source::*;

#[cfg(feature = "gpui")]
mod gpui_source {
    use std::borrow::Cow;

    use gpui_kit::{AssetSource, Result, SharedString, assets};

    use super::*;

    assets::icon_assets!(AdditionalIcons, [Wifi, EthernetPort]);

    pub struct FerronAssets;

    impl AssetSource for FerronAssets {
        fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
            let local_icon = match path {
                SIDEBAR_APPEARANCE
                | FERRON
                | SIDEBAR_DISPLAY
                | SIDEBAR_WIFI
                | SIDEBAR_ETHERNET
                | SIDEBAR_WIFI_MENU
                | SIDEBAR_ETHERNET_MENU
                | WIFI_FULL
                | WIFI_HALF
                | WIFI_LOW
                | WIFI_QUARTER
                | WIFI_BAR_CONNECTED
                | WIFI_BAR_DISCONNECTED
                | ETHERNET_BAR
                | BATTERY_EMPTY
                | BATTERY_LOW
                | BATTERY_HALF
                | BATTERY_75
                | BATTERY_FULL
                | BATTERY_CHARGING
                | SETTINGS
                | MENU_LABEL
                | BRIGHTNESS
                | VOLUME_FULL
                | MUTE
                | BLUETOOTH
                | BLUETOOTH_OFF
                | MEDIA_PLAY
                | MEDIA_PAUSE
                | MEDIA_FAST_FORWARD
                | MEDIA_FAST_BACKWARD
                | MEDIA_SEARCH
                | MEDIA_FILE
                | MEDIA_FOLDER
                | MEDIA_COPY
                | MEDIA_PIN
                | MEDIA_TRASH
                | MEDIA_APPS
                | MEDIA_FINGERPRINT => Some(svg_data(path)),
                _ => None,
            };
            if let Some(icon) = local_icon {
                return Ok(Some(Cow::Borrowed(icon)));
            }

            if let Some(asset) = AdditionalIcons.load(path)? {
                return Ok(Some(asset));
            }

            assets::Assets.load(path)
        }

        fn list(&self, path: &str) -> Result<Vec<SharedString>> {
            let mut paths = assets::Assets.list(path)?;
            paths.extend(AdditionalIcons.list(path)?);
            paths.sort();
            paths.dedup();
            Ok(paths)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn loads_bundled_svg_assets() {
            let assets = FerronAssets;
            let paths = [
                FERRON,
                SIDEBAR_APPEARANCE,
                SIDEBAR_DISPLAY,
                SIDEBAR_WIFI,
                SIDEBAR_ETHERNET,
                SIDEBAR_WIFI_MENU,
                SIDEBAR_ETHERNET_MENU,
                WIFI_FULL,
                WIFI_HALF,
                WIFI_LOW,
                WIFI_QUARTER,
                WIFI_BAR_CONNECTED,
                WIFI_BAR_DISCONNECTED,
                ETHERNET_BAR,
                BATTERY_EMPTY,
                BATTERY_LOW,
                BATTERY_HALF,
                BATTERY_75,
                BATTERY_FULL,
                BATTERY_CHARGING,
                SETTINGS,
                MENU_LABEL,
                BRIGHTNESS,
                VOLUME_FULL,
                MUTE,
                BLUETOOTH,
                BLUETOOTH_OFF,
                MEDIA_PLAY,
                MEDIA_PAUSE,
                MEDIA_FAST_FORWARD,
                MEDIA_FAST_BACKWARD,
                MEDIA_SEARCH,
                MEDIA_FILE,
                MEDIA_FOLDER,
                MEDIA_COPY,
                MEDIA_PIN,
                MEDIA_TRASH,
                MEDIA_APPS,
                MEDIA_FINGERPRINT,
            ];

            for path in paths {
                let svg = std::str::from_utf8(svg_data(path)).unwrap();
                assert!(svg.starts_with("<svg "), "invalid SVG asset: {path}");
                assert!(
                    svg.contains("<path") || svg.contains("<rect"),
                    "SVG has no drawable shape data: {path}"
                );
                assert!(
                    assets.load(path).unwrap().is_some(),
                    "missing SVG asset: {path}"
                );
            }

            for icon in [
                assets::IconName::Wifi,
                assets::IconName::EthernetPort,
                assets::IconName::Search,
                assets::IconName::Close,
            ] {
                assert!(
                    assets.load(&icon.path()).unwrap().is_some(),
                    "missing icon asset: {}",
                    icon.path()
                );
            }
        }
    }
}
