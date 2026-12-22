use zbus::{Connection, Proxy};

use ferron_services::services::battery::model::{BatteryInfo, BatteryState};

const SERVICE_NAME: &str = "org.ferron.Service";
const OBJECT_PATH: &str = "/org/ferron/Battery";
const INTERFACE: &str = "org.ferron.Battery";

type ServiceResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub struct BatteryClient {
    connection: Connection,
}

impl BatteryClient {
    pub async fn connect() -> ServiceResult<Self> {
        let connection = Connection::session().await?;
        Ok(Self { connection })
    }

    pub async fn get_battery(&self) -> ServiceResult<BatteryInfo> {
        let proxy = self.proxy().await?;

        let info: (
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
        ) = proxy.call("GetBatteryInfo", &()).await?;

        let state = match info.11.as_str() {
            "Charging" => BatteryState::Charging,
            "Discharging" => BatteryState::Discharging,
            "Empty" => BatteryState::Empty,
            "FullyCharged" => BatteryState::FullyCharged,
            "PendingCharge" => BatteryState::PendingCharge,
            "PendingDischarge" => BatteryState::PendingDischarge,
            _ => BatteryState::Unknown,
        };

        Ok(BatteryInfo {
            present: info.0,
            percentage: info.1,
            capacity: info.2,
            voltage: info.3,
            energy: info.4,
            energy_full: info.5,
            energy_full_design: info.6,
            energy_rate: info.7,
            time_to_empty: info.8,
            time_to_full: info.9,
            charge_cycles: info.10,
            state,
            vendor: info.12,
            model: info.13,
            technology: info.14,
        })
    }

    async fn proxy(&self) -> ServiceResult<Proxy<'_>> {
        Ok(Proxy::new(&self.connection, SERVICE_NAME, OBJECT_PATH, INTERFACE).await?)
    }
}
