mod service;

use cpui::{IconName, Style, Ui};
use service::{BluetoothDevice, Reply, Request, SCAN_TIMEOUT, ScanTimer, Snapshot, Watcher};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Operation {
    #[default]
    Refresh,
    Power,
    Discoverable,
    Scan,
    StopScan,
    Connect,
    Disconnect,
    Pair,
    Trust,
    Forget,
}

impl Operation {
    fn label(self) -> &'static str {
        match self {
            Self::Refresh => "Refreshing",
            Self::Power => "Updating Bluetooth",
            Self::Discoverable => "Updating visibility",
            Self::Scan => "Starting scan",
            Self::StopScan => "Stopping scan",
            Self::Connect => "Connecting",
            Self::Disconnect => "Disconnecting",
            Self::Pair => "Pairing",
            Self::Trust => "Updating device",
            Self::Forget => "Forgetting device",
        }
    }
}

#[derive(Default)]
pub struct Bluetooth {
    started: bool,
    watcher: Option<Watcher>,
    scan_timer: Option<ScanTimer>,
    scanning_started_by_us: bool,
    state: Option<Snapshot>,
    pending: Option<Receiver<Reply>>,
    status: Operation,
    error: Option<String>,
    expanded: Option<String>,
    confirm_forget: Option<String>,
    show_unnamed: bool,
}

impl Bluetooth {
    pub fn leave(&mut self) {
        self.watcher = None;
        self.scan_timer = None;
        self.started = false;
        self.pending = None;
        self.error = None;
        self.expanded = None;
        self.confirm_forget = None;

        if self.scanning_started_by_us {
            if let Some(adapter) = self
                .state
                .as_ref()
                .and_then(|s| s.adapter.as_ref())
                .map(|a| a.path.clone())
            {
                service::stop_discovery_background(adapter);
            }
        }
        self.scanning_started_by_us = false;
    }

    pub fn shutdown(&mut self) {
        let stop_adapter = if self.scanning_started_by_us {
            self.state
                .as_ref()
                .and_then(|s| s.adapter.as_ref())
                .map(|a| a.path.clone())
        } else {
            None
        };
        self.scanning_started_by_us = false;
        self.leave();
        if let Some(adapter) = stop_adapter {
            service::stop_discovery_bounded(&adapter, std::time::Duration::from_millis(400));
        }
    }

    fn ensure_started(&mut self, ui: &Ui<'_>) {
        if self.started {
            return;
        }
        self.started = true;
        self.error = None;
        self.watcher = Some(service::spawn_watcher(ui.waker()));
    }

    fn start(&mut self, ui: &Ui<'_>, action: Request) {
        if self.pending.is_some() {
            return;
        }
        self.status = match &action {
            Request::Refresh => Operation::Refresh,
            Request::Power { .. } => Operation::Power,
            Request::Discoverable { .. } => Operation::Discoverable,
            Request::StartScan { .. } => Operation::Scan,
            Request::StopScan { .. } => Operation::StopScan,
            Request::Connect { .. } => Operation::Connect,
            Request::Disconnect { .. } => Operation::Disconnect,
            Request::Pair { .. } => Operation::Pair,
            Request::Trust { .. } => Operation::Trust,
            Request::Forget { .. } => Operation::Forget,
        };
        if let Request::StartScan { adapter } = &action {
            self.scanning_started_by_us = true;
            self.scan_timer = Some(service::spawn_scan_timeout(
                adapter.clone(),
                SCAN_TIMEOUT,
                ui.waker(),
            ));
        } else if matches!(
            action,
            Request::StopScan { .. } | Request::Power { enabled: false, .. }
        ) {
            self.scanning_started_by_us = false;
            self.scan_timer = None;
        }
        self.error = None;
        let waker = ui.waker();
        self.pending = Some(service::send(action, waker.clone()));
        waker.wake();
    }

    fn poll(&mut self, ui: &Ui<'_>) {
        self.ensure_started(ui);

        if let Some(watcher) = &self.watcher {
            let mut latest = None;
            while let Ok(msg) = watcher.rx.try_recv() {
                latest = Some(msg);
            }
            if let Some(update) = latest {
                match update {
                    Ok(snap) => {
                        self.apply_snapshot(snap);
                    }
                    Err(err) => {
                        if self.state.is_none() {
                            self.error = Some(err);
                        }
                    }
                }
            }
        }

        if let Some(rx) = &self.pending {
            let reply = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    Err("Bluetooth worker stopped. Try again.".into())
                }
            };
            self.pending = None;
            match reply {
                Ok(snap) => {
                    if matches!(self.status, Operation::Forget | Operation::Power) {
                        self.confirm_forget = None;
                    }
                    self.apply_snapshot(snap);
                }
                Err(err) => {
                    if self.status == Operation::Scan {
                        self.scanning_started_by_us = false;
                        self.scan_timer = None;
                    }
                    self.error = Some(err);
                }
            }
        }
    }

    fn apply_snapshot(&mut self, snap: Snapshot) {
        if !snap.adapter.as_ref().is_some_and(|a| a.discovering) {
            self.scanning_started_by_us = false;
            self.scan_timer = None;
        }
        if let Some(expanded) = &self.expanded {
            if !snap.devices.iter().any(|d| &d.path == expanded) {
                self.expanded = None;
            }
        }
        if let Some(confirm) = &self.confirm_forget {
            if !snap.devices.iter().any(|d| &d.path == confirm) {
                self.confirm_forget = None;
            }
        }
        self.state = Some(snap);
    }

    pub fn header(&mut self, ui: &mut Ui<'_>) {
        self.poll(ui);
        let busy = self.pending.is_some();
        let adapter = self.state.as_ref().and_then(|s| s.adapter.clone());

        if busy && self.status != Operation::Refresh {
            ui.spinner();
            ui.text(self.status.label()).text_sm().muted();
        } else if adapter.as_ref().is_some_and(|a| a.powered && a.discovering) {
            ui.spinner();
            ui.text("Scanning").text_sm().muted();
        }

        if let Some(adapter) = &adapter {
            if adapter.powered {
                let label = if adapter.discovering {
                    "Stop scan"
                } else {
                    "Scan"
                };
                if ui
                    .button(label)
                    .icon(IconName::Search)
                    .ghost()
                    .small()
                    .disabled(busy)
                    .clicked()
                {
                    if adapter.discovering {
                        self.start(
                            ui,
                            Request::StopScan {
                                adapter: adapter.path.clone(),
                            },
                        );
                    } else {
                        self.start(
                            ui,
                            Request::StartScan {
                                adapter: adapter.path.clone(),
                            },
                        );
                    }
                }
            }
        }

        if ui
            .button("Refresh")
            .icon(IconName::Refresh)
            .ghost()
            .small()
            .disabled(busy)
            .clicked()
        {
            self.start(ui, Request::Refresh);
        }
    }

    pub fn show(&mut self, ui: &mut Ui<'_>) {
        self.poll(ui);
        let busy = self.pending.is_some();
        let adapter = self.state.as_ref().and_then(|s| s.adapter.clone());
        let mut powered = adapter.as_ref().is_some_and(|a| a.powered);
        let mut discoverable = adapter.as_ref().is_some_and(|a| a.discoverable);

        ui.card().w_fill().gap(12).children(|ui| {
            ui.container(row()).children(|ui| {
                ui.icon(IconName::Bluetooth).size(18);
                ui.column().w_fill().gap(3).children(|ui| {
                    ui.text("Bluetooth").font_semibold();
                    let subtitle = match &adapter {
                        Some(a) if !a.alias.is_empty() && !a.address.is_empty() => {
                            format!("{} · {}", a.alias, a.address)
                        }
                        Some(a) if !a.alias.is_empty() => format!("Adapter: {}", a.alias),
                        _ => "Connect headphones, keyboards, and other wireless devices.".into(),
                    };
                    ui.text(subtitle).text_sm().muted();
                });
                if ui
                    .switch(&mut powered, "")
                    .aria_label("Bluetooth")
                    .disabled(busy || adapter.is_none())
                    .changed()
                {
                    if let Some(a) = &adapter {
                        self.start(
                            ui,
                            Request::Power {
                                adapter: a.path.clone(),
                                enabled: powered,
                            },
                        );
                    }
                }
            });

            if let Some(a) = &adapter {
                if a.powered {
                    ui.separator();
                    ui.container(row()).children(|ui| {
                        ui.column().w_fill().gap(3).children(|ui| {
                            ui.text("Discoverable").font_medium();
                            ui.text("Allow nearby devices to find this computer.")
                                .text_sm()
                                .muted();
                        });
                        if ui
                            .switch(&mut discoverable, "")
                            .aria_label("Discoverable")
                            .disabled(busy)
                            .changed()
                        {
                            self.start(
                                ui,
                                Request::Discoverable {
                                    adapter: a.path.clone(),
                                    enabled: discoverable,
                                },
                            );
                        }
                    });
                }
            }
        });

        if let Some(message) = &self.error {
            let danger = ui.theme().danger;
            ui.text(message).text_color(danger).text_sm();
        }

        let Some(state) = self.state.clone() else {
            if self.error.is_none() {
                ui.text("Checking Bluetooth adapter…").muted();
            }
            return;
        };

        let Some(adapter) = state.adapter else {
            ui.text("No Bluetooth adapter found.").muted();
            return;
        };

        if !adapter.powered {
            ui.text("Turn on Bluetooth to connect and discover nearby devices.")
                .muted();
            return;
        }

        let connected: Vec<BluetoothDevice> = state
            .devices
            .iter()
            .filter(|d| d.connected)
            .cloned()
            .collect();
        let paired: Vec<BluetoothDevice> = state
            .devices
            .iter()
            .filter(|d| d.paired && !d.connected)
            .cloned()
            .collect();
        let nearby_all: Vec<BluetoothDevice> = state
            .devices
            .iter()
            .filter(|d| !d.paired && !d.connected)
            .cloned()
            .collect();

        ui.heading("Connected").text_size(15);
        if connected.is_empty() {
            ui.text("No connected devices").muted();
        } else {
            ui.card().w_fill().gap(8).children(|ui| {
                for (i, device) in connected.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.key(&device.path, |ui| {
                        self.connected_device(ui, &adapter.path, device);
                    });
                }
            });
        }

        ui.heading("Paired devices").text_size(15);
        if paired.is_empty() {
            ui.text("No paired devices").muted();
        } else {
            ui.card().w_fill().gap(8).children(|ui| {
                for (i, device) in paired.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.key(&device.path, |ui| {
                        self.paired_device(ui, &adapter.path, device);
                    });
                }
            });
        }

        let unnamed_count = nearby_all.iter().filter(|d| !d.named).count();
        let visible_nearby: Vec<&BluetoothDevice> = nearby_all
            .iter()
            .filter(|d| self.show_unnamed || d.named)
            .collect();

        ui.container(row()).children(|ui| {
            ui.heading("Nearby devices").text_size(15);
            ui.spacer();
            if unnamed_count > 0 {
                let label = if self.show_unnamed {
                    "Hide unnamed".to_string()
                } else {
                    format!("Show unnamed ({unnamed_count})")
                };
                if ui.button(label).ghost().small().clicked() {
                    self.show_unnamed = !self.show_unnamed;
                    ui.request_repaint();
                }
            }
        });

        if visible_nearby.is_empty() {
            ui.text(if adapter.discovering {
                "Searching for nearby devices…"
            } else {
                "Click Scan to search for nearby devices."
            })
            .muted();
        } else {
            ui.card().w_fill().gap(8).children(|ui| {
                for (i, device) in visible_nearby.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.key(&device.path, |ui| {
                        self.nearby_device(ui, device);
                    });
                }
            });
        }
    }

    fn connected_device(&mut self, ui: &mut Ui<'_>, adapter_path: &str, device: &BluetoothDevice) {
        let busy = self.pending.is_some();
        let expanded = self.expanded.as_deref() == Some(device.path.as_str());
        let accent = ui.theme().accent;

        ui.container(row()).children(|ui| {
            ui.icon(device_icon(device.icon.as_deref()))
                .size(18)
                .text_color(accent);
            ui.column().w_fill().gap(2).children(|ui| {
                ui.text(&device.name).w_fill().truncate().font_medium();
                let mut meta = String::from("Connected");
                if let Some(pct) = device.battery {
                    meta.push_str(&format!(" · Battery {pct}%"));
                }
                ui.text(meta).text_sm().muted();
            });
            if let Some(pct) = device.battery {
                ui.icon(if pct <= 20 {
                    IconName::BatteryLow
                } else {
                    IconName::Battery
                })
                .size(15);
                ui.text(format!("{pct}%"))
                    .tabular_nums(true)
                    .muted()
                    .text_sm();
            }
            if ui
                .button(if expanded { "Close" } else { "Details" })
                .outline()
                .small()
                .clicked()
            {
                self.expanded = (!expanded).then(|| device.path.clone());
                self.confirm_forget = None;
                ui.request_repaint();
            }
            if ui
                .button("Disconnect")
                .outline()
                .small()
                .disabled(busy)
                .clicked()
            {
                self.start(
                    ui,
                    Request::Disconnect {
                        device: device.path.clone(),
                    },
                );
            }
        });

        if expanded {
            self.device_details(ui, adapter_path, device);
        }
    }

    fn paired_device(&mut self, ui: &mut Ui<'_>, adapter_path: &str, device: &BluetoothDevice) {
        let busy = self.pending.is_some();
        let expanded = self.expanded.as_deref() == Some(device.path.as_str());

        ui.container(row()).children(|ui| {
            ui.icon(device_icon(device.icon.as_deref())).size(18);
            ui.column().w_fill().gap(2).children(|ui| {
                ui.text(&device.name).w_fill().truncate().font_medium();
                ui.text(service::device_type_label(device.icon.as_deref()))
                    .text_sm()
                    .muted();
            });
            if ui
                .button(if expanded { "Close" } else { "Details" })
                .ghost()
                .small()
                .clicked()
            {
                self.expanded = (!expanded).then(|| device.path.clone());
                self.confirm_forget = None;
                ui.request_repaint();
            }
            if ui
                .button("Connect")
                .outline()
                .small()
                .disabled(busy)
                .clicked()
            {
                self.start(
                    ui,
                    Request::Connect {
                        device: device.path.clone(),
                    },
                );
            }
            self.forget_button(ui, adapter_path, &device.path);
        });

        if expanded {
            self.device_details(ui, adapter_path, device);
        }
    }

    fn nearby_device(&mut self, ui: &mut Ui<'_>, device: &BluetoothDevice) {
        let busy = self.pending.is_some();
        ui.container(row()).children(|ui| {
            ui.icon(device_icon(device.icon.as_deref())).size(18);
            ui.column().w_fill().gap(2).children(|ui| {
                ui.text(&device.name).w_fill().truncate();
                if device.named {
                    ui.text(&device.address).text_sm().muted();
                } else {
                    ui.text("Unnamed device").text_sm().muted();
                }
            });
            if let Some(rssi) = device.rssi {
                ui.text(format!("{rssi} dBm"))
                    .tabular_nums(true)
                    .muted()
                    .text_sm();
            }
            if ui
                .button("Pair")
                .outline()
                .small()
                .disabled(busy)
                .clicked()
            {
                self.start(
                    ui,
                    Request::Pair {
                        device: device.path.clone(),
                    },
                );
            }
        });
    }

    fn device_details(&mut self, ui: &mut Ui<'_>, adapter_path: &str, device: &BluetoothDevice) {
        let busy = self.pending.is_some();
        let mut trusted = device.trusted;

        ui.column().w_fill().gap(8).p(8).children(|ui| {
            detail_row(ui, "MAC address", &device.address);
            detail_row(ui, "Type", service::device_type_label(device.icon.as_deref()));
            if let Some(pct) = device.battery {
                detail_row(ui, "Battery", &format!("{pct}%"));
            }
            if let Some(rssi) = device.rssi {
                detail_row(ui, "Signal", &format!("{rssi} dBm"));
            }
            ui.container(row()).children(|ui| {
                ui.text("Trusted").w(112).muted().text_sm();
                if ui
                    .switch(&mut trusted, "")
                    .aria_label("Trusted")
                    .disabled(busy)
                    .changed()
                {
                    self.start(
                        ui,
                        Request::Trust {
                            device: device.path.clone(),
                            trusted,
                        },
                    );
                }
                ui.spacer();
                self.forget_button(ui, adapter_path, &device.path);
            });
        });
    }

    fn forget_button(&mut self, ui: &mut Ui<'_>, adapter_path: &str, device_path: &str) {
        let confirm = self.confirm_forget.as_deref() == Some(device_path);
        if ui
            .button(if confirm { "Confirm forget" } else { "Forget" })
            .ghost()
            .small()
            .disabled(self.pending.is_some())
            .clicked()
        {
            if confirm {
                self.confirm_forget = None;
                self.start(
                    ui,
                    Request::Forget {
                        adapter: adapter_path.to_owned(),
                        device: device_path.to_owned(),
                    },
                );
            } else {
                self.confirm_forget = Some(device_path.to_owned());
                ui.request_repaint();
            }
        }
    }
}

fn device_icon(icon: Option<&str>) -> IconName {
    match icon.unwrap_or_default() {
        "audio-headphones" | "audio-headset" => IconName::Headphones,
        "audio-card" | "audio-speakers" => IconName::VolumeHigh,
        "input-keyboard" => IconName::Keyboard,
        "input-mouse" => IconName::Mouse,
        "phone" | "smartphone" => IconName::Smartphone,
        "computer" | "laptop" => IconName::Laptop,
        _ => IconName::Bluetooth,
    }
}

fn detail_row(ui: &mut Ui<'_>, label: &str, value: &str) {
    ui.container(row()).children(|ui| {
        ui.text(label).w(112).muted().text_sm();
        ui.text(if value.is_empty() { "—" } else { value })
            .selectable()
            .text_sm();
    });
}

fn row() -> Style {
    Style::row().w_fill().gap(10).items_center()
}

#[cfg(test)]
mod tests;
