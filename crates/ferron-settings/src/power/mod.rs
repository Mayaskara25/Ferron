mod service;

use crate::stasis_config::{self, LidAction};
use cpui::{IconName, Rect, Sizing, Style, Ui};
use service::{
    BatteryInfo, BatteryState, PowerProfileKind, PowerProfilesInfo, Reply, Request, Snapshot,
    Watcher, battery_status_line, degraded_reason_label,
};
use std::sync::mpsc::{Receiver, TryRecvError};

pub(crate) const SUSPEND_MINUTES: &[(u32, &str)] = &[
    (0, "Never"),
    (5, "5 minutes"),
    (10, "10 minutes"),
    (15, "15 minutes"),
    (30, "30 minutes"),
    (60, "1 hour"),
    (120, "2 hours"),
];

const LID_ACTIONS: &[(LidAction, &str)] = &[
    (LidAction::Suspend, "Suspend"),
    (LidAction::Lock, "Lock screen"),
    (LidAction::Nothing, "Do nothing"),
];

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Operation {
    #[default]
    Refresh,
    SetProfile,
}

impl Operation {
    fn label(self) -> &'static str {
        match self {
            Self::Refresh => "Refreshing",
            Self::SetProfile => "Switching power mode",
        }
    }
}

#[derive(Default)]
pub struct Power {
    started: bool,
    watcher: Option<Watcher>,
    state: Option<Snapshot>,
    pending: Option<Receiver<Reply>>,
    status: Operation,
    error: Option<String>,
    // Shared stasis.rune power settings
    stasis_loaded: bool,
    stasis_custom: bool,
    stasis_message: String,
    suspend_minutes: u32,
    low_power_when_idle: bool,
    lid_action: LidAction,
}

impl Power {
    pub fn leave(&mut self) {
        self.watcher = None;
        self.started = false;
        self.pending = None;
        self.error = None;
        self.stasis_loaded = false;
    }

    pub fn reload_stasis(&mut self) {
        let loaded = stasis_config::load();
        self.stasis_loaded = true;
        self.stasis_custom = loaded.is_custom;
        if loaded.is_custom {
            self.stasis_message =
                "Custom Stasis configuration detected. Edit it in stasis.rune.".into();
        } else {
            self.suspend_minutes = loaded.config.suspend_minutes;
            self.low_power_when_idle = loaded.config.low_power_when_idle;
            self.lid_action = loaded.config.lid_action;
            self.stasis_message.clear();
        }
    }

    fn ensure_started(&mut self, ui: &Ui<'_>) {
        if !self.stasis_loaded {
            self.reload_stasis();
        }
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
            Request::SetProfile { .. } => Operation::SetProfile,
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
                    Ok(snap) => self.state = Some(snap),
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
                Err(TryRecvError::Disconnected) => Err("Power worker stopped. Try again.".into()),
            };
            self.pending = None;
            match reply {
                Ok(snap) => self.state = Some(snap),
                Err(err) => self.error = Some(err),
            }
        }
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

        if let Some(message) = &self.error {
            let danger = ui.theme().danger;
            ui.text(message).text_color(danger).text_sm();
        }

        let snapshot = self.state.clone();
        if let Some(state) = &snapshot {
            if state.battery.present {
                self.battery_card(ui, &state.battery, state.on_battery);
            } else {
                self.ac_card(ui);
            }

            if let Some(pp) = &state.power_profiles {
                if !pp.available.is_empty() {
                    self.power_mode_card(ui, pp);
                }
            }
        } else if self.error.is_none() {
            ui.text("Checking battery and power status…").muted();
        }

        let is_laptop = snapshot.as_ref().is_some_and(|s| s.is_laptop);
        self.sleep_card(ui, is_laptop);
    }

    fn battery_card(&self, ui: &mut Ui<'_>, battery: &BatteryInfo, on_battery: bool) {
        let charging = matches!(
            battery.state,
            BatteryState::Charging | BatteryState::FullyCharged
        );
        let pct = battery.percentage.clamp(0.0, 100.0);
        let theme = ui.theme();
        let fill_color = if pct <= 15.0 && !charging {
            theme.danger
        } else if pct <= 30.0 && !charging {
            theme.warning
        } else {
            theme.success
        };
        let track_color = theme.foreground.alpha(0.12);
        let fraction = (pct / 100.0) as f32;

        ui.card().w_fill().gap(12).children(|ui| {
            ui.container(row()).children(|ui| {
                ui.icon(if charging {
                    IconName::Zap
                } else if pct <= 20.0 {
                    IconName::BatteryLow
                } else {
                    IconName::Battery
                })
                .size(22)
                .text_color(fill_color);

                ui.column().w_fill().gap(2).children(|ui| {
                    ui.text(format!("{pct:.0}%"))
                        .text_size(26)
                        .font_semibold()
                        .tabular_nums(true);
                    ui.text(battery_status_line(battery, on_battery))
                        .text_sm()
                        .muted();
                });
            });

            ui.canvas(Sizing::FILL, 10).paint(|p| {
                let (w, h) = p.size();
                let radius = h / 2.0;
                p.rounded(Rect::new(0.0, 0.0, w, h), radius, track_color);
                let filled = (w * fraction).clamp(0.0, w);
                if filled > 0.5 {
                    p.rounded(
                        Rect::new(0.0, 0.0, filled.max(h).min(w), h),
                        radius,
                        fill_color,
                    );
                }
            });

            let has_details = battery.capacity > 0.0
                || battery.energy > 0.0
                || battery.energy_rate > 0.0
                || battery.charge_cycles > 0
                || !battery.vendor.is_empty()
                || !battery.model.is_empty();

            if has_details {
                ui.separator();
                if battery.energy > 0.0 && battery.energy_full > 0.0 {
                    detail_row(
                        ui,
                        "Current charge",
                        &format!("{:.1} / {:.1} Wh", battery.energy, battery.energy_full),
                    );
                }
                if battery.capacity > 0.0 {
                    let health = if battery.energy_full > 0.0 && battery.energy_full_design > 0.0 {
                        format!(
                            "{:.0}% ({:.1} / {:.1} Wh)",
                            battery.capacity, battery.energy_full, battery.energy_full_design
                        )
                    } else {
                        format!("{:.0}%", battery.capacity)
                    };
                    detail_row(ui, "Battery health", &health);
                }
                if battery.energy_rate > 0.0 {
                    let rate_label = if battery.state == BatteryState::Charging {
                        "Charge rate"
                    } else {
                        "Power draw"
                    };
                    detail_row(ui, rate_label, &format!("{:.1} W", battery.energy_rate));
                }
                if battery.charge_cycles > 0 {
                    detail_row(ui, "Charge cycles", &battery.charge_cycles.to_string());
                }
                let model = format!("{} {}", battery.vendor.trim(), battery.model.trim())
                    .trim()
                    .to_string();
                if !model.is_empty() {
                    detail_row(ui, "Battery model", &model);
                }
            }
        });
    }

    fn ac_card(&self, ui: &mut Ui<'_>) {
        let accent = ui.theme().accent;
        ui.card().w_fill().gap(10).children(|ui| {
            ui.container(row()).children(|ui| {
                ui.icon(IconName::Plug).size(20).text_color(accent);
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.text("Connected to AC power").font_semibold();
                    ui.text("No internal battery detected on this computer.")
                        .text_sm()
                        .muted();
                });
            });
        });
    }

    fn power_mode_card(&mut self, ui: &mut Ui<'_>, pp: &PowerProfilesInfo) {
        let busy = self.pending.is_some();
        let mut selected = pp.active;
        let mut requested = None;

        ui.card().w_fill().gap(12).children(|ui| {
            ui.heading("Power mode").text_size(15);
            ui.text("Choose how the system balances performance and energy use.")
                .text_sm()
                .muted();

            ui.column().w_fill().disabled(busy).children(|ui| {
                if ui
                    .segmented(&mut selected)
                    .w_fill()
                    .aria_label("Power mode")
                    .children(|group| {
                        for &profile in &pp.available {
                            let icon = match profile {
                                PowerProfileKind::PowerSaver => IconName::Leaf,
                                PowerProfileKind::Balanced => IconName::Settings,
                                PowerProfileKind::Performance => IconName::Flame,
                            };
                            group.item(profile, profile.label()).icon(icon);
                        }
                    })
                {
                    requested = Some(selected);
                }
            });

            if !pp.performance_degraded.is_empty() {
                let warning = ui.theme().warning;
                ui.container(row()).children(|ui| {
                    ui.icon(IconName::Warning).size(15).text_color(warning);
                    ui.text(degraded_reason_label(&pp.performance_degraded))
                        .text_color(warning)
                        .text_sm();
                });
            }
        });

        if let Some(profile) = requested {
            self.start(
                ui,
                Request::SetProfile {
                    service_name: pp.service_name.clone(),
                    profile,
                },
            );
        }
    }

    fn sleep_card(&mut self, ui: &mut Ui<'_>, is_laptop: bool) {
        ui.heading("Sleep and power saving").text_size(15);
        ui.text("Automatic suspend and idle power settings managed by Stasis.")
            .text_sm()
            .muted();

        let custom = self.stasis_custom;
        ui.card().w_fill().disabled(custom).gap(14).children(|ui| {
            ui.container(Style::row().w_fill().items_center())
                .children(|ui| {
                    ui.text("Suspend after inactivity").w_fill();
                    ui.select(&mut self.suspend_minutes, SUSPEND_MINUTES).w(150);
                });

            ui.separator();
            ui.switch(
                &mut self.low_power_when_idle,
                "Use low-power mode when idle",
            );

            if is_laptop {
                ui.separator();
                ui.container(Style::row().w_fill().items_center())
                    .children(|ui| {
                        ui.text("When laptop lid closes").w_fill();
                        ui.select(&mut self.lid_action, LID_ACTIONS).w(150);
                    });
            }
        });

        if is_laptop && crate::agent_config::path().is_file() {
            ui.text("AI agent mode in Displays overrides lid suspend while the eye is visible.")
                .text_sm()
                .muted();
        }

        if ui.button("Apply changes").disabled(custom).clicked() {
            match stasis_config::save_power(
                self.suspend_minutes,
                self.low_power_when_idle,
                self.lid_action,
            ) {
                Ok(saved) => {
                    self.suspend_minutes = saved.suspend_minutes;
                    self.low_power_when_idle = saved.low_power_when_idle;
                    self.lid_action = saved.lid_action;
                    self.stasis_message.clear();
                    ui.toast("Power settings applied")
                        .description("Stasis power settings have been updated successfully.")
                        .success();
                }
                Err(err) => {
                    if err.contains("Custom Stasis") {
                        self.stasis_custom = true;
                        self.stasis_message = err.clone();
                    }
                    ui.toast("Unable to apply power settings")
                        .description(err)
                        .danger();
                }
            }
        }

        if !self.stasis_message.is_empty() {
            ui.text(&self.stasis_message).text_sm().muted();
        }
    }
}

fn detail_row(ui: &mut Ui<'_>, label: &str, value: &str) {
    ui.container(row()).children(|ui| {
        ui.text(label).w(128).muted().text_sm();
        ui.text(value).selectable().text_sm();
    });
}

fn row() -> Style {
    Style::row().w_fill().gap(10).items_center()
}

#[cfg(test)]
mod tests;
