//! Event-driven desktop alerts. Only start a UI process during verification.
use ferron_services::services::hardware;
use futures_lite::StreamExt;
use std::{process::Command, time::Duration};
use tokio::process::{Child, Command as AsyncCommand};

pub fn start() {
    // Hardware connection and disconnection notifications.
    hardware::start();

    // Fingerprint verification events.
    tokio::spawn(async {
        loop {
            if let Err(e) = reader().await {
                eprintln!("Fingerprint events: {e}");
            }

            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });

    // Memory management notifications.
    if let Err(e) = std::thread::Builder::new()
        .name("bustd-events".into())
        .spawn(|| {
            loop {
                if let Err(e) = journal() {
                    eprintln!("Memory alerts: {e}");
                }

                std::thread::sleep(Duration::from_secs(10));
            }
        })
    {
        eprintln!("Cannot start memory alerts: {e}");
    }
}

async fn reader() -> zbus::Result<()> {
    let bus = zbus::Connection::system().await?;
    let mut signals = zbus::MessageStream::for_match_rule(
        "type='signal',sender='net.reactivated.Fprint',interface='net.reactivated.Fprint.Device'",
        &bus,
        None,
    )
    .await?;
    let popup = std::env::current_exe()?.with_file_name("ferron-auth");
    let mut child: Option<Child> = None;
    loop {
        let next = if let Some(p) = &mut child {
            tokio::select! {
            event=signals.next()=>event,
            _=p.wait()=>{ child=None; continue; }
            }
        } else {
            signals.next().await
        };
        let Some(msg) = next else { break };
        let msg = msg?;
        match msg.header().member().map(|m| m.as_str()) {
            Some("VerifyFingerSelected") if child.is_none() => {
                match AsyncCommand::new(&popup).kill_on_drop(true).spawn() {
                    Ok(p) => child = Some(p),
                    Err(e) => eprintln!("Cannot show fingerprint reminder: {e}"),
                }
            }
            Some("VerifyStatus") if msg.body().deserialize::<(String, bool)>()?.1 => {
                if let Some(mut p) = child.take() {
                    let _ = p.kill().await;
                }
            }
            _ => {}
        }
    }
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
