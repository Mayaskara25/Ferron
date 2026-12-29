use std::{fs, path::Path};

use zbus::{Connection, OwnedObjectPath, Proxy, interface, proxy::CacheProperties};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const NM_DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const NM_STATE_ACTIVATED: u32 = 2;

const NM_DEVICE_TYPE_ETHERNET: u32 = 1;
const NM_DEVICE_TYPE_WIFI: u32 = 2;
const NM_DEVICE_TYPE_MODEM: u32 = 8;

const ETHERNET: &str = "802-3-ethernet";
const WIFI: &str = "802-11-wireless";
const GSM: &str = "gsm";
const CDMA: &str = "cdma";

const SYS_CLASS_NET: &str = "/sys/class/net";
const PROC_NET_ROUTE: &str = "/proc/net/route";
const PROC_NET_IPV6_ROUTE: &str = "/proc/net/ipv6_route";
const RTF_UP: u32 = 0x1;
const ARPHRD_ETHER: &str = "1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport {
    Wired,
    Wifi,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActiveConnectionInfo {
    path: String,
    is_default: bool,
    transport: Transport,
}

pub struct EthernetService {
    system_bus: Connection,
}

impl EthernetService {
    pub async fn new() -> zbus::Result<Self> {
        Ok(Self {
            system_bus: Connection::system().await?,
        })
    }

    async fn is_in_use(&self) -> zbus::Result<bool> {
        let kernel_transport = active_default_route_transport();

        match self.read_nm_state().await {
            Ok((primary_path, primary_type, active)) => Ok(resolve_ethernet_in_use(
                primary_path.as_deref(),
                &primary_type,
                &active,
                kernel_transport,
            )),
            Err(error) => match kernel_transport {
                Some(Transport::Wired) => Ok(true),
                Some(Transport::Wifi) => Ok(false),
                Some(Transport::Other) | None => Err(error),
            },
        }
    }

    async fn read_nm_state(
        &self,
    ) -> zbus::Result<(Option<String>, String, Vec<ActiveConnectionInfo>)> {
        let manager = self.proxy(NM_PATH, NM).await?;
        let primary_path = manager
            .get_property::<OwnedObjectPath>("PrimaryConnection")
            .await
            .ok()
            .map(|p| p.as_str().to_owned())
            .filter(|p| !p.is_empty() && p != "/");
        let primary_type: String = manager
            .get_property("PrimaryConnectionType")
            .await
            .unwrap_or_default();

        let paths: Vec<OwnedObjectPath> = manager.get_property("ActiveConnections").await?;
        let mut active = Vec::new();
        for path in &paths {
            // A connection can go away while the list is being read.
            if let Ok(Some(info)) = self.activated_connection(path.as_str()).await {
                active.push(info);
            }
        }
        Ok((primary_path, primary_type, active))
    }

    async fn activated_connection(&self, path: &str) -> zbus::Result<Option<ActiveConnectionInfo>> {
        let connection = self.proxy(path, NM_ACTIVE).await?;
        if connection.get_property::<u32>("State").await? != NM_STATE_ACTIVATED {
            return Ok(None);
        }

        let kind: String = connection.get_property("Type").await?;
        let default4: bool = connection.get_property("Default").await.unwrap_or(false);
        let default6: bool = connection.get_property("Default6").await.unwrap_or(false);
        let device_paths: Vec<OwnedObjectPath> =
            connection.get_property("Devices").await.unwrap_or_default();

        let mut devices = Vec::with_capacity(device_paths.len());
        for dev_path in &device_paths {
            if let Ok(dev) = self.proxy(dev_path.as_str(), NM_DEVICE).await {
                let device_type: u32 = dev.get_property("DeviceType").await.unwrap_or(0);
                let interface: String = dev.get_property("Interface").await.unwrap_or_default();
                devices.push((device_type, interface));
            }
        }

        let transport = classify_connection(&kind, &devices, |iface| {
            classify_sysfs_interface(Path::new(SYS_CLASS_NET), iface)
        });

        Ok(Some(ActiveConnectionInfo {
            path: path.to_owned(),
            is_default: default4 || default6,
            transport,
        }))
    }

    async fn proxy<'a>(&self, path: &'a str, interface: &'a str) -> zbus::Result<Proxy<'a>> {
        zbus::proxy::Builder::new(&self.system_bus)
            .destination(NM)
            .path(path)
            .interface(interface)
            .cache_properties(CacheProperties::No)
            .build()
            .await
    }
}

fn classify_connection(
    kind: &str,
    devices: &[(u32, String)],
    classify_iface: impl Fn(&str) -> Transport,
) -> Transport {
    match kind {
        ETHERNET | GSM | CDMA => return Transport::Wired,
        WIFI => return Transport::Wifi,
        _ => {}
    }

    let mut saw_wifi = false;
    for (device_type, iface) in devices {
        match *device_type {
            NM_DEVICE_TYPE_ETHERNET | NM_DEVICE_TYPE_MODEM => return Transport::Wired,
            NM_DEVICE_TYPE_WIFI => saw_wifi = true,
            _ => {
                if !iface.is_empty() {
                    match classify_iface(iface) {
                        Transport::Wired => return Transport::Wired,
                        Transport::Wifi => saw_wifi = true,
                        Transport::Other => {}
                    }
                }
            }
        }
    }

    if saw_wifi {
        Transport::Wifi
    } else {
        Transport::Other
    }
}

fn active_default_route_transport() -> Option<Transport> {
    let mut ifaces = fs::read_to_string(PROC_NET_ROUTE)
        .ok()
        .map(|s| default_route_interfaces_v4(&s))
        .unwrap_or_default();

    if let Ok(v6) = fs::read_to_string(PROC_NET_IPV6_ROUTE) {
        ifaces.extend(default_route_interfaces_v6(&v6));
    }

    route_transport(&ifaces, |iface| {
        classify_sysfs_interface(Path::new(SYS_CLASS_NET), iface)
    })
}

fn default_route_interfaces_v4(contents: &str) -> Vec<String> {
    let mut routes: Vec<(u32, usize, String)> = Vec::new();
    for (idx, line) in contents.lines().enumerate().skip(1) {
        let mut fields = line.split_whitespace();
        let Some(iface) = fields.next() else {
            continue;
        };
        let Some(dest) = fields.next() else {
            continue;
        };
        let _gateway = fields.next();
        let Some(flags_hex) = fields.next() else {
            continue;
        };
        let _refcnt = fields.next();
        let _use = fields.next();
        let Some(metric_str) = fields.next() else {
            continue;
        };
        let Some(mask) = fields.next() else {
            continue;
        };

        if dest != "00000000" || mask != "00000000" {
            continue;
        }
        let Ok(flags) = u32::from_str_radix(flags_hex, 16) else {
            continue;
        };
        if flags & RTF_UP == 0 {
            continue;
        }
        let metric = metric_str.parse::<u32>().unwrap_or(u32::MAX);
        routes.push((metric, idx, iface.to_owned()));
    }

    routes.sort_by_key(|(metric, idx, _)| (*metric, *idx));
    routes.into_iter().map(|(_, _, iface)| iface).collect()
}

fn default_route_interfaces_v6(contents: &str) -> Vec<String> {
    let mut routes: Vec<(u32, usize, String)> = Vec::new();
    for (idx, line) in contents.lines().enumerate() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 10 {
            continue;
        }
        let dest = fields[0];
        let prefix = fields[1];
        let metric_hex = fields[5];
        let flags_hex = fields[8];
        let iface = fields[9];

        if dest != "00000000000000000000000000000000" || prefix != "00" || iface == "lo" {
            continue;
        }
        let Ok(flags) = u32::from_str_radix(flags_hex, 16) else {
            continue;
        };
        if flags & RTF_UP == 0 {
            continue;
        }
        let metric = u32::from_str_radix(metric_hex, 16).unwrap_or(u32::MAX);
        routes.push((metric, idx, iface.to_owned()));
    }

    routes.sort_by_key(|(metric, idx, _)| (*metric, *idx));
    routes.into_iter().map(|(_, _, iface)| iface).collect()
}

fn route_transport(
    default_ifaces: &[String],
    classify_iface: impl Fn(&str) -> Transport,
) -> Option<Transport> {
    for iface in default_ifaces {
        match classify_iface(iface) {
            Transport::Wired => return Some(Transport::Wired),
            Transport::Wifi => return Some(Transport::Wifi),
            Transport::Other => continue,
        }
    }
    None
}

fn classify_sysfs_interface(sys_class_net: &Path, iface: &str) -> Transport {
    if iface.is_empty() || iface.contains('/') || iface == "." || iface == ".." {
        return Transport::Other;
    }

    let dir = sys_class_net.join(iface);
    if !dir.exists() {
        return Transport::Other;
    }

    // USB tethering drivers (rndis_host, cdc_ether, cdc_ncm, ipheth) often report
    // operstate = "unknown" while active, so accept "up" or "unknown" unless carrier is 0.
    let operstate = fs::read_to_string(dir.join("operstate"))
        .ok()
        .map(|s| s.trim().to_ascii_lowercase());
    match operstate.as_deref() {
        Some("up") => {}
        Some("unknown") => {
            if let Ok(carrier) = fs::read_to_string(dir.join("carrier"))
                && carrier.trim() == "0"
            {
                return Transport::Other;
            }
        }
        _ => return Transport::Other,
    }

    let uevent = fs::read_to_string(dir.join("uevent")).unwrap_or_default();
    let devtype = uevent
        .lines()
        .find_map(|line| line.strip_prefix("DEVTYPE="));

    if dir.join("wireless").exists() || dir.join("phy80211").exists() || devtype == Some("wlan") {
        return Transport::Wifi;
    }

    // Require a backing hardware device (PCI NIC or USB tether/dongle) so virtual
    // interfaces like lo, docker0, virbr0, veth*, tun*, and wg* are ignored.
    if !dir.join("device").exists() {
        return Transport::Other;
    }

    let iface_type = fs::read_to_string(dir.join("type")).unwrap_or_default();
    if iface_type.trim() == ARPHRD_ETHER || devtype == Some("wwan") {
        Transport::Wired
    } else {
        Transport::Other
    }
}

/// Decides whether default network traffic goes over Ethernet (including USB
/// tethering) rather than Wi-Fi.
///
/// The kernel default route takes precedence because it reflects the actual
/// egress interface even for unmanaged USB-tethered links (`usb0`, `enp*u*`,
/// `enx*`) or when NetworkManager's `PrimaryConnectionType` is generic/VPN/empty.
fn resolve_ethernet_in_use(
    primary_path: Option<&str>,
    primary_type: &str,
    active: &[ActiveConnectionInfo],
    kernel_route: Option<Transport>,
) -> bool {
    match kernel_route {
        Some(Transport::Wired) => return true,
        Some(Transport::Wifi) => return false,
        Some(Transport::Other) | None => {}
    }

    if let Some(primary_path) = primary_path
        && let Some(primary) = active.iter().find(|conn| conn.path == primary_path)
    {
        match primary.transport {
            Transport::Wired => return true,
            Transport::Wifi => return false,
            Transport::Other => {}
        }
    }

    match primary_type {
        ETHERNET | GSM | CDMA => return true,
        WIFI => return false,
        _ => {}
    }

    let has_default_wired = active
        .iter()
        .any(|conn| conn.is_default && conn.transport == Transport::Wired);
    let has_default_wifi = active
        .iter()
        .any(|conn| conn.is_default && conn.transport == Transport::Wifi);
    if has_default_wired || has_default_wifi {
        return has_default_wired;
    }

    let has_wired = active.iter().any(|conn| conn.transport == Transport::Wired);
    let has_wifi = active.iter().any(|conn| conn.transport == Transport::Wifi);
    has_wired && !has_wifi
}

#[interface(name = "org.ferron.Ethernet")]
impl EthernetService {
    async fn is_ethernet_in_use(&self) -> zbus::fdo::Result<bool> {
        self.is_in_use()
            .await
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn active(path: &str, is_default: bool, transport: Transport) -> ActiveConnectionInfo {
        ActiveConnectionInfo {
            path: path.to_owned(),
            is_default,
            transport,
        }
    }

    fn temp_sysfs(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "ferron-ethernet-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn primary_connection_decides_between_ethernet_and_wifi() {
        let both = [
            active("/ac/1", true, Transport::Wired),
            active("/ac/2", false, Transport::Wifi),
        ];

        assert!(resolve_ethernet_in_use(
            Some("/ac/1"),
            ETHERNET,
            &both,
            None
        ));
        assert!(!resolve_ethernet_in_use(Some("/ac/2"), WIFI, &both, None));
    }

    #[test]
    fn other_primary_connections_use_default_or_non_wifi_wired() {
        let wired_vpn = [
            active("/ac/1", false, Transport::Wired),
            active("/ac/2", true, Transport::Other),
        ];
        let both_with_default_wired = [
            active("/ac/1", true, Transport::Wired),
            active("/ac/2", false, Transport::Wifi),
            active("/ac/3", true, Transport::Other),
        ];
        let both_without_default = [
            active("/ac/1", false, Transport::Wired),
            active("/ac/2", false, Transport::Wifi),
            active("/ac/3", true, Transport::Other),
        ];

        assert!(resolve_ethernet_in_use(
            Some("/ac/2"),
            "vpn",
            &wired_vpn,
            None
        ));
        assert!(resolve_ethernet_in_use(None, "", &wired_vpn, None));
        assert!(resolve_ethernet_in_use(
            Some("/ac/3"),
            "vpn",
            &both_with_default_wired,
            None
        ));
        assert!(!resolve_ethernet_in_use(
            Some("/ac/3"),
            "vpn",
            &both_without_default,
            None
        ));
        assert!(!resolve_ethernet_in_use(None, "", &[], None));
    }

    #[test]
    fn kernel_default_route_handles_usb_tethering_even_when_wifi_is_connected() {
        let wifi_only_nm = [active("/ac/wifi", true, Transport::Wifi)];

        // Unmanaged USB tethering with lower metric than Wi-Fi wins.
        assert!(resolve_ethernet_in_use(
            Some("/ac/wifi"),
            WIFI,
            &wifi_only_nm,
            Some(Transport::Wired),
        ));
        // When Wi-Fi actually owns the default route, show Wi-Fi.
        assert!(!resolve_ethernet_in_use(
            None,
            ETHERNET,
            &[],
            Some(Transport::Wifi),
        ));
    }

    #[test]
    fn generic_nm_connection_on_usb_tether_device_classifies_as_wired() {
        let devices = [(0, "enp0s20f0u1".to_owned())];
        let transport = classify_connection("generic", &devices, |iface| {
            if iface == "enp0s20f0u1" {
                Transport::Wired
            } else {
                Transport::Other
            }
        });
        assert_eq!(transport, Transport::Wired);

        let modem = classify_connection("gsm", &[], |_| Transport::Other);
        assert_eq!(modem, Transport::Wired);
    }

    #[test]
    fn parses_v4_and_v6_default_routes_by_metric_and_skips_tunnels() {
        let v4 = "\
Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT
wg0\t00000000\t00000000\t0001\t0\t0\t50\t00000000\t0\t0\t0
wlo1\t00000000\t0100A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0
usb0\t00000000\t012AA8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0
eth0\t00000000\t0101A8C0\t0000\t0\t0\t10\t00000000\t0\t0\t0
";
        let ifaces = default_route_interfaces_v4(v4);
        assert_eq!(ifaces, vec!["wg0", "usb0", "wlo1"]);

        let transport = route_transport(&ifaces, |iface| match iface {
            "usb0" => Transport::Wired,
            "wlo1" => Transport::Wifi,
            _ => Transport::Other,
        });
        assert_eq!(transport, Some(Transport::Wired));

        let v6 = "\
00000000000000000000000000000000 00 00000000000000000000000000000000 00 fe800000000000000000000000000001 00000258 00000001 00000000 00000003 wlo1
00000000000000000000000000000000 00 00000000000000000000000000000000 00 fe800000000000000000000000000002 00000064 00000001 00000000 00000003 enp0s20f0u1
";
        let v6_ifaces = default_route_interfaces_v6(v6);
        assert_eq!(v6_ifaces, vec!["enp0s20f0u1", "wlo1"]);
    }

    #[test]
    fn sysfs_classifier_detects_usb_tethering_with_unknown_operstate_and_ignores_virtual() {
        let root = temp_sysfs("usb-tether");

        // USB tethering (RNDIS / ipheth): operstate=unknown, carrier=1, device present, type=1
        let usb = root.join("usb0");
        fs::create_dir_all(usb.join("device")).unwrap();
        fs::write(usb.join("operstate"), "unknown\n").unwrap();
        fs::write(usb.join("carrier"), "1\n").unwrap();
        fs::write(usb.join("type"), "1\n").unwrap();
        assert_eq!(classify_sysfs_interface(&root, "usb0"), Transport::Wired);

        // Disconnected USB tether: operstate=unknown, carrier=0
        fs::write(usb.join("carrier"), "0\n").unwrap();
        assert_eq!(classify_sysfs_interface(&root, "usb0"), Transport::Other);

        // Wi-Fi interface: wireless dir present
        let wifi = root.join("wlo1");
        fs::create_dir_all(wifi.join("device")).unwrap();
        fs::create_dir_all(wifi.join("wireless")).unwrap();
        fs::write(wifi.join("operstate"), "up\n").unwrap();
        fs::write(wifi.join("type"), "1\n").unwrap();
        assert_eq!(classify_sysfs_interface(&root, "wlo1"), Transport::Wifi);

        // Virtual interface (docker0 / wg0): no device dir
        let docker = root.join("docker0");
        fs::create_dir_all(&docker).unwrap();
        fs::write(docker.join("operstate"), "up\n").unwrap();
        fs::write(docker.join("type"), "1\n").unwrap();
        assert_eq!(classify_sysfs_interface(&root, "docker0"), Transport::Other);

        let _ = fs::remove_dir_all(&root);
    }
}
