use std::collections::HashMap;
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};

use calloop::channel::Sender;
use serde::Deserialize;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant, interface};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuAction {
    Dbus {
        service: String,
        path: String,
        id: i32,
    },
    IpcCloseWindow(u64),
    IpcToggleFloat(u64),
    IpcFullscreen(u64),
    IpcMaximizeColumn,
    IpcSpawn(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    pub id: i32,
    pub label: String,
    pub shortcut: String,
    pub enabled: bool,
    pub separator: bool,
    pub checked: Option<bool>,
    pub children: Vec<MenuItem>,
    pub action: Option<MenuAction>,
}

impl MenuItem {
    fn separator() -> Self {
        Self {
            id: 0,
            label: String::new(),
            shortcut: String::new(),
            enabled: false,
            separator: true,
            checked: None,
            children: Vec::new(),
            action: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopMenu {
    pub label: String,
    pub items: Vec<MenuItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalMenuSnapshot {
    pub app_name: String,
    pub is_floating: bool,
    pub focused_window_id: Option<u64>,
    pub menus: Vec<TopMenu>,
}

impl Default for GlobalMenuSnapshot {
    fn default() -> Self {
        Self {
            app_name: "Ferron".to_string(),
            focused_window_id: None,
            is_floating: false,
            menus: desktop_fallback_menus(),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
struct IpcWindow {
    id: u64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    pid: Option<i32>,
    #[serde(default)]
    is_focused: bool,
    #[serde(default)]
    is_minimized: Option<bool>,
    #[serde(default)]
    is_floating: bool,
    #[serde(default)]
    app_menu: Option<(String, String)>,
}

#[derive(Debug, Deserialize)]
enum IpcEvent {
    WindowsChanged {
        windows: Vec<IpcWindow>,
    },
    WindowOpenedOrChanged {
        window: IpcWindow,
    },
    WindowClosed {
        id: u64,
    },
    WindowFocusChanged {
        id: Option<u64>,
    },
    #[serde(other)]
    Other,
}

#[derive(Default)]
struct RegistrarMap {
    by_win: HashMap<u32, (String, OwnedObjectPath, Option<u32>)>,
    by_pid: HashMap<u32, (String, OwnedObjectPath)>,
}

struct AppMenuRegistrar {
    conn: Connection,
    map: Arc<Mutex<RegistrarMap>>,
    notify: tokio::sync::mpsc::UnboundedSender<()>,
}

#[interface(name = "com.canonical.AppMenu.Registrar")]
impl AppMenuRegistrar {
    async fn register_window(
        &self,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        window_id: u32,
        menu_object_path: OwnedObjectPath,
    ) -> zbus::fdo::Result<()> {
        let sender = hdr
            .sender()
            .map(|s| s.to_string())
            .ok_or_else(|| zbus::fdo::Error::Failed("missing D-Bus sender".into()))?;

        let pid = query_sender_pid(&self.conn, &sender).await;
        {
            let mut guard = self.map.lock().unwrap();
            guard
                .by_win
                .insert(window_id, (sender.clone(), menu_object_path.clone(), pid));
            if let Some(pid) = pid {
                guard.by_pid.insert(pid, (sender, menu_object_path));
            }
        }
        let _ = self.notify.send(());
        Ok(())
    }

    async fn unregister_window(&self, window_id: u32) -> zbus::fdo::Result<()> {
        {
            let mut guard = self.map.lock().unwrap();
            if let Some((svc, _, pid)) = guard.by_win.remove(&window_id) {
                if let Some(pid) = pid {
                    if guard.by_pid.get(&pid).is_some_and(|(s, _)| s == &svc) {
                        guard.by_pid.remove(&pid);
                    }
                }
            }
        }
        let _ = self.notify.send(());
        Ok(())
    }

    async fn get_menu_for_window(
        &self,
        window_id: u32,
    ) -> zbus::fdo::Result<(String, OwnedObjectPath)> {
        let guard = self.map.lock().unwrap();
        guard
            .by_win
            .get(&window_id)
            .map(|(s, p, _)| (s.clone(), p.clone()))
            .ok_or_else(|| zbus::fdo::Error::Failed("window menu not registered".into()))
    }
}

async fn query_sender_pid(conn: &Connection, sender: &str) -> Option<u32> {
    let proxy = Proxy::new(
        conn,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )
    .await
    .ok()?;
    proxy
        .call::<_, _, u32>("GetConnectionUnixProcessID", &(sender,))
        .await
        .ok()
}

#[derive(Default, PartialEq, Clone)]
pub struct Windows {
    pub apps: Vec<(u64, String)>,
    pub titles: HashMap<u64, String>,
    pub minimized: Vec<u64>,
    pub can_minimize: bool,
    pub focused: Option<u64>,
}

pub async fn global_menu_service(tx: Sender<Option<GlobalMenuSnapshot>>, dock: Sender<Windows>) {
    let (ipc_tx, mut ipc_rx) = tokio::sync::mpsc::unbounded_channel::<()>();

    let windows: Arc<Mutex<HashMap<u64, IpcWindow>>> = Arc::new(Mutex::new(HashMap::new()));

    let focused_id: Arc<Mutex<Option<u64>>> = Arc::new(Mutex::new(None));

    // Task 1: Compositor IPC event stream.
    let windows_ipc = Arc::clone(&windows);
    let focused_ipc = Arc::clone(&focused_id);
    let ipc_notify = ipc_tx.clone();

    tokio::spawn(async move {
        let result = tokio::task::spawn_blocking(move || {
            run_ipc_stream(windows_ipc, focused_ipc, ipc_notify, dock);
        })
        .await;
        if let Err(err) = result {
            eprintln!("ferron-shell: global menu IPC stream failed: {err}");
        }
    });

    // Task 2: D-Bus AppMenu.Registrar + dbusmenu fetcher.
    let registrar_map = Arc::new(Mutex::new(RegistrarMap::default()));

    let conn = match Connection::session().await {
        Ok(conn) => conn,
        Err(err) => {
            eprintln!("ferron-shell: session D-Bus unavailable for global menu: {err}");

            // Continue forwarding compositor-only snapshots.
            while ipc_rx.recv().await.is_some() {
                let snap = build_snapshot_without_dbus(&windows, &focused_id);

                if tx.send(Some(snap)).is_err() {
                    return;
                }
            }

            return;
        }
    };

    let registrar = AppMenuRegistrar {
        conn: conn.clone(),
        map: Arc::clone(&registrar_map),
        notify: ipc_tx.clone(),
    };

    if let Err(err) = conn
        .object_server()
        .at("/com/canonical/AppMenu/Registrar", registrar)
        .await
    {
        eprintln!("ferron-shell: failed to mount AppMenu.Registrar: {err}");
    }

    if let Err(err) = conn.request_name("com.canonical.AppMenu.Registrar").await {
        eprintln!("ferron-shell: failed to claim AppMenu.Registrar name: {err}");
    }

    // Send initial snapshot and update only when it changes.
    let mut last: Option<GlobalMenuSnapshot> = None;

    loop {
        let snap = build_snapshot(&conn, &windows, &focused_id, &registrar_map).await;

        if last.as_ref() != Some(&snap) {
            last = Some(snap.clone());

            if tx.send(Some(snap)).is_err() {
                return;
            }
        }

        // Wait for an event and coalesce bursts.
        if ipc_rx.recv().await.is_none() {
            return;
        }

        while ipc_rx.try_recv().is_ok() {}
    }
}

fn run_ipc_stream(
    windows: Arc<Mutex<HashMap<u64, IpcWindow>>>,
    focused_id: Arc<Mutex<Option<u64>>>,
    notify: tokio::sync::mpsc::UnboundedSender<()>,
    dock: Sender<Windows>,
) {
    let mut last = Windows::default();
    loop {
        let Some(path) = env::var_os("NIRI_SOCKET") else {
            std::thread::sleep(std::time::Duration::from_secs(2));
            continue;
        };

        let Ok(mut stream) = UnixStream::connect(&path) else {
            std::thread::sleep(std::time::Duration::from_secs(2));
            continue;
        };

        if stream.write_all(b"\"EventStream\"\n").is_err() {
            std::thread::sleep(std::time::Duration::from_secs(1));
            continue;
        }
        let _ = stream.flush();

        let reader = BufReader::new(stream);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            // Skip the initial `{"Ok":"Handled"}` reply.
            if let Ok(event) = serde_json::from_str::<IpcEvent>(trimmed) {
                let mut changed = false;
                match event {
                    IpcEvent::WindowsChanged { windows: list } => {
                        let mut wguard = windows.lock().unwrap();
                        wguard.clear();
                        let mut new_focus = None;
                        for w in list {
                            if w.is_focused {
                                new_focus = Some(w.id);
                            }
                            wguard.insert(w.id, w);
                        }
                        *focused_id.lock().unwrap() = new_focus;
                        changed = true;
                    }
                    IpcEvent::WindowOpenedOrChanged { window } => {
                        let id = window.id;
                        let is_focused = window.is_focused;
                        windows.lock().unwrap().insert(id, window);
                        if is_focused {
                            *focused_id.lock().unwrap() = Some(id);
                        }
                        changed = true;
                    }
                    IpcEvent::WindowClosed { id } => {
                        windows.lock().unwrap().remove(&id);
                        let mut fg = focused_id.lock().unwrap();
                        if *fg == Some(id) {
                            *fg = None;
                        }
                        changed = true;
                    }
                    IpcEvent::WindowFocusChanged { id } => {
                        let mut wguard = windows.lock().unwrap();
                        for w in wguard.values_mut() {
                            w.is_focused = Some(w.id) == id;
                        }
                        *focused_id.lock().unwrap() = id;
                        changed = true;
                    }
                    IpcEvent::Other => {}
                }
                if changed {
                    let mut next = Windows {
                        focused: *focused_id.lock().unwrap(),
                        ..Default::default()
                    };
                    for w in windows.lock().unwrap().values() {
                        next.can_minimize |= w.is_minimized.is_some();
                        if let Some(id) = &w.app_id {
                            next.apps.push((w.id, id.clone()));
                            if let Some(title) = &w.title {
                                next.titles.insert(w.id, title.clone());
                            }
                            if w.is_minimized == Some(true) {
                                next.minimized.push(w.id);
                            }
                        }
                    }
                    next.apps.sort_unstable_by_key(|w| w.0);
                    next.minimized.sort_unstable();
                    if last != next {
                        last = next;
                        let _ = dock.send(last.clone());
                    }
                    let _ = notify.send(());
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

fn build_snapshot_without_dbus(
    windows: &Mutex<HashMap<u64, IpcWindow>>,
    focused_id: &Mutex<Option<u64>>,
) -> GlobalMenuSnapshot {
    let fid = *focused_id.lock().unwrap();
    let win = fid.and_then(|id| windows.lock().unwrap().get(&id).cloned());
    match win {
        Some(w) => {
            let app_name = format_app_name(w.app_id.as_deref(), w.title.as_deref());
            GlobalMenuSnapshot {
                menus: window_fallback_menus(&app_name, w.id),
                app_name,
                focused_window_id: Some(w.id),
                is_floating: w.is_floating,
            }
        }
        None => GlobalMenuSnapshot::default(),
    }
}

async fn build_snapshot(
    conn: &Connection,
    windows: &Mutex<HashMap<u64, IpcWindow>>,
    focused_id: &Mutex<Option<u64>>,
    registrar_map: &Mutex<RegistrarMap>,
) -> GlobalMenuSnapshot {
    let fid = *focused_id.lock().unwrap();
    let win = fid.and_then(|id| windows.lock().unwrap().get(&id).cloned());
    let Some(w) = win else {
        return GlobalMenuSnapshot::default();
    };

    let app_name = format_app_name(w.app_id.as_deref(), w.title.as_deref());
    if !should_use_dbus_app_menu(w.app_id.as_deref()) {
        return GlobalMenuSnapshot {
            menus: window_fallback_menus(&app_name, w.id),
            app_name,
            focused_window_id: Some(w.id),
            is_floating: w.is_floating,
        };
    }

    let addr = w.app_menu.clone().or_else(|| {
        let pid = w.pid.and_then(|p| u32::try_from(p).ok())?;
        registrar_map
            .lock()
            .unwrap()
            .by_pid
            .get(&pid)
            .map(|(s, p)| (s.clone(), p.to_string()))
    });

    if let Some((service, path)) = addr {
        if let Some(dbus_menus) = fetch_dbus_menus(conn, &service, &path).await {
            if !dbus_menus.is_empty() {
                let mut menus = Vec::with_capacity(dbus_menus.len() + 1);
                // First bold/app menu stays macOS-consistent.
                menus.push(TopMenu {
                    label: app_name.clone(),
                    items: app_menu_items(w.id),
                });
                menus.extend(dbus_menus);
                return GlobalMenuSnapshot {
                    app_name,
                    focused_window_id: Some(w.id),
                    is_floating: w.is_floating,
                    menus,
                };
            }
        }
    }

    GlobalMenuSnapshot {
        menus: window_fallback_menus(&app_name, w.id),
        app_name,
        focused_window_id: Some(w.id),
        is_floating: w.is_floating,
    }
}

async fn fetch_dbus_menus(conn: &Connection, service: &str, path: &str) -> Option<Vec<TopMenu>> {
    let proxy = Proxy::new(conn, service, path, "com.canonical.dbusmenu")
        .await
        .ok()?;
    let _ = proxy.call_method("AboutToShow", &(0i32,)).await;
    let reply = proxy
        .call_method("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
        .await
        .ok()?;

    let (_rev, (_root_id, _root_props, children)): (
        u32,
        (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>),
    ) = reply.body().deserialize().ok()?;

    let mut top = Vec::new();
    for child in &children {
        if let Some(item) = parse_dbus_item(child, service, path) {
            if item.separator || item.label.is_empty() {
                continue;
            }
            top.push(TopMenu {
                label: item.label,
                items: item.children,
            });
        }
    }
    Some(top)
}

fn parse_dbus_item(raw: &OwnedVariant, service: &str, path: &str) -> Option<MenuItem> {
    let val: &Variant<'_> = raw;
    let val = match val {
        Variant::Variant(inner) => inner.as_ref(),
        other => other,
    };
    let Variant::Structure(s) = val else {
        return None;
    };
    let fields = s.fields();
    let Some(Variant::I32(id)) = fields.first() else {
        return None;
    };

    let mut props: HashMap<String, Variant<'_>> = HashMap::new();
    if let Some(Variant::Dict(dict)) = fields.get(1) {
        for (k, v) in dict.iter() {
            if let Variant::Str(key) = k {
                let v = match v {
                    Variant::Variant(inner) => inner.as_ref().try_clone().ok()?,
                    other => other.try_clone().ok()?,
                };
                props.insert(key.to_string(), v);
            }
        }
    }

    let get_str = |k: &str| match props.get(k) {
        Some(Variant::Str(s)) => s.to_string(),
        _ => String::new(),
    };
    let get_bool = |k: &str, default: bool| match props.get(k) {
        Some(Variant::Bool(b)) => *b,
        _ => default,
    };

    if !get_bool("visible", true) {
        return None;
    }

    if get_str("type") == "separator" {
        return Some(MenuItem::separator());
    }

    let mut children = Vec::new();
    if let Some(Variant::Array(arr)) = fields.get(2) {
        for c in arr.iter() {
            if let Ok(owned) = OwnedVariant::try_from(c.try_clone().ok()?) {
                if let Some(item) = parse_dbus_item(&owned, service, path) {
                    children.push(item);
                }
            }
        }
    }

    let checked = if get_str("toggle-type").is_empty() {
        None
    } else {
        Some(matches!(props.get("toggle-state"), Some(Variant::I32(1))))
    };

    let shortcut = match props.get("shortcut") {
        Some(Variant::Array(outer)) => outer
            .iter()
            .next()
            .and_then(|inner| match inner {
                Variant::Array(keys) => {
                    let parts: Vec<String> = keys
                        .iter()
                        .filter_map(|k| match k {
                            Variant::Str(s) => Some(format_shortcut_token(s.as_str())),
                            _ => None,
                        })
                        .collect();
                    (!parts.is_empty()).then(|| parts.join("+"))
                }
                _ => None,
            })
            .unwrap_or_default(),
        _ => String::new(),
    };

    let label = clean_mnemonic(&get_str("label"));
    let enabled = get_bool("enabled", true);
    let action = children.is_empty().then(|| MenuAction::Dbus {
        service: service.to_string(),
        path: path.to_string(),
        id: *id,
    });

    Some(MenuItem {
        id: *id,
        label,
        shortcut,
        enabled,
        separator: false,
        checked,
        children,
        action,
    })
}

pub(super) fn clean_mnemonic(s: &str) -> String {
    s.replace("__", "\u{1}")
        .replace('_', "")
        .replace('\u{1}', "_")
}

fn format_shortcut_token(tok: &str) -> String {
    match tok {
        "Control" | "Control_L" | "Control_R" => "Ctrl".to_string(),
        "Shift" | "Shift_L" | "Shift_R" => "Shift".to_string(),
        "Alt" | "Alt_L" | "Alt_R" => "Alt".to_string(),
        "Super" | "Super_L" | "Super_R" => "Super".to_string(),
        other => other.to_string(),
    }
}

pub fn format_app_name(app_id: Option<&str>, title: Option<&str>) -> String {
    if is_browser_pwa_app_id(app_id) {
        return title
            .map(str::trim)
            .filter(|title| !title.is_empty() && !is_browser_pwa_app_id(Some(title)))
            .map(str::to_string)
            .unwrap_or_else(|| "Web App".to_string());
    }

    let raw = app_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| title.map(str::trim).filter(|s| !s.is_empty()));
    let Some(raw) = raw else {
        return "Ferron".to_string();
    };

    let short = raw.rsplit('.').next().unwrap_or(raw);
    let friendly = match short.to_ascii_lowercase().as_str() {
        "code" | "code-oss" | "codium" => "Code",
        "firefox" | "org.mozilla.firefox" => "Firefox",
        "chromium" | "google-chrome" | "brave-browser" => "Browser",
        "ferron-settings" => "Settings",
        _ => short,
    };

    let mut chars = friendly.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Ferron".to_string(),
    }
}

fn is_browser_pwa_app_id(app_id: Option<&str>) -> bool {
    let Some(app_id) = app_id.map(str::trim) else {
        return false;
    };
    let app_id = app_id.to_ascii_lowercase();

    ["brave-", "chrome-", "chromium-", "google-chrome-"]
        .iter()
        .any(|prefix| {
            let Some(instance) = app_id
                .strip_prefix(prefix)
                .and_then(|instance| instance.strip_suffix("-default"))
            else {
                return false;
            };
            instance.len() >= 16
                && instance
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric())
        })
}

fn should_use_dbus_app_menu(app_id: Option<&str>) -> bool {
    !is_browser_pwa_app_id(app_id)
}

pub static SYSTEM_MENU: std::sync::LazyLock<Vec<MenuItem>> = std::sync::LazyLock::new(|| {
    fn entry(label: &str, command: &[&str]) -> MenuItem {
        MenuItem {
            label: label.into(),
            enabled: true,
            separator: false,
            action: Some(MenuAction::IpcSpawn(
                command.iter().map(|s| s.to_string()).collect(),
            )),
            ..MenuItem::separator()
        }
    }

    fn confirm(label: &str, operation: &str) -> MenuItem {
        MenuItem {
            label: format!("{label}…"),
            enabled: true,
            separator: false,
            children: vec![
                MenuItem {
                    label: "Unsaved changes may be lost.".into(),
                    separator: false,
                    ..MenuItem::separator()
                },
                entry(&format!("{label} Now"), &["systemctl", operation]),
            ],
            ..MenuItem::separator()
        }
    }

    vec![
        entry("About This Ferron", &["ferron-settings", "--about"]),
        MenuItem::separator(),
        entry("System Settings…", &["ferron-settings"]),
        MenuItem::separator(),
        entry("Lock Screen", &["ferron-shell", "--lock"]),
        confirm("Restart", "reboot"),
        confirm("Shut Down", "poweroff"),
    ]
});

#[test]
fn power_commands_require_a_second_selection() {
    for operation in ["reboot", "poweroff"] {
        let action = Some(MenuAction::IpcSpawn(vec![
            "systemctl".into(),
            operation.into(),
        ]));
        assert!(SYSTEM_MENU.iter().all(|item| item.action != action));
        assert!(SYSTEM_MENU.iter().any(|item| {
            item.action.is_none()
                && item
                    .children
                    .iter()
                    .any(|child| child.enabled && child.action == action)
        }));
    }
}

fn desktop_fallback_menus() -> Vec<TopMenu> {
    vec![TopMenu {
        label: "Ferron".to_string(),
        items: vec![
            MenuItem {
                id: 1,
                label: "System Settings...".to_string(),
                shortcut: String::new(),
                enabled: true,
                separator: false,
                checked: None,
                children: Vec::new(),
                action: Some(MenuAction::IpcSpawn(vec!["ferron-settings".into()])),
            },
            MenuItem {
                id: 2,
                label: "Open Terminal".to_string(),
                shortcut: String::new(),
                enabled: true,
                separator: false,
                checked: None,
                children: Vec::new(),
                action: Some(MenuAction::IpcSpawn(vec!["alacritty".into()])),
            },
        ],
    }]
}

fn app_menu_items(window_id: u64) -> Vec<MenuItem> {
    vec![
        MenuItem {
            id: 101,
            label: "Maximize Column".to_string(),
            shortcut: String::new(),
            enabled: true,
            separator: false,
            checked: None,
            children: Vec::new(),
            action: Some(MenuAction::IpcMaximizeColumn),
        },
        MenuItem {
            id: 102,
            label: "Toggle Floating".to_string(),
            shortcut: String::new(),
            enabled: true,
            separator: false,
            checked: None,
            children: Vec::new(),
            action: Some(MenuAction::IpcToggleFloat(window_id)),
        },
        MenuItem {
            id: 103,
            label: "Toggle Fullscreen".to_string(),
            shortcut: String::new(),
            enabled: true,
            separator: false,
            checked: None,
            children: Vec::new(),
            action: Some(MenuAction::IpcFullscreen(window_id)),
        },
        MenuItem::separator(),
        MenuItem {
            id: 104,
            label: "Close Window".to_string(),
            shortcut: "Super+Q".to_string(),
            enabled: true,
            separator: false,
            checked: None,
            children: Vec::new(),
            action: Some(MenuAction::IpcCloseWindow(window_id)),
        },
    ]
}

fn window_fallback_menus(app_name: &str, window_id: u64) -> Vec<TopMenu> {
    vec![
        TopMenu {
            label: app_name.to_string(),
            items: app_menu_items(window_id),
        },
        TopMenu {
            label: "Window".to_string(),
            items: app_menu_items(window_id),
        },
    ]
}

pub fn trigger_action(action: MenuAction) {
    std::thread::spawn(move || match action {
        MenuAction::Dbus { service, path, id } => {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let Ok(conn) = Connection::session().await else {
                    return;
                };
                if let Ok(proxy) = Proxy::new(
                    &conn,
                    service.as_str(),
                    path.as_str(),
                    "com.canonical.dbusmenu",
                )
                .await
                {
                    let _ = proxy
                        .call_method("Event", &(id, "clicked", Variant::from(0i32), 0u32))
                        .await;
                }
            });
        }
        MenuAction::IpcCloseWindow(id) => {
            send_ipc_action(serde_json::json!({ "Action": { "CloseWindow": { "id": id } } }));
        }
        MenuAction::IpcToggleFloat(id) => {
            send_ipc_action(
                serde_json::json!({ "Action": { "ToggleWindowFloating": { "id": id } } }),
            );
        }
        MenuAction::IpcFullscreen(id) => {
            send_ipc_action(serde_json::json!({ "Action": { "FullscreenWindow": { "id": id } } }));
        }
        MenuAction::IpcMaximizeColumn => {
            send_ipc_action(serde_json::json!({ "Action": { "MaximizeColumn": {} } }));
        }
        MenuAction::IpcSpawn(command) => {
            send_ipc_action(serde_json::json!({ "Action": { "Spawn": { "command": command } } }));
        }
    });
}

pub(crate) fn send_ipc_action(payload: serde_json::Value) {
    let Some(path) = env::var_os("NIRI_SOCKET") else {
        return;
    };
    let Ok(mut stream) = UnixStream::connect(path) else {
        return;
    };
    if let Ok(mut line) = serde_json::to_string(&payload) {
        line.push('\n');
        let _ = stream.write_all(line.as_bytes());
        let _ = stream.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_mnemonic_removes_single_underscores_and_keeps_escaped() {
        assert_eq!(clean_mnemonic("_File"), "File");
        assert_eq!(clean_mnemonic("Save _As..."), "Save As...");
        assert_eq!(clean_mnemonic("foo__bar"), "foo_bar");
    }

    #[test]
    fn format_app_name_normalizes_reverse_dns_and_common_apps() {
        assert_eq!(
            format_app_name(Some("org.mozilla.firefox"), None),
            "Firefox"
        );
        assert_eq!(format_app_name(Some("code"), None), "Code");
        assert_eq!(format_app_name(Some("Alacritty"), None), "Alacritty");
        assert_eq!(format_app_name(None, None), "Ferron");
    }

    #[test]
    fn browser_pwa_uses_its_window_title_and_skips_browser_menus() {
        let pwa_id = "Brave-hnpfjngllonbngcfapefaidbnjnm-Default";

        assert!(is_browser_pwa_app_id(Some(pwa_id)));
        assert_eq!(format_app_name(Some(pwa_id), Some("Sick Boy")), "Sick Boy");
        assert_eq!(format_app_name(Some(pwa_id), Some(pwa_id)), "Web App");
        assert!(!should_use_dbus_app_menu(Some(pwa_id)));
        assert!(should_use_dbus_app_menu(Some("brave-browser")));
        assert!(!is_browser_pwa_app_id(Some("brave-browser")));
        assert!(!is_browser_pwa_app_id(Some("google-chrome")));
    }
}
