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

fn chime() -> Vec<u8> {
    let mut pcm = Vec::with_capacity(38400);
    for n in 0..19200 {
        let t = n as f32 / 48000.;
        let phase = t * std::f32::consts::TAU;
        let env = (t / 0.012).min(1.) * (-12. * t).exp() * (1. - t / 0.4);
        let sample = env * (0.72 * (784. * phase).sin() + 0.28 * (1174.66 * phase).sin());
        pcm.extend_from_slice(&((sample * 3100.) as i16).to_le_bytes());
    }
    pcm
}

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
                "--raw",
                "--format=s16le",
                "--rate=48000",
                "--channels=1",
                "--client-name=ferron-notifications",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut s) = child.stdin.take() {
                let _ = s.write_all(&chime());
            }
            let _ = child.wait();
        }
    });
}
