//! Only renderer IDs shipped in this build may be activated.
use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub version: String,
}

pub fn path(id: &str) -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("ferron/extensions")
        .join(format!("{id}.json"))
}

pub fn installed(id: &str) -> bool {
    let Ok(bytes) = fs::read(path(id)) else {
        return false;
    };
    serde_json::from_slice::<Manifest>(&bytes)
        .is_ok_and(|m| m.id == id && m.schema == 1 && id.ends_with(&format!("-{}", m.kind)))
}
