use std::{fs, path::PathBuf, process::Command};
fn dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
        .join("ferron/notifications")
}
pub struct Preferences {
    quiet: bool,
    sound: bool,
    error: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            quiet: dir().join("quiet").exists(),
            sound: !dir().join("silent").exists(),
            error: false,
        }
    }
}
fn set(name: &str, on: bool) -> std::io::Result<()> {
    let d = dir();
    fs::create_dir_all(&d)?;
    if on {
        fs::write(d.join(name), b"")
    } else {
        fs::remove_file(d.join(name))
    }
}
impl Preferences {
    pub fn show(&mut self, ui: &mut cpui::Ui<'_>) {
        ui.heading("Notification banners");
        ui.text("Banners appear in the upper-right corner.").muted();
        let old = (self.quiet, self.sound);
        ui.switch(&mut self.quiet, "Do Not Disturb");
        ui.switch(&mut self.sound, "Play a soft chime");
        if old != (self.quiet, self.sound) {
            self.error = if old.0 != self.quiet {
                set("quiet", self.quiet)
            } else {
                set("silent", !self.sound)
            }
            .is_err();
            if self.error {
                (self.quiet, self.sound) = old
            }
        }
        if self.error {
            ui.text("Could not save notification preferences.");
        }
        if self.quiet {
            ui.text("Banners and sounds are paused.").muted();
        } else if ui.button("Preview notification").outline().clicked() {
            std::thread::spawn(|| {
                let _ = Command::new("notify-send")
                    .args([
                        "-a",
                        "Ferron",
                        "-i",
                        "preferences-system",
                        "Notifications",
                        "This is how your banners will appear.",
                    ])
                    .status();
            });
        }
    }
}
