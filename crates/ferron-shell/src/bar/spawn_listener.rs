use ferron_services::services::battery::model::BatteryInfo;
use ferron_themes::ThemeKind;
use calloop::channel::Sender;

use crate::{
    bar::{
        components::{
            battery::battery_service,
            ethernet::ethernet_service,
            media::{MediaRequest, MediaUpdate, media_service},
            quick::{BluetoothCommand, BluetoothEvent, bluetooth_service},
            settings_control::{ControlRequest, ControlResult, control_service},
            wifi::{
                WifiActionRequest, WifiActionResult, WifiInfo, WifiToggleRequest, WifiToggleResult,
                wifi_action_service, wifi_service, wifi_toggle_service,
            },
        },
        global_menu::{GlobalMenuSnapshot, global_menu_service},
    },
    wayland::theme_service,
};

// --------------------------------------------------
// Single background thread + Tokio runtime
// --------------------------------------------------

pub fn spawn_system_services(
    battery_tx: Sender<Option<BatteryInfo>>,
    wifi_tx: Sender<Option<WifiInfo>>,
    ethernet_tx: Sender<bool>,
    wifi_toggle_result_tx: Sender<WifiToggleResult>,
    wifi_action_result_tx: Sender<WifiActionResult>,
    bluetooth_result_tx: Sender<BluetoothEvent>,
    control_result_tx: Sender<ControlResult>,
    media_tx: Sender<MediaUpdate>,
    theme_tx: Sender<Option<ThemeKind>>,
    menu_tx: Sender<Option<GlobalMenuSnapshot>>,
    windows_tx: Sender<super::global_menu::Windows>,
    tray_tx: Sender<Vec<super::tray::Item>>,
    requests: tokio::sync::mpsc::Receiver<super::tray::Request>,
) -> (
    tokio::sync::mpsc::UnboundedSender<WifiToggleRequest>,
    tokio::sync::mpsc::UnboundedSender<WifiActionRequest>,
    tokio::sync::mpsc::UnboundedSender<BluetoothCommand>,
    tokio::sync::mpsc::UnboundedSender<ControlRequest>,
    tokio::sync::mpsc::UnboundedSender<MediaRequest>,
) {
    let (wifi_toggle_tx, wifi_toggle_rx) =
        tokio::sync::mpsc::unbounded_channel::<WifiToggleRequest>();
    let (wifi_action_tx, wifi_action_rx) =
        tokio::sync::mpsc::unbounded_channel::<WifiActionRequest>();
    let (bluetooth_tx, bluetooth_rx) =
        tokio::sync::mpsc::unbounded_channel::<BluetoothCommand>();
    let (control_tx, control_rx) = tokio::sync::mpsc::unbounded_channel::<ControlRequest>();
    let (media_control_tx, media_control_rx) =
        tokio::sync::mpsc::unbounded_channel::<MediaRequest>();
    let initial_theme = ThemeKind::load_saved().unwrap_or_else(|error| {
        eprintln!("Ferron: failed to load initial theme: {error}");
        ThemeKind::default()
    });

    std::thread::Builder::new()
        .name("ferron-shell".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("failed to create Ferron services runtime");

            runtime.block_on(async move {
                tokio::join!(
                    battery_service(battery_tx),
                    wifi_service(wifi_tx),
                    ethernet_service(ethernet_tx),
                    wifi_toggle_service(wifi_toggle_rx, wifi_toggle_result_tx),
                    wifi_action_service(wifi_action_rx, wifi_action_result_tx),
                    bluetooth_service(bluetooth_rx, bluetooth_result_tx),
                    control_service(control_rx, control_result_tx),
                    media_service(media_tx, media_control_rx),
                    theme_service(theme_tx, initial_theme),
                    global_menu_service(menu_tx, windows_tx),
                    super::tray::service(tray_tx, requests),
                );
            });
        })
        .expect("failed to spawn Ferron services thread");

    (
        wifi_toggle_tx,
        wifi_action_tx,
        bluetooth_tx,
        control_tx,
        media_control_tx,
    )
}
