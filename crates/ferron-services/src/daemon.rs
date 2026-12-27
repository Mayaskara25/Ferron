use std::{sync::Arc, time::Duration};

use futures_lite::StreamExt;
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::watch,
};
use zbus::{
    Connection, MatchRule, MessageStream,
    fdo::{RequestNameFlags, RequestNameReply},
};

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

const SERVICE_NAME: &str = "org.ferron.Service";

fn service_name_flags() -> RequestNameFlags {
    RequestNameFlags::ALLOW_REPLACEMENT
        | RequestNameFlags::REPLACE_EXISTING
        | RequestNameFlags::DO_NOT_QUEUE
}

fn ensure_name_owned(
    reply: RequestNameReply,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    match reply {
        RequestNameReply::PrimaryOwner
        | RequestNameReply::AlreadyOwner => Ok(()),

        RequestNameReply::Exists
        | RequestNameReply::InQueue => {
            Err(format!(
                "Failed to acquire D-Bus name {SERVICE_NAME}: {reply:?}"
            )
            .into())
        }
    }
}

fn is_service_name_lost(name: &str) -> bool {
    name == SERVICE_NAME
}

pub async fn start() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Create the session D-Bus connection.
    let connection = Connection::session().await?;

    // Watch for ownership loss before claiming the bus name.
    let name_lost_rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.DBus")
        .interface("org.freedesktop.DBus")
        .member("NameLost")
        .build()?;

    let mut name_lost =
        MessageStream::for_match_rule(
            name_lost_rule,
            &connection,
            None,
        )
        .await?;

    // Register core services.

    // Appearance
    let theme_manager = ThemeManager::load()?;
    let appearance_service = AppearanceService::new(theme_manager);

    connection
        .object_server()
        .at("/org/ferron/Appearance", appearance_service)
        .await?;

    // Battery
    let battery_manager = Arc::new(BatteryManager::new());
    let battery_service = BatteryService::new(battery_manager);

    connection
        .object_server()
        .at("/org/ferron/Battery", battery_service)
        .await?;

    // Applications
    let applications_service = ApplicationsService;

    connection
        .object_server()
        .at("/org/ferron/Applications", applications_service)
        .await?;

    // Optional subsystems degrade gracefully so core
    // desktop services remain available.

    // Bluetooth
    match BluetoothManager::new().await {
        Ok(bluetooth_manager) => {
            let bluetooth_service =
                BluetoothService::new(Arc::new(bluetooth_manager));

            if let Err(error) = connection
                .object_server()
                .at("/org/ferron/Bluetooth", bluetooth_service)
                .await
            {
                eprintln!(
                    "Ferron services: failed to register Bluetooth service: {error}"
                );
            }
        }

        Err(error) => {
            eprintln!(
                "Ferron services: Bluetooth service unavailable: {error}"
            );
        }
    }

    // Media
    match MediaManager::new().await {
        Ok(media_manager) => {
            let media_service =
                MediaService::new(Arc::new(media_manager));

            if let Err(error) = connection
                .object_server()
                .at("/org/ferron/Media", media_service)
                .await
            {
                eprintln!(
                    "Ferron services: failed to register Media service: {error}"
                );
            }
        }

        Err(error) => {
            eprintln!(
                "Ferron services: Media service unavailable: {error}"
            );
        }
    }

    // Wi-Fi
    match WifiManager::new().await {
        Ok(wifi_manager) => {
            let wifi_service =
                WifiService::new(Arc::new(wifi_manager));

            if let Err(error) = connection
                .object_server()
                .at("/org/ferron/Network/Wifi", wifi_service)
                .await
            {
                eprintln!(
                    "Ferron services: failed to register Wi-Fi service: {error}"
                );
            }
        }

        Err(error) => {
            eprintln!(
                "Ferron services: Wi-Fi service unavailable: {error}"
            );
        }
    }

    // Ethernet
    match EthernetService::new().await {
        Ok(ethernet_service) => {
            if let Err(error) = connection
                .object_server()
                .at("/org/ferron/Network/Ethernet", ethernet_service)
                .await
            {
                eprintln!(
                    "Ferron services: failed to register Ethernet service: {error}"
                );
            }
        }

        Err(error) => {
            eprintln!(
                "Ferron services: Ethernet service unavailable: {error}"
            );
        }
    }

    // Acquire the Ferron bus name only after every
    // available object path is exported.
    let reply = connection
        .request_name_with_flags(
            SERVICE_NAME,
            service_name_flags(),
        )
        .await?;

    ensure_name_owned(reply)?;

    // Start alerts service.
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let alerts_task = crate::alerts::start(shutdown_rx);

    println!("Ferron services daemon started");

    let mut sigterm = signal(SignalKind::terminate())?;
    let mut lost_name = false;

    // Handle daemon shutdown and D-Bus ownership loss.
    loop {
        tokio::select! {
            _ = sigterm.recv() => {
                println!(
                    "Ferron services daemon received SIGTERM, shutting down"
                );
                break;
            }

            res = tokio::signal::ctrl_c() => {
                res?;

                println!(
                    "Ferron services daemon received SIGINT, shutting down"
                );

                break;
            }

            msg = name_lost.next() => {
                match msg {
                    Some(Ok(message)) => {
                        if let Ok(name) =
                            message.body().deserialize::<String>()
                            && is_service_name_lost(&name)
                        {
                            eprintln!(
                                "Ferron services daemon lost D-Bus name \
                                 {SERVICE_NAME}, shutting down"
                            );

                            lost_name = true;
                            break;
                        }
                    }

                    Some(Err(error)) => {
                        eprintln!(
                            "Ferron services D-Bus signal stream error: {error}"
                        );

                        lost_name = true;
                        break;
                    }

                    None => {
                        eprintln!(
                            "Ferron services D-Bus connection closed, shutting down"
                        );

                        lost_name = true;
                        break;
                    }
                }
            }
        }
    }

    // Gracefully stop alerts.
    let _ = shutdown_tx.send(true);

    let _ = tokio::time::timeout(
        Duration::from_secs(2),
        alerts_task,
    )
    .await;

    // Release the D-Bus name if still owned.
    if !lost_name {
        if let Err(error) =
            connection.release_name(SERVICE_NAME).await
        {
            eprintln!(
                "Ferron services: failed to release {SERVICE_NAME}: {error}"
            );
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_name_flags_allow_clean_replacement() {
        let flags = service_name_flags();

        assert!(flags.contains(
            RequestNameFlags::ALLOW_REPLACEMENT
        ));

        assert!(flags.contains(
            RequestNameFlags::REPLACE_EXISTING
        ));

        assert!(flags.contains(
            RequestNameFlags::DO_NOT_QUEUE
        ));
    }

    #[test]
    fn ensure_name_owned_accepts_owner_replies_and_rejects_conflicts() {
        assert!(
            ensure_name_owned(RequestNameReply::PrimaryOwner).is_ok()
        );

        assert!(
            ensure_name_owned(RequestNameReply::AlreadyOwner).is_ok()
        );

        assert!(
            ensure_name_owned(RequestNameReply::Exists).is_err()
        );

        assert!(
            ensure_name_owned(RequestNameReply::InQueue).is_err()
        );
    }

    #[test]
    fn name_lost_matches_only_service_name() {
        assert!(is_service_name_lost("org.ferron.Service"));
        assert!(!is_service_name_lost(":1.42"));
        assert!(!is_service_name_lost("org.ferron.Other"));
    }
}