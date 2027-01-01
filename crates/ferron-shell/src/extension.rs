//! Extensions installed by Settings. Shared by the shell and Settings.
use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default)]
    pub actions: Vec<Action>,
}

/// Ids become file names, so this also rules out path traversal.
pub fn valid_id(id: &str) -> bool {
    (1..=48).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        && (id.ends_with("-widget") || id.ends_with("-topbar"))
}

/// Keeps valid ids for the lifetime of the process so that they stay `Copy`.
pub fn intern(id: &str) -> Option<&'static str> {
    use std::{collections::HashSet, sync::Mutex};
    static IDS: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    if !valid_id(id) {
        return None;
    }
    let mut ids = IDS.lock().unwrap();
    let ids = ids.get_or_insert_default();
    if let Some(known) = ids.get(id) {
        return Some(known);
    }
    let id: &'static str = Box::leak(id.into());
    ids.insert(id);
    Some(id)
}

pub fn root() -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/share")
        })
        .join("ferron/extensions")
}

/// The program of an installed extension.
pub fn program(id: &str) -> Option<PathBuf> {
    let path = root().join(id).join("extension");
    (valid_id(id) && path.is_file()).then_some(path)
}

pub fn installed(id: &str) -> Option<Manifest> {
    program(id)?;
    let bytes = fs::read(root().join(id).join("manifest.json")).ok()?;
    serde_json::from_slice::<Manifest>(&bytes)
        .ok()
        .filter(|m| m.id == id && m.schema == 2)
}
