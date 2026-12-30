//! Event-driven desktop alerts. Only start a UI process during verification.
use ferron_services::services::hardware;
use futures_lite::StreamExt;
use std::{process::Command, time::Duration};
use tokio::{
    process::{Child, Command as AsyncCommand},
    sync::watch,
    task::JoinHandle,
};

pub fn start(mut shutdown: watch::Receiver<bool>) -> JoinHandle<()> {
    // Hardware connection and disconnection notifications.
    hardware::start();

    let journal_shutdown = shutdown.clone();

    // Fingerprint verification events.
    let fingerprint_task = tokio::spawn(async move {
        while !*shutdown.borrow() {
            if let Err(e) = reader(&mut shutdown).await {
                eprintln!("Fingerprint events: {e}");
            }

            if *shutdown.borrow() {
                break;
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                _ = wait_for_shutdown(&mut shutdown) => break,
            }
        }
    });

    // Memory management notifications.
    if let Err(e) = std::thread::Builder::new()
        .name("bustd-events".into())
        .spawn(move || {
            while !*journal_shutdown.borrow() {
                if let Err(e) = journal() {
                    eprintln!("Memory alerts: {e}");
                }

                if *journal_shutdown.borrow() {
                    break;
                }

                std::thread::sleep(Duration::from_secs(10));
            }
        })
    {
        eprintln!("Cannot start memory alerts: {e}");
    }

    fingerprint_task
}

async fn wait_for_shutdown(shutdown: &mut watch::Receiver<bool>) {
    while !*shutdown.borrow_and_update() {
        if shutdown.changed().await.is_err() {
            break;
        }
    }
}

async fn kill_and_reap(child: &mut Option<Child>) {
    if let Some(mut process) = child.take() {
        let _ = process.kill().await;
        let _ = process.wait().await;
    }
}

// The popup is only a reminder for an existing verification. Never claim
// the device here: PAM owns the verification and decides authentication.
async fn enrolled(bus: &zbus::Connection, path: &str) -> zbus::Result<bool> {
    const SERVICE: &str = "net.reactivated.Fprint";
    let manager = zbus::Proxy::new(
        bus,
        SERVICE,
        "/net/reactivated/Fprint/Manager",
        "net.reactivated.Fprint.Manager",
    )
    .await?;
    let devices: Vec<zbus::OwnedObjectPath> = manager.call("GetDevices", &()).await?;
    if !devices.iter().any(|d| d.as_str() == path) {
        return Ok(false);
    }
    let device = zbus::Proxy::new(bus, SERVICE, path, "net.reactivated.Fprint.Device").await?;
    // fprintd resolves an empty username to the calling user's account.
    let fingers: Vec<String> = device.call("ListEnrolledFingers", &("",)).await?;
    Ok(!fingers.is_empty())
}

async fn reader(shutdown: &mut watch::Receiver<bool>) -> zbus::Result<()> {
    let bus = tokio::select! {
        res = zbus::Connection::system() => res?,
        _ = wait_for_shutdown(shutdown) => return Ok(()),
    };
    let mut signals = tokio::select! {
        res = zbus::MessageStream::for_match_rule(
            "type='signal',sender='net.reactivated.Fprint',interface='net.reactivated.Fprint.Device'",
            &bus,
            None,
        ) => res?,
        _ = wait_for_shutdown(shutdown) => return Ok(()),
    };
    let popup = std::env::current_exe()?.with_file_name("ferron-auth");
    let mut child: Option<Child> = None;
    loop {
        let mut shutdown_requested = false;
        let next = if let Some(p) = &mut child {
            tokio::select! {
                _ = wait_for_shutdown(shutdown) => {
                    shutdown_requested = true;
                    None
                }
                event = signals.next() => event,
                _ = p.wait() => {
                    child = None;
                    continue;
                }
            }
        } else {
            tokio::select! {
                _ = wait_for_shutdown(shutdown) => {
                    shutdown_requested = true;
                    None
                }
                event = signals.next() => event,
            }
        };
        if shutdown_requested {
            kill_and_reap(&mut child).await;
            return Ok(());
        }
        let Some(msg) = next else { break };
        let msg = msg?;
        let header = msg.header();
        match header.member().map(|m| m.as_str()) {
            Some("VerifyFingerSelected") if child.is_none() => {
                let Some(path) = header.path() else { continue };
                if !matches!(
                    tokio::time::timeout(Duration::from_millis(750), enrolled(&bus, path.as_str()))
                        .await,
                    Ok(Ok(true))
                ) {
                    continue;
                }
                match AsyncCommand::new(&popup).kill_on_drop(true).spawn() {
                    Ok(p) => child = Some(p),
                    Err(e) => eprintln!("Cannot show fingerprint reminder: {e}"),
                }
            }
            Some("VerifyStatus") if msg.body().deserialize::<(String, bool)>()?.1 => {
                kill_and_reap(&mut child).await;
            }
            _ => {}
        }
    }
    kill_and_reap(&mut child).await;
    Ok(())
}
#[derive(Default)]
struct Exits {
    pending: Option<(u32, String)>,
}
impl Exits {
    fn parse(&mut self, line: &str) -> Option<String> {
        if let Some(rest) = line.strip_prefix("[bustd-closed] ") {
            let (pid, name) = rest.split_once(' ')?;
            pid.parse::<u32>().ok()?;
            return Some(name.to_owned());
        }
        // Support the previous daemon until the system service is upgraded.
        if let Some(rest) = line.strip_prefix("[LOG] Victim => pid: ") {
            let (pid, name) = rest.split_once(", comm: ")?;
            self.pending = Some((pid.parse().ok()?, name.split_once(", oom_score:")?.0.into()));
        }
        let pid = line
            .strip_prefix("[LOG] Process with PID ")?
            .strip_suffix(" has exited.")?
            .parse::<u32>()
            .ok()?;
        if self.pending.as_ref()?.0 == pid {
            return self.pending.take().map(|p| p.1);
        }
        None
    }
}

fn journal() -> Result<(), Box<dyn std::error::Error>> {
    use inotify::{EventMask, Inotify, WatchMask};
    use systemd::journal::{OpenFilesOptions, OpenOptions};

    // Avoid mapping every archived system journal just to follow new exits.
    // Keep directory-based discovery for nonstandard journal locations.
    let id = std::fs::read_to_string("/etc/machine-id").unwrap_or_default();
    let active = ["/var/log", "/run/log"].into_iter().find_map(|root| {
        let path = format!("{root}/journal/{}/system.journal", id.trim());
        let watch = Inotify::init().ok()?;
        watch
            .watches()
            .add(
                &path,
                WatchMask::MODIFY | WatchMask::MOVE_SELF | WatchMask::DELETE_SELF,
            )
            .ok()?;
        let log = OpenFilesOptions::default()
            .open_files([path.as_str()])
            .ok()?;
        Some((log, Some(watch)))
    });
    let (mut log, mut watch) = match active {
        Some(pair) => pair,
        None => (
            OpenOptions::default()
                .system(true)
                .local_only(true)
                .open()?,
            None,
        ),
    };
    log.match_add("_SYSTEMD_UNIT", "bustd.service")?;
    log.seek_tail()?;
    let mut exits = Exits::default();
    loop {
        while log.next()? != 0 {
            let Some(field) = log.get_data("MESSAGE")? else {
                continue;
            };
            let Some(line) = field.value().and_then(|v| std::str::from_utf8(v).ok()) else {
                continue;
            };
            if let Some(name) = exits.parse(line) {
                let safe: String = name
                    .chars()
                    .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '&'))
                    .take(48)
                    .collect();
                let _ = Command::new("notify-send")
                    .args([
                        "-a",
                        "Ferron",
                        "-i",
                        "dialog-warning",
                        "-t",
                        "8000",
                        "--",
                        "Low memory",
                        &format!("bustd closed {safe} to free memory."),
                    ])
                    .status();
            }
        }

        if let Some(watcher) = &mut watch {
            let mut buf = [0; 1024];
            if watcher.read_events_blocking(&mut buf)?.any(|ev| {
                ev.mask.intersects(
                    EventMask::MOVE_SELF
                        | EventMask::DELETE_SELF
                        | EventMask::IGNORED
                        | EventMask::Q_OVERFLOW,
                )
            }) {
                // Follow the replacement through libsystemd after rotation.
                let cursor = log.cursor().ok();
                log = OpenOptions::default()
                    .system(true)
                    .local_only(true)
                    .open()?;
                log.match_add("_SYSTEMD_UNIT", "bustd.service")?;
                if let Some(cursor) = cursor {
                    log.seek_cursor(cursor.as_str())?;
                    log.next()?;
                } else {
                    log.seek_tail()?;
                }
                watch = None;
            }
        } else {
            log.wait(None)?;
        }
    }
}
#[test]
fn only_confirmed_exits() {
    let mut e = Exits::default();
    assert_eq!(
        e.parse("[LOG] Victim => pid: 10, comm: code, oom_score: 120"),
        None
    );
    assert_eq!(e.parse("[LOG] Process with PID 11 has exited."), None);
    assert_eq!(
        e.parse("[LOG] Process with PID 10 has exited.").as_deref(),
        Some("code")
    );
    assert_eq!(
        e.parse("[bustd-closed] 123 Web Content").as_deref(),
        Some("Web Content")
    );
}

#[tokio::test]
async fn shutdown_wait_resolves_on_signal_or_drop() {
    let (tx, mut rx) = watch::channel(false);
    tx.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(1), wait_for_shutdown(&mut rx))
        .await
        .expect("shutdown wait should resolve when signaled");

    let (tx_drop, mut rx_drop) = watch::channel(false);
    drop(tx_drop);
    tokio::time::timeout(Duration::from_secs(1), wait_for_shutdown(&mut rx_drop))
        .await
        .expect("shutdown wait should resolve when sender drops");
}

#[tokio::test]
async fn kill_and_reap_terminates_running_child() {
    let spawned = AsyncCommand::new("sh")
        .args(["-c", "sleep 60"])
        .kill_on_drop(true)
        .spawn()
        .expect("spawn sleep child");
    let mut child = Some(spawned);
    tokio::time::timeout(Duration::from_secs(2), kill_and_reap(&mut child))
        .await
        .expect("kill_and_reap should complete promptly");
    assert!(child.is_none());
}
