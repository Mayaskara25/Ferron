mod details;
mod service;
use cpui::{IconName, Style, Ui};
use service::{Reply, Request, Snapshot, Update, WifiNetwork};
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Default)]
enum Operation {
    #[default]
    Scan,
    Refresh,
    Power,
    Join,
    Forget,
    Share,
}
impl Operation {
    fn label(self) -> &'static str {
        match self {
            Self::Scan => "Scanning",
            Self::Refresh => "Refreshing",
            Self::Power => "Updating",
            Self::Join => "Connecting",
            Self::Forget => "Forgetting network",
            Self::Share => "Loading sharing details",
        }
    }
}

#[derive(Default)]
pub struct Wifi {
    state: Option<Snapshot>,
    pending: Option<Receiver<Reply>>,
    status: Operation,
    error: Option<String>,
    refresh: Option<Instant>,
    selected: Option<WifiNetwork>,
    password: String,
    details: bool,
    share: Option<details::Share>,
    forget: Option<String>,
}

impl Wifi {
    pub fn leave(&mut self) {
        self.selected = None;
        self.password.clear();
        self.details = false;
        self.share = None;
        self.forget = None;
        self.refresh = None;
        self.error = None;
        if self.status == Operation::Share {
            self.pending = None;
        }
    }
    fn start(&mut self, ui: &Ui<'_>, action: Request) {
        if self.pending.is_some() {
            return;
        }
        self.status = match &action {
            Request::Scan => Operation::Scan,
            Request::Refresh => Operation::Refresh,
            Request::Power(_) => Operation::Power,
            Request::Join(..) => Operation::Join,
            Request::Forget(_) => Operation::Forget,
            Request::Share(_) => Operation::Share,
        };
        self.error = None;
        let waker = ui.waker();
        self.pending = Some(service::send(action, waker.clone()));
        waker.wake();
    }
    fn poll(&mut self, ui: &mut Ui<'_>) {
        if let Some(rx) = &self.pending {
            let reply = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("Wi-Fi worker stopped. Try again.".into()),
            };
            self.pending = None;
            match reply {
                Ok(Update::State(state)) => {
                    if self.status == Operation::Join
                        || self.status == Operation::Forget
                        || !state.enabled
                    {
                        self.selected = None;
                        self.password.clear();
                        self.forget = None;
                    }
                    if self
                        .state
                        .as_ref()
                        .and_then(|s| s.connected.as_ref())
                        .map(|n| &n.ssid)
                        != state.connected.as_ref().map(|n| &n.ssid)
                    {
                        self.details = false;
                        self.share = None;
                        self.forget = None;
                    }
                    self.state = Some(state);
                }
                Ok(Update::Share(ssid, password, payload)) => {
                    if self.details
                        && self
                            .state
                            .as_ref()
                            .and_then(|s| s.connected.as_ref())
                            .is_some_and(|n| n.ssid == ssid)
                    {
                        self.share = Some(details::Share::new(password, payload));
                    }
                }
                Err(error) => self.error = Some(error),
            }
            self.refresh = Some(Instant::now() + Duration::from_secs(15));
        }
        if self.error.is_some() || self.selected.is_some() || self.forget.is_some() {
            return;
        }
        match self.refresh {
            None => self.start(ui, Request::Scan),
            Some(at) if Instant::now() >= at => self.start(ui, Request::Refresh),
            Some(at) => ui.request_repaint_after(at.saturating_duration_since(Instant::now())),
        }
    }
    pub fn header(&mut self, ui: &mut Ui<'_>) {
        self.poll(ui);
        if self.pending.is_some() && self.status != Operation::Refresh {
            ui.spinner();
            ui.text(self.status.label()).text_sm().muted();
        }
        if ui
            .button("Refresh")
            .icon(IconName::Refresh)
            .ghost()
            .small()
            .disabled(self.pending.is_some())
            .clicked()
        {
            self.start(ui, Request::Scan);
        }
    }
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        let busy = self.pending.is_some();
        let mut enabled = self.state.as_ref().is_some_and(|s| s.enabled);
        ui.container(row()).children(|ui| {
            ui.icon(if enabled {
                IconName::Wifi
            } else {
                IconName::WifiOff
            })
            .size(18);
            ui.column().w_fill().gap(3).children(|ui| {
                ui.text("Wi-Fi").font_semibold();
                ui.text("Manage wireless connections and nearby networks.")
                    .text_sm()
                    .muted();
            });
            if ui
                .switch(&mut enabled, "")
                .aria_label("Wi-Fi")
                .disabled(busy || self.state.is_none())
                .changed()
            {
                self.start(ui, Request::Power(enabled));
            }
        });
        if let Some(message) = self
            .error
            .as_ref()
            .or_else(|| self.state.as_ref()?.warning.as_ref())
        {
            let danger = ui.theme().danger;
            ui.text(message).text_color(danger);
        }
        let Some(state) = &self.state else { return };
        if !state.enabled {
            ui.text("Turn on Wi-Fi to see nearby networks.").muted();
            return;
        }
        let connected = state.connected.clone();
        let available = state
            .networks
            .iter()
            .filter(|network| !connected.as_ref().is_some_and(|c| c.ssid == network.ssid))
            .cloned()
            .collect::<Vec<_>>();
        ui.separator();
        ui.heading("Connected network").text_size(15);
        if let Some(network) = connected {
            self.connected(ui, &network);
        } else {
            ui.text("No connected Wi-Fi network").muted();
        }
        ui.separator();
        ui.heading("Available networks").text_size(15);
        if available.is_empty() && !busy {
            ui.text("No Wi-Fi networks found").muted();
        }
        ui.column().w_fill().gap(0).children(|ui| {
            for network in available {
                ui.key((&network.ssid, &network.uuid), |ui| {
                    self.network(ui, &network)
                });
            }
        });
    }
    fn network(&mut self, ui: &mut Ui<'_>, network: &WifiNetwork) {
        let busy = self.pending.is_some();
        let selected = self
            .selected
            .as_ref()
            .is_some_and(|n| n.ssid == network.ssid && n.uuid == network.uuid);
        ui.container(row().py(9)).children(|ui| {
            ui.icon(IconName::Wifi).size(18);
            ui.text(&network.ssid).w_fill().truncate();
            if network.is_saved {
                ui.text("Saved").muted().text_sm();
            }
            if network.requires_password {
                ui.icon(IconName::Lock).size(14);
            }
            ui.text(format!("{}%", network.strength))
                .tabular_nums(true)
                .muted()
                .text_sm()
                .w(42);
            if ui
                .button(if selected { "Cancel" } else { "Connect" })
                .w(76)
                .outline()
                .small()
                .disabled(busy)
                .clicked()
            {
                self.password.clear();
                self.error = None;
                self.forget = None;
                self.selected = (!selected).then(|| network.clone());
                ui.request_repaint();
            }
        });
        if !self
            .selected
            .as_ref()
            .is_some_and(|n| n.ssid == network.ssid && n.uuid == network.uuid)
        {
            return;
        }
        ui.column().w_fill().gap(10).p(12).children(|ui| {
            let needs_password = network.requires_password && !network.is_saved;
            let mut submit = false;
            if needs_password {
                submit = ui
                    .text_input(&mut self.password)
                    .password()
                    .placeholder("Network password")
                    .w_fill()
                    .disabled(busy)
                    .submitted();
            } else {
                ui.text(if network.is_saved {
                    "Use the saved connection profile."
                } else {
                    "This network is open."
                })
                .muted()
                .text_sm();
            }
            ui.container(row()).children(|ui| {
                if let Some(uuid) = &network.uuid {
                    self.forget_button(ui, uuid);
                }
                ui.spacer();
                submit |= ui
                    .button("Join network")
                    .small()
                    .disabled(busy || needs_password && self.password.is_empty())
                    .clicked();
            });
            if submit && (!needs_password || !self.password.is_empty()) {
                let password = std::mem::take(&mut self.password);
                self.start(ui, Request::Join(network.ssid.clone(), password));
            }
        });
    }
}
fn row() -> Style {
    Style::row().w_fill().gap(10).items_center()
}

#[cfg(test)]
mod tests;
