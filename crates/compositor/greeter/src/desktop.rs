use gtk::glib;
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug)]
pub struct Desktop {
    pub name: String,
    pub id: String,
    pub desktop: String,
    pub cmd: Vec<String>,
}
pub type Selection = Arc<Mutex<Desktop>>;

impl Default for Desktop {
    fn default() -> Self {
        Self {
            name: "Ferron".into(),
            id: "ferron".into(),
            desktop: "ferron".into(),
            cmd: vec!["/usr/local/bin/ferron-session".into()],
        }
    }
}

impl Desktop {
    // greetd passes the command to sh. Accept only plain executable paths
    // and literal arguments from system-managed Wayland session entries.
    fn read(path: &Path) -> Option<Self> {
        if path.extension()? != "desktop" {
            return None;
        }
        let id = path.file_stem()?.to_str()?;
        let key = glib::KeyFile::new();
        key.load_from_file(path, glib::KeyFileFlags::NONE).ok()?;
        let group = "Desktop Entry";
        let get = |k: &str| key.string(group, k).ok().map(|s| s.to_string());
        if ["Hidden", "NoDisplay"]
            .iter()
            .any(|k| key.boolean(group, k).unwrap_or(false))
        {
            return None;
        }
        if let Some(test) = get("TryExec") {
            glib::find_program_in_path(test)?;
        }
        let mut cmd: Vec<String> = glib::shell_parse_argv(get("Exec")?)
            .ok()?
            .into_iter()
            .map(|s| s.into_string().ok())
            .collect::<Option<_>>()?;
        cmd[0] = glib::find_program_in_path(cmd.first()?)?.to_str()?.into();
        let safe = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"/._-+=:,".contains(&c))
        };
        let desktop = get("DesktopNames")
            .unwrap_or_else(|| id.into())
            .trim_end_matches(';')
            .replace(';', ":");
        if !safe(id) || !safe(&desktop) || !cmd.iter().all(|s| safe(s)) {
            return None;
        }
        Some(Self {
            name: get("Name")?,
            id: id.into(),
            desktop,
            cmd,
        })
    }

    pub fn installed() -> Vec<Self> {
        let mut entries: Vec<_> = fs::read_dir("/usr/share/wayland-sessions")
            .into_iter()
            .flatten()
            .filter_map(|e| Self::read(&e.ok()?.path()))
            .filter(|d| d.id != "ferron")
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries.insert(0, Self::default());
        entries
    }

    pub fn start(&self) -> greetd_ipc::Request {
        greetd_ipc::Request::StartSession {
            cmd: self.cmd.clone(),
            env: vec![
                "XDG_SESSION_TYPE=wayland".into(),
                format!("XDG_CURRENT_DESKTOP={}", self.desktop),
                format!("XDG_SESSION_DESKTOP={}", self.id),
                format!("DESKTOP_SESSION={}", self.id),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installed_sessions_use_their_own_command_and_environment() {
        let sessions = Desktop::installed();
        assert_eq!(sessions[0].id, "ferron");
        for s in sessions {
            let greetd_ipc::Request::StartSession { cmd, env } = s.start() else {
                panic!()
            };
            assert!(cmd[0].starts_with('/'));
            assert!(env.contains(&format!("XDG_CURRENT_DESKTOP={}", s.desktop)));
            println!("{} {:?}", s.name, cmd);
        }
    }
}
