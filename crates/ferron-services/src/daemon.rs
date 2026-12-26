use std::sync::Arc;

use zbus::Connection;

use ferron_services::services::{
    appearance::{dbus::AppearanceService, manager::ThemeManager},
    applications::ApplicationsService,
    battery::{dbus::BatteryService, manager::BatteryManager},
    bluetooth::{dbus::BluetoothService, manager::BluetoothManager},
    media::{dbus::MediaService, manager::MediaManager},
    network::{
        ethernet::EthernetService,
        wifi::{dbus::WifiService, manager::WifiManager},
    },
};

pub async fn start() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Create the session D-Bus connection.
    let connection = Connection::session().await?;

    // Acquire the Ferron bus name.
    connection.request_name("org.ferron.Service").await?;

    // Initialize Appearance.
    let theme_manager = ThemeManager::load()?;
    let appearance_service = AppearanceService::new(theme_manager);

    // Initialize Battery.
    let battery_manager = Arc::new(BatteryManager::new());
    let battery_service = BatteryService::new(battery_manager);

    // Initialize Bluetooth.
    let bluetooth_manager = Arc::new(BluetoothManager::new().await?);
    let bluetooth_service = BluetoothService::new(bluetooth_manager);

    // Initialize applications.
    let applications_service = ApplicationsService;

    // Initialize media.
    let media_manager = Arc::new(MediaManager::new().await?);
    let media_service = MediaService::new(media_manager);

    // Initialize Wi-Fi.
    let wifi_manager = Arc::new(WifiManager::new().await?);
    let wifi_service = WifiService::new(wifi_manager);

    // Initialize Ethernet.
    let ethernet_service = EthernetService::new().await?;

    // Register Appearance.
    connection
        .object_server()
        .at("/org/ferron/Appearance", appearance_service)
        .await?;

    // Register Battery.
    connection
        .object_server()
        .at("/org/ferron/Battery", battery_service)
        .await?;

    // Register Bluetooth.
    connection
        .object_server()
        .at("/org/ferron/Bluetooth", bluetooth_service)
        .await?;

    // Register applications.
    connection
        .object_server()
        .at("/org/ferron/Applications", applications_service)
        .await?;

    // Register media.
    connection
        .object_server()
        .at("/org/ferron/Media", media_service)
        .await?;

    // Register Wi-Fi.
    connection
        .object_server()
        .at("/org/ferron/Network/Wifi", wifi_service)
        .await?;

    // Register Ethernet.
    connection
        .object_server()
        .at("/org/ferron/Network/Ethernet", ethernet_service)
        .await?;

    crate::alerts::start();
    println!("Ferron services daemon started");

    tokio::signal::ctrl_c().await?;

    Ok(())
}
