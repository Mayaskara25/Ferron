use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

pub const MIN_SIZE_PERCENT: u32 = 60;
pub const MAX_SIZE_PERCENT: u32 = 140;
pub const MAX_PINNED_APPS: usize = 256;
pub const DEFAULT_PINNED_APPS: &[&str] = &[
    "org.gnome.Nautilus.desktop",
    "google-chrome.desktop",
    "vscode.desktop",
    "Alacritty.desktop",
    "ferron-settings-cpui.desktop",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockSettings {
    pub enabled: bool,
    pub show_desktop_files: bool,
    pub auto_hide: bool,
    pub size_percent: u32,
    pub pinned_apps: Vec<String>,
}

impl Default for DockSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            show_desktop_files: true,
            auto_hide: false,
            size_percent: 100,
            pinned_apps: DEFAULT_PINNED_APPS
                .iter()
                .map(|id| (*id).to_owned())
                .collect(),
        }
    }
}

impl DockSettings {
    pub fn load() -> io::Result<Self> {
        let path = config_path();
        let (mut settings, has_pin_settings) = match fs::read_to_string(path) {
            Ok(text) => {
                let has_pin_settings = text.lines().any(|line| {
                    let line = line.trim();
                    line.strip_prefix("# ")
                        .unwrap_or(line)
                        .split_once('=')
                        .is_some_and(|(key, _)| matches!(key.trim(), "pin" | "pins_configured"))
                });
                (Self::parse(&text)?, has_pin_settings)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (Self::default(), false),
            Err(error) => return Err(error),
        };

        if !has_pin_settings {
            match fs::read_to_string(legacy_pinned_apps_path()) {
                Ok(text) => settings.pinned_apps = parse_pinned_apps(&text)?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }

        Ok(settings)
    }

    pub fn parse(text: &str) -> io::Result<Self> {
        let mut settings = Self::default();
        let mut parsed_pins = Vec::new();
        let mut pins_configured = false;
        let mut saw_pin = false;

        for line in text.lines().map(str::trim) {
            if line == "# pins_configured = true" {
                pins_configured = true;
                continue;
            }
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let (key, value) = line.split_once('=').ok_or_else(|| invalid_setting(line))?;

            let value = value.trim();

            match key.trim() {
                "enabled" => {
                    settings.enabled = value.parse().map_err(|_| invalid_setting(line))?;
                }
                "show_desktop_files" => {
                    settings.show_desktop_files =
                        value.parse().map_err(|_| invalid_setting(line))?;
                }
                "auto_hide" => {
                    settings.auto_hide = value.parse().map_err(|_| invalid_setting(line))?;
                }

                "size_percent" => {
                    settings.size_percent = value.parse().map_err(|_| invalid_setting(line))?;
                }

                "pins_configured" => {
                    pins_configured = value.parse().map_err(|_| invalid_setting(line))?;
                }

                "pin" => {
                    if !valid_app_id(value) {
                        return Err(invalid_setting(line));
                    }

                    saw_pin = true;
                    if !parsed_pins.iter().any(|id| id == value) {
                        parsed_pins.push(value.to_string());
                    }
                }

                _ => return Err(invalid_setting(line)),
            }
        }

        if saw_pin || pins_configured {
            settings.pinned_apps = parsed_pins;
        }
        if settings.pinned_apps.len() > MAX_PINNED_APPS {
            return Err(invalid_setting("too many pinned applications"));
        }
        settings.size_percent = settings
            .size_percent
            .clamp(MIN_SIZE_PERCENT, MAX_SIZE_PERCENT);

        Ok(settings)
    }

    pub fn save(&self) -> io::Result<()> {
        let path = config_path();

        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Invalid dock settings path"))?;

        fs::create_dir_all(parent)?;

        let mut text = format!(
            "enabled = {}\nshow_desktop_files = {}\nauto_hide = {}\nsize_percent = {}\n",
            self.enabled,
            self.show_desktop_files,
            self.auto_hide,
            self.size_percent.clamp(MIN_SIZE_PERCENT, MAX_SIZE_PERCENT)
        );
        text.push_str("# pins_configured = true\n");
        if self.pinned_apps.len() > MAX_PINNED_APPS {
            return Err(invalid_setting("too many pinned applications"));
        }

        for id in &self.pinned_apps {
            if !valid_app_id(id) {
                return Err(invalid_setting(id));
            }

            text.push_str(&format!("pin = {id}\n"));
        }

        atomic_write(&path, text.as_bytes())
    }

    pub fn scale(&self) -> f32 {
        self.size_percent.clamp(MIN_SIZE_PERCENT, MAX_SIZE_PERCENT) as f32 / 100.0
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned_apps.iter().any(|app| app == id)
    }

    pub fn pin(&mut self, id: &str) -> io::Result<()> {
        if !valid_app_id(id) {
            return Err(invalid_setting(id));
        }
        if self.is_pinned(id) {
            return Ok(());
        }
        if self.pinned_apps.len() >= MAX_PINNED_APPS {
            return Err(invalid_setting("too many pinned applications"));
        }
        self.pinned_apps.push(id.to_string());
        Ok(())
    }

    pub fn unpin(&mut self, id: &str) {
        self.pinned_apps.retain(|app| app != id);
    }
}

fn legacy_pinned_apps_path() -> PathBuf {
    config_path().with_file_name("dock-pins.conf")
}

fn parse_pinned_apps(contents: &str) -> io::Result<Vec<String>> {
    let mut pinned_apps = Vec::new();
    for line in contents.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !valid_app_id(line) {
            return Err(invalid_setting(line));
        }
        if pinned_apps.iter().any(|id| id == line) {
            continue;
        }
        if pinned_apps.len() >= MAX_PINNED_APPS {
            return Err(invalid_setting("too many pinned applications"));
        }
        pinned_apps.push(line.to_string());
    }
    Ok(pinned_apps)
}

fn valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 255
        && id.ends_with(".desktop")
        && !id.starts_with(['.', '-'])
        && !id.contains('/')
        && !id.contains('\\')
        && !id.chars().any(char::is_control)
}

fn invalid_setting(line: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("invalid dock setting: {line}"),
    )
}

pub fn config_path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("ferron/dock.conf")
}

fn atomic_write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let temp = path.with_extension("conf.tmp");
    fs::write(&temp, contents)?;
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(temp);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabled_defaults_to_true_and_round_trips() {
        assert!(DockSettings::parse("").unwrap().enabled);
        let disabled = DockSettings::parse("enabled = false\n").unwrap();
        assert!(!disabled.enabled);
        let serialized = format!("enabled = {}\n", disabled.enabled);
        assert_eq!(DockSettings::parse(&serialized).unwrap().enabled, false);
        assert!(DockSettings::parse("enabled = maybe\n").is_err());
    }

    #[test]
    fn desktop_visibility_defaults_to_on() {
        assert!(DockSettings::parse("").unwrap().show_desktop_files);
        assert!(
            !DockSettings::parse("show_desktop_files = false")
                .unwrap()
                .show_desktop_files
        );
    }

    #[test]
    fn missing_fields_use_default_preferences() {
        assert_eq!(
            DockSettings::parse("auto_hide = true\n").unwrap(),
            DockSettings {
                auto_hide: true,
                ..DockSettings::default()
            }
        );
    }

    #[test]
    fn size_is_clamped_to_supported_limits() {
        assert_eq!(
            DockSettings::parse("size_percent = 10\n")
                .unwrap()
                .size_percent,
            MIN_SIZE_PERCENT
        );
        assert_eq!(
            DockSettings::parse("size_percent = 200\n")
                .unwrap()
                .size_percent,
            MAX_SIZE_PERCENT
        );
    }

    #[test]
    fn malformed_settings_are_reported() {
        assert!(DockSettings::parse("auto_hide = definitely\n").is_err());
    }

    #[test]
    fn configured_pin_list_can_be_empty_or_replace_defaults() {
        assert!(
            DockSettings::parse("# pins_configured = true\n")
                .unwrap()
                .pinned_apps
                .is_empty()
        );
        assert_eq!(
            DockSettings::parse("pin = org.mozilla.firefox.desktop\n")
                .unwrap()
                .pinned_apps,
            vec!["org.mozilla.firefox.desktop"]
        );
    }
}
