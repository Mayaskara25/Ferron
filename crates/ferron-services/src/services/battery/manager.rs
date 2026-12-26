use crate::services::battery::model::{BatteryInfo, BatteryState};
use zbus::{Connection, OwnedObjectPath, Proxy};

const UPOWER_SERVICE: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower";
const UPOWER_INTERFACE: &str = "org.freedesktop.UPower";
const DEVICE_INTERFACE: &str = "org.freedesktop.UPower.Device";
/// UPower's combined view of all batteries that power the system.
const DISPLAY_DEVICE_PATH: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const DEVICE_TYPE_BATTERY: u32 = 2;

pub struct BatteryManager;

impl BatteryManager {
    pub fn new() -> Self {
        Self
    }

    /// Reads the system battery. `present` is false if the machine has none.
    ///
    /// With several batteries, charge, state and times cover all of them, and the
    /// remaining details describe the first.
    pub async fn read_battery(&self) -> zbus::Result<BatteryInfo> {
        let connection = Connection::system().await?;
        let batteries = system_batteries(&connection).await?;
        let Some(first) = batteries.first() else {
            return Ok(BatteryInfo::default());
        };

        let battery = read_device(&connection, first.as_str()).await?;
        if batteries.len() == 1 {
            return Ok(battery);
        }

        let combined = read_device(&connection, DISPLAY_DEVICE_PATH).await?;
        Ok(BatteryInfo {
            percentage: combined.percentage,
            energy: combined.energy,
            energy_full: combined.energy_full,
            energy_rate: combined.energy_rate,
            time_to_empty: combined.time_to_empty,
            time_to_full: combined.time_to_full,
            state: combined.state,
            ..battery
        })
    }
}

async fn system_batteries(connection: &Connection) -> zbus::Result<Vec<OwnedObjectPath>> {
    let upower = Proxy::new(connection, UPOWER_SERVICE, UPOWER_PATH, UPOWER_INTERFACE).await?;
    let devices: Vec<OwnedObjectPath> = upower.call("EnumerateDevices", &()).await?;

    let mut batteries = Vec::new();
    for device in devices {
        // A device can go away while the list is being read.
        if is_system_battery(connection, device.as_str())
            .await
            .unwrap_or(false)
        {
            batteries.push(device);
        }
    }
    Ok(batteries)
}

/// Mice, headsets and phones are batteries too, but do not power the system.
async fn is_system_battery(connection: &Connection, path: &str) -> zbus::Result<bool> {
    let device = Proxy::new(connection, UPOWER_SERVICE, path, DEVICE_INTERFACE).await?;
    Ok(
        device.get_property::<u32>("Type").await? == DEVICE_TYPE_BATTERY
            && device.get_property::<bool>("PowerSupply").await?
            && device.get_property::<bool>("IsPresent").await?,
    )
}

async fn read_device(connection: &Connection, path: &str) -> zbus::Result<BatteryInfo> {
    let proxy = Proxy::new(connection, UPOWER_SERVICE, path, DEVICE_INTERFACE).await?;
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
