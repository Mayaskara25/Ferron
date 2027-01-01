//! Placement and settings of extensions. Shared by the shell and Settings.
use std::{collections::BTreeMap, env, fs, io, path::PathBuf};

#[derive(Default, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Placement {
    pub desktop: bool,
    pub center: bool,
    /// Values for the settings in the extension manifest.
    pub settings: BTreeMap<String, String>,
}

/// Keyed by extension id.
#[derive(Default, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Widgets(pub BTreeMap<String, Placement>);

/// The format used while the four widgets were part of the shell.
#[derive(serde::Deserialize)]
struct Legacy {
    desktop: bool,
    center: bool,
    #[serde(default)]
    weather_desktop: bool,
    #[serde(default)]
    weather_center: bool,
    #[serde(default)]
    city: String,
    #[serde(default)]
    codex_desktop: bool,
    #[serde(default)]
    codex_center: bool,
    #[serde(default)]
    claude_desktop: bool,
    #[serde(default)]
    claude_center: bool,
}

fn path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("ferron/widgets.json")
}

fn parse(data: &[u8]) -> io::Result<Widgets> {
    let Ok(old) = serde_json::from_slice::<Legacy>(data) else {
        return Ok(serde_json::from_slice(data)?);
    };
    let mut weather = BTreeMap::new();
    if !old.city.is_empty() {
        weather.insert("city".to_owned(), old.city);
    }
    let entries = [
        ("calendar", old.desktop, old.center, BTreeMap::new()),
        ("weather", old.weather_desktop, old.weather_center, weather),
        ("codex", old.codex_desktop, old.codex_center, BTreeMap::new()),
        ("claude", old.claude_desktop, old.claude_center, BTreeMap::new()),
    ];
    Ok(Widgets(
        entries
            .into_iter()
            .filter(|(_, desktop, center, settings)| *desktop || *center || !settings.is_empty())
            .map(|(name, desktop, center, settings)| {
                let placement = Placement {
                    desktop,
                    center,
                    settings,
                };
                (format!("{name}-widget"), placement)
            })
            .collect(),
    ))
}

impl Widgets {
    pub fn load() -> io::Result<Self> {
        match fs::read(path()) {
            Ok(data) => parse(&data),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    #[allow(dead_code)] // Only Settings writes this file.
    pub fn save(&self) -> io::Result<()> {
        let file = path();
        fs::create_dir_all(file.parent().unwrap())?;
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_vec(&self)?)?;
        fs::rename(tmp, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrates_old_placements_and_round_trips() {
        let widgets = parse(br#"{"desktop":false,"center":true,"weather_desktop":true,"city":"Oslo","codex_center":true}"#).unwrap();
        assert_eq!(widgets.0.len(), 3);
        assert!(widgets.0["calendar-widget"].center && !widgets.0["calendar-widget"].desktop);
        assert_eq!(widgets.0["weather-widget"].settings["city"], "Oslo");
        assert!(widgets.0["codex-widget"].center);
        assert_eq!(parse(&serde_json::to_vec(&widgets).unwrap()).unwrap(), widgets);
        assert!(parse(b"{}").unwrap().0.is_empty());
    }
}
