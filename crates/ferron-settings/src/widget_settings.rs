use std::{env, fs, io, path::PathBuf};

#[derive(Default, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Widgets {
    pub desktop: bool,
    pub center: bool,
    #[serde(default)]
    pub weather_desktop: bool,
    #[serde(default)]
    pub weather_center: bool,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub codex_desktop: bool,
    #[serde(default)]
    pub codex_center: bool,
    #[serde(default)]
    pub claude_center: bool,
    #[serde(default)]
    pub claude_desktop: bool,
}

fn path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("ferron/widgets.json")
}

impl Widgets {
    pub fn load() -> io::Result<Self> {
        let mut widgets: Self = match fs::read(path()) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e),
        };
        if !crate::extension::installed("calendar-widget") {
            widgets.center = false;
            widgets.desktop = false;
        }
        if !crate::extension::installed("weather-widget") {
            widgets.weather_center = false;
            widgets.weather_desktop = false;
        }
        if !crate::extension::installed("codex-widget") {
            widgets.codex_center = false;
            widgets.codex_desktop = false;
        }
        if !crate::extension::installed("claude-widget") {
            widgets.claude_center = false;
            widgets.claude_desktop = false;
        }
        Ok(widgets)
    }
    pub fn save(&self) -> io::Result<()> {
        let file = path();
        fs::create_dir_all(file.parent().unwrap())?;
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_vec(&self)?)?;
        fs::rename(tmp, file)
    }
}
