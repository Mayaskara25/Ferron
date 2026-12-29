use std::time::Duration;

use zbus::{Connection, Proxy};

const SERVICE_NAME: &str = "org.ferron.Service";
const OBJECT_PATH: &str = "/org/ferron/Bluetooth";
const INTERFACE: &str = "org.ferron.Bluetooth";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BluetoothState {
    #[default]
    Unknown,
    On,
    Off,
    NoAdapter,
    Unavailable,
}

impl BluetoothState {
    pub fn from_status(available: bool, powered: bool) -> Self {
        if !available {
            Self::NoAdapter
        } else if powered {
            Self::On
        } else {
            Self::Off
        }
    }

    pub fn is_toggleable(self) -> bool {
        self.toggle_target().is_some()
    }

    pub fn toggle_target(self) -> Option<bool> {
        match self {
            Self::On => Some(false),
            Self::Off => Some(true),
            Self::Unknown | Self::NoAdapter | Self::Unavailable => None,
        }
    }
}

#[derive(Clone)]
pub struct BluetoothClient {
    connection: Connection,
}

impl BluetoothClient {
    pub async fn connect() -> Result<Self, String> {
        let connection = tokio::time::timeout(REQUEST_TIMEOUT, Connection::session())
            .await
            .map_err(|_| "Bluetooth service connection timed out".to_owned())?
            .map_err(|error| error.to_string())?;

        Ok(Self { connection })
    }

    pub async fn get_status(&self) -> Result<BluetoothState, String> {
        let proxy = self.proxy().await?;
        let (available, powered) = tokio::time::timeout(
            REQUEST_TIMEOUT,
            proxy.call::<_, _, (bool, bool)>("GetStatus", &()),
        )
        .await
        .map_err(|_| "Bluetooth status request timed out".to_owned())?
        .map_err(|error| error.to_string())?;

        Ok(BluetoothState::from_status(available, powered))
    }

    pub async fn set_powered(&self, enabled: bool) -> Result<BluetoothState, String> {
        let proxy = self.proxy().await?;
        let powered = tokio::time::timeout(
            REQUEST_TIMEOUT,
            proxy.call::<_, _, bool>("SetPowered", &(enabled,)),
        )
        .await
        .map_err(|_| "Bluetooth power request timed out".to_owned())?
        .map_err(|error| error.to_string())?;

        Ok(BluetoothState::from_status(true, powered))
    }

    async fn proxy(&self) -> Result<Proxy<'_>, String> {
        tokio::time::timeout(
            REQUEST_TIMEOUT,
            Proxy::new(&self.connection, SERVICE_NAME, OBJECT_PATH, INTERFACE),
        )
        .await
        .map_err(|_| "Bluetooth proxy creation timed out".to_owned())?
        .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_status_maps_adapter_availability_and_power() {
        assert_eq!(BluetoothState::from_status(true, true), BluetoothState::On);
        assert_eq!(
            BluetoothState::from_status(true, false),
            BluetoothState::Off
        );
        assert_eq!(
            BluetoothState::from_status(false, false),
            BluetoothState::NoAdapter
        );
        assert_eq!(
            BluetoothState::from_status(false, true),
            BluetoothState::NoAdapter
        );
    }

    #[test]
    fn only_known_present_adapters_are_toggleable() {
        assert_eq!(BluetoothState::On.toggle_target(), Some(false));
        assert!(BluetoothState::On.is_toggleable());

        assert_eq!(BluetoothState::Off.toggle_target(), Some(true));
        assert!(BluetoothState::Off.is_toggleable());

        for state in [
            BluetoothState::NoAdapter,
            BluetoothState::Unavailable,
            BluetoothState::Unknown,
        ] {
            assert_eq!(state.toggle_target(), None);
            assert!(!state.is_toggleable());
        }
    }
}
