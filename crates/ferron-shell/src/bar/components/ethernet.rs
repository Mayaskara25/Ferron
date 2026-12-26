use std::time::Duration;

use calloop::channel::Sender;
use zbus::{Connection, Proxy};

const SERVICE_NAME: &str = "org.ferron.Service";
const OBJECT_PATH: &str = "/org/ferron/Network/Ethernet";
const INTERFACE: &str = "org.ferron.Ethernet";

const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// Reports whether the active network connection is Ethernet.
///
/// Separate from the Wi-Fi service, whose scans can delay it by several seconds.
pub async fn ethernet_service(tx: Sender<bool>) {
    let mut bus: Option<Connection> = None;
    let mut last = false;
    let mut last_error: Option<String> = None;

    loop {
        let in_use = match tokio::time::timeout(REQUEST_TIMEOUT, read(&mut bus)).await {
            Ok(Ok(in_use)) => {
                last_error = None;
                in_use
            }
            Ok(Err(error)) => {
                bus = None;
                log_error(&mut last_error, error.to_string());
                false
            }
            Err(_) => {
                bus = None;
                log_error(&mut last_error, "request timed out".into());
                false
            }
        };

        if in_use != last {
            last = in_use;
            if tx.send(in_use).is_err() {
                return;
            }
        }

        tokio::time::sleep(REFRESH_INTERVAL).await;
    }
}

async fn read(bus: &mut Option<Connection>) -> zbus::Result<bool> {
    let bus = match bus {
        Some(bus) => bus,
        None => bus.insert(Connection::session().await?),
    };
    let proxy = Proxy::new(bus, SERVICE_NAME, OBJECT_PATH, INTERFACE).await?;
    proxy.call("IsEthernetInUse", &()).await
}

fn log_error(last_error: &mut Option<String>, message: String) {
    if last_error.as_ref() != Some(&message) {
        eprintln!("Ferron Ethernet: {message}");
        *last_error = Some(message);
    }
}
