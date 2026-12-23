use cpui::{Style, Ui};
use std::{fs, path::PathBuf, process::Command};

const HEADER: &str = "# Ferron Settings · Stasis";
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
    lock: u32,
    screen: u32,
    media: bool,
    message: String,
    original: Option<String>,
}

fn path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").expect("HOME is required")).join(".config")
        })
        .join("stasis/stasis.rune")
}
fn binary(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
        .join(".local/bin")
        .join(name)
}
impl Default for Display {
    fn default() -> Self {
        let original = fs::read_to_string(path()).ok();
        let mut d = Self {
            lock: 0,
            screen: 10,
            media: true,
            message: String::new(),
            original,
        };
        if let Some(text) = &d.original {
            if text.starts_with(HEADER) {
                d.media = text.contains("monitor_media true");
                d.lock = timeout(text, "lock_screen");
                d.screen = timeout(text, "dpms");
            } else {
                d.message = "Custom Stasis configuration detected. Edit it in stasis.rune.".into();
            }
        }
        d
    }
}
fn timeout(config: &str, step: &str) -> u32 {
    config
        .split_once(&format!("  {step}:\n    timeout "))
        .and_then(|(_, rest)| rest.lines().next()?.parse::<u32>().ok())
        .unwrap_or(0)
        / 60
}
impl Display {
    fn config(&self) -> String {
        let mut config = format!(
            "{HEADER}\ndefault:\n  enable_loginctl_integration false\n  enable_dbus_inhibit true\n  monitor_media {}\n  monitor_games false\n  monitor_gamepad false\n  notify_before_action true\n",
            self.media
        );
        if self.lock > 0 {
            config.push_str(&format!("  lock_screen:\n    timeout {}\n    command \"{} --lock\"\n    notification \"Locking in 10 seconds\"\n    notify_seconds_before 10\n  end\n",self.lock*60,binary("ferron-shell").display()));
        }
        if self.screen > 0 {
            config.push_str(&format!("  dpms:\n    timeout {}\n    command \"ferron msg action power-off-monitors\"\n    resume_command \"ferron msg action power-on-monitors\"\n  end\n",self.screen*60));
        }
        config.push_str("end\n");
        config
    }
    fn save(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let path = path();
        if fs::read_to_string(&path).ok() != self.original {
            return Err("Stasis was edited elsewhere. Reopen Settings.".into());
        }
        if self.lock > 0 && !binary("ferron-shell").is_file() {
            return Err("Install the Ferron locker first.".into());
        }
        let config = self.config();
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("rune.tmp");
        fs::write(&tmp, &config)?;
        fs::rename(tmp, &path)?;
        self.original = Some(config);
        if !Command::new(binary("stasis"))
            .arg("reload")
            .output()?
            .status
            .success()
        {
            return Err("Saved. Start the Stasis service to apply changes.".into());
        }
        Ok(())
    }
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        ui.heading("Screen lock and energy saving").text_size(16);
        ui.text("Stasis manages idle time on this computer.")
            .muted();
        let custom = self
            .original
            .as_ref()
            .is_some_and(|t| !t.starts_with(HEADER));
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
            ui.switch(&mut self.media, "Pause idle timers while media plays");
        });
        ui.text("Press Super + Alt + L to lock immediately. Use your login password to unlock.")
            .muted()
            .text_sm();
        if ui
            .button("Apply changes")
            .disabled(custom || self.lock + self.screen == 0)
            .clicked()
        {
            match self.save() {
                Ok(()) => {
                    self.message.clear();

                    ui.toast("Settings applied")
                        .description("Stasis settings have been updated successfully.")
                        .success();
                }
                Err(e) => {
                    ui.toast("Unable to apply settings")
                        .description(e.to_string())
                        .danger();
                }
            }
        }
        if self.lock + self.screen == 0 {
            ui.text("Choose a timer to enable Stasis.");
        }
        if !self.message.is_empty() {
            ui.text(&self.message);
        }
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
        lock: 10,
        screen: 1,
        media: true,
        message: String::new(),
        original: None,
    };
    let text = settings.config();
    assert_eq!(timeout(&text, "lock_screen"), 10);
    assert_eq!(timeout(&text, "dpms"), 1);
    assert!(text.contains("ferron-shell --lock"));
    assert!(text.contains("power-on-monitors"));
}
