use super::{canonical_app_id, manager::executable};
use gio::prelude::*;
use serde::Deserialize;
use serde_json::json;
use std::{
    env,
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

#[derive(Deserialize)]
struct Window {
    id: u64,
    app_id: Option<String>,
    #[serde(default)]
    is_focused: bool,
    focus_timestamp: Option<Timestamp>,
}

#[derive(Deserialize, PartialEq, Eq, PartialOrd, Ord)]
struct Timestamp {
    secs: u64,
    nanos: u32,
}

fn target(
    windows: &[Window],
    desktop: &str,
    class: Option<&str>,
    executable: Option<&str>,
) -> Option<u64> {
    let id = canonical_app_id(desktop);
    windows
        .iter()
        .filter(|window| {
            let Some(name) = window.app_id.as_deref().filter(|name| !name.is_empty()) else {
                return false;
            };
            canonical_app_id(name).eq_ignore_ascii_case(&id)
                || class.is_some_and(|c| name.eq_ignore_ascii_case(c))
                || executable.is_some_and(|exe| name.eq_ignore_ascii_case(exe))
        })
        .max_by_key(|w| (w.is_focused, w.focus_timestamp.as_ref(), w.id))
        .map(|w| w.id)
}

// A fresh snapshot covers every output and workspace, including minimized windows.
// The helper is short lived; a missing or incompatible compositor falls back to GIO.
pub(super) fn existing(
    desktop: &str,
    app: &gio::AppInfo,
    installed: &[gio::AppInfo],
) -> io::Result<bool> {
    let Some(socket) = env::var_os("NIRI_SOCKET") else {
        return Ok(false);
    };
    let stream = UnixStream::connect(socket)?;
    let timeout = Some(Duration::from_millis(500));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    let mut ipc = BufReader::new(stream);
    ipc.get_mut().write_all(b"\"Windows\"\n")?;
    let mut line = String::new();
    ipc.read_line(&mut line)?;
    #[derive(Deserialize)]
    enum Reply {
        Windows(Vec<Window>),
    }
    let Ok(Reply::Windows(windows)) = serde_json::from_str::<Result<Reply, String>>(&line)? else {
        return Ok(false);
    };
    let class = gio::DesktopAppInfo::new(desktop).and_then(|d| d.startup_wm_class());
    let matched = target(&windows, desktop, class.as_deref(), None).or_else(|| {
        if class.is_some() {
            return None;
        }
        let path = executable(app)?;
        let name = path.file_name()?;
        let candidate = target(&windows, desktop, None, Some(name.to_str()?))?;
        // Shared programs such as browsers can host several distinct apps.
        let matches = installed
            .iter()
            .filter_map(executable)
            .filter(|other| other.file_name() == Some(name))
            .take(2)
            .count();
        (matches == 1).then_some(candidate)
    });
    let Some(id) = matched else {
        return Ok(false);
    };
    writeln!(
        ipc.get_mut(),
        "{}",
        json!({"Action":{"FocusWindow":{"id":id}}})
    )?;
    line.clear();
    ipc.read_line(&mut line)?;
    Ok(
        matches!(serde_json::from_str::<Result<String,String>>(&line)?,Ok(reply) if reply=="Handled"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selects_recent_window_across_workspaces_and_restores_minimized() {
        let windows:Vec<Window>=serde_json::from_value(json!([
            {"id":8,"app_id":"Code","workspace_id":1,"focus_timestamp":{"secs":1,"nanos":0}},
            {"id":4,"app_id":"code","workspace_id":2,"is_minimized":true,"focus_timestamp":{"secs":2,"nanos":0}},
            {"id":9,"app_id":"other","is_focused":true}
        ])).unwrap();
        assert_eq!(target(&windows, "vscode.desktop", None, None), Some(4));
        assert_eq!(target(&windows, "missing.desktop", None, None), None);
    }
    #[test]
    fn distinguishes_web_apps_and_matches_startup_class() {
        let windows: Vec<Window> = serde_json::from_value(json!([
            {"id":1,"app_id":"brave-browser","is_focused":true},
            {"id":2,"app_id":"brave-example-Default"},
            {"id":3,"app_id":"com.rustyfiles.linux"}
        ]))
        .unwrap();
        assert_eq!(
            target(&windows, "brave-example-Default.desktop", None, None),
            Some(2)
        );
        assert_eq!(
            target(&windows, "brave-another-Default.desktop", None, None),
            None
        );
        assert_eq!(
            target(
                &windows,
                "rustyfiles.desktop",
                Some("com.rustyfiles.linux"),
                None
            ),
            Some(3)
        );
    }
}
