#[derive(Debug, Clone, Default, PartialEq)]
pub struct BatteryInfo {
    pub present: bool,
    pub percentage: f64,
    pub capacity: f64,
    pub voltage: f64,
    pub energy: f64,
    pub energy_full: f64,
    pub energy_full_design: f64,
    pub energy_rate: f64,
    pub time_to_empty: i64,
    pub time_to_full: i64,
    pub charge_cycles: i32,
    pub state: BatteryState,
    pub vendor: String,
    pub model: String,
    pub technology: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum BatteryState {
    #[default]
    Unknown,
    Charging,
    Discharging,
    Empty,
    FullyCharged,
    PendingCharge,
    PendingDischarge,
}
