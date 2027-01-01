//! Where Ferron AI appears in the top bar. Shared with Ferron Settings.
use std::{fs, path::PathBuf, sync::OnceLock};

/// The Dynamic Island is on while this file exists.
pub const FILE: &str = "dynamic-island";

pub fn path() -> PathBuf {
    crate::agent_config::path().with_file_name(FILE)
}

/// Ferron AI belongs to Ferron OS. Preview builds show it elsewhere for testing.
pub fn supported() -> bool {
    static OS: OnceLock<bool> = OnceLock::new();
    cfg!(feature = "ai-preview")
        || *OS.get_or_init(|| is_ferron(&fs::read_to_string("/etc/os-release").unwrap_or_default()))
}

fn is_ferron(os_release: &str) -> bool {
    os_release.lines().any(|line| {
        line.strip_prefix("ID=")
            .is_some_and(|id| matches!(id.trim_matches('"'), "ferron" | "ferron-os"))
    })
}

#[allow(dead_code)] // Used by the shell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Hidden,
    Button,
    Island,
}

#[allow(dead_code)] // Used by the shell.
impl Placement {
    pub fn load() -> Self {
        Self::new(supported(), path().is_file())
    }

    fn new(supported: bool, island: bool) -> Self {
        match (supported, island) {
            (false, _) => Self::Hidden,
            (true, false) => Self::Button,
            (true, true) => Self::Island,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_ferron_shows_ai_and_the_switch_picks_one_place() {
        assert!(is_ferron("NAME=x\nID=ferron\n") && is_ferron("ID=\"ferron-os\""));
        assert!(!is_ferron("ID=fedora\nID_LIKE=ferron\n") && !is_ferron(""));
        assert_eq!(Placement::new(false, true), Placement::Hidden);
        assert_eq!(Placement::new(true, false), Placement::Button);
        assert_eq!(Placement::new(true, true), Placement::Island);
    }
}
