//! Shared between Ferron Settings and the OS assistant.
use serde::{Deserialize, Serialize};
use std::{env, fs, io, path::PathBuf};

pub const AETHER: &str = "ferron-action:v3";
pub const PREVIOUS: &str = "ferron-action:v2";

pub fn action_model() -> &'static str {
    if env::var_os("HOME").is_some_and(|h| {
        PathBuf::from(h)
            .join(".local/share/ferron/ai/models")
            .join(format!("{AETHER}.gguf"))
            .is_file()
    }) {
        AETHER
    } else {
        PREVIOUS
    }
}
pub const DEFAULT: &str = "qwen3:0.6b";
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub endpoint: String,
    pub model: String,
    pub has_key: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub profiles: Vec<Profile>,
    pub local: String,
    pub custom: bool,
    pub endpoint: String,
    pub model: String,
    pub has_key: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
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
        Ok(bytes) => {
            let mut cfg: Config = serde_json::from_slice(&bytes)?;
            // Older versions kept the last API even while a local model was selected.
            if !cfg.endpoint.is_empty() && !cfg.model.is_empty() {
                cfg.remember();
            }
            Ok(Some(cfg))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Config {
    pub fn remember(&mut self) {
        for p in &mut self.profiles {
            if p.endpoint == self.endpoint {
                p.has_key = self.has_key;
            }
        }
        if !self
            .profiles
            .iter()
            .any(|p| p.endpoint == self.endpoint && p.model == self.model)
        {
            self.profiles.push(Profile {
                endpoint: self.endpoint.clone(),
                model: self.model.clone(),
                has_key: self.has_key,
            });
        }
    }
    pub fn active(&self) -> &str {
        if self.custom {
            &self.model
        } else {
            &self.local
        }
    }
    #[allow(dead_code)] // Used by Settings, which includes this shared module.
    pub fn remove(&mut self, index: usize) -> Option<String> {
        let removed = self.profiles.remove(index);
        if removed.endpoint == self.endpoint && removed.model == self.model {
            self.custom = false;
            self.endpoint.clear();
            self.model.clear();
            self.has_key = false;
        }
        (removed.has_key && !self.profiles.iter().any(|p| p.endpoint == removed.endpoint))
            .then_some(removed.endpoint)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_share_endpoint_key_and_fall_back_to_local() {
        let mut c:Config=serde_json::from_str(r#"{"local":"local","custom":true,"endpoint":"https://example.org/v1","model":"one","has_key":true}"#).unwrap();
        c.remember();
        c.model = "two".into();
        c.remember();
        c.remember();
        let mut c: Config = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
        assert_eq!(c.remove(0), None);
        assert_eq!(c.active(), "two");
        assert_eq!(c.remove(0).as_deref(), Some("https://example.org/v1"));
        assert_eq!(c.active(), "local");
    }
}
