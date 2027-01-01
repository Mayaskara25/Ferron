//! Shared between Ferron Settings and the OS assistant.
use serde::{Deserialize, Serialize};
use std::{env, fs, io, path::PathBuf};

pub const AETHER: &str = "ferron-action:v2";
pub const DEFAULT: &str = "qwen3:0.6b";
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub local: String,
    pub custom: bool,
    pub endpoint: String,
    pub model: String,
    pub has_key: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            local: DEFAULT.into(),
            custom: false,
            endpoint: String::new(),
            model: String::new(),
            has_key: false,
        }
    }
}
pub fn path() -> io::Result<PathBuf> {
    let root = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or_else(|| io::Error::other("Missing home directory"))?;
    Ok(root.join("ferron/ai.json"))
}
pub fn read() -> io::Result<Option<Config>> {
    match fs::read(path()?) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
