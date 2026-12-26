use zbus::{Connection, OwnedObjectPath, Proxy, interface, proxy::CacheProperties};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const NM_STATE_ACTIVATED: u32 = 2;

const ETHERNET: &str = "802-3-ethernet";
const WIFI: &str = "802-11-wireless";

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
        let manager = self.proxy(NM_PATH, NM).await?;
        let primary: String = manager.get_property("PrimaryConnectionType").await?;
        if primary == ETHERNET || primary == WIFI {
            return Ok(primary == ETHERNET);
        }

        let paths: Vec<OwnedObjectPath> = manager.get_property("ActiveConnections").await?;
        let mut active = Vec::new();
        for path in &paths {
            // A connection can go away while the list is being read.
            if let Ok(Some(kind)) = self.activated_type(path.as_str()).await {
                active.push(kind);
            }
        }
        Ok(ethernet_in_use(&primary, &active))
    }

    async fn activated_type(&self, path: &str) -> zbus::Result<Option<String>> {
        let connection = self.proxy(path, NM_ACTIVE).await?;
        if connection.get_property::<u32>("State").await? != NM_STATE_ACTIVATED {
            return Ok(None);
        }
        connection.get_property("Type").await.map(Some)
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

/// Whether traffic goes over Ethernet, given NetworkManager's primary connection
/// type and the types of all activated connections.
///
/// The primary connection can be a VPN, or missing when there is no default
/// route. Ethernet then counts only if Wi-Fi is not connected as well.
fn ethernet_in_use(primary: &str, active: &[String]) -> bool {
    match primary {
        ETHERNET => true,
        WIFI => false,
        _ => active.iter().any(|kind| kind == ETHERNET) && !active.iter().any(|kind| kind == WIFI),
    }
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

    #[test]
    fn primary_connection_decides_between_ethernet_and_wifi() {
        let both = [ETHERNET.to_owned(), WIFI.to_owned()];

        assert!(ethernet_in_use(ETHERNET, &both));
        assert!(!ethernet_in_use(WIFI, &both));
    }

    #[test]
    fn other_primary_connections_use_ethernet_only_without_wifi() {
        let wired = [ETHERNET.to_owned(), "vpn".to_owned()];
        let both = [ETHERNET.to_owned(), WIFI.to_owned(), "vpn".to_owned()];

        assert!(ethernet_in_use("vpn", &wired));
        assert!(ethernet_in_use("", &wired));
        assert!(!ethernet_in_use("vpn", &both));
        assert!(!ethernet_in_use("", &[]));
    }
}
