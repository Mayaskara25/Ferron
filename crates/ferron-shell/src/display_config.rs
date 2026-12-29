use std::{env, fs, path::PathBuf};
pub type Pair = (String, String);
pub const MIRROR: &str = "// Ferron mirror ";
pub fn path() -> PathBuf {
    env::var_os("NIRI_CONFIG")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config")
                })
                .join("ferron/config.kdl")
        })
}
pub fn mirror() -> Option<Pair> {
    let text = fs::read_to_string(path()).ok()?;
    serde_json::from_str(text.lines().find_map(|l| l.strip_prefix(MIRROR))?).ok()
}
pub fn helper() -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    env::split_paths(&env::var_os("PATH")?)
        .map(|p| p.join("wl-mirror"))
        .find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}
