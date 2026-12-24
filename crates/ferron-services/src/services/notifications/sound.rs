//! Notification sound/preferences (service-side logic).

use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

pub fn preference(key: &str) -> bool {
    if cfg!(test) {
        return false;
    }
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        });
    dir.join("ferron/notifications").join(key).exists()
}

const PING: &[u8] = include_bytes!("ping.wav");

pub fn play() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    if cfg!(test) || preference("silent") {
        return;
    }
    let mut last = LAST.lock().unwrap();
    if last.is_some_and(|t| t.elapsed() < Duration::from_millis(1200)) {
        return;
    }
    *last = Some(Instant::now());
    std::thread::spawn(|| {
        if let Ok(mut child) = Command::new("paplay")
            .args([
                "--file-format=wav",
                "--client-name=ferron-notifications",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut s) = child.stdin.take() {
                let _ = s.write_all(PING);
            }
            let _ = child.wait();
        }
    });
}
