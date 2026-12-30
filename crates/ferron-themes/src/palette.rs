use crate::wallpaper::settings_path;
use std::{error::Error, fs, path::Path};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ThemeKind {
    #[default]
    Black,
    White,
}

impl ThemeKind {
    pub const ALL: [Self; 2] = [Self::Black, Self::White];

    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "black" => Some(Self::Black),
            "white" => Some(Self::White),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Black => "Black",
            Self::White => "White",
        }
    }

    pub fn load_saved() -> Result<Self, Box<dyn Error + Send + Sync>> {
        Self::load_from(&settings_path()?)
    }

    pub fn load_from(path: &Path) -> Result<Self, Box<dyn Error + Send + Sync>> {
        if !path.exists() {
            return Ok(Self::Black);
        }

        let value: toml::Value = fs::read_to_string(path)?.parse()?;
        let name = value
            .get("appearance")
            .and_then(|appearance| appearance.get("theme"))
            .and_then(toml::Value::as_str)
            .ok_or("Missing appearance.theme in Ferron settings")?;
        Self::from_name(name).ok_or_else(|| format!("Invalid saved Ferron theme: {name}").into())
    }

    pub fn save(self) -> Result<(), Box<dyn Error + Send + Sync>> {
        let path = settings_path()?;
        let mut value = if path.exists() {
            fs::read_to_string(&path)?.parse::<toml::Value>()?
        } else {
            toml::Value::Table(toml::map::Map::new())
        };
        update_saved_theme(&mut value, self)?;

        let parent = path.parent().ok_or("Invalid Ferron settings path")?;
        fs::create_dir_all(parent)?;
        let temporary_path = path.with_extension("toml.tmp");
        fs::write(&temporary_path, toml::to_string_pretty(&value)?)?;
        fs::rename(temporary_path, path)?;
        Ok(())
    }
}

fn update_saved_theme(
    value: &mut toml::Value,
    theme: ThemeKind,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let table = value
        .as_table_mut()
        .ok_or("Ferron settings must contain a TOML table")?;
    let appearance = table
        .entry("appearance")
        .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
    let appearance = appearance
        .as_table_mut()
        .ok_or("Ferron appearance settings must be a TOML table")?;
    appearance.insert(
        "theme".into(),
        toml::Value::String(theme.name().to_ascii_lowercase()),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_theme_preserves_other_settings() {
        let mut settings: toml::Value = "[appearance]\ntheme = \"black\"\n\n[other]\nvalue = 1\n"
            .parse()
            .unwrap();

        update_saved_theme(&mut settings, ThemeKind::White).unwrap();

        assert_eq!(settings["appearance"]["theme"].as_str(), Some("white"));
        assert_eq!(settings["other"]["value"].as_integer(), Some(1));
    }
}
