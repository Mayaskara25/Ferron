use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

pub const MIN_SIZE_PERCENT: u32 = 60;
pub const MAX_SIZE_PERCENT: u32 = 140;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockSettings {
    pub auto_hide: bool,
    pub size_percent: u32,
}

impl Default for DockSettings {
    fn default() -> Self {
        Self {
            auto_hide: false,
            size_percent: 100,
        }
    }
}

impl DockSettings {
    pub fn load() -> io::Result<Self> {
        let path = config_path();
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> io::Result<Self> {
        let mut settings = Self::default();
        let mut auto_hide_seen = false;
        let mut size_seen = false;
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| invalid_setting(line))?;
            match key.trim() {
                "auto_hide" if !auto_hide_seen => {
                    settings.auto_hide = value.trim().parse().map_err(|_| invalid_setting(line))?;
                    auto_hide_seen = true;
                }
                "size_percent" if !size_seen => {
                    settings.size_percent =
                        value.trim().parse().map_err(|_| invalid_setting(line))?;
                    size_seen = true;
                }
                _ => return Err(invalid_setting(line)),
            }
        }
        settings.size_percent = settings
            .size_percent
            .clamp(MIN_SIZE_PERCENT, MAX_SIZE_PERCENT);
        Ok(settings)
    }

    pub fn save(self) -> io::Result<()> {
        let path = config_path();
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Dock settings path has no parent directory"))?;
        fs::create_dir_all(parent)?;
        let text = format!(
            "auto_hide = {}\nsize_percent = {}\n",
            self.auto_hide,
            self.size_percent.clamp(MIN_SIZE_PERCENT, MAX_SIZE_PERCENT)
        );
        atomic_write(&path, text.as_bytes())
    }

    pub fn scale(self) -> f32 {
        self.size_percent.clamp(MIN_SIZE_PERCENT, MAX_SIZE_PERCENT) as f32 / 100.0
    }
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
}
