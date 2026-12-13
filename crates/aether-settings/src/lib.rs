#[path = "services/battery/client.rs"]
pub mod battery_client;

#[path = "services/wifi/client.rs"]
pub mod wifi_client;

pub mod clients {
    pub use crate::battery_client as battery;
    pub use crate::wifi_client as wifi;
}
