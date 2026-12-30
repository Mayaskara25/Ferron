use std::{env, path::PathBuf};

pub const FILE: &str = "ai-agent-mode";

pub fn path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("ferron")
        .join(FILE)
}
