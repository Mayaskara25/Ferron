use std::{env, fs, io, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    Tray,
    Network,
    Battery,
    Controls,
    /// The id of an installed extension.
    Extension(&'static str),
}

impl Item {
    pub fn name(self) -> &'static str {
        match self {
            Self::Tray => "tray",
            Self::Network => "network",
            Self::Battery => "battery",
            Self::Controls => "controls",
            Self::Extension(id) => id,
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "tray" => Self::Tray,
            "network" => Self::Network,
            "battery" => Self::Battery,
            "controls" => Self::Controls,
            // Names written before extensions were downloaded.
            "cpu" | "ram" | "codex" | "claude" => {
                Self::Extension(crate::extension::intern(&format!("{name}-topbar"))?)
            }
            id if id.ends_with("-topbar") => Self::Extension(crate::extension::intern(id)?),
            _ => return None,
        })
    }
}

impl serde::Serialize for Item {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

pub const DEFAULT: [Item; 4] = [Item::Tray, Item::Network, Item::Battery, Item::Controls];

pub fn path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("ferron/topbar.json")
}

fn parse(bytes: &[u8]) -> io::Result<Vec<Item>> {
    let mut items = Vec::new();
    for name in serde_json::from_slice::<Vec<String>>(bytes)? {
        if let Some(item) = Item::parse(&name).filter(|item| !items.contains(item)) {
            items.push(item);
        }
    }
    Ok(items)
}

/// Includes extensions that are not installed. They take no space in the bar.
pub fn load() -> io::Result<Vec<Item>> {
    match fs::read(path()) {
        Ok(bytes) => parse(&bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(DEFAULT.to_vec()),
        Err(e) => Err(e),
    }
}

pub fn save(items: &[Item]) -> io::Result<()> {
    let path = path();
    fs::create_dir_all(path.parent().unwrap())?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, serde_json::to_vec(items)?)?;
    fs::rename(temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrates_old_names_and_round_trips() {
        let items = parse(br#"["tray","ram","ram-topbar","../x-topbar","new-topbar","gone"]"#).unwrap();
        let names: Vec<_> = items.iter().map(|i| i.name()).collect();
        assert_eq!(names, ["tray", "ram-topbar", "new-topbar"]);
        assert_eq!(parse(&serde_json::to_vec(&items).unwrap()).unwrap(), items);
    }
}
