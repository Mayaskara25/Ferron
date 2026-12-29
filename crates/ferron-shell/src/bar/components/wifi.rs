use std::time::{Duration, Instant};

use crate::clients::wifi::{ConnectedNetwork, WifiClient, WifiNetwork};
use calloop::channel::Sender;
use ferron_themes::assets::{self, ETHERNET_BAR, WIFI_BAR_CONNECTED, WIFI_BAR_DISCONNECTED};
use ferron_ui::gfx::{Canvas, SvgCache};
use tokio::sync::mpsc::UnboundedReceiver;

const REFRESH_INTERVAL: Duration = Duration::from_secs(5);
const SCAN_INTERVAL: Duration = Duration::from_secs(30);
const RECONNECT_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WifiInfo {
    pub enabled: bool,
    pub connected: Option<ConnectedNetwork>,
    pub networks: Vec<WifiNetwork>,
}

#[derive(Debug)]
pub struct WifiToggleRequest {
    pub generation: u64,
    pub enabled: bool,
}

#[derive(Debug)]
pub struct WifiToggleResult {
    pub generation: u64,
    pub enabled: bool,
    pub result: Result<(), String>,
}

#[derive(Debug)]
pub enum WifiActionRequest {
    Connect {
        ssid: String,
        password: Option<String>,
    },
    Disconnect {
        ssid: String,
        uuid: String,
    },
}

#[derive(Debug)]
pub struct WifiActionResult {
    pub ssid: String,
    pub connected: bool,
    pub result: Result<(), String>,
}

// --------------------------------------------------
// Wi-Fi background service
// Runs inside the shared Tokio runtime.
// --------------------------------------------------

pub async fn wifi_service(tx: Sender<Option<WifiInfo>>) {
    let mut last: Option<WifiInfo> = None;
    let mut last_error: Option<String> = None;

    loop {
        let client = match WifiClient::connect().await {
            Ok(client) => client,
            Err(error) => {
                log_wifi_error(&mut last_error, "connection failed", error);

                if last.take().is_some() && tx.send(None).is_err() {
                    return;
                }

                tokio::time::sleep(RECONNECT_INTERVAL).await;
                continue;
            }
        };

        let mut networks: Vec<WifiNetwork> = Vec::new();
        let mut last_scan: Option<Instant> = None;

        loop {
            let enabled = match client.is_enabled().await {
                Ok(enabled) => enabled,
                Err(error) => {
                    log_wifi_error(&mut last_error, "enabled-state read failed", error);
                    break;
                }
            };

            let connected = if enabled {
                match client.connected_wifi().await {
                    Ok(connected) => connected,
                    Err(error) => {
                        log_wifi_error(&mut last_error, "connection read failed", error);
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
                            log_wifi_error(&mut last_error, "scan failed", error);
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

            last_error = None;
            tokio::time::sleep(REFRESH_INTERVAL).await;
        }

        // Wi-Fi service became unavailable.
        if last.take().is_some() && tx.send(None).is_err() {
            return;
        }

        tokio::time::sleep(RECONNECT_INTERVAL).await;
    }
}

fn log_wifi_error(last_error: &mut Option<String>, context: &str, error: impl std::fmt::Display) {
    let message = format!("{context}: {error}");
    if last_error.as_deref() != Some(message.as_str()) {
        eprintln!("Ferron Wi-Fi: {message}");
        *last_error = Some(message);
    }
}

pub async fn wifi_toggle_service(
    mut requests: UnboundedReceiver<WifiToggleRequest>,
    results: Sender<WifiToggleResult>,
) {
    while let Some(request) = requests.recv().await {
        let result = match WifiClient::connect().await {
            Ok(client) => client
                .set_enabled(request.enabled)
                .await
                .map_err(|error| error.to_string()),
            Err(error) => Err(error.to_string()),
        };

        if results
            .send(WifiToggleResult {
                generation: request.generation,
                enabled: request.enabled,
                result,
            })
            .is_err()
        {
            return;
        }
    }
}

pub async fn wifi_action_service(
    mut requests: UnboundedReceiver<WifiActionRequest>,
    results: Sender<WifiActionResult>,
) {
    while let Some(request) = requests.recv().await {
        let (ssid, connected, result) = match request {
            WifiActionRequest::Connect { ssid, password } => {
                let res = match WifiClient::connect().await {
                    Ok(client) => client
                        .connect_network(&ssid, password.as_deref(), None)
                        .await
                        .map_err(|error| error.to_string()),
                    Err(error) => Err(error.to_string()),
                };
                (ssid, true, res)
            }
            WifiActionRequest::Disconnect { ssid, uuid } => {
                let res = match WifiClient::connect().await {
                    Ok(client) => client
                        .disconnect_wifi(&uuid)
                        .await
                        .map_err(|error| error.to_string()),
                    Err(error) => Err(error.to_string()),
                };
                (ssid, false, res)
            }
        };

        if results
            .send(WifiActionResult {
                ssid,
                connected,
                result,
            })
            .is_err()
        {
            return;
        }
    }
}

pub fn draw(
    cv: &mut Canvas<'_>,
    svgs: &mut SvgCache,
    right_x: i32,
    bar_h: i32,
    scale: f32,
    wifi: Option<&WifiInfo>,
    ethernet: bool,
) {
    let icon_sz = (18.0 * scale).round().max(1.0) as i32;

    let x = right_x - icon_sz;
    let y = (bar_h - icon_sz) / 2;

    let icon = network_icon(wifi, ethernet);

    if let Some(pixels) =
        svgs.get_or_render(icon, assets::svg_data(icon), icon_sz as u32, icon_sz as u32)
    {
        cv.blit_premul(x, y, icon_sz, icon_sz, pixels);
    }
}

fn network_icon(wifi: Option<&WifiInfo>, ethernet: bool) -> &'static str {
    if ethernet {
        ETHERNET_BAR
    } else {
        wifi_icon(wifi)
    }
}

pub fn wifi_icon(wifi: Option<&WifiInfo>) -> &'static str {
    match wifi {
        Some(info) if info.enabled && info.connected.is_some() => WIFI_BAR_CONNECTED,
        _ => WIFI_BAR_DISCONNECTED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_icon_uses_visible_connected_and_disconnected_assets() {
        let connected = WifiInfo {
            enabled: true,
            connected: Some(ConnectedNetwork {
                ssid: "network".into(),
                interface: "wlan0".into(),
                bssid: String::new(),
                strength: 100,
                ip4_address: String::new(),
                ip6_address: String::new(),
                password: String::new(),
                qr_payload: String::new(),
            }),
            ..WifiInfo::default()
        };
        let disconnected = WifiInfo {
            enabled: true,
            ..WifiInfo::default()
        };

        assert_eq!(wifi_icon(Some(&connected)), WIFI_BAR_CONNECTED);
        assert_eq!(wifi_icon(Some(&disconnected)), WIFI_BAR_DISCONNECTED);
        assert_eq!(wifi_icon(None), WIFI_BAR_DISCONNECTED);

        for wifi in [Some(&connected), Some(&disconnected), None] {
            assert_eq!(network_icon(wifi, true), ETHERNET_BAR);
            assert_eq!(network_icon(wifi, false), wifi_icon(wifi));
        }
    }
}
