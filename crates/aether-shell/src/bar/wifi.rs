
use std::time::{Duration, Instant};

use aether_settings::clients::wifi::{
    ConnectedNetwork,
    WifiClient,
    WifiNetwork,
};
use calloop::channel::Sender;

const REFRESH_INTERVAL: Duration = Duration::from_secs(5);
const SCAN_INTERVAL: Duration = Duration::from_secs(30);
const RECONNECT_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq)]
pub struct WifiInfo {
    pub enabled: bool,
    pub connected: Option<ConnectedNetwork>,
    pub networks: Vec<WifiNetwork>,
}

impl Default for WifiInfo {
    fn default() -> Self {
        Self {
            enabled: false,
            connected: None,
            networks: Vec::new(),
        }
    }
}

pub fn spawn_listener(tx: Sender<Option<WifiInfo>>) {
    std::thread::Builder::new()
        .name("aether-wifi".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("failed to create Wi-Fi runtime");

            runtime.block_on(async move {
                let mut last: Option<WifiInfo> = None;

                loop {
                    let client = match WifiClient::connect().await {
                        Ok(client) => client,
                        Err(error) => {
                            eprintln!("Aether Wi-Fi: connection failed: {error}");

                            if last.take().is_some() {
                                if tx.send(None).is_err() {
                                    return;
                                }
                            }

                            tokio::time::sleep(RECONNECT_INTERVAL).await;
                            continue;
                        }
                    };

                    let mut networks = Vec::new();
                    let mut last_scan: Option<Instant> = None;

                    loop {
                        let enabled = match client.is_enabled().await {
                            Ok(enabled) => enabled,
                            Err(error) => {
                                eprintln!("Aether Wi-Fi: enabled-state read failed: {error}");
                                break;
                            }
                        };

                        let connected = if enabled {
                            match client.connected_wifi().await {
                                Ok(connected) => connected,
                                Err(error) => {
                                    eprintln!("Aether Wi-Fi: connection read failed: {error}");
                                    break;
                                }
                            }
                        } else {
                            networks.clear();
                            last_scan = None;
                            None
                        };

                        if enabled {
                            let should_scan = last_scan
                                .map(|time| time.elapsed() >= SCAN_INTERVAL)
                                .unwrap_or(true);

                            if should_scan {
                                match client.scan_and_list_networks().await {
                                    Ok(found) => {
                                        networks = found;
                                    }
                                    Err(error) => {
                                        eprintln!("Aether Wi-Fi: scan failed: {error}");
                                    }
                                }

                                last_scan = Some(Instant::now());
                            }
                        }

                        let info = WifiInfo {
                            enabled,
                            connected,
                            networks: networks.clone(),
                        };

                        if last.as_ref() != Some(&info) {
                            last = Some(info.clone());

                            if tx.send(Some(info)).is_err() {
                                return;
                            }
                        }

                        tokio::time::sleep(REFRESH_INTERVAL).await;
                    }

                    // The service became unavailable. Notify the shell.
                    last = None;

                    if tx.send(None).is_err() {
                        return;
                    }

                    tokio::time::sleep(RECONNECT_INTERVAL).await;
                }
            });
        })
        .expect("failed to spawn Wi-Fi listener thread");
}
