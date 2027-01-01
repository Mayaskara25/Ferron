//! Where Ferron AI appears in the top bar. Shared with Ferron Settings.
use std::{fs, path::PathBuf, sync::OnceLock};

/// The Dynamic Island is on while this file exists.
pub const FILE: &str = "dynamic-island";

pub fn path() -> PathBuf {
    crate::agent_config::path().with_file_name(FILE)
}

/// Answers are not read aloud while this file exists.
pub const MUTED: &str = "ferron-ai-muted";

pub fn muted() -> bool {
    path().with_file_name(MUTED).is_file()
}

pub fn set_muted(muted: bool) -> std::io::Result<()> {
    let path = path().with_file_name(MUTED);
    if muted {
        fs::create_dir_all(path.parent().unwrap())?;
        return fs::write(path, b"");
    }
    match fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Shows Ferron AI outside Ferron OS, whichever way the shell was built.
/// `scripts/update-desktop.sh --ai-preview` creates it.
const PREVIEW: &str = "ai-preview";

/// Ferron AI belongs to Ferron OS. Previews show it elsewhere for testing.
pub fn supported() -> bool {
    static OS: OnceLock<bool> = OnceLock::new();
    cfg!(feature = "ai-preview")
        || *OS.get_or_init(|| {
            path().with_file_name(PREVIEW).is_file()
                || is_ferron(&fs::read_to_string("/etc/os-release").unwrap_or_default())
        })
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
