use std::sync::Arc;

use zbus::Connection;

use ferron_services::services::{
    appearance::{dbus::AppearanceService, manager::ThemeManager},
    applications::{ApplicationManager, ApplicationsService},
    battery::{dbus::BatteryService, manager::BatteryManager},
    display::wallpaper,
    media::{dbus::MediaService, manager::MediaManager},
    network::wifi::{dbus::WifiService, manager::WifiManager},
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

    // Initialize applications.
    let applications_manager = Arc::new(ApplicationManager::new());
    let applications_service = ApplicationsService::new(applications_manager);

    // Initialize media.
    let media_manager = Arc::new(MediaManager::new().await?);
    let media_service = MediaService::new(media_manager);

    // Initialize Wi-Fi.
    let wifi_manager = Arc::new(WifiManager::new().await?);
    let wifi_service = WifiService::new(wifi_manager);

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

    // Start the native low-RAM Wayland wallpaper daemon.
    wallpaper::spawn_daemon();

    println!("Ferron services daemon started");

    tokio::signal::ctrl_c().await?;

    Ok(())
}
