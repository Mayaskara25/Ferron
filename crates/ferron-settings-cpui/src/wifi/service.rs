#[path = "../../../ferron-settings/src/services/wifi/client.rs"]
mod client;
use client::WifiClient;
pub use client::{ConnectedNetwork, WifiNetwork};
use cpui::Waker;
use std::{
    sync::mpsc::{self, Receiver},
    time::Duration,
};

#[derive(Default)]
pub struct Snapshot {
    pub enabled: bool,
    pub connected: Option<ConnectedNetwork>,
    pub networks: Vec<WifiNetwork>,
    pub warning: Option<String>,
}

pub enum Request {
    Scan,
    Refresh,
    Power(bool),
    Join(String, String),
    Forget(String),
    Share(String),
}
pub enum Update {
    State(Snapshot),
    Share(String, String, String),
}
pub type Reply = Result<Update, String>;

pub fn send(request: Request, waker: Waker) -> Receiver<Reply> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let reply = futures::executor::block_on(execute(request)).map_err(|err| err.to_string());
        if tx.send(reply).is_ok() {
            waker.wake();
        }
    });
    rx
}

async fn execute(request: Request) -> Result<Update, Box<dyn std::error::Error + Send + Sync>> {
    let client = WifiClient::connect().await?;
    let scan = !matches!(request, Request::Refresh);
    match request {
        Request::Power(enabled) => client.set_enabled(enabled).await?,
        Request::Join(ssid, password) => {
            if let Err(err) = client.connect_network(&ssid, Some(&password), None).await {
                let message = err.to_string().to_lowercase();
                if [
                    "no-secrets",
                    "secrets were required",
                    "supplicant",
                    "authentication",
                    "wrong password",
                    "invalid key",
                    "802-11-wireless-security",
                ]
                .iter()
                .any(|s| message.contains(s))
                {
                    return Err(
                        "Authentication failed. Check the Wi-Fi password and try again.".into(),
                    );
                }
                return Err("Could not connect. Check the network and try again.".into());
            }
            futures_timer::Delay::new(Duration::from_secs(2)).await;
        }
        Request::Forget(uuid) => client.forget_wifi(&uuid).await?,
        Request::Share(ssid) => {
            let (password, payload) = client.connected_wifi_qr().await?;
            if !client
                .connected_wifi()
                .await?
                .is_some_and(|n| n.ssid == ssid)
            {
                return Err("The connected network changed. Refresh and try again.".into());
            }
            return Ok(Update::Share(ssid, password, payload));
        }
        _ => {}
    }
    let mut state = Snapshot {
        enabled: client.is_enabled().await?,
        ..Default::default()
    };
    if state.enabled {
        state.connected = client.connected_wifi().await?;
        let result = if scan {
            client.scan_and_list_networks().await
        } else {
            client.list_networks().await
        };
        match result {
            Ok(mut list) => {
                list.sort_by_key(|n| std::cmp::Reverse(n.strength));
                state.networks = list;
            }
            Err(e) => state.warning = Some(format!("Network scan failed. {e}")),
        }
    }
    Ok(Update::State(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the Ferron session service"]
    fn read_live_wifi_status() {
        let Ok(Update::State(state)) = futures::executor::block_on(execute(Request::Refresh))
        else {
            panic!("Wi-Fi status unavailable")
        };
        assert!(state.warning.is_none());
        assert!(state.networks.iter().all(|n| n.strength <= 100));
    }
}
