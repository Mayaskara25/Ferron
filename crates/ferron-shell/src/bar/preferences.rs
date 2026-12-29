use std::{env, fs, io, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Item {
    Tray,
    Network,
    Battery,
    Controls,
    Cpu,
    Ram,
}

pub const DEFAULT: [Item; 4] = [Item::Tray, Item::Network, Item::Battery, Item::Controls];

pub fn path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("ferron/topbar.json")
}

pub fn load() -> io::Result<Vec<Item>> {
    let bytes = match fs::read(path()) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(DEFAULT.to_vec()),
        Err(e) => return Err(e),
    };
    let mut items = serde_json::from_slice::<Vec<Item>>(&bytes)?;
    let mut seen = Vec::new();
    items.retain(|item| {
        if seen.contains(item) {
            false
        } else {
            seen.push(*item);
            true
        }
    });
    Ok(items)
}
