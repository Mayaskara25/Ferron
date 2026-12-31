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
    Codex,
    Claude,
}

impl Item {
    pub fn extension(self) -> Option<&'static str> {
        match self {
            Self::Cpu => Some("cpu-topbar"),
            Self::Ram => Some("ram-topbar"),
            Self::Codex => Some("codex-topbar"),
            Self::Claude => Some("claude-topbar"),
            _ => None,
        }
    }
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
        if seen.contains(item)
            || item
                .extension()
                .is_some_and(|id| !crate::extension::installed(id))
        {
            false
        } else {
            seen.push(*item);
            true
        }
    });
    Ok(items)
}
