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
    use systemd::journal::OpenOptions;

    // Avoid mapping every archived system journal just to follow new exits.
    // Keep directory-based discovery for nonstandard journal locations.
    let id = std::fs::read_to_string("/etc/machine-id").unwrap_or_default();
    let paths =
        ["/var/log", "/run/log"].map(|root| format!("{root}/journal/{}/system.journal", id.trim()));
    let open_all = || OpenOptions::default().system(true).local_only(true).open();
    let mut exits = Exits::default();
    follow(&paths, &open_all, &mut |line| {
        let Some(name) = exits.parse(line) else {
            return;
        };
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
    })
}

/// The journal being read: the active file alone, or every system journal.
struct Source {
    log: systemd::journal::Journal,
    active: Option<ActiveFile>,
}

struct ActiveFile {
    path: String,
    inode: u64,
    watch: inotify::Inotify,
}

fn inode(path: &str) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().map(|file| file.ino())
}

fn open_active(paths: &[String]) -> Option<Source> {
    use inotify::{Inotify, WatchMask};
    use systemd::journal::OpenFilesOptions;

    paths.iter().find_map(|path| {
        let before = inode(path)?;
        let watch = Inotify::init().ok()?;
        watch
            .watches()
            .add(
                path,
                WatchMask::MODIFY | WatchMask::MOVE_SELF | WatchMask::DELETE_SELF,
            )
            .ok()?;
        let log = OpenFilesOptions::default()
            .open_files([path.as_str()])
            .ok()?;
        // A rotation in between would leave the watch and the reader apart.
        (inode(path) == Some(before)).then(|| Source {
            log,
            active: Some(ActiveFile {
                path: path.clone(),
                inode: before,
                watch,
            }),
        })
    })
}

#[derive(Debug, PartialEq)]
enum Step {
    Wait,
    /// The followed file was rotated away, or an active file (re)appeared.
    Switch,
}

/// `following` is None while reading every journal; `present` is the inode now
/// at the active journal's path.
fn next_step(following: Option<u64>, present: Option<u64>) -> Step {
    if following == present {
        Step::Wait
    } else {
        Step::Switch
    }
}

/// Report each new bustd message once, across journal rotations. Only returns
/// on error.
fn follow(
    paths: &[String],
    open_all: &dyn Fn() -> systemd::Result<systemd::journal::Journal>,
    report: &mut dyn FnMut(&str),
) -> Result<(), Box<dyn std::error::Error>> {
    let all = || open_all().map(|log| Source { log, active: None });
    let unit = |source: &mut Source| {
        source
            .log
            .match_add("_SYSTEMD_UNIT", "bustd.service")
            .map(drop)
    };
    let mut source = match open_active(paths) {
        Some(source) => source,
        None => all()?,
    };
    unit(&mut source)?;
    // Time of the newest entry read, for resuming in a different journal set.
    let mut since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_micros() as u64;
    // Not seek_tail(): a following next() does not see entries appended later.
    source.log.seek_realtime_usec(since)?;
    loop {
        // Look before reading: a file renamed by now receives no more entries,
        // so the reads below are sure to drain it.
        let present = match &source.active {
            Some(file) => inode(&file.path),
            None => paths.iter().find_map(|path| inode(path)),
        };
        while source.log.next()? != 0 {
            since = source.log.timestamp_usec()?;
            let Some(field) = source.log.get_data("MESSAGE")? else {
                continue;
            };
            if let Some(line) = field.value().and_then(|v| std::str::from_utf8(v).ok()) {
                report(line);
            }
        }

        let following = source.active.as_ref().map(|file| file.inode);
        if next_step(following, present) == Step::Switch {
            let mut next = open_active(paths);
            if following.is_some() {
                // The replacement may not exist for a moment after a rotation.
                for _ in 0..50 {
                    if next.is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                    next = open_active(paths);
                }
                if next.is_none() {
                    next = Some(all()?);
                }
            }
            if let Some(mut next) = next {
                unit(&mut next)?;
                let path = |source: &Source| source.active.as_ref().map(|f| f.path.clone());
                if following.is_some() && path(&next) == path(&source) {
                    // Everything in a rotated file's successor is new.
                    next.log.seek_head()?;
                } else {
                    next.log.seek_realtime_usec(since + 1)?;
                }
                source = next;
                continue;
            }
        }

        match &mut source.active {
            Some(file) => {
                let mut buf = [0; 1024];
                // The events only wake us; the inode decides what happened.
                let _ = file.watch.read_events_blocking(&mut buf)?;
            }
            None => {
                source.log.wait(None)?;
            }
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

#[test]
fn switches_only_when_the_followed_file_changes() {
    assert_eq!(next_step(Some(1), Some(1)), Step::Wait);
    // Rotated: a successor exists, or does not yet.
    assert_eq!(next_step(Some(1), Some(2)), Step::Switch);
    assert_eq!(next_step(Some(1), None), Step::Switch);
    // Reading every journal: stay until the active file appears.
    assert_eq!(next_step(None, None), Step::Wait);
    assert_eq!(next_step(None, Some(2)), Step::Switch);
}

/// Writes real journal files, so it is skipped without systemd-journal-remote.
#[test]
fn follows_rotations_without_missing_or_repeating_entries() {
    use std::{io::Write, path::Path, process::Stdio, sync::mpsc};
    const REMOTE: &str = "/usr/lib/systemd/systemd-journal-remote";
    if !Path::new(REMOTE).exists() {
        eprintln!("skipped: {REMOTE} is not installed");
        return;
    }
    let dir = std::env::temp_dir().join(format!("ferron-alerts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir(&dir).unwrap();
    let active = dir.join("system.journal");

    let append = |message: &str| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros();
        let mut writer = std::process::Command::new(REMOTE)
            .arg("--split-mode=none")
            .arg("-o")
            .arg(&active)
            .arg("-")
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        write!(
            writer.stdin.take().unwrap(),
            "__REALTIME_TIMESTAMP={now}\n__MONOTONIC_TIMESTAMP={now}\n\
             _BOOT_ID=0123456789abcdef0123456789abcdef\n\
             _SYSTEMD_UNIT=bustd.service\nMESSAGE={message}\n\n"
        )
        .unwrap();
        assert!(writer.wait().unwrap().success());
    };
    let rotate = |number: u32| {
        std::fs::rename(&active, dir.join(format!("system@{number}.journal"))).unwrap();
    };

    append("before startup");

    let (tx, rx) = mpsc::channel();
    let paths = [active.to_str().unwrap().to_owned()];
    let directory = dir.to_str().unwrap().to_owned();
    // follow() never returns; the thread ends with the test process.
    std::thread::spawn(move || {
        let open_all =
            || systemd::journal::OpenDirectoryOptions::default().open_directory(directory.as_str());
        follow(&paths, &open_all, &mut |line| {
            let _ = tx.send(line.to_owned());
        })
        .unwrap();
    });
    let settle = || std::thread::sleep(Duration::from_millis(500));
    let expect = |message: &str| {
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(10)).as_deref(),
            Ok(message)
        );
    };

    settle();
    append("live");
    expect("live");

    // The successor is written before the follower can open it.
    rotate(1);
    append("first after rotation");
    expect("first after rotation");
    append("second after rotation");
    expect("second after rotation");

    // No successor for long enough to fall back to the whole directory.
    rotate(2);
    std::thread::sleep(Duration::from_secs(7));
    append("after fallback");
    expect("after fallback");
    settle();
    append("back on the active file");
    expect("back on the active file");
    rotate(3);
    append("rotated again");
    expect("rotated again");

    assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
