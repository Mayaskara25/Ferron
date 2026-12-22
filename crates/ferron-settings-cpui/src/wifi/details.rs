use super::{
    Wifi, row,
    service::{ConnectedNetwork, Request},
};
use cpui::{Color, IconName, Rect, Ui};
use qrcode::QrCode;

pub(super) struct Share {
    password: String,
    visible: bool,
    qr: Option<QrCode>,
}
impl Share {
    pub(super) fn new(password: String, payload: String) -> Self {
        let qr = if payload.is_empty() {
            None
        } else {
            QrCode::new(payload).ok()
        };
        Self {
            password,
            visible: false,
            qr,
        }
    }
    fn show(&mut self, ui: &mut Ui<'_>) {
        if let Some(qr) = &self.qr {
            let width = qr.width();
            let unit = (180 / (width + 8)).max(1) as f32;
            let size = unit * (width + 8) as f32;
            ui.canvas(size, size).paint(|p| {
                p.rect(Rect::new(0., 0., size, size), Color::hex(0xffffff));
                for y in 0..width {
                    for x in 0..width {
                        if qr[(x, y)] == qrcode::Color::Dark {
                            p.rect(
                                Rect::new((x + 4) as f32 * unit, (y + 4) as f32 * unit, unit, unit),
                                Color::hex(0),
                            );
                        }
                    }
                }
            });
        } else {
            ui.text("QR code unavailable").muted();
        }
        if !self.password.is_empty() {
            ui.container(row()).children(|ui| {
                ui.text(if self.visible {
                    &self.password
                } else {
                    "••••••••"
                })
                .w_fill()
                .truncate();
                if ui
                    .button(if self.visible { "Hide" } else { "Show" })
                    .ghost()
                    .small()
                    .clicked()
                {
                    self.visible = !self.visible;
                }
                if ui
                    .button("Copy password")
                    .icon(IconName::Copy)
                    .outline()
                    .small()
                    .clicked()
                {
                    ui.copy_text(&self.password);
                }
            });
        }
    }
}
impl Wifi {
    pub(super) fn forget_button(&mut self, ui: &mut Ui<'_>, uuid: &str) {
        let confirm = self.forget.as_deref() == Some(uuid);
        if ui
            .button(if confirm {
                "Confirm forget"
            } else {
                "Forget network"
            })
            .ghost()
            .small()
            .disabled(self.pending.is_some())
            .clicked()
        {
            if confirm {
                self.start(ui, Request::Forget(uuid.to_owned()));
            } else {
                self.forget = Some(uuid.to_owned());
            }
        }
    }
    pub(super) fn connected(&mut self, ui: &mut Ui<'_>, network: &ConnectedNetwork) {
        ui.container(row()).children(|ui| {
            let accent = ui.theme().accent;
            ui.icon(IconName::Check).size(18).text_color(accent);
            ui.text(&network.ssid).w_fill().truncate().font_medium();
            ui.text(format!("{}%", network.strength))
                .tabular_nums(true)
                .muted()
                .text_sm()
                .w(42);
            if ui
                .button(if self.details { "Close" } else { "Details" })
                .w(76)
                .outline()
                .small()
                .clicked()
            {
                self.details = !self.details;
                self.share = None;
                self.forget = None;
            }
        });
        if !self.details {
            return;
        }
        ui.card().w_fill().gap(10).children(|ui| {
            for (label, value) in [
                ("Interface", &network.interface),
                ("BSSID", &network.bssid),
                ("IPv4 address", &network.ip4_address),
                ("IPv6 address", &network.ip6_address),
            ] {
                ui.container(row()).children(|ui| {
                    ui.text(label).w(112).muted().text_sm();
                    ui.text(if value.is_empty() { "—" } else { value })
                        .selectable()
                        .text_sm();
                });
            }
            ui.container(row()).children(|ui| {
                if ui
                    .button(if self.share.is_some() {
                        "Hide sharing details"
                    } else {
                        "Share Wi-Fi"
                    })
                    .outline()
                    .small()
                    .disabled(self.pending.is_some())
                    .clicked()
                    && self.share.take().is_none()
                {
                    self.start(ui, Request::Share(network.ssid.clone()));
                }
                ui.spacer();
                if let Some(uuid) = self
                    .state
                    .as_ref()
                    .and_then(|s| s.networks.iter().find(|n| n.ssid == network.ssid))
                    .and_then(|n| n.uuid.clone())
                {
                    self.forget_button(ui, &uuid);
                }
            });
            if let Some(share) = &mut self.share {
                share.show(ui);
            }
        });
    }
}
