use super::Page;
use cpui::{Color, Style, Ui};
use std::{
    io::Write,
    process::{Command, Stdio},
    thread::{self, JoinHandle},
    time::Duration,
};

const HELPER: &str = "/usr/local/lib/ferron/wifi.py";

struct Network {
    path: String,
    kind: String,
    connected: bool,
    label: String,
}

fn parse(line: &str) -> Option<Network> {
    let mut fields = line.splitn(5, '\t');
    let path = fields.next()?.to_owned();
    let kind = fields.next()?.to_owned();
    let connected = fields.next()? == "1";
    let dbm = fields.next()?.parse::<i32>().ok()?;
    let signal = if dbm >= -60 {
        "Strong"
    } else if dbm >= -75 {
        "Fair"
    } else {
        "Weak"
    };
    let label = format!("{}  ·  {signal}", fields.next()?);
    Some(Network {
        path,
        kind,
        connected,
        label,
    })
}

enum Response {
    Networks(Vec<Network>),
    Connected,
    Error(&'static str),
}

#[derive(Default)]
pub struct Wifi {
    networks: Vec<Network>,
    selected: usize,
    password: String,
    message: &'static str,
    job: Option<JoinHandle<Response>>,
}

fn helper() -> Command {
    let mut cmd = Command::new("/usr/bin/python3");
    cmd.args(["-I", HELPER]).stderr(Stdio::null());
    cmd
}

fn ethernet() -> bool {
    let Ok(entries) = std::fs::read_dir("/sys/class/net") else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        path.join("device").exists()
            && !path.join("wireless").exists()
            && !path.join("phy80211").exists()
            && std::fs::read_to_string(path.join("carrier")).is_ok_and(|s| s.trim() == "1")
    })
}

impl Wifi {
    pub fn summary(&self) -> &str {
        self.networks
            .iter()
            .find(|n| n.connected)
            .map(|n| n.label.as_str())
            .unwrap_or("No Wi-Fi connection recorded")
    }

    pub fn scan(&mut self) {
        self.password.clear();
        self.networks.clear();
        self.selected = 0;
        self.message = "Searching for Wi-Fi networks…";
        self.job = Some(thread::spawn(|| {
            if !std::path::Path::new(HELPER).exists() {
                return Response::Error("Wi-Fi setup is available on the Ferron live ISO.");
            }
            let Ok(out) = helper().output() else {
                return Response::Error("Wi-Fi service unavailable.");
            };
            match out.status.code() {
                Some(0) => Response::Networks(
                    String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .filter_map(parse)
                        .collect(),
                ),
                Some(2) if ethernet() => {
                    Response::Error("Ethernet detected. No Wi-Fi adapter found.")
                }
                Some(2) => Response::Error("No Wi-Fi adapter found. Check your device."),
                _ => Response::Error("Could not scan. Check Wi-Fi and try again."),
            }
        }));
    }

    fn connect(&mut self) {
        let path = self.networks[self.selected].path.clone();
        let password = std::mem::take(&mut self.password);
        self.message = "Connecting…";
        self.job = Some(thread::spawn(move || {
            let result = (|| -> std::io::Result<bool> {
                let mut child = helper().arg(path).stdin(Stdio::piped()).spawn()?;
                let sent = child.stdin.take().unwrap().write_all(password.as_bytes());
                let status = child.wait()?;
                sent?;
                Ok(status.success())
            })();
            if matches!(result, Ok(true)) {
                Response::Connected
            } else {
                Response::Error("Could not connect. Check credentials or rescan.")
            }
        }));
    }

    pub(super) fn show(&mut self, ui: &mut Ui<'_>, compact: bool) -> Option<Page> {
        if self.job.as_ref().is_some_and(JoinHandle::is_finished) {
            match self
                .job
                .take()
                .unwrap()
                .join()
                .unwrap_or(Response::Error("Wi-Fi service unavailable."))
            {
                Response::Networks(list) => {
                    self.selected = list.iter().position(|n| n.connected).unwrap_or(0);
                    self.networks = list;
                    self.message = if self.networks.is_empty() {
                        "No networks found. Try scanning again."
                    } else {
                        ""
                    };
                }
                Response::Connected => {
                    for (i, n) in self.networks.iter_mut().enumerate() {
                        n.connected = i == self.selected;
                    }
                    self.message = "";
                }
                Response::Error(msg) => self.message = msg,
            }
        }
        let busy = self.job.is_some();
        if busy {
            ui.request_repaint_after(Duration::from_millis(150));
        }
        let mut next = None;
        ui.container(
            Style::column()
                .w(if compact { 364 } else { 396 })
                .p(if compact { 8 } else { 22 })
                .gap(12)
                .items_center()
                .rounded(18)
                .bg(Color::hex(0xf4f6fa))
                .border(1, Color::hex(0xe1e6ee)),
        )
        .children(|ui| {
            if !self.networks.is_empty() && !busy {
                let options: Vec<_> = self
                    .networks
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (i, n.label.as_str()))
                    .collect();
                if ui
                    .select(&mut self.selected, &options)
                    .large()
                    .w(344)
                    .changed()
                {
                    self.password.clear();
                    self.message = "";
                }
                let n = &self.networks[self.selected];
                if n.connected {
                    ui.text("Connected").text_color(Color::hex(0x087944));
                } else if matches!(n.kind.as_str(), "open" | "psk") {
                    let secured = n.kind == "psk";
                    if secured {
                        ui.text_input(&mut self.password)
                            .password()
                            .placeholder("Wi-Fi password")
                            .w(344);
                    } else {
                        ui.text("Open network · No password required");
                    }
                    if ui
                        .button("Connect")
                        .primary()
                        .w(344)
                        .disabled(secured && self.password.is_empty())
                        .clicked()
                    {
                        self.connect();
                    }
                } else {
                    ui.text("This network needs unsupported authentication.");
                }
            }
            if !self.message.is_empty() {
                ui.text(self.message)
                    .text_size(14)
                    .text_color(Color::hex(0x475467));
            }
        });
        let pending = self.job.is_some();
        ui.row().gap(8).children(|ui| {
            if ui
                .button("Back")
                .outline()
                .w(92)
                .disabled(pending)
                .clicked()
            {
                next = Some(Page::Keyboard);
            }
            if ui
                .button("Rescan")
                .outline()
                .w(100)
                .disabled(pending)
                .clicked()
            {
                self.scan();
            }
            if ui
                .button("Continue")
                .primary()
                .w(136)
                .disabled(pending)
                .clicked()
            {
                next = Some(Page::Disk);
            }
        });
        if next.is_some() {
            self.password.clear();
        }
        next
    }
}
