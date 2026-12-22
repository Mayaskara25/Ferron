use std::sync::Arc;

use zbus::interface;

use super::manager::BatteryManager;

pub struct BatteryService {
    manager: Arc<BatteryManager>,
}

impl BatteryService {
    pub fn new(manager: Arc<BatteryManager>) -> Self {
        Self { manager }
    }
}

#[interface(name = "org.ferron.Battery")]
impl BatteryService {
    async fn get_battery_info(
        &self,
    ) -> zbus::fdo::Result<(
        bool,
        f64,
        f64,
        f64,
        f64,
        f64,
        f64,
        f64,
        i64,
        i64,
        i32,
        String,
        String,
        String,
        u32,
    )> {
        let battery = self
            .manager
            .read_battery()
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;

        Ok((
            battery.present,
            battery.percentage,
            battery.capacity,
            battery.voltage,
            battery.energy,
            battery.energy_full,
            battery.energy_full_design,
            battery.energy_rate,
            battery.time_to_empty,
            battery.time_to_full,
            battery.charge_cycles,
            format!("{:?}", battery.state),
            battery.vendor,
            battery.model,
            battery.technology,
        ))
    }
}
