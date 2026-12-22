use crate::services::battery::model::{BatteryInfo, BatteryState};
use zbus::{Connection, Proxy};

const UPOWER_SERVICE: &str = "org.freedesktop.UPower";
const BATTERY_PATH: &str = "/org/freedesktop/UPower/devices/battery_BAT0";
const BATTERY_INTERFACE: &str = "org.freedesktop.UPower.Device";

pub struct BatteryManager;

impl BatteryManager {
    pub fn new() -> Self {
        Self
    }

    pub async fn read_battery(&self) -> zbus::Result<BatteryInfo> {
        let connection = Connection::system().await?;
        let proxy =
            Proxy::new(&connection, UPOWER_SERVICE, BATTERY_PATH, BATTERY_INTERFACE).await?;
        let percentage = proxy.get_property::<f64>("Percentage").await?;
        let capacity = proxy.get_property::<f64>("Capacity").await?;
        let voltage = proxy.get_property::<f64>("Voltage").await?;
        let energy = proxy.get_property::<f64>("Energy").await?;
        let energy_full = proxy.get_property::<f64>("EnergyFull").await?;
        let energy_full_design = proxy.get_property::<f64>("EnergyFullDesign").await?;

        let energy_rate = proxy.get_property::<f64>("EnergyRate").await?;

        let time_to_empty = proxy.get_property::<i64>("TimeToEmpty").await?;

        let time_to_full = proxy.get_property::<i64>("TimeToFull").await?;

        let charge_cycles = proxy.get_property::<i32>("ChargeCycles").await?;

        let state = proxy.get_property::<u32>("State").await?;

        let present = proxy.get_property::<bool>("IsPresent").await?;

        let vendor = proxy.get_property::<String>("Vendor").await?;
        let model = proxy.get_property::<String>("Model").await?;

        let technology = proxy.get_property::<u32>("Technology").await?;
        let state = match state {
            1 => BatteryState::Charging,
            2 => BatteryState::Discharging,
            3 => BatteryState::Empty,
            4 => BatteryState::FullyCharged,
            5 => BatteryState::PendingCharge,
            6 => BatteryState::PendingDischarge,
            _ => BatteryState::Unknown,
        };

        Ok(BatteryInfo {
            present,
            percentage,
            capacity,
            voltage,
            energy,
            energy_full,
            energy_full_design,
            energy_rate,
            time_to_empty,
            time_to_full,
            charge_cycles,
            state,
            vendor,
            model,
            technology,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_get_battery() {
        let manager = BatteryManager::new();

        let battery = manager.read_battery().await.unwrap();

        println!("\n========== FERRON BATTERY ==========");
        println!("Present       : {}", battery.present);
        println!("Percentage    : {:.1}%", battery.percentage);
        println!("Battery health: {:.2}%", battery.capacity);
        println!("Voltage       : {:.3} V", battery.voltage);
        println!("Energy        : {:.2} Wh", battery.energy);
        println!("Full energy   : {:.2} Wh", battery.energy_full);
        println!("Design energy : {:.2} Wh", battery.energy_full_design);
        println!("Power rate    : {:.3} W", battery.energy_rate);
        println!("State         : {:?}", battery.state);
        println!("Time to full  : {} seconds", battery.time_to_full);
        println!("Time to empty : {} seconds", battery.time_to_empty);
        println!("Charge cycles : {}", battery.charge_cycles);
        println!("Vendor        : {}", battery.vendor);
        println!("Model         : {}", battery.model);
        println!("====================================\n");
    }
}
