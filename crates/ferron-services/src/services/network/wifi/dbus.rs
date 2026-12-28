use std::sync::Arc;

use zbus::{interface, object_server::SignalEmitter};

use super::manager::WifiManager;

pub struct WifiService {
    manager: Arc<WifiManager>,
}

impl WifiService {
    pub fn new(manager: Arc<WifiManager>) -> Self {
        Self { manager }
    }
}

#[interface(name = "org.ferron.Wifi")]
impl WifiService {
    async fn is_wifi_enabled(&self) -> zbus::fdo::Result<bool> {
        self.manager
            .is_wifi_enabled()
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))
    }

    async fn set_wifi_enabled(
        &self,
        enabled: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        let current = self
            .manager
            .is_wifi_enabled()
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;

        if current == enabled {
            return Ok(());
        }

        self.manager
            .set_wifi_enabled(enabled)
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;

        Self::wifi_state_changed(&emitter, enabled)
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;

        Ok(())
    }

    async fn scan_networks(&self) -> zbus::fdo::Result<()> {
        self.manager
            .scan()
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))
    }

    async fn list_networks(&self) -> zbus::fdo::Result<Vec<(String, String, u8, bool, bool)>> {
        let networks = self
            .manager
            .list_access_points()
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;

        let networks = networks
            .into_iter()
            .map(|network| {
                (
                    network.uuid.unwrap_or_default(),
                    network.access_point.ssid,
                    network.access_point.strength,
                    network.is_saved,
                    network.requires_password,
                )
            })
            .collect();

        Ok(networks)
    }

    async fn connected_wifi(
        &self,
    ) -> zbus::fdo::Result<Vec<(String, String, String, u8, String, String)>> {
        let devices = self
            .manager
            .connected_wifi()
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;

        if devices.is_empty() {
            return Ok(Vec::new());
        }

        let mut result = Vec::new();

        for device in devices {
            if let nmrs::ActiveConnection::Wifi(wifi) = device.connection {
                result.push((
                    wifi.ssid,
                    wifi.interface.unwrap_or_default(),
                    wifi.bssid.unwrap_or_default(),
                    wifi.strength.unwrap_or_default(),
                    wifi.ip4_address.unwrap_or_default(),
                    wifi.ip6_address.unwrap_or_default(),
                ));
            }
        }
        Ok(result)
    }

    async fn connected_wifi_qr(&self) -> zbus::fdo::Result<(String, String)> {
        let info = self
            .manager
            .connected_wifi_qr()
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error))?;

        Ok((info.password.unwrap_or_default(), info.qr_payload))
    }

    async fn connect_network(
        &self,
        ssid: String,
        password: String,
        interface: String,
    ) -> zbus::fdo::Result<()> {
        self.manager
            .connect_wifi(
                &ssid,
                if password.is_empty() {
                    None
                } else {
                    Some(&password)
                },
                if interface.is_empty() {
                    None
                } else {
                    Some(&interface)
                },
            )
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;

        Ok(())
    }

    async fn disconnect_wifi(&self, uuid: String) -> zbus::fdo::Result<()> {
        self.manager
            .disconnect_wifi(&uuid)
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;
        Ok(())
    }

    async fn forget_wifi(&self, uuid: String) -> zbus::fdo::Result<()> {
        self.manager
            .forget_wifi(&uuid)
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;
        Ok(())
    }

    #[zbus(signal)]
    async fn wifi_state_changed(emitter: &SignalEmitter<'_>, enabled: bool) -> zbus::Result<()>;
}
