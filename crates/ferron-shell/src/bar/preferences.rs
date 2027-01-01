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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub items: Vec<Item>,
    pub show_app_menu: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            items: DEFAULT.to_vec(),
            show_app_menu: true,
        }
    }
}

impl Preferences {
    pub fn to_json(&self) -> serde_json::Result<Vec<u8>> {
        #[derive(serde::Serialize)]
        struct Stored<'a> {
            items: &'a [Item],
            show_app_menu: bool,
        }
        serde_json::to_vec(&Stored {
            items: &self.items,
            show_app_menu: self.show_app_menu,
        })
    }
}

pub fn path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("ferron/topbar.json")
}

fn parse_items(names: Vec<String>) -> Vec<Item> {
    let mut items = Vec::new();
    for name in names {
        if let Some(item) = Item::parse(&name).filter(|item| !items.contains(item)) {
            items.push(item);
        }
    }
    items
}

fn default_show_app_menu() -> bool {
    true
}

fn parse(bytes: &[u8]) -> io::Result<Preferences> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Legacy(Vec<String>),
        Current {
            #[serde(default)]
            items: Option<Vec<String>>,
            #[serde(default = "default_show_app_menu")]
            show_app_menu: bool,
        },
    }
    match serde_json::from_slice::<Raw>(bytes)? {
        Raw::Legacy(names) => Ok(Preferences {
            items: parse_items(names),
            show_app_menu: true,
        }),
        Raw::Current {
            items,
            show_app_menu,
        } => Ok(Preferences {
            items: items.map(parse_items).unwrap_or_else(|| DEFAULT.to_vec()),
            show_app_menu,
        }),
    }
}

/// Includes extensions that are not installed. They take no space in the bar.
pub fn load() -> io::Result<Preferences> {
    match fs::read(path()) {
        Ok(bytes) => parse(&bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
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
        let prefs = parse(br#"["tray","ram","ram-topbar","../x-topbar","new-topbar","gone"]"#)
            .unwrap();
        let names: Vec<_> = prefs.items.iter().map(|i| i.name()).collect();
        assert_eq!(names, ["tray", "ram-topbar", "new-topbar"]);
        assert!(prefs.show_app_menu);
        assert_eq!(parse(&prefs.to_json().unwrap()).unwrap(), prefs);
    }

    #[test]
    fn round_trips_hidden_app_menu() {
        let prefs = Preferences {
            items: vec![Item::Network, Item::Controls],
            show_app_menu: false,
        };
        let decoded = parse(&prefs.to_json().unwrap()).unwrap();
        assert_eq!(decoded, prefs);
    }
}
