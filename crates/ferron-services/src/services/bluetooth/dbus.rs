use std::sync::Arc;

use zbus::interface;

use super::{manager::BluetoothManager, model::BluetoothAdapterState};

pub struct BluetoothService {
    manager: Arc<BluetoothManager>,
}

impl BluetoothService {
    pub fn new(manager: Arc<BluetoothManager>) -> Self {
        Self { manager }
    }
}

#[interface(name = "org.ferron.Bluetooth")]
impl BluetoothService {
    async fn get_status(&self) -> zbus::fdo::Result<(bool, bool)> {
        let state = self
            .manager
            .get_status()
            .await
            .map_err(zbus::fdo::Error::Failed)?;

        Ok(match state {
            BluetoothAdapterState::On => (true, true),
            BluetoothAdapterState::Off => (true, false),
            BluetoothAdapterState::NoAdapter => (false, false),
        })
    }

    async fn set_powered(&self, enabled: bool) -> zbus::fdo::Result<bool> {
        self.manager
            .set_powered(enabled)
            .await
            .map_err(zbus::fdo::Error::Failed)
    }
}
