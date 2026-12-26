mod service;

use cpui::{IconName, Style, Ui};
use service::{
    Ipv4Form, Ipv4Method, Reply, Request, Snapshot, Watcher, WiredDevice, format_speed,
    validate_ipv4_form,
};
use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, TryRecvError},
};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Operation {
    #[default]
    Refresh,
    Connect,
    Disconnect,
    UpdateIpv4,
}

impl Operation {
    fn label(self) -> &'static str {
        match self {
            Self::Refresh => "Refreshing",
            Self::Connect => "Connecting",
            Self::Disconnect => "Disconnecting",
            Self::UpdateIpv4 => "Applying IPv4 settings",
        }
    }
}

struct Ipv4Editor {
    device_path: String,
    connection_path: String,
    form: Ipv4Form,
}

#[derive(Default)]
pub struct Ethernet {
    started: bool,
    watcher: Option<Watcher>,
    state: Option<Snapshot>,
    pending: Option<Receiver<Reply>>,
    status: Operation,
    error: Option<String>,
    toast: Option<(bool, String, String)>,
    selected_profiles: HashMap<String, String>,
    editor: Option<Ipv4Editor>,
}

impl Ethernet {
    pub fn leave(&mut self) {
        self.watcher = None;
        self.started = false;
        self.pending = None;
        self.error = None;
        self.editor = None;
        self.toast = None;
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
            Request::Connect { .. } => Operation::Connect,
            Request::Disconnect { .. } => Operation::Disconnect,
            Request::UpdateIpv4 { .. } => Operation::UpdateIpv4,
        };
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
                    Ok(snap) => self.apply_snapshot(snap),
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
                    Err("Ethernet worker stopped. Try again.".into())
                }
            };
            self.pending = None;
            let op = self.status;
            match reply {
                Ok(snap) => {
                    if op == Operation::UpdateIpv4 {
                        self.editor = None;
                        self.toast = Some((
                            true,
                            "IPv4 settings updated".into(),
                            "The wired connection profile has been saved and applied.".into(),
                        ));
                    }
                    self.apply_snapshot(snap);
                }
                Err(err) => {
                    if op == Operation::UpdateIpv4 {
                        self.toast =
                            Some((false, "Could not update IPv4 settings".into(), err.clone()));
                    }
                    self.error = Some(err);
                }
            }
        }
    }

    fn apply_snapshot(&mut self, snap: Snapshot) {
        for dev in &snap.devices {
            if let Some(active) = &dev.active_profile_path {
                self.selected_profiles
                    .insert(dev.path.clone(), active.clone());
            } else {
                let keep_existing = self
                    .selected_profiles
                    .get(&dev.path)
                    .is_some_and(|p| dev.profiles.iter().any(|prof| &prof.path == p));
                if !keep_existing {
                    if let Some(first) = dev.profiles.first() {
                        self.selected_profiles
                            .insert(dev.path.clone(), first.path.clone());
                    } else {
                        self.selected_profiles.remove(&dev.path);
                    }
                }
            }
        }
        if let Some(editor) = &self.editor {
            if !snap.devices.iter().any(|d| d.path == editor.device_path) {
                self.editor = None;
            }
        }
        self.state = Some(snap);
    }

    pub fn header(&mut self, ui: &mut Ui<'_>) {
        self.poll(ui);
        let busy = self.pending.is_some();

        if busy && self.status != Operation::Refresh {
            ui.spinner();
            ui.text(self.status.label()).text_sm().muted();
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

        if let Some((ok, title, desc)) = self.toast.take() {
            let toast = ui.toast(title).description(desc);
            if ok {
                toast.success();
            } else {
                toast.danger();
            }
        }

        if let Some(message) = &self.error {
            let danger = ui.theme().danger;
            ui.text(message).text_color(danger).text_sm();
        }

        let Some(state) = self.state.clone() else {
            if self.error.is_none() {
                ui.text("Checking wired network adapters…").muted();
            }
            return;
        };

        if state.devices.is_empty() {
            ui.card().w_fill().gap(10).children(|ui| {
                ui.container(row()).children(|ui| {
                    let muted = ui.theme().muted_foreground;
                    ui.icon(IconName::Plug).size(20).text_color(muted);
                    ui.column().w_fill().gap(3).children(|ui| {
                        ui.text("No wired network adapter found").font_semibold();
                        ui.text("Connect an Ethernet cable or USB Ethernet adapter to configure wired networking.")
                            .text_sm()
                            .muted();
                    });
                });
            });
            return;
        }

        for device in &state.devices {
            ui.key(&device.path, |ui| {
                self.device_card(ui, device);
            });
        }
    }

    fn device_card(&mut self, ui: &mut Ui<'_>, device: &WiredDevice) {
        let busy = self.pending.is_some();
        let connected = device.is_connected();
        let connecting = device.is_connecting();
        let icon_color = if connected {
            ui.theme().success
        } else if connecting {
            ui.theme().accent
        } else {
            ui.theme().muted_foreground
        };

        let mut selected_profile = self
            .selected_profiles
            .get(&device.path)
            .cloned()
            .or_else(|| device.active_profile_path.clone())
            .or_else(|| device.profiles.first().map(|p| p.path.clone()))
            .unwrap_or_default();

        let editing_this = self
            .editor
            .as_ref()
            .is_some_and(|e| e.device_path == device.path);

        let mut open_editor_profile: Option<String> = None;
        let mut close_editor = false;
        let mut submit_ipv4: Option<(String, service::Ipv4EditPayload)> = None;
        let mut action: Option<Request> = None;

        ui.card().w_fill().gap(12).children(|ui| {
            // Header row
            ui.container(row()).children(|ui| {
                ui.icon(if connected {
                    IconName::Globe
                } else {
                    IconName::Plug
                })
                .size(20)
                .text_color(icon_color);

                ui.column().w_fill().gap(2).children(|ui| {
                    let title = match &device.active_connection_name {
                        Some(name) if !name.is_empty() => {
                            format!("{} · {name}", device.interface)
                        }
                        _ => device.interface.clone(),
                    };
                    ui.text(title).font_semibold().w_fill().truncate();

                    let subtitle = if connected && device.speed_mbps > 0 {
                        format!(
                            "{} · {}",
                            device.status_label(),
                            format_speed(device.speed_mbps)
                        )
                    } else {
                        device.status_label().to_string()
                    };
                    ui.text(subtitle).text_sm().muted();
                });

                if connected || connecting {
                    if ui
                        .button("Disconnect")
                        .outline()
                        .small()
                        .disabled(busy)
                        .clicked()
                    {
                        action = Some(Request::Disconnect {
                            device_path: device.path.clone(),
                        });
                    }
                } else if ui
                    .button("Connect")
                    .outline()
                    .small()
                    .disabled(busy || !device.carrier)
                    .clicked()
                {
                    let conn_path = (!selected_profile.is_empty()).then(|| selected_profile.clone());
                    action = Some(Request::Connect {
                        device_path: device.path.clone(),
                        connection_path: conn_path,
                    });
                }
            });

            // Saved profile selector
            if !device.profiles.is_empty() {
                let options: Vec<(String, &str)> = device
                    .profiles
                    .iter()
                    .map(|p| (p.path.clone(), p.name.as_str()))
                    .collect();
                ui.container(row()).children(|ui| {
                    ui.text("Profile").w(112).muted().text_sm();
                    if ui
                        .select(&mut selected_profile, &options)
                        .w(220)
                        .disabled(busy)
                        .changed()
                    {
                        self.selected_profiles
                            .insert(device.path.clone(), selected_profile.clone());
                        if editing_this {
                            open_editor_profile = Some(selected_profile.clone());
                        }
                        if connected || device.carrier {
                            action = Some(Request::Connect {
                                device_path: device.path.clone(),
                                connection_path: Some(selected_profile.clone()),
                            });
                        }
                    }
                });
            }

            ui.separator();

            // Details grid
            detail_row(ui, "Status", device.status_label());
            detail_row(ui, "Link speed", &format_speed(device.speed_mbps));
            detail_row(ui, "MAC address", &device.hw_address);

            ui.container(row()).children(|ui| {
                ui.text("IPv4 address").w(112).muted().text_sm();
                ui.text(if device.ip4_cidr.is_empty() {
                    "—"
                } else {
                    &device.ip4_cidr
                })
                .selectable()
                .text_sm()
                .w_fill();
                if !device.ip4_address.is_empty()
                    && ui
                        .button("Copy IP")
                        .icon(IconName::Copy)
                        .ghost()
                        .small()
                        .clicked()
                {
                    ui.copy_text(&device.ip4_address);
                    ui.toast("IP address copied")
                        .description(device.ip4_address.clone())
                        .success();
                }
            });

            detail_row(ui, "Gateway", &device.ip4_gateway);
            let dns_text = device.ip4_dns.join(", ");
            detail_row(ui, "DNS", &dns_text);
            if !device.ip6_address.is_empty() {
                detail_row(ui, "IPv6 address", &device.ip6_address);
            }

            // Expandable IPv4 configuration
            if !selected_profile.is_empty() {
                ui.separator();
                ui.container(row()).children(|ui| {
                    if ui
                        .button(if editing_this {
                            "Close IPv4 settings"
                        } else {
                            "Configure IPv4"
                        })
                        .icon(IconName::Edit)
                        .outline()
                        .small()
                        .disabled(busy)
                        .clicked()
                    {
                        if editing_this {
                            close_editor = true;
                        } else {
                            open_editor_profile = Some(selected_profile.clone());
                        }
                    }
                });
            }

            if let Some(editor) = self
                .editor
                .as_mut()
                .filter(|e| e.device_path == device.path)
            {
                ui.separator();
                ui.column().w_fill().gap(10).disabled(busy).children(|ui| {
                    ui.segmented(&mut editor.form.method)
                        .aria_label("IPv4 method")
                        .children(|group| {
                            group.item(Ipv4Method::Auto, "Automatic (DHCP)");
                            group.item(Ipv4Method::Manual, "Manual");
                        });

                    if editor.form.method == Ipv4Method::Manual {
                        ui.container(row()).children(|ui| {
                            ui.text("IPv4 address").w(112).muted().text_sm();
                            ui.text_input(&mut editor.form.address)
                                .placeholder("192.168.1.50")
                                .w_fill()
                                .disabled(busy);
                            ui.text("/").muted();
                            ui.text_input(&mut editor.form.prefix)
                                .placeholder("24")
                                .w(64)
                                .disabled(busy);
                        });
                        ui.container(row()).children(|ui| {
                            ui.text("Gateway").w(112).muted().text_sm();
                            ui.text_input(&mut editor.form.gateway)
                                .placeholder("192.168.1.1 (optional)")
                                .w_fill()
                                .disabled(busy);
                        });
                    }

                    ui.container(row()).children(|ui| {
                        ui.text("DNS servers").w(112).muted().text_sm();
                        ui.text_input(&mut editor.form.dns)
                            .placeholder("1.1.1.1, 8.8.8.8 (optional)")
                            .w_fill()
                            .disabled(busy);
                    });

                    ui.switch(&mut editor.form.autoconnect, "Connect automatically")
                        .disabled(busy);

                    let validation = validate_ipv4_form(&editor.form);
                    if let Err(err) = &validation {
                        let danger = ui.theme().danger;
                        ui.text(err).text_color(danger).text_sm();
                    }

                    ui.container(row()).children(|ui| {
                        ui.spacer();
                        if ui.button("Cancel").outline().small().disabled(busy).clicked() {
                            close_editor = true;
                        }
                        if ui
                            .button("Apply")
                            .small()
                            .disabled(busy || validation.is_err())
                            .clicked()
                        {
                            if let Ok(payload) = validation {
                                submit_ipv4 = Some((editor.connection_path.clone(), payload));
                            }
                        }
                    });
                });
            }
        });

        if close_editor {
            self.editor = None;
            ui.request_repaint();
        } else if let Some(profile_path) = open_editor_profile {
            if let Some(profile) = device.profiles.iter().find(|p| p.path == profile_path) {
                self.editor = Some(Ipv4Editor {
                    device_path: device.path.clone(),
                    connection_path: profile.path.clone(),
                    form: Ipv4Form::from_profile(profile),
                });
                ui.request_repaint();
            }
        }

        if let Some((connection_path, payload)) = submit_ipv4 {
            self.start(
                ui,
                Request::UpdateIpv4 {
                    device_path: device.path.clone(),
                    connection_path,
                    payload,
                },
            );
        } else if let Some(req) = action {
            self.start(ui, req);
        }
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
