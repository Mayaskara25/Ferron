use cpui::Ui;
use std::process::Command;

#[derive(Default)]
pub struct Credentials {
    active: Option<bool>,
    status: String,
}

fn running() -> bool {
    Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", "oo7-daemon.service"])
        .status()
        .is_ok_and(|s| s.success())
}

impl Credentials {
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        let active = *self.active.get_or_insert_with(running);
        ui.heading("Ferron Passwords");
        ui.text("oo7 · Desktop Secret Service").muted();
        ui.separator();
        ui.heading(if active {
            "Service running"
        } else {
            "Service stopped"
        });
        ui.text("Apps can store passwords and keys in your encrypted keyring.");
        ui.text("Use the system prompt to unlock a keyring when an app requests access.")
            .muted();
        if !active && ui.button("Start oo7").clicked() {
            self.status = if Command::new("systemctl")
                .args(["--user", "start", "--no-block", "oo7-daemon.service"])
                .status()
                .is_ok_and(|s| s.success())
            {
                "Start requested. Refresh to check the service."
            } else {
                "Could not start oo7."
            }
            .into();
        }
        if ui.button("Refresh").outline().clicked() {
            self.active = None;
            self.status.clear();
        }
        ui.text(&self.status);
    }
}
