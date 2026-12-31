use crate::agent_config;

mod monitors;
use crate::stasis_config;
use cpui::{Style, Ui};

const MINUTES: &[(u32, &str)] = &[
    (0, "Never"),
    (1, "1 minute"),
    (5, "5 minutes"),
    (10, "10 minutes"),
    (15, "15 minutes"),
    (30, "30 minutes"),
    (60, "1 hour"),
];

pub struct Display {
    monitors: monitors::Panel,
    lock: u32,
    screen: u32,
    suspend: u32,
    media: bool,
    custom: bool,
    agent: bool,
    message: String,
}

impl Default for Display {
    fn default() -> Self {
        let mut d = Self {
            monitors: Default::default(),
            lock: 0,
            screen: 10,
            suspend: 0,
            media: true,
            custom: false,
            agent: false,
            message: String::new(),
        };
        d.reload();
        d
    }
}

impl Display {
    pub fn reload(&mut self) {
        self.agent = agent_config::path().is_file();
        self.monitors = Default::default();
        let loaded = stasis_config::load();
        self.custom = loaded.is_custom;
        if loaded.is_custom {
            self.message = "Custom Stasis configuration detected. Edit it in stasis.rune.".into();
        } else {
            self.lock = loaded.config.lock_minutes;
            self.screen = loaded.config.dpms_minutes;
            self.suspend = loaded.config.suspend_minutes;
            self.media = loaded.config.monitor_media;
            self.message.clear();
        }
    }

    #[cfg(test)]
    fn config(&self) -> String {
        stasis_config::StasisConfig {
            lock_minutes: self.lock,
            dpms_minutes: self.screen,
            suspend_minutes: self.suspend,
            monitor_media: self.media,
            ..stasis_config::StasisConfig::default()
        }
        .render()
    }

    fn save(&mut self) -> Result<(), String> {
        let saved = stasis_config::save_display(self.lock, self.screen, self.suspend, self.media)?;
        self.lock = saved.lock_minutes;
        self.screen = saved.dpms_minutes;
        self.suspend = saved.suspend_minutes;
        self.media = saved.monitor_media;
        self.custom = false;
        Ok(())
    }

    pub fn show(&mut self, ui: &mut Ui<'_>) {
        self.monitors.show(ui);
        ui.heading("Screen lock and energy saving").text_size(16);
        ui.text("Locking, turning off the display and suspending are separate timers.")
            .muted();
        let custom = self.custom;
        ui.card().w_fill().disabled(custom).gap(14).children(|ui| {
            setting(ui, "Lock after inactivity", &mut self.lock);
            ui.separator();
            setting(
                ui,
                if self.lock == 0 {
                    "Turn off displays after inactivity"
                } else {
                    "Turn off displays after locking"
                },
                &mut self.screen,
            );
            ui.separator();
            ui.row().w_fill().items_center().children(|ui| {
                ui.text(if self.screen > 0 {
                    "Suspend after displays turn off"
                } else if self.lock > 0 {
                    "Suspend after locking"
                } else {
                    "Suspend after inactivity"
                })
                .w_fill();
                ui.select(&mut self.suspend, crate::power::SUSPEND_MINUTES)
                    .w(142);
            });
            ui.separator();
            ui.switch(&mut self.media, "Pause idle timers while media plays");
        });
        if ui.button("Apply changes").disabled(custom).clicked() {
            match self.save() {
                Ok(()) => {
                    self.message.clear();

                    ui.toast("Settings applied")
                        .description("Stasis settings have been updated successfully.")
                        .success();
                }
                Err(e) => {
                    if e.contains("Custom Stasis") {
                        self.custom = true;
                        self.message = e.clone();
                    }
                    ui.toast("Unable to apply settings").description(e).danger();
                }
            }
        }
        if !custom && self.suspend == 0 {
            ui.text(if self.screen == 0 {
                "The display and computer will stay on during inactivity."
            } else {
                "The screen will turn off, but the computer will stay awake."
            })
            .muted()
            .text_sm();
        }
        if !self.message.is_empty() {
            ui.text(&self.message);
        }
        ui.card().w_fill().gap(6).children(|ui| {
            let before = self.agent;
            ui.switch(&mut self.agent, "AI agent mode");
            ui.text("Close the lid to turn off displays while agents and terminals keep running.")
                .muted()
                .text_sm();
            ui.text(
                "Ferron requests power saver and retries saved Wi-Fi networks with auto-connect.",
            )
            .muted()
            .text_sm();
            ui.text(
                "Heavy tasks still drain the battery. Keep vents clear and use AC for long runs.",
            )
            .muted()
            .text_sm();
            ui.text("Applies immediately. Wait for the eye in the top bar before closing the lid.")
                .muted()
                .text_sm();
            if custom && self.agent {
                ui.text("Custom Stasis rules may still suspend this laptop.")
                    .text_sm();
            }
            if before != self.agent {
                let path = agent_config::path();
                let result = if self.agent {
                    std::fs::create_dir_all(path.parent().unwrap())
                        .and_then(|_| std::fs::write(path, b""))
                } else {
                    std::fs::remove_file(path)
                };
                if let Err(error) = result {
                    self.agent = before;
                    ui.toast("Could not change AI agent mode")
                        .description(error.to_string())
                        .danger();
                }
            }
        });
    }
}

fn setting(ui: &mut Ui<'_>, label: &str, value: &mut u32) {
    ui.container(Style::row().w_fill().items_center())
        .children(|ui| {
            ui.text(label).w_fill();
            ui.select(value, MINUTES).w(142);
        });
}

#[test]
fn sequential_timers() {
    let settings = Display {
        monitors: Default::default(),
        lock: 10,
        screen: 1,
        suspend: 0,
        media: true,
        custom: false,
        agent: false,
        message: String::new(),
    };
    let text = settings.config();
    assert_eq!(stasis_config::timeout_minutes(&text, "lock_screen"), 10);
    assert_eq!(stasis_config::timeout_minutes(&text, "dpms"), 1);
    assert!(text.contains("ferron-shell --lock"));
    assert!(text.contains("power-on-monitors"));
}
