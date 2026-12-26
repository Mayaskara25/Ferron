use cpui::Waker;
use futures::{
    FutureExt, StreamExt,
    channel::oneshot,
    future::{Either, select},
    stream::SelectAll,
};
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    net::Ipv4Addr,
    pin::pin,
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};
use zbus::{
    Connection, MatchRule, MessageStream, Proxy,
    message::Type as MessageType,
    proxy::CacheProperties,
    zvariant::{Array, ObjectPath, OwnedObjectPath, OwnedValue, Str, Value},
};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const NM_SETTINGS_IFACE: &str = "org.freedesktop.NetworkManager.Settings";
const NM_SETTINGS_CONN_IFACE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const NM_DEVICE_IFACE: &str = "org.freedesktop.NetworkManager.Device";
const NM_WIRED_IFACE: &str = "org.freedesktop.NetworkManager.Device.Wired";
const NM_ACTIVE_IFACE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const NM_IP4_IFACE: &str = "org.freedesktop.NetworkManager.IP4Config";
const NM_IP6_IFACE: &str = "org.freedesktop.NetworkManager.IP6Config";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";

const NM_DEVICE_TYPE_ETHERNET: u32 = 1;
const ETHERNET_CONN_TYPE: &str = "802-3-ethernet";

pub type SettingsMap = HashMap<String, HashMap<String, OwnedValue>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ipv4Method {
    #[default]
    Auto,
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SavedIpv4 {
    pub method: Ipv4Method,
    pub address: String,
    pub prefix: u32,
    pub gateway: String,
    pub dns: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedProfile {
    pub path: String,
    pub name: String,
    pub interface_name: Option<String>,
    pub autoconnect: bool,
    pub ipv4: SavedIpv4,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WiredDevice {
    pub path: String,
    pub interface: String,
    pub state: u32,
    pub carrier: bool,
    pub speed_mbps: u32,
    pub hw_address: String,
    pub active_connection_name: Option<String>,
    pub active_profile_path: Option<String>,
    pub ip4_address: String,
    pub ip4_cidr: String,
    pub ip4_gateway: String,
    pub ip4_dns: Vec<String>,
    pub ip6_address: String,
    pub profiles: Vec<SavedProfile>,
}

impl WiredDevice {
    pub fn is_connected(&self) -> bool {
        self.state == 100
    }

    pub fn is_connecting(&self) -> bool {
        (40..=90).contains(&self.state)
    }

    pub fn status_label(&self) -> &'static str {
        device_state_label(self.state, self.carrier)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub devices: Vec<WiredDevice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ipv4Form {
    pub method: Ipv4Method,
    pub address: String,
    pub prefix: String,
    pub gateway: String,
    pub dns: String,
    pub autoconnect: bool,
}

impl Ipv4Form {
    pub fn from_profile(profile: &SavedProfile) -> Self {
        let prefix = if profile.ipv4.prefix > 0 {
            profile.ipv4.prefix.to_string()
        } else {
            "24".into()
        };
        Self {
            method: profile.ipv4.method,
            address: profile.ipv4.address.clone(),
            prefix,
            gateway: profile.ipv4.gateway.clone(),
            dns: profile.ipv4.dns.join(", "),
            autoconnect: profile.autoconnect,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ipv4EditPayload {
    pub method: Ipv4Method,
    pub address: Option<Ipv4Addr>,
    pub prefix: Option<u32>,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
    pub autoconnect: bool,
}

pub enum Request {
    Refresh,
    Connect {
        device_path: String,
        connection_path: Option<String>,
    },
    Disconnect {
        device_path: String,
    },
    UpdateIpv4 {
        device_path: String,
        connection_path: String,
        payload: Ipv4EditPayload,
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
    if tx.send(initial).is_err() {
        return;
    }
    waker.wake();

    let mut streams = SelectAll::new();

    let rules = [
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender(NM)
            .and_then(|b| b.interface(NM))
            .map(|b| b.build()),
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender(NM)
            .and_then(|b| b.interface(NM_DEVICE_IFACE))
            .and_then(|b| b.member("StateChanged"))
            .map(|b| b.build()),
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender(NM)
            .and_then(|b| b.interface(PROPERTIES_IFACE))
            .and_then(|b| b.member("PropertiesChanged"))
            .and_then(|b| b.arg(0, NM_WIRED_IFACE))
            .map(|b| b.build()),
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender(NM)
            .and_then(|b| b.interface(NM_SETTINGS_IFACE))
            .map(|b| b.build()),
    ];

    for rule in rules.into_iter().flatten() {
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
        Request::Connect {
            device_path,
            connection_path,
        } => {
            let nm = nm_proxy(&conn, NM_PATH, NM)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            let dev_obj = ObjectPath::try_from(device_path.as_str())
                .map_err(|e| format!("Invalid device path: {e}"))?;
            let root_obj = ObjectPath::try_from("/")
                .map_err(|e| format!("Invalid object path: {e}"))?;

            if let Some(conn_path) = connection_path {
                let conn_obj = ObjectPath::try_from(conn_path.as_str())
                    .map_err(|e| format!("Invalid connection path: {e}"))?;
                with_timeout(
                    Duration::from_secs(15),
                    nm.call::<_, _, OwnedObjectPath>(
                        "ActivateConnection",
                        &(conn_obj, dev_obj, root_obj),
                    ),
                )
                .await?;
            } else {
                let empty: SettingsMap = HashMap::new();
                with_timeout(
                    Duration::from_secs(15),
                    nm.call::<_, _, (OwnedObjectPath, OwnedObjectPath)>(
                        "AddAndActivateConnection",
                        &(empty, dev_obj, root_obj),
                    ),
                )
                .await?;
            }
            futures_timer::Delay::new(Duration::from_millis(400)).await;
        }
        Request::Disconnect { device_path } => {
            let dev = nm_proxy(&conn, &device_path, NM_DEVICE_IFACE)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            with_timeout(
                Duration::from_secs(10),
                dev.call::<_, _, ()>("Disconnect", &()),
            )
            .await?;
            futures_timer::Delay::new(Duration::from_millis(300)).await;
        }
        Request::UpdateIpv4 {
            device_path,
            connection_path,
            payload,
        } => {
            let conn_proxy = nm_proxy(&conn, &connection_path, NM_SETTINGS_CONN_IFACE)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            let mut settings: SettingsMap = with_timeout(
                Duration::from_secs(10),
                conn_proxy.call("GetSettings", &()),
            )
            .await?;

            patch_ipv4_settings(&mut settings, &payload)?;

            with_timeout(
                Duration::from_secs(10),
                conn_proxy.call::<_, _, ()>("Update", &(settings,)),
            )
            .await?;

            // Re-activate profile so NetworkManager applies the new IPv4 settings immediately.
            let nm = nm_proxy(&conn, NM_PATH, NM)
                .await
                .map_err(|e| friendly_error(&e.to_string()))?;
            let conn_obj = ObjectPath::try_from(connection_path.as_str())
                .map_err(|e| format!("Invalid connection path: {e}"))?;
            let dev_obj = ObjectPath::try_from(device_path.as_str())
                .map_err(|e| format!("Invalid device path: {e}"))?;
            let root_obj = ObjectPath::try_from("/")
                .map_err(|e| format!("Invalid object path: {e}"))?;
            let _ = with_timeout(
                Duration::from_secs(15),
                nm.call::<_, _, OwnedObjectPath>(
                    "ActivateConnection",
                    &(conn_obj, dev_obj, root_obj),
                ),
            )
            .await;
            futures_timer::Delay::new(Duration::from_millis(400)).await;
        }
    }

    fetch_snapshot(&conn).await
}

async fn fetch_snapshot(conn: &Connection) -> Reply {
    let nm = nm_proxy(conn, NM_PATH, NM)
        .await
        .map_err(|e| friendly_error(&e.to_string()))?;
    let device_paths: Vec<OwnedObjectPath> =
        with_timeout(Duration::from_secs(10), nm.call("GetDevices", &())).await?;

    let saved_profiles = load_saved_ethernet_profiles(conn).await;
    let mut devices = Vec::new();

    for path in device_paths {
        if let Ok(Some(dev)) = read_wired_device(conn, path.as_str(), &saved_profiles).await {
            devices.push(dev);
        }
    }

    devices.sort_by(|a, b| a.interface.cmp(&b.interface));
    Ok(Snapshot { devices })
}

async fn load_saved_ethernet_profiles(conn: &Connection) -> Vec<SavedProfile> {
    let Ok(settings_proxy) = nm_proxy(conn, NM_SETTINGS_PATH, NM_SETTINGS_IFACE).await else {
        return Vec::new();
    };
    let Ok(paths) = settings_proxy
        .call::<_, _, Vec<OwnedObjectPath>>("ListConnections", &())
        .await
    else {
        return Vec::new();
    };

    let mut profiles = Vec::new();
    for path in paths {
        let Ok(conn_proxy) = nm_proxy(conn, path.as_str(), NM_SETTINGS_CONN_IFACE).await else {
            continue;
        };
        let Ok(settings) = conn_proxy.call::<_, _, SettingsMap>("GetSettings", &()).await else {
            continue;
        };
        if let Some(profile) = parse_ethernet_profile(path.as_str(), &settings) {
            profiles.push(profile);
        }
    }
    profiles.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    profiles
}

async fn read_wired_device(
    conn: &Connection,
    path: &str,
    all_profiles: &[SavedProfile],
) -> zbus::Result<Option<WiredDevice>> {
    let dev = nm_proxy(conn, path, NM_DEVICE_IFACE).await?;
    if dev.get_property::<u32>("DeviceType").await? != NM_DEVICE_TYPE_ETHERNET {
        return Ok(None);
    }

    let interface: String = dev.get_property("Interface").await.unwrap_or_default();
    let state: u32 = dev.get_property("State").await.unwrap_or(0);
    let active_path: Option<OwnedObjectPath> = dev.get_property("ActiveConnection").await.ok();
    let ip4_path: Option<OwnedObjectPath> = dev.get_property("Ip4Config").await.ok();
    let ip6_path: Option<OwnedObjectPath> = dev.get_property("Ip6Config").await.ok();
    let available_paths: Vec<OwnedObjectPath> = dev
        .get_property("AvailableConnections")
        .await
        .unwrap_or_default();

    let wired = nm_proxy(conn, path, NM_WIRED_IFACE).await?;
    let carrier: bool = wired.get_property("Carrier").await.unwrap_or(false);
    let speed_mbps: u32 = wired.get_property("Speed").await.unwrap_or(0);
    let hw_address: String = wired.get_property("HwAddress").await.unwrap_or_default();

    let mut active_connection_name = None;
    let mut active_profile_path = None;
    if let Some(ap) = active_path.as_ref().filter(|p| p.as_str() != "/") {
        if let Ok(active_proxy) = nm_proxy(conn, ap.as_str(), NM_ACTIVE_IFACE).await {
            active_connection_name = active_proxy.get_property::<String>("Id").await.ok();
            active_profile_path = active_proxy
                .get_property::<OwnedObjectPath>("Connection")
                .await
                .ok()
                .filter(|p| p.as_str() != "/")
                .map(|p| p.as_str().to_string());
        }
    }

    let (ip4_address, ip4_cidr, ip4_gateway, ip4_dns) =
        if let Some(ip4p) = ip4_path.as_ref().filter(|p| p.as_str() != "/") {
            read_ip4_config(conn, ip4p.as_str()).await
        } else {
            (String::new(), String::new(), String::new(), Vec::new())
        };

    let ip6_address = if let Some(ip6p) = ip6_path.as_ref().filter(|p| p.as_str() != "/") {
        read_ip6_config(conn, ip6p.as_str()).await
    } else {
        String::new()
    };

    let avail_set: HashSet<&str> = available_paths.iter().map(|p| p.as_str()).collect();
    let profiles: Vec<SavedProfile> = all_profiles
        .iter()
        .filter(|p| {
            avail_set.contains(p.path.as_str())
                || active_profile_path.as_deref() == Some(p.path.as_str())
                || p.interface_name.is_none()
                || p.interface_name.as_deref() == Some(interface.as_str())
        })
        .cloned()
        .collect();

    Ok(Some(WiredDevice {
        path: path.to_string(),
        interface,
        state,
        carrier,
        speed_mbps,
        hw_address,
        active_connection_name,
        active_profile_path,
        ip4_address,
        ip4_cidr,
        ip4_gateway,
        ip4_dns,
        ip6_address,
        profiles,
    }))
}

async fn read_ip4_config(conn: &Connection, path: &str) -> (String, String, String, Vec<String>) {
    let Ok(proxy) = nm_proxy(conn, path, NM_IP4_IFACE).await else {
        return (String::new(), String::new(), String::new(), Vec::new());
    };

    let mut addr = String::new();
    let mut cidr = String::new();
    if let Ok(addr_data) = proxy
        .get_property::<Vec<HashMap<String, OwnedValue>>>("AddressData")
        .await
    {
        if let Some(first) = addr_data.first() {
            if let Some(ip) = prop_str(first, "address") {
                addr = ip.to_string();
                cidr = match prop_u32(first, "prefix") {
                    Some(prefix) => format!("{ip}/{prefix}"),
                    None => ip.to_string(),
                };
            }
        }
    }

    let gateway: String = proxy.get_property("Gateway").await.unwrap_or_default();

    let mut dns = Vec::new();
    if let Ok(ns_data) = proxy
        .get_property::<Vec<HashMap<String, OwnedValue>>>("NameserverData")
        .await
    {
        for entry in &ns_data {
            if let Some(ip) = prop_str(entry, "address") {
                dns.push(ip.to_string());
            }
        }
    }
    if dns.is_empty() {
        if let Ok(ns_u32) = proxy.get_property::<Vec<u32>>("Nameservers").await {
            for raw in ns_u32 {
                dns.push(Ipv4Addr::from(raw.to_ne_bytes()).to_string());
            }
        }
    }

    (addr, cidr, gateway, dns)
}

async fn read_ip6_config(conn: &Connection, path: &str) -> String {
    let Ok(proxy) = nm_proxy(conn, path, NM_IP6_IFACE).await else {
        return String::new();
    };
    let Ok(addr_data) = proxy
        .get_property::<Vec<HashMap<String, OwnedValue>>>("AddressData")
        .await
    else {
        return String::new();
    };
    let mut fallback = String::new();
    for entry in &addr_data {
        if let Some(ip) = prop_str(entry, "address") {
            let formatted = match prop_u32(entry, "prefix") {
                Some(prefix) => format!("{ip}/{prefix}"),
                None => ip.to_string(),
            };
            if !ip.starts_with("fe80:") {
                return formatted;
            }
            if fallback.is_empty() {
                fallback = formatted;
            }
        }
    }
    fallback
}

async fn nm_proxy<'a>(
    conn: &Connection,
    path: &'a str,
    interface: &'a str,
) -> zbus::Result<Proxy<'a>> {
    zbus::proxy::Builder::<Proxy<'a>>::new(conn)
        .destination(NM)?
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

fn prop_str<'a>(map: &'a HashMap<String, OwnedValue>, key: &str) -> Option<&'a str> {
    match unwrap_value(map.get(key)?) {
        Value::Str(s) => Some(s.as_str()),
        _ => None,
    }
}

fn prop_bool(map: &HashMap<String, OwnedValue>, key: &str) -> Option<bool> {
    match unwrap_value(map.get(key)?) {
        Value::Bool(v) => Some(*v),
        _ => None,
    }
}

fn prop_u32(map: &HashMap<String, OwnedValue>, key: &str) -> Option<u32> {
    match unwrap_value(map.get(key)?) {
        Value::U32(v) => Some(*v),
        _ => None,
    }
}

pub(super) fn parse_ethernet_profile(path: &str, settings: &SettingsMap) -> Option<SavedProfile> {
    let conn = settings.get("connection")?;
    if prop_str(conn, "type")? != ETHERNET_CONN_TYPE {
        return None;
    }
    let name = prop_str(conn, "id")
        .filter(|s| !s.is_empty())
        .unwrap_or("Wired connection")
        .to_string();
    let interface_name = prop_str(conn, "interface-name")
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let autoconnect = prop_bool(conn, "autoconnect").unwrap_or(true);
    let ipv4 = settings
        .get("ipv4")
        .map(parse_ipv4_section)
        .unwrap_or_default();

    Some(SavedProfile {
        path: path.to_string(),
        name,
        interface_name,
        autoconnect,
        ipv4,
    })
}

fn parse_ipv4_section(ipv4: &HashMap<String, OwnedValue>) -> SavedIpv4 {
    let method = match prop_str(ipv4, "method") {
        Some("manual") => Ipv4Method::Manual,
        _ => Ipv4Method::Auto,
    };

    let mut address = String::new();
    let mut prefix = 24u32;
    let mut gateway = prop_str(ipv4, "gateway").unwrap_or_default().to_string();

    if let Some(val) = ipv4.get("address-data") {
        if let Value::Array(arr) = unwrap_value(val) {
            if let Some(first) = arr.inner().first() {
                if let Value::Dict(dict) = unwrap_value(first) {
                    for (k, v) in dict.iter() {
                        if let Value::Str(key) = unwrap_value(k) {
                            match key.as_str() {
                                "address" => {
                                    if let Value::Str(s) = unwrap_value(v) {
                                        address = s.as_str().to_string();
                                    }
                                }
                                "prefix" => {
                                    if let Value::U32(p) = unwrap_value(v) {
                                        prefix = *p;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }

    if address.is_empty() {
        if let Some(val) = ipv4.get("addresses") {
            if let Value::Array(arr) = unwrap_value(val) {
                if let Some(first) = arr.inner().first() {
                    if let Value::Array(tuple) = unwrap_value(first) {
                        let nums: Vec<u32> = tuple
                            .inner()
                            .iter()
                            .filter_map(|item| match unwrap_value(item) {
                                Value::U32(n) => Some(*n),
                                _ => None,
                            })
                            .collect();
                        if nums.len() >= 2 {
                            address = Ipv4Addr::from(nums[0].to_ne_bytes()).to_string();
                            prefix = nums[1];
                            if gateway.is_empty() && nums.len() >= 3 && nums[2] != 0 {
                                gateway = Ipv4Addr::from(nums[2].to_ne_bytes()).to_string();
                            }
                        }
                    }
                }
            }
        }
    }

    let mut dns = Vec::new();
    if let Some(val) = ipv4.get("dns-data") {
        if let Value::Array(arr) = unwrap_value(val) {
            for item in arr.inner() {
                if let Value::Str(s) = unwrap_value(item) {
                    dns.push(s.as_str().to_string());
                }
            }
        }
    }
    if dns.is_empty() {
        if let Some(val) = ipv4.get("dns") {
            if let Value::Array(arr) = unwrap_value(val) {
                for item in arr.inner() {
                    if let Value::U32(raw) = unwrap_value(item) {
                        dns.push(Ipv4Addr::from(raw.to_ne_bytes()).to_string());
                    }
                }
            }
        }
    }

    SavedIpv4 {
        method,
        address,
        prefix,
        gateway,
        dns,
    }
}

pub(super) fn validate_ipv4_form(form: &Ipv4Form) -> Result<Ipv4EditPayload, String> {
    let mut dns = Vec::new();
    for token in form
        .dns
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
    {
        let ip = token
            .parse::<Ipv4Addr>()
            .map_err(|_| format!("Invalid DNS server address: \"{token}\""))?;
        if ip.is_unspecified() {
            return Err("DNS server address cannot be 0.0.0.0.".into());
        }
        dns.push(ip);
    }

    match form.method {
        Ipv4Method::Auto => Ok(Ipv4EditPayload {
            method: Ipv4Method::Auto,
            address: None,
            prefix: None,
            gateway: None,
            dns,
            autoconnect: form.autoconnect,
        }),
        Ipv4Method::Manual => {
            let raw_addr = form.address.trim();
            if raw_addr.is_empty() {
                return Err("Enter an IPv4 address for manual configuration.".into());
            }
            let (addr_part, inline_prefix) = match raw_addr.split_once('/') {
                Some((a, p)) => (a.trim(), Some(p.trim())),
                None => (raw_addr, None),
            };
            let address = addr_part
                .parse::<Ipv4Addr>()
                .map_err(|_| format!("Invalid IPv4 address: \"{addr_part}\""))?;
            if address.is_unspecified() {
                return Err("IPv4 address cannot be 0.0.0.0.".into());
            }

            let prefix_str = match inline_prefix {
                Some(p) if !p.is_empty() => p,
                _ => form.prefix.trim(),
            };
            let prefix = prefix_str
                .parse::<u32>()
                .map_err(|_| "Prefix length must be a number between 1 and 32.".to_string())?;
            if !(1..=32).contains(&prefix) {
                return Err("Prefix length must be between 1 and 32.".into());
            }

            let gw_str = form.gateway.trim();
            let gateway = if gw_str.is_empty() {
                None
            } else {
                let gw = gw_str
                    .parse::<Ipv4Addr>()
                    .map_err(|_| format!("Invalid gateway address: \"{gw_str}\""))?;
                if gw.is_unspecified() {
                    return Err("Gateway address cannot be 0.0.0.0.".into());
                }
                Some(gw)
            };

            Ok(Ipv4EditPayload {
                method: Ipv4Method::Manual,
                address: Some(address),
                prefix: Some(prefix),
                gateway,
                dns,
                autoconnect: form.autoconnect,
            })
        }
    }
}

pub(super) fn patch_ipv4_settings(
    settings: &mut SettingsMap,
    payload: &Ipv4EditPayload,
) -> Result<(), String> {
    settings
        .entry("connection".to_string())
        .or_default()
        .insert("autoconnect".to_string(), OwnedValue::from(payload.autoconnect));

    let ipv4 = settings.entry("ipv4".to_string()).or_default();
    for key in [
        "addresses",
        "address-data",
        "gateway",
        "dns",
        "dns-data",
        "ignore-auto-dns",
    ] {
        ipv4.remove(key);
    }

    match payload.method {
        Ipv4Method::Auto => {
            ipv4.insert("method".to_string(), OwnedValue::from(Str::from("auto")));
            if !payload.dns.is_empty() {
                let dns_u32: Vec<u32> = payload
                    .dns
                    .iter()
                    .map(|ip| u32::from_ne_bytes(ip.octets()))
                    .collect();
                let dns_val = OwnedValue::try_from(Array::from(dns_u32))
                    .map_err(|e| format!("Failed to encode DNS servers: {e}"))?;
                ipv4.insert("dns".to_string(), dns_val);
                ipv4.insert("ignore-auto-dns".to_string(), OwnedValue::from(true));
            }
        }
        Ipv4Method::Manual => {
            let addr = payload
                .address
                .ok_or_else(|| "Manual IPv4 requires an address.".to_string())?;
            let prefix = payload
                .prefix
                .ok_or_else(|| "Manual IPv4 requires a prefix length.".to_string())?;

            ipv4.insert("method".to_string(), OwnedValue::from(Str::from("manual")));

            let mut entry: HashMap<String, OwnedValue> = HashMap::new();
            entry.insert(
                "address".to_string(),
                OwnedValue::from(Str::from(addr.to_string())),
            );
            entry.insert("prefix".to_string(), OwnedValue::from(prefix));
            let addr_data = OwnedValue::try_from(Array::from(vec![entry]))
                .map_err(|e| format!("Failed to encode IPv4 address data: {e}"))?;
            ipv4.insert("address-data".to_string(), addr_data);

            if let Some(gw) = payload.gateway {
                ipv4.insert(
                    "gateway".to_string(),
                    OwnedValue::from(Str::from(gw.to_string())),
                );
            }

            if !payload.dns.is_empty() {
                let dns_u32: Vec<u32> = payload
                    .dns
                    .iter()
                    .map(|ip| u32::from_ne_bytes(ip.octets()))
                    .collect();
                let dns_val = OwnedValue::try_from(Array::from(dns_u32))
                    .map_err(|e| format!("Failed to encode DNS servers: {e}"))?;
                ipv4.insert("dns".to_string(), dns_val);
            }
        }
    }

    Ok(())
}

pub(super) fn device_state_label(state: u32, carrier: bool) -> &'static str {
    match state {
        100 => "Connected",
        40..=90 => "Connecting",
        110 => "Disconnecting",
        120 => "Connection failed",
        30 => {
            if carrier {
                "Disconnected"
            } else {
                "Cable unplugged"
            }
        }
        20 => "Cable unplugged",
        10 => "Unmanaged",
        _ => "Unknown",
    }
}

pub(super) fn format_speed(speed_mbps: u32) -> String {
    if speed_mbps == 0 {
        "—".into()
    } else if speed_mbps >= 1000 && speed_mbps % 1000 == 0 {
        format!("{} Gbps", speed_mbps / 1000)
    } else {
        format!("{speed_mbps} Mbps")
    }
}

pub(super) fn friendly_error(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("serviceunknown")
        || lower.contains("namehasnoowner")
        || lower.contains("networkmanager was not provided")
    {
        return "NetworkManager service is not running.".into();
    }
    if lower.contains("permission") || lower.contains("not authorized") || lower.contains("accessdenied") {
        return "Permission denied by NetworkManager.".into();
    }
    if lower.contains("timed out") {
        return "NetworkManager request timed out. Try again.".into();
    }
    format!("Network error: {}", raw.trim())
}
