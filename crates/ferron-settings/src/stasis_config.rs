use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

pub const HEADER: &str = "# Ferron Settings · Stasis";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LidAction {
    #[default]
    Suspend,
    Lock,
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StasisConfig {
    // Display settings
    pub lock_minutes: u32,
    pub dpms_minutes: u32,
    pub monitor_media: bool,
    // Power settings
    pub suspend_minutes: u32,
    pub low_power_when_idle: bool,
    pub lid_action: LidAction,
}

impl Default for StasisConfig {
    fn default() -> Self {
        Self {
            lock_minutes: 0,
            dpms_minutes: 10,
            monitor_media: true,
            suspend_minutes: 0,
            low_power_when_idle: false,
            lid_action: LidAction::Suspend,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LoadedStasis {
    pub config: StasisConfig,
    pub is_custom: bool,
}

pub fn config_path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
        .join("stasis/stasis.rune")
}

pub fn binary_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
        .join(".local/bin")
        .join(name)
}

pub fn load() -> LoadedStasis {
    load_from_path(&config_path())
}

pub fn load_from_path(path: &Path) -> LoadedStasis {
    match fs::read_to_string(path) {
        Ok(text) if text.starts_with(HEADER) => LoadedStasis {
            config: parse(&text),
            is_custom: false,
        },
        Ok(_) => LoadedStasis {
            config: StasisConfig::default(),
            is_custom: true,
        },
        Err(_) => LoadedStasis {
            config: StasisConfig::default(),
            is_custom: false,
        },
    }
}

pub fn timeout_minutes(config: &str, step: &str) -> u32 {
    config
        .split_once(&format!("  {step}:\n    timeout "))
        .and_then(|(_, rest)| rest.lines().next()?.trim().parse::<u32>().ok())
        .unwrap_or(0)
        / 60
}

fn parse_quoted_value<'a>(config: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key} \"");
    for line in config.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(&prefix) {
            if let Some(end) = rest.find('"') {
                return Some(&rest[..end]);
            }
        }
    }
    None
}

fn parse_bool(config: &str, key: &str, default: bool) -> bool {
    let true_line = format!("{key} true");
    let false_line = format!("{key} false");
    for line in config.lines() {
        let trimmed = line.trim();
        if trimmed == true_line {
            return true;
        }
        if trimmed == false_line {
            return false;
        }
    }
    default
}

pub fn parse(text: &str) -> StasisConfig {
    let lid_action = match parse_quoted_value(text, "lid_close_action") {
        Some("") => LidAction::Nothing,
        Some(cmd) if cmd.contains("--lock") => LidAction::Lock,
        Some(cmd) if cmd.contains("suspend") => LidAction::Suspend,
        _ => LidAction::Suspend,
    };

    StasisConfig {
        lock_minutes: timeout_minutes(text, "lock_screen"),
        dpms_minutes: timeout_minutes(text, "dpms"),
        monitor_media: parse_bool(text, "monitor_media", true),
        suspend_minutes: timeout_minutes(text, "suspend"),
        low_power_when_idle: parse_bool(text, "low_power_when_idle", false),
        lid_action,
    }
}

impl StasisConfig {
    #[cfg(test)]
    pub fn render(&self) -> String {
        self.render_with_locker(&binary_path("ferron-shell"))
    }

    pub fn render_with_locker(&self, locker: &Path) -> String {
        let locker_str = locker.display();
        let mut config = format!(
            "{HEADER}\ndefault:\n  enable_loginctl_integration true\n  enable_dbus_inhibit true\n  monitor_media {}\n  monitor_games false\n  monitor_gamepad false\n  notify_before_action true\n  low_power_when_idle {}\n",
            self.monitor_media, self.low_power_when_idle
        );

        if self.lock_minutes > 0 {
            config.push_str(&format!(
                "  prepare_sleep_command \"{locker_str} --lock >/dev/null 2>&1 &\"\n"
            ));
        }

        // logind owns suspend on lid close. A second request can run after resume.
        let lid_cmd = match self.lid_action {
            LidAction::Suspend => None,
            LidAction::Lock => Some(format!("{locker_str} --lock")),
            LidAction::Nothing => Some(String::new()),
        };
        if let Some(lid_cmd) = lid_cmd {
            config.push_str(&format!("  lid_close_action \"{lid_cmd}\"\n"));
        }

        if self.lock_minutes > 0 {
            config.push_str(&format!(
                "  lock_screen:\n    timeout {}\n    command \"{locker_str} --lock\"\n    notification \"Locking in 10 seconds\"\n    notify_seconds_before 10\n  end\n",
                self.lock_minutes * 60
            ));
        }
        if self.dpms_minutes > 0 {
            config.push_str(&format!(
                "  dpms:\n    timeout {}\n    command \"ferron msg action power-off-monitors\"\n    resume_command \"ferron msg action power-on-monitors\"\n  end\n",
                self.dpms_minutes * 60
            ));
        }
        if self.suspend_minutes > 0 {
            config.push_str(&format!(
                "  suspend:\n    timeout {}\n    command \"systemctl suspend\"\n  end\n",
                self.suspend_minutes * 60
            ));
        }
        config.push_str("end\n");
        config
    }
}

pub fn save_to_path<F>(path: &Path, locker: &Path, update: F) -> Result<StasisConfig, String>
where
    F: FnOnce(&mut StasisConfig),
{
    let mut config = match fs::read_to_string(path) {
        Ok(existing) => {
            if !existing.starts_with(HEADER) {
                return Err("Custom Stasis configuration detected. Edit it in stasis.rune.".into());
            }
            parse(&existing)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => StasisConfig::default(),
        Err(err) => return Err(format!("Could not read stasis.rune: {err}")),
    };

    update(&mut config);

    let rendered = config.render_with_locker(locker);
    let parent = path
        .parent()
        .ok_or_else(|| "Invalid stasis.rune path.".to_string())?;
    fs::create_dir_all(parent).map_err(|err| format!("Could not create config folder: {err}"))?;

    let mut tmp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|err| format!("Could not create temporary file: {err}"))?;
    tmp.write_all(rendered.as_bytes())
        .map_err(|err| format!("Could not write stasis.rune: {err}"))?;
    tmp.persist(path)
        .map_err(|err| format!("Could not save stasis.rune: {err}"))?;

    Ok(config)
}

pub fn save_display(
    lock_minutes: u32,
    dpms_minutes: u32,
    suspend_minutes: u32,
    monitor_media: bool,
) -> Result<StasisConfig, String> {
    let locker = binary_path("ferron-shell");
    if lock_minutes > 0 && !locker.is_file() {
        return Err("Install the Ferron locker first.".into());
    }
    let updated = save_to_path(&config_path(), &locker, |cfg| {
        cfg.lock_minutes = lock_minutes;
        cfg.dpms_minutes = dpms_minutes;
        cfg.suspend_minutes = suspend_minutes;
        cfg.monitor_media = monitor_media;
    })?;
    reload_stasis()?;
    Ok(updated)
}

pub fn save_power(
    suspend_minutes: u32,
    low_power_when_idle: bool,
    lid_action: LidAction,
) -> Result<StasisConfig, String> {
    let locker = binary_path("ferron-shell");
    if lid_action == LidAction::Lock && !locker.is_file() {
        return Err("Install the Ferron locker first.".into());
    }
    let updated = save_to_path(&config_path(), &locker, |cfg| {
        cfg.suspend_minutes = suspend_minutes;
        cfg.low_power_when_idle = low_power_when_idle;
        cfg.lid_action = lid_action;
    })?;
    reload_stasis()?;
    Ok(updated)
}

pub fn reload_stasis() -> Result<(), String> {
    let local = binary_path("stasis");
    let output = match Command::new(&local).arg("reload").output() {
        Ok(out) => Ok(out),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            Command::new("stasis").arg("reload").output()
        }
        Err(err) => Err(err),
    };

    match output {
        Ok(out) if out.status.success() => Ok(()),
        _ => Err("Saved. Start the Stasis service to apply changes.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_preserves_display_and_power_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stasis/stasis.rune");
        let locker = PathBuf::from("/usr/local/bin/ferron-shell");

        let saved_display = save_to_path(&path, &locker, |cfg| {
            cfg.lock_minutes = 5;
            cfg.dpms_minutes = 10;
            cfg.monitor_media = false;
        })
        .unwrap();
        assert_eq!(saved_display.lock_minutes, 5);
        assert_eq!(saved_display.dpms_minutes, 10);
        assert!(!saved_display.monitor_media);

        let saved_power = save_to_path(&path, &locker, |cfg| {
            cfg.suspend_minutes = 30;
            cfg.low_power_when_idle = true;
            cfg.lid_action = LidAction::Lock;
        })
        .unwrap();

        assert_eq!(saved_power.lock_minutes, 5);
        assert_eq!(saved_power.dpms_minutes, 10);
        assert!(!saved_power.monitor_media);
        assert_eq!(saved_power.suspend_minutes, 30);
        assert!(saved_power.low_power_when_idle);
        assert_eq!(saved_power.lid_action, LidAction::Lock);

        let loaded = load_from_path(&path);
        assert!(!loaded.is_custom);
        assert_eq!(loaded.config, saved_power);

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(HEADER));
        assert!(text.contains("enable_loginctl_integration true"));
        assert!(text.contains(
            "prepare_sleep_command \"/usr/local/bin/ferron-shell --lock >/dev/null 2>&1 &\""
        ));
        assert!(text.contains("lid_close_action \"/usr/local/bin/ferron-shell --lock\""));
        assert!(text.contains("low_power_when_idle true"));
        assert!(text.contains("suspend:\n    timeout 1800\n    command \"systemctl suspend\""));
    }

    #[test]
    fn never_clears_all_idle_actions_and_preserves_lid_policy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stasis.rune");
        let locker = Path::new("/usr/bin/ferron-shell");
        save_to_path(&path, locker, |cfg| {
            cfg.lock_minutes = 5;
            cfg.suspend_minutes = 30;
            cfg.lid_action = LidAction::Lock;
        })
        .unwrap();
        save_to_path(&path, locker, |cfg| {
            cfg.lock_minutes = 0;
            cfg.dpms_minutes = 0;
            cfg.suspend_minutes = 0;
        })
        .unwrap();
        let text = fs::read_to_string(path).unwrap();
        assert!(!text.contains("timeout "));
        assert!(!text.contains("power-off-monitors"));
        assert!(!text.contains("systemctl suspend"));
        assert_eq!(parse(&text).lid_action, LidAction::Lock);
        assert_eq!(parse(&text).dpms_minutes, 0);
    }

    #[test]
    fn suspend_on_lid_close_is_left_to_logind() {
        let cfg = parse("default:\n  lid_close_action \"systemctl suspend\"\nend");
        let text = cfg.render();
        assert!(!text.contains("lid_close_action"));
        assert_eq!(parse(&text).lid_action, LidAction::Suspend);
    }

    #[test]
    fn never_overwrites_custom_stasis_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stasis.rune");
        let custom = "# My custom hand-written config\ndefault:\n  monitor_media true\nend\n";
        fs::write(&path, custom).unwrap();

        let loaded = load_from_path(&path);
        assert!(loaded.is_custom);

        let err = save_to_path(&path, Path::new("/bin/ferron-shell"), |cfg| {
            cfg.suspend_minutes = 15;
        })
        .unwrap_err();
        assert!(err.contains("Custom Stasis"));
        assert_eq!(fs::read_to_string(&path).unwrap(), custom);
    }

    #[test]
    fn no_prepare_sleep_command_when_lock_disabled() {
        let cfg = StasisConfig {
            lock_minutes: 0,
            dpms_minutes: 5,
            monitor_media: true,
            suspend_minutes: 15,
            low_power_when_idle: false,
            lid_action: LidAction::Nothing,
        };
        let text = cfg.render_with_locker(Path::new("/home/u/.local/bin/ferron-shell"));
        assert!(text.contains("enable_loginctl_integration true"));
        assert!(!text.contains("prepare_sleep_command"));
        assert!(text.contains("lid_close_action \"\""));
        assert_eq!(parse(&text), cfg);
    }
}
