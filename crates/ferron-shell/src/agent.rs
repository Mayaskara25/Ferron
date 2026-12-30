//! The shell owns the inhibitor for the session. Dropping the worker future
//! releases the logind fd and any power-profile hold, even during a retry.
use calloop::channel::Sender;
use futures::{FutureExt, StreamExt, channel::mpsc, select};
use futures_timer::Delay;
use std::{collections::HashMap, time::Duration};
use zbus::{Connection, OwnedFd, OwnedObjectPath, OwnedVariant, Proxy};

pub fn start(status: Sender<bool>) -> mpsc::UnboundedSender<bool> {
    let (tx, mut changes) = mpsc::unbounded::<bool>();
    std::thread::spawn(move || {
        futures::executor::block_on(async move {
            while let Some(enabled) = changes.next().await {
                if !enabled {
                    continue;
                }
                let disabled = async { while let Some(true) = changes.next().await {} }.fuse();
                futures::pin_mut!(disabled);
                loop {
                    select! {
                        _ = disabled => break,
                        result = run(&status).fuse() => {
                            let _ = status.send(false);
                            eprintln!("AI agent mode: logind monitoring stopped: {result:?}");
                        }
                    }
                    select! {
                        _ = disabled => break,
                        _ = Delay::new(Duration::from_secs(30)).fuse() => {}
                    }
                }
                let _ = status.send(false);
            }
        })
    });
    tx
}

async fn run(status: &Sender<bool>) -> zbus::Result<()> {
    let bus = Connection::system().await?;
    let login = Proxy::new(
        &bus,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    let mut lid = login.receive_property_changed::<bool>("LidClosed").await;
    // Only intercept lid handling. Manual sleep and critical battery actions remain available.
    let _inhibitor: OwnedFd = login
        .call(
            "Inhibit",
            &(
                "handle-lid-switch",
                "Ferron",
                "Keep AI agents running",
                "block",
            ),
        )
        .await?;
    let mut closed: bool = login.get_property("LidClosed").await?;
    let _ = status.send(true);
    loop {
        {
            let work = background(&bus).fuse();
            futures::pin_mut!(work);
            while closed {
                select! {
                    change = lid.next().fuse() => match change {
                        Some(event) => closed = event.get().await?,
                        None => return Ok(()),
                    },
                    _ = work => return Ok(()),
                }
            }
        }
        let Some(event) = lid.next().await else { break };
        closed = event.get().await?;
    }
    Ok(())
}

async fn background(bus: &Connection) {
    // HoldProfile is tied to a dedicated D-Bus connection. The daemon restores
    // the previous profile on disconnect without rewriting the user's choice.
    let _profile = power_saver().await;
    loop {
        if let Err(error) = reconnect(bus).await {
            eprintln!("AI agent Wi-Fi: {error}");
        }
        Delay::new(Duration::from_secs(60)).await;
    }
}

async fn power_saver() -> Option<Connection> {
    let bus = Connection::system().await.ok()?;
    for name in [
        "org.freedesktop.UPower.PowerProfiles",
        "net.hadess.PowerProfiles",
    ] {
        let path = format!("/{}", name.replace('.', "/"));
        let Ok(proxy) = Proxy::new(&bus, name, path.as_str(), name).await else {
            continue;
        };
        let hold: zbus::Result<u32> = proxy
            .call(
                "HoldProfile",
                &("power-saver", "Closed lid AI agents", "ferron-shell"),
            )
            .await;
        if hold.is_ok() {
            return Some(bus.clone());
        }
    }
    None
}

const NM: &str = "org.freedesktop.NetworkManager";
type Settings = HashMap<String, HashMap<String, OwnedVariant>>;

fn eligible(settings: &Settings) -> bool {
    settings.contains_key("802-11-wireless")
        && settings.get("connection").is_some_and(|props| {
            props
                .get("autoconnect")
                .is_none_or(|v| matches!(bool::try_from(v), Ok(true)))
        })
        && settings["802-11-wireless"]
            .get("mode")
            .is_none_or(|v| matches!(<&str>::try_from(v), Ok("infrastructure")))
}

async fn reconnect(bus: &Connection) -> zbus::Result<()> {
    let nm = Proxy::new(bus, NM, "/org/freedesktop/NetworkManager", NM).await?;
    if !nm.get_property::<bool>("WirelessEnabled").await? {
        return Ok(());
    }
    let devices: Vec<OwnedObjectPath> = nm.call("GetDevices", &()).await?;
    let mut disconnected = vec![];
    for path in devices {
        let dev = Proxy::new(
            bus,
            NM,
            path.as_str(),
            "org.freedesktop.NetworkManager.Device",
        )
        .await?;
        if dev.get_property::<u32>("DeviceType").await? != 2 {
            continue;
        }
        match dev.get_property::<u32>("State").await? {
            30 => disconnected.push((
                path.clone(),
                dev.get_property::<Vec<OwnedObjectPath>>("AvailableConnections")
                    .await?,
            )),
            40..=110 => return Ok(()), // Already connecting, connected or disconnecting.
            _ => {}
        }
    }
    for (device, profiles) in disconnected {
        for profile in profiles {
            let saved = Proxy::new(
                bus,
                NM,
                profile.as_str(),
                "org.freedesktop.NetworkManager.Settings.Connection",
            )
            .await?;
            let Ok(settings) = saved.call::<_, _, Settings>("GetSettings", &()).await else {
                continue;
            };
            if !eligible(&settings) {
                continue;
            }
            let target = zbus::ObjectPath::try_from("/").unwrap();
            let result: zbus::Result<OwnedObjectPath> = nm
                .call("ActivateConnection", &(&profile, &device, target))
                .await;
            if result.is_ok() {
                return Ok(());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_auto_connect_saved_station_profiles() {
        let mut settings = Settings::from([
            ("connection".into(), HashMap::new()),
            ("802-11-wireless".into(), HashMap::new()),
        ]);
        assert!(eligible(&settings));
        for enabled in [false, true] {
            settings
                .get_mut("connection")
                .unwrap()
                .insert("autoconnect".into(), enabled.into());
            assert_eq!(eligible(&settings), enabled);
        }
        for mode in ["ap", "adhoc", "infrastructure"] {
            settings
                .get_mut("802-11-wireless")
                .unwrap()
                .insert("mode".into(), zbus::Str::from(mode).into());
            assert_eq!(eligible(&settings), mode == "infrastructure");
        }
        settings.remove("802-11-wireless");
        assert!(!eligible(&settings));
    }
}
