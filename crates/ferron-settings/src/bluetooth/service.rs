use cpui::Waker;
use futures::{
    FutureExt, StreamExt,
    channel::oneshot,
    future::{Either, select},
    stream::SelectAll,
};
use std::{
    collections::HashMap,
    future::Future,
    pin::pin,
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};
use zbus::{
    Connection, MatchRule, MessageStream, Proxy,
    fdo::{ManagedObjects, ObjectManagerProxy},
    message::Type as MessageType,
    names::OwnedInterfaceName,
    proxy::CacheProperties,
    zvariant::{ObjectPath, OwnedValue, Value},
};

const BLUEZ: &str = "org.bluez";
const ADAPTER_IFACE: &str = "org.bluez.Adapter1";
const DEVICE_IFACE: &str = "org.bluez.Device1";
const BATTERY_IFACE: &str = "org.bluez.Battery1";
const OBJECT_MANAGER_IFACE: &str = "org.freedesktop.DBus.ObjectManager";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";

pub const SCAN_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterInfo {
    pub path: String,
    pub alias: String,
    pub address: String,
    pub powered: bool,
    pub discoverable: bool,
    pub discovering: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BluetoothDevice {
    pub path: String,
    pub address: String,
    pub name: String,
    pub named: bool,
    pub icon: Option<String>,
    pub paired: bool,
    pub trusted: bool,
    pub connected: bool,
    pub rssi: Option<i16>,
    pub battery: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub adapter: Option<AdapterInfo>,
    pub devices: Vec<BluetoothDevice>,
}

pub enum Request {
    Refresh,
    Power { adapter: String, enabled: bool },
    Discoverable { adapter: String, enabled: bool },
    StartScan { adapter: String },
    StopScan { adapter: String },
    Connect { device: String },
    Disconnect { device: String },
    Pair { device: String },
    Trust { device: String, trusted: bool },
    Forget { adapter: String, device: String },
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

pub struct ScanTimer {
    stop: Option<oneshot::Sender<()>>,
}

impl Drop for ScanTimer {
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

pub fn spawn_scan_timeout(adapter: String, duration: Duration, waker: Waker) -> ScanTimer {
    let (stop_tx, mut stop_rx) = oneshot::channel();
    std::thread::spawn(move || {
        futures::executor::block_on(async move {
            let delay = pin!(futures_timer::Delay::new(duration));
            if matches!(select(delay, &mut stop_rx).await, Either::Left(_)) {
                if let Ok(conn) = Connection::system().await {
                    let _ = stop_discovery_on(&conn, &adapter, Duration::from_secs(5)).await;
                }
                waker.wake();
            }
        });
    });
    ScanTimer {
        stop: Some(stop_tx),
    }
}

pub fn stop_discovery_background(adapter: String) {
    std::thread::spawn(move || {
        futures::executor::block_on(async move {
            if let Ok(conn) = Connection::system().await {
                let _ = stop_discovery_on(&conn, &adapter, Duration::from_secs(3)).await;
            }
        });
    });
}

pub fn stop_discovery_bounded(adapter: &str, timeout: Duration) {
    let adapter = adapter.to_owned();
    futures::executor::block_on(async move {
        let work = async {
            if let Ok(conn) = Connection::system().await {
                let _ = stop_discovery_on(&conn, &adapter, timeout).await;
            }
        };
        let work = pin!(work);
        let timer = pin!(futures_timer::Delay::new(timeout));
        let _ = select(work, timer).await;
    });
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
    if tx.send(initial).is_err() {
        return;
    }
    waker.wake();

    let mut streams = SelectAll::new();

    if let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(BLUEZ)
        .and_then(|b| b.interface(OBJECT_MANAGER_IFACE))
        .map(|b| b.build())
    {
        if let Ok(stream) = MessageStream::for_match_rule(rule, &conn, Some(64)).await {
            streams.push(stream);
        }
    }

    if let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(BLUEZ)
        .and_then(|b| b.interface(PROPERTIES_IFACE))
        .and_then(|b| b.member("PropertiesChanged"))
        .map(|b| b.build())
    {
        if let Ok(stream) = MessageStream::for_match_rule(rule, &conn, Some(64)).await {
            streams.push(stream);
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
        Request::Power { adapter, enabled } => {
            let p = proxy(&conn, &adapter, ADAPTER_IFACE)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            with_timeout(Duration::from_secs(10), p.set_property("Powered", enabled)).await?;
        }
        Request::Discoverable { adapter, enabled } => {
            let p = proxy(&conn, &adapter, ADAPTER_IFACE)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            with_timeout(
                Duration::from_secs(10),
                p.set_property("Discoverable", enabled),
            )
            .await?;
        }
        Request::StartScan { adapter } => {
            let p = proxy(&conn, &adapter, ADAPTER_IFACE)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            if let Err(err) = with_timeout(
                Duration::from_secs(10),
                p.call::<_, _, ()>("StartDiscovery", &()),
            )
            .await
            {
                if !err.contains("already in progress") {
                    return Err(err);
                }
            }
        }
        Request::StopScan { adapter } => {
            let _ = stop_discovery_on(&conn, &adapter, Duration::from_secs(5)).await;
        }
        Request::Connect { device } => {
            let p = proxy(&conn, &device, DEVICE_IFACE)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            with_timeout(Duration::from_secs(20), p.call::<_, _, ()>("Connect", &())).await?;
        }
        Request::Disconnect { device } => {
            let p = proxy(&conn, &device, DEVICE_IFACE)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            with_timeout(
                Duration::from_secs(10),
                p.call::<_, _, ()>("Disconnect", &()),
            )
            .await?;
        }
        Request::Pair { device } => {
            let p = proxy(&conn, &device, DEVICE_IFACE)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            with_timeout(Duration::from_secs(30), p.call::<_, _, ()>("Pair", &())).await?;
            let _ = with_timeout(Duration::from_secs(5), p.set_property("Trusted", true)).await;
            let _ =
                with_timeout(Duration::from_secs(20), p.call::<_, _, ()>("Connect", &())).await;
        }
        Request::Trust { device, trusted } => {
            let p = proxy(&conn, &device, DEVICE_IFACE)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            with_timeout(Duration::from_secs(10), p.set_property("Trusted", trusted)).await?;
        }
        Request::Forget { adapter, device } => {
            let p = proxy(&conn, &adapter, ADAPTER_IFACE)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            let dev_path = ObjectPath::try_from(device.as_str())
                .map_err(|e| format!("Invalid device path: {e}"))?;
            with_timeout(
                Duration::from_secs(10),
                p.call::<_, _, ()>("RemoveDevice", &(dev_path,)),
            )
            .await?;
        }
    }

    fetch_snapshot(&conn).await
}

async fn stop_discovery_on(
    conn: &Connection,
    adapter: &str,
    timeout: Duration,
) -> Result<(), String> {
    let p = proxy(conn, adapter, ADAPTER_IFACE)
        .await
        .map_err(|e| friendly_error(&e.to_string()))?;
    match with_timeout(timeout, p.call::<_, _, ()>("StopDiscovery", &())).await {
        Ok(()) => Ok(()),
        Err(err) if is_benign_stop_error(&err) => Ok(()),
        Err(err) => Err(err),
    }
}

async fn fetch_snapshot(conn: &Connection) -> Reply {
    let om = ObjectManagerProxy::builder(conn)
        .destination(BLUEZ)
        .and_then(|b| b.path("/"))
        .map_err(|e| friendly_error(&e.to_string()))?
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .map_err(|e| friendly_error(&e.to_string()))?;

    let objects = with_timeout(Duration::from_secs(10), om.get_managed_objects()).await?;
    Ok(parse_managed_objects(&objects))
}

async fn proxy<'a>(conn: &Connection, path: &'a str, interface: &'a str) -> zbus::Result<Proxy<'a>> {
    zbus::proxy::Builder::<Proxy<'a>>::new(conn)
        .destination(BLUEZ)?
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

fn get_iface<'a>(
    ifaces: &'a HashMap<OwnedInterfaceName, HashMap<String, OwnedValue>>,
    name: &str,
) -> Option<&'a HashMap<String, OwnedValue>> {
    ifaces.iter().find(|(k, _)| k.as_str() == name).map(|(_, v)| v)
}

fn unwrap_value<'a, 'v>(mut val: &'a Value<'v>) -> &'a Value<'v> {
    while let Value::Value(inner) = val {
        val = inner;
    }
    val
}

fn prop_bool(map: &HashMap<String, OwnedValue>, key: &str) -> Option<bool> {
    match unwrap_value(map.get(key)?) {
        Value::Bool(v) => Some(*v),
        _ => None,
    }
}

fn prop_str<'a>(map: &'a HashMap<String, OwnedValue>, key: &str) -> Option<&'a str> {
    match unwrap_value(map.get(key)?) {
        Value::Str(s) => Some(s.as_str()),
        _ => None,
    }
}

fn prop_path<'a>(map: &'a HashMap<String, OwnedValue>, key: &str) -> Option<&'a str> {
    match unwrap_value(map.get(key)?) {
        Value::ObjectPath(p) => Some(p.as_str()),
        _ => None,
    }
}

fn prop_i16(map: &HashMap<String, OwnedValue>, key: &str) -> Option<i16> {
    match unwrap_value(map.get(key)?) {
        Value::I16(v) => Some(*v),
        _ => None,
    }
}

fn prop_u8(map: &HashMap<String, OwnedValue>, key: &str) -> Option<u8> {
    match unwrap_value(map.get(key)?) {
        Value::U8(v) => Some(*v),
        _ => None,
    }
}

pub(super) fn is_mac_like_name(name: &str, address: &str) -> bool {
    let norm_name = name.trim().replace('-', ":");
    let norm_addr = address.trim().replace('-', ":");
    !norm_addr.is_empty() && norm_name.eq_ignore_ascii_case(&norm_addr)
}

pub(super) fn parse_managed_objects(objects: &ManagedObjects) -> Snapshot {
    let mut adapters: Vec<AdapterInfo> = objects
        .iter()
        .filter_map(|(path, ifaces)| {
            let props = get_iface(ifaces, ADAPTER_IFACE)?;
            let alias = prop_str(props, "Alias")
                .or_else(|| prop_str(props, "Name"))
                .unwrap_or("Bluetooth Adapter")
                .to_string();
            Some(AdapterInfo {
                path: path.as_str().to_string(),
                alias,
                address: prop_str(props, "Address").unwrap_or_default().to_string(),
                powered: prop_bool(props, "Powered").unwrap_or(false),
                discoverable: prop_bool(props, "Discoverable").unwrap_or(false),
                discovering: prop_bool(props, "Discovering").unwrap_or(false),
            })
        })
        .collect();

    adapters.sort_by(|a, b| a.path.cmp(&b.path));
    let adapter = adapters.into_iter().next();

    let Some(selected_adapter) = adapter else {
        return Snapshot::default();
    };

    let adapter_prefix = format!("{}/", selected_adapter.path);

    let mut devices: Vec<BluetoothDevice> = objects
        .iter()
        .filter_map(|(path, ifaces)| {
            let props = get_iface(ifaces, DEVICE_IFACE)?;
            let belongs = prop_path(props, "Adapter")
                .map(|a| a == selected_adapter.path)
                .unwrap_or_else(|| path.as_str().starts_with(&adapter_prefix));
            if !belongs {
                return None;
            }

            let address = prop_str(props, "Address").unwrap_or_default().to_string();
            let raw_name = prop_str(props, "Name")
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let raw_alias = prop_str(props, "Alias")
                .map(str::trim)
                .filter(|s| !s.is_empty());

            let named = raw_name.is_some()
                || raw_alias.is_some_and(|alias| !is_mac_like_name(alias, &address));

            let name = raw_alias
                .or(raw_name)
                .filter(|s| !s.is_empty())
                .unwrap_or(&address)
                .to_string();

            let battery = get_iface(ifaces, BATTERY_IFACE)
                .and_then(|b| prop_u8(b, "Percentage"))
                .map(|pct| pct.min(100));

            Some(BluetoothDevice {
                path: path.as_str().to_string(),
                address,
                name,
                named,
                icon: prop_str(props, "Icon").map(str::to_string),
                paired: prop_bool(props, "Paired").unwrap_or(false),
                trusted: prop_bool(props, "Trusted").unwrap_or(false),
                connected: prop_bool(props, "Connected").unwrap_or(false),
                rssi: prop_i16(props, "RSSI"),
                battery,
            })
        })
        .collect();

    sort_devices(&mut devices);

    Snapshot {
        adapter: Some(selected_adapter),
        devices,
    }
}

pub(super) fn sort_devices(devices: &mut [BluetoothDevice]) {
    devices.sort_by(|a, b| {
        let group = |d: &BluetoothDevice| -> u8 {
            if d.connected {
                0
            } else if d.paired {
                1
            } else {
                2
            }
        };
        group(a)
            .cmp(&group(b))
            .then_with(|| b.named.cmp(&a.named))
            .then_with(|| {
                if !a.connected && !a.paired {
                    // Nearby devices: strongest RSSI first (None last)
                    match (a.rssi, b.rssi) {
                        (Some(ra), Some(rb)) => rb.cmp(&ra),
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        (None, None) => std::cmp::Ordering::Equal,
                    }
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.address.cmp(&b.address))
    });
}

pub(super) fn device_type_label(icon: Option<&str>) -> &'static str {
    match icon.unwrap_or_default() {
        "audio-headphones" | "audio-headset" => "Headphones",
        "audio-card" | "audio-speakers" => "Speaker",
        "input-keyboard" => "Keyboard",
        "input-mouse" => "Mouse",
        "input-gaming" => "Controller",
        "phone" | "smartphone" => "Phone",
        "computer" | "laptop" => "Computer",
        "camera-photo" | "camera-video" => "Camera",
        _ => "Bluetooth device",
    }
}

fn is_benign_stop_error(msg: &str) -> bool {
    let lower = msg.to_lowercase();
    lower.contains("no discovery") || lower.contains("not ready")
}

pub(super) fn friendly_error(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("serviceunknown")
        || lower.contains("namehasnoowner")
        || lower.contains("org.bluez was not provided")
    {
        return "Bluetooth service (BlueZ) is not running.".into();
    }
    if lower.contains("notready") || lower.contains("rfkill") {
        return "Bluetooth adapter is unavailable or blocked by a hardware switch.".into();
    }
    if lower.contains("authenticationfailed")
        || lower.contains("authenticationrejected")
        || lower.contains("authenticationcanceled")
    {
        return "Pairing was rejected or canceled. Try pairing again.".into();
    }
    if lower.contains("alreadyexists") {
        return "This device is already paired.".into();
    }
    if lower.contains("page-timeout") || lower.contains("timed out") || lower.contains("timeout") {
        return "Device did not respond. Make sure it is turned on and in range.".into();
    }
    if lower.contains("profile-unavailable") || lower.contains("protocol not available") {
        return "Device profile is unavailable. Ensure PipeWire/WirePlumber Bluetooth support is running.".into();
    }
    if lower.contains("inprogress") {
        return "Another Bluetooth operation is already in progress.".into();
    }
    if lower.contains("accessdenied") || lower.contains("permission") {
        return "Permission denied by BlueZ. Check your user's Bluetooth permissions.".into();
    }
    format!("Bluetooth error: {}", raw.trim())
}
