use cpui::Waker;
use futures::{
    FutureExt, StreamExt,
    channel::oneshot,
    future::{Either, select},
    stream::SelectAll,
};
use std::{
    collections::HashMap,
    fs,
    future::Future,
    pin::pin,
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};
use zbus::{
    Connection, MatchRule, MessageStream, Proxy,
    message::Type as MessageType,
    proxy::CacheProperties,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

const UPOWER_SERVICE: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower";
const UPOWER_IFACE: &str = "org.freedesktop.UPower";
const UPOWER_DEVICE_IFACE: &str = "org.freedesktop.UPower.Device";
const DISPLAY_DEVICE_PATH: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const DEVICE_TYPE_BATTERY: u32 = 2;

const PPD_UPOWER_SERVICE: &str = "org.freedesktop.UPower.PowerProfiles";
const PPD_UPOWER_PATH: &str = "/org/freedesktop/UPower/PowerProfiles";
const PPD_UPOWER_IFACE: &str = "org.freedesktop.UPower.PowerProfiles";

const PPD_HADESS_SERVICE: &str = "net.hadess.PowerProfiles";
const PPD_HADESS_PATH: &str = "/net/hadess/PowerProfiles";
const PPD_HADESS_IFACE: &str = "net.hadess.PowerProfiles";

const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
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

impl BatteryState {
    pub fn from_upower(raw: u32) -> Self {
        match raw {
            1 => Self::Charging,
            2 => Self::Discharging,
            3 => Self::Empty,
            4 => Self::FullyCharged,
            5 => Self::PendingCharge,
            6 => Self::PendingDischarge,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatteryInfo {
    pub present: bool,
    pub percentage: f64,
    pub state: BatteryState,
    pub time_to_empty: i64,
    pub time_to_full: i64,
    pub capacity: f64,
    pub energy: f64,
    pub energy_full: f64,
    pub energy_full_design: f64,
    pub energy_rate: f64,
    pub charge_cycles: i32,
    pub vendor: String,
    pub model: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerProfileKind {
    PowerSaver,
    Balanced,
    Performance,
}

impl PowerProfileKind {
    pub fn as_dbus_str(self) -> &'static str {
        match self {
            Self::PowerSaver => "power-saver",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
        }
    }

    pub fn from_dbus_str(raw: &str) -> Option<Self> {
        match raw {
            "power-saver" => Some(Self::PowerSaver),
            "balanced" => Some(Self::Balanced),
            "performance" => Some(Self::Performance),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PowerSaver => "Power Saver",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PowerProfilesInfo {
    pub service_name: String,
    pub active: PowerProfileKind,
    pub available: Vec<PowerProfileKind>,
    pub performance_degraded: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub on_battery: bool,
    pub battery: BatteryInfo,
    pub power_profiles: Option<PowerProfilesInfo>,
    pub is_laptop: bool,
}

pub enum Request {
    Refresh,
    SetProfile {
        service_name: String,
        profile: PowerProfileKind,
    },
}

pub type Reply = Result<Snapshot, String>;

pub struct Watcher {
    stop: Option<oneshot::Sender<()>>,
    pub rx: Receiver<Reply>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.take();
    }
}

pub fn spawn_watcher(waker: Waker) -> Watcher {
    let (stop_tx, stop_rx) = oneshot::channel();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        futures::executor::block_on(watch_loop(tx, stop_rx, waker));
    });
    Watcher {
        stop: Some(stop_tx),
        rx,
    }
}

pub fn send(request: Request, waker: Waker) -> Receiver<Reply> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let reply = futures::executor::block_on(execute(request));
        if tx.send(reply).is_ok() {
            waker.wake();
        }
    });
    rx
}

async fn watch_loop(tx: Sender<Reply>, mut stop: oneshot::Receiver<()>, waker: Waker) {
    let conn = match with_timeout(Duration::from_secs(10), Connection::system()).await {
        Ok(conn) => conn,
        Err(err) => {
            let _ = tx.send(Err(err));
            waker.wake();
            return;
        }
    };

    let initial = fetch_snapshot(&conn).await;
    let ppd_service = initial
        .as_ref()
        .ok()
        .and_then(|s| s.power_profiles.as_ref())
        .map(|p| p.service_name.clone());

    if tx.send(initial).is_err() {
        return;
    }
    waker.wake();

    let mut streams = SelectAll::new();

    if let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(UPOWER_SERVICE)
        .and_then(|b| b.interface(PROPERTIES_IFACE))
        .and_then(|b| b.member("PropertiesChanged"))
        .map(|b| b.build())
    {
        if let Ok(stream) = MessageStream::for_match_rule(rule, &conn, Some(64)).await {
            streams.push(stream);
        }
    }

    if let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(UPOWER_SERVICE)
        .and_then(|b| b.interface(UPOWER_IFACE))
        .map(|b| b.build())
    {
        if let Ok(stream) = MessageStream::for_match_rule(rule, &conn, Some(32)).await {
            streams.push(stream);
        }
    }

    if let Some(ppd) = ppd_service {
        if let Ok(rule) = MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender(ppd.as_str())
            .and_then(|b| b.interface(PROPERTIES_IFACE))
            .and_then(|b| b.member("PropertiesChanged"))
            .map(|b| b.build())
        {
            if let Ok(stream) = MessageStream::for_match_rule(rule, &conn, Some(32)).await {
                streams.push(stream);
            }
        }
    }

    if streams.is_empty() {
        let _ = stop.await;
        return;
    }

    loop {
        let next_event = pin!(streams.next());
        match select(next_event, &mut stop).await {
            Either::Left((Some(Ok(_)), _)) => {
                let debounce = pin!(futures_timer::Delay::new(Duration::from_millis(150)));
                if matches!(select(debounce, &mut stop).await, Either::Right(_)) {
                    break;
                }
                while let Some(item) = streams.next().now_or_never() {
                    if item.is_none() {
                        return;
                    }
                }
                let snap = fetch_snapshot(&conn).await;
                if tx.send(snap).is_err() {
                    break;
                }
                waker.wake();
            }
            Either::Left((Some(Err(_)), _)) => continue,
            Either::Left((None, _)) | Either::Right(_) => break,
        }
    }
}

async fn execute(request: Request) -> Reply {
    let conn = with_timeout(Duration::from_secs(10), Connection::system()).await?;

    match request {
        Request::Refresh => {}
        Request::SetProfile {
            service_name,
            profile,
        } => {
            let (dest, path, iface) = if service_name == PPD_HADESS_SERVICE {
                (PPD_HADESS_SERVICE, PPD_HADESS_PATH, PPD_HADESS_IFACE)
            } else {
                (PPD_UPOWER_SERVICE, PPD_UPOWER_PATH, PPD_UPOWER_IFACE)
            };
            let proxy = build_proxy(&conn, dest, path, iface)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            with_timeout(
                Duration::from_secs(10),
                proxy.set_property("ActiveProfile", profile.as_dbus_str()),
            )
            .await?;
        }
    }

    fetch_snapshot(&conn).await
}

async fn fetch_snapshot(conn: &Connection) -> Reply {
    let upower = build_proxy(conn, UPOWER_SERVICE, UPOWER_PATH, UPOWER_IFACE)
        .await
        .map_err(|e| friendly_error(&e.to_string()))?;

    let on_battery = with_timeout(
        Duration::from_secs(10),
        upower.get_property::<bool>("OnBattery"),
    )
    .await?;

    let battery = read_system_battery(conn, &upower).await.unwrap_or_default();
    let power_profiles = read_power_profiles(conn).await;
    let chassis = fs::read_to_string("/sys/class/dmi/id/chassis_type").ok();
    let is_laptop = is_laptop_chassis(chassis.as_deref(), battery.present);

    Ok(Snapshot {
        on_battery,
        battery,
        power_profiles,
        is_laptop,
    })
}

async fn read_system_battery(conn: &Connection, upower: &Proxy<'_>) -> zbus::Result<BatteryInfo> {
    let devices: Vec<OwnedObjectPath> = upower.call("EnumerateDevices", &()).await?;
    let mut batteries = Vec::new();

    for path in devices {
        if is_system_battery(conn, path.as_str()).await.unwrap_or(false) {
            batteries.push(path);
        }
    }

    let Some(first) = batteries.first() else {
        // Fallback: some systems expose battery status only through DisplayDevice.
        if let Ok(display) = read_battery_device(conn, DISPLAY_DEVICE_PATH).await {
            if display.present {
                return Ok(display);
            }
        }
        return Ok(BatteryInfo::default());
    };

    let primary = read_battery_device(conn, first.as_str()).await?;
    if batteries.len() == 1 {
        return Ok(primary);
    }

    if let Ok(combined) = read_battery_device(conn, DISPLAY_DEVICE_PATH).await {
        return Ok(BatteryInfo {
            percentage: combined.percentage,
            state: combined.state,
            time_to_empty: combined.time_to_empty,
            time_to_full: combined.time_to_full,
            energy: combined.energy,
            energy_full: combined.energy_full,
            energy_rate: combined.energy_rate,
            ..primary
        });
    }

    Ok(primary)
}

async fn is_system_battery(conn: &Connection, path: &str) -> zbus::Result<bool> {
    let dev = build_proxy(conn, UPOWER_SERVICE, path, UPOWER_DEVICE_IFACE).await?;
    Ok(
        dev.get_property::<u32>("Type").await? == DEVICE_TYPE_BATTERY
            && dev.get_property::<bool>("PowerSupply").await?
            && dev.get_property::<bool>("IsPresent").await?,
    )
}

async fn read_battery_device(conn: &Connection, path: &str) -> zbus::Result<BatteryInfo> {
    let dev = build_proxy(conn, UPOWER_SERVICE, path, UPOWER_DEVICE_IFACE).await?;
    let dev_type = dev.get_property::<u32>("Type").await.unwrap_or(0);
    let present = dev.get_property::<bool>("IsPresent").await.unwrap_or(false)
        && dev_type == DEVICE_TYPE_BATTERY;

    if !present {
        return Ok(BatteryInfo::default());
    }

    let percentage = dev
        .get_property::<f64>("Percentage")
        .await
        .unwrap_or(0.0)
        .clamp(0.0, 100.0);
    let state = BatteryState::from_upower(dev.get_property::<u32>("State").await.unwrap_or(0));
    let time_to_empty = dev.get_property::<i64>("TimeToEmpty").await.unwrap_or(0);
    let time_to_full = dev.get_property::<i64>("TimeToFull").await.unwrap_or(0);
    let capacity = dev.get_property::<f64>("Capacity").await.unwrap_or(0.0);
    let energy = dev.get_property::<f64>("Energy").await.unwrap_or(0.0);
    let energy_full = dev.get_property::<f64>("EnergyFull").await.unwrap_or(0.0);
    let energy_full_design = dev
        .get_property::<f64>("EnergyFullDesign")
        .await
        .unwrap_or(0.0);
    let energy_rate = dev.get_property::<f64>("EnergyRate").await.unwrap_or(0.0);
    let charge_cycles = dev.get_property::<i32>("ChargeCycles").await.unwrap_or(-1);
    let vendor = dev.get_property::<String>("Vendor").await.unwrap_or_default();
    let model = dev.get_property::<String>("Model").await.unwrap_or_default();

    Ok(BatteryInfo {
        present,
        percentage,
        state,
        time_to_empty,
        time_to_full,
        capacity,
        energy,
        energy_full,
        energy_full_design,
        energy_rate,
        charge_cycles,
        vendor,
        model,
    })
}

async fn read_power_profiles(conn: &Connection) -> Option<PowerProfilesInfo> {
    for (dest, path, iface) in [
        (PPD_UPOWER_SERVICE, PPD_UPOWER_PATH, PPD_UPOWER_IFACE),
        (PPD_HADESS_SERVICE, PPD_HADESS_PATH, PPD_HADESS_IFACE),
    ] {
        let Ok(proxy) = build_proxy(conn, dest, path, iface).await else {
            continue;
        };
        let Ok(active_str) = proxy.get_property::<String>("ActiveProfile").await else {
            continue;
        };
        let active = PowerProfileKind::from_dbus_str(&active_str)
            .unwrap_or(PowerProfileKind::Balanced);
        let raw_profiles = proxy
            .get_property::<Vec<HashMap<String, OwnedValue>>>("Profiles")
            .await
            .unwrap_or_default();
        let available = parse_available_profiles(&raw_profiles);
        let performance_degraded = proxy
            .get_property::<String>("PerformanceDegraded")
            .await
            .unwrap_or_default();

        return Some(PowerProfilesInfo {
            service_name: dest.to_string(),
            active,
            available,
            performance_degraded,
        });
    }
    None
}

async fn build_proxy<'a>(
    conn: &Connection,
    dest: &'a str,
    path: &'a str,
    interface: &'a str,
) -> zbus::Result<Proxy<'a>> {
    zbus::proxy::Builder::<Proxy<'a>>::new(conn)
        .destination(dest)?
        .path(path)?
        .interface(interface)?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

async fn with_timeout<F, T, E>(duration: Duration, fut: F) -> Result<T, String>
where
    F: Future<Output = Result<T, E>>,
    E: std::fmt::Display,
{
    let fut = pin!(fut);
    let timer = pin!(futures_timer::Delay::new(duration));
    match select(fut, timer).await {
        Either::Left((res, _)) => res.map_err(|e| friendly_error(&e.to_string())),
        Either::Right(_) => Err(friendly_error("timed out")),
    }
}

fn unwrap_value<'a, 'v>(mut val: &'a Value<'v>) -> &'a Value<'v> {
    while let Value::Value(inner) = val {
        val = inner;
    }
    val
}

pub(super) fn parse_available_profiles(
    raw: &[HashMap<String, OwnedValue>],
) -> Vec<PowerProfileKind> {
    let mut found = Vec::new();
    for entry in raw {
        if let Some(val) = entry.get("Profile") {
            if let Value::Str(s) = unwrap_value(val) {
                if let Some(kind) = PowerProfileKind::from_dbus_str(s.as_str()) {
                    if !found.contains(&kind) {
                        found.push(kind);
                    }
                }
            }
        }
    }

    // Keep consistent UI ordering: Power Saver -> Balanced -> Performance
    let order = [
        PowerProfileKind::PowerSaver,
        PowerProfileKind::Balanced,
        PowerProfileKind::Performance,
    ];
    order.into_iter().filter(|k| found.contains(k)).collect()
}

pub(super) fn is_laptop_chassis(chassis_type: Option<&str>, battery_present: bool) -> bool {
    if battery_present {
        return true;
    }
    matches!(
        chassis_type.map(str::trim),
        Some("8" | "9" | "10" | "11" | "14" | "30" | "31" | "32")
    )
}

pub(super) fn format_duration(seconds: i64) -> Option<String> {
    if seconds <= 0 {
        return None;
    }
    if seconds < 60 {
        return Some("< 1 min".into());
    }
    let total_minutes = (seconds + 30) / 60;
    let hours = total_minutes / 60;
    let mins = total_minutes % 60;
    match (hours, mins) {
        (0, m) => Some(format!("{m} min")),
        (h, 0) => Some(format!("{h}h")),
        (h, m) => Some(format!("{h}h {m}m")),
    }
}

pub(super) fn battery_status_line(battery: &BatteryInfo, on_battery: bool) -> String {
    match battery.state {
        BatteryState::Charging => match format_duration(battery.time_to_full) {
            Some(dur) => format!("Charging · {dur} until full"),
            None => "Charging".into(),
        },
        BatteryState::Discharging => match format_duration(battery.time_to_empty) {
            Some(dur) => format!("On battery · {dur} remaining"),
            None => "On battery".into(),
        },
        BatteryState::FullyCharged => "Fully charged".into(),
        BatteryState::PendingCharge => "Plugged in · Not charging".into(),
        BatteryState::PendingDischarge => "On battery".into(),
        BatteryState::Empty => "Battery empty".into(),
        BatteryState::Unknown => {
            if on_battery {
                "On battery".into()
            } else {
                "Plugged in".into()
            }
        }
    }
}

pub(super) fn degraded_reason_label(reason: &str) -> String {
    match reason.trim() {
        "lap-detected" => "Performance mode is temporarily limited while on a lap.".into(),
        "high-operating-temperature" => {
            "Performance mode is temporarily limited due to high temperature.".into()
        }
        other => format!("Performance mode is temporarily limited ({other})."),
    }
}

pub(super) fn friendly_error(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("serviceunknown")
        || lower.contains("namehasnoowner")
        || lower.contains("upower was not provided")
    {
        return "UPower service is not running.".into();
    }
    if lower.contains("permission") || lower.contains("accessdenied") || lower.contains("not authorized") {
        return "Permission denied when changing power settings.".into();
    }
    if lower.contains("timed out") {
        return "Power service request timed out. Try again.".into();
    }
    format!("Power error: {}", raw.trim())
}
