use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use std::{env, io};

pub(crate) fn settings_path() -> io::Result<PathBuf> {
    let config_dir = match env::var_os("XDG_CONFIG_HOME") {
        Some(path) => PathBuf::from(path),
        None => {
            let home = env::var_os("HOME").ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "HOME environment variable not found",
                )
            })?;
            PathBuf::from(home).join(".config")
        }
    };

    Ok(config_dir.join("ferron").join("settings.toml"))
}

type ConfigResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WallpaperConfig {
    pub current: Option<PathBuf>,
    pub wallpapers: Vec<PathBuf>,
}

impl WallpaperConfig {
    pub fn load_saved() -> ConfigResult<Self> {
        let path = settings_path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = fs::read_to_string(path)?;
        let value: toml::Value = content.parse()?;
        Ok(from_toml(&value))
    }

    pub fn save(&self) -> ConfigResult<()> {
        let path = settings_path()?;
        let mut value = if path.exists() {
            fs::read_to_string(&path)?.parse::<toml::Value>()?
        } else {
            toml::Value::Table(toml::map::Map::new())
        };
        update_toml(&mut value, self)?;

        let parent = path.parent().ok_or("Invalid Ferron settings path")?;
        fs::create_dir_all(parent)?;
        let temporary_path = path.with_extension("toml.tmp");
        fs::write(&temporary_path, toml::to_string_pretty(&value)?)?;
        fs::rename(temporary_path, path)?;
        Ok(())
    }

    /// Adds `path` (if not already present), sets it as the active wallpaper, and saves to disk.
    pub fn add_and_apply(&mut self, path: PathBuf) -> ConfigResult<()> {
        let normalized = normalize_path(path);
        if !self.wallpapers.iter().any(|p| p == &normalized) {
            self.wallpapers.push(normalized.clone());
        }
        self.current = Some(normalized);
        self.save()
    }

    /// Sets `path` as the active wallpaper (ensuring it is in `wallpapers`) and saves to disk.
    pub fn set_current(&mut self, path: PathBuf) -> ConfigResult<()> {
        self.add_and_apply(path)
    }

    /// Removes `path` from the saved wallpaper list (clearing `current` if it matches) and saves.
    pub fn remove(&mut self, path: &Path) -> ConfigResult<()> {
        let normalized = normalize_path(path.to_path_buf());
        self.wallpapers.retain(|p| p != &normalized && p != path);
        if self
            .current
            .as_ref()
            .is_some_and(|cur| cur == &normalized || cur == path)
        {
            self.current = None;
        }
        self.save()
    }
}

fn normalize_path(path: PathBuf) -> PathBuf {
    fs::canonicalize(&path).unwrap_or(path)
}

fn from_toml(value: &toml::Value) -> WallpaperConfig {
    let Some(section) = value.get("wallpaper").and_then(toml::Value::as_table) else {
        return WallpaperConfig::default();
    };

    let current = section
        .get("current")
        .and_then(toml::Value::as_str)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    let mut wallpapers = Vec::new();
    if let Some(list) = section.get("wallpapers").and_then(toml::Value::as_array) {
        for item in list {
            if let Some(s) = item.as_str().filter(|s| !s.is_empty()) {
                let path = PathBuf::from(s);
                if !wallpapers.contains(&path) {
                    wallpapers.push(path);
                }
            }
        }
    }

    if let Some(cur) = &current {
        if !wallpapers.contains(cur) {
            wallpapers.insert(0, cur.clone());
        }
    }

    WallpaperConfig {
        current,
        wallpapers,
    }
}

fn update_toml(value: &mut toml::Value, config: &WallpaperConfig) -> ConfigResult<()> {
    let table = value
        .as_table_mut()
        .ok_or("Ferron settings must contain a TOML table")?;
    let section = table
        .entry("wallpaper")
        .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
    let section = section
        .as_table_mut()
        .ok_or("Ferron wallpaper settings must be a TOML table")?;

    match &config.current {
        Some(path) => {
            section.insert(
                "current".into(),
                toml::Value::String(path.to_string_lossy().into_owned()),
            );
        }
        None => {
            section.remove("current");
        }
    }

    let list = config
        .wallpapers
        .iter()
        .map(|p| toml::Value::String(p.to_string_lossy().into_owned()))
        .collect();
    section.insert("wallpapers".into(), toml::Value::Array(list));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallpaper_toml_preserves_other_sections_and_deduplicates() {
        let mut settings: toml::Value = "[appearance]\ntheme = \"black\"\n\n[other]\nvalue = 42\n"
            .parse()
            .unwrap();
        let config = WallpaperConfig {
            current: Some(PathBuf::from("/tmp/one.png")),
            wallpapers: vec![PathBuf::from("/tmp/one.png"), PathBuf::from("/tmp/two.jpg")],
        };

        update_toml(&mut settings, &config).unwrap();

        assert_eq!(settings["appearance"]["theme"].as_str(), Some("black"));
        assert_eq!(settings["other"]["value"].as_integer(), Some(42));
        let parsed = from_toml(&settings);
        assert_eq!(parsed, config);
    }

    #[test]
    fn wallpaper_from_toml_includes_current_if_missing_from_list() {
        let settings: toml::Value =
            "[wallpaper]\ncurrent = \"/tmp/solo.png\"\nwallpapers = [\"/tmp/other.png\"]\n"
                .parse()
                .unwrap();
        let parsed = from_toml(&settings);
        assert_eq!(parsed.current, Some(PathBuf::from("/tmp/solo.png")));
        assert_eq!(
            parsed.wallpapers,
            vec![
                PathBuf::from("/tmp/solo.png"),
                PathBuf::from("/tmp/other.png")
            ]
        );
    }

    #[test]
    fn wallpaper_update_clears_current_when_none() {
        let mut settings: toml::Value =
            "[wallpaper]\ncurrent = \"/tmp/a.png\"\nwallpapers = [\"/tmp/a.png\"]\n"
                .parse()
                .unwrap();
        let config = WallpaperConfig::default();
        update_toml(&mut settings, &config).unwrap();
        assert!(settings["wallpaper"].get("current").is_none());
        assert_eq!(
            settings["wallpaper"]["wallpapers"]
                .as_array()
                .unwrap()
                .len(),
            0
        );
    }
}
