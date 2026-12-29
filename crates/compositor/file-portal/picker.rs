// Included inside the Linux picker module of the dedicated portal build.
use crate::t;
use rf_ui::FluentBuilder as _;
pub fn begin(folder: String, cx: &mut App) {
    let mode = match std::env::var("FERRON_MODE").as_deref() {
        Ok("open") => Mode::Open,
        Ok("save") => Mode::Save,
        _ => Mode::Folder,
    };
    let start = Some(rf_core::Location::Path(PathBuf::from(folder)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None, size(px(940.), px(640.)), cx,
        ))),
        window_min_size: Some(size(px(560.), px(360.))),
        app_id: Some("ferron-folder-picker".into()),
        window_background: crate::theme::window_material(WindowBackgroundAppearance::MicaBackdrop),
        ..rf_ui::title_bar::window_options()
    };
    let opened = rf_ui::root::open(options, cx, move |window, cx| {
        let session = Rc::new(PickSession {
            req: Request { mode, replace: Default::default() },
            name: cx.new(|cx| InputState::new(window, cx)),
            filter_ix: Cell::new(0),
            touched: Cell::new(false),
            ok_at: Rc::new(Cell::new(None)),
        });
        let ws = cx.new(|cx| Workspace::new(start.into(), None, window, cx));
        ws.update(cx, |ws, cx| {
            ws.set_picker(session.clone(), window, cx);
            if mode == Mode::Save {
                use rf_ui::input::InputEvent;
                let initial = std::env::var("FERRON_FILENAME").unwrap_or_default();
                session.name.update(cx, |st, cx| st.set_value(initial, window, cx));
                cx.subscribe_in(&session.name, window, |ws, _, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::PressEnter { .. } => accept(ws, window, cx),
                        InputEvent::Change => {
                            if let Some(pk) = ws.picker() { pk.req.replace.borrow_mut().take(); }
                            cx.notify();
                        }
                        _ => {}
                    }
                }).detach();
            } else {
                ws.focus_active(window, cx);
            }
        });
        ws
    });
    if let Ok((handle, _)) = opened {
        cx.on_window_closed(move |cx, id| {
            if id == handle.window_id() {
                cx.quit();
            }
        }).detach();
    } else {
        cx.quit();
    }
}

pub(crate) fn cancel(_ws: &mut Workspace, window: &mut Window) {
    window.remove_window();
}

fn selection(ws: &Workspace, cx: &App) -> Vec<PathBuf> {
    let Some(session) = ws.picker() else { return vec![] };
    let view = ws.active_view();
    let view = view.read(cx);
    if session.req.mode == Mode::Save {
        let rf_core::Location::Path(dir) = view.location() else { return vec![] };
        let name = session.name.read(cx).value().to_string();
        if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
            return vec![];
        }
        return vec![dir.join(name)];
    }
    let folders = session.folders_only();
    if !folders || !view.selected.is_empty() {
        return view.name_selection(cx).into_iter()
            .filter_map(|(path, folder)| (folder == folders).then_some(path)).collect();
    }
    match view.location() {
        rf_core::Location::Path(path) => vec![path.clone()],
        _ => Vec::new(),
    }
}

pub(crate) fn picked(ws: &mut Workspace, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(session) = ws.picker() else { return };
    match session.req.mode {
        Mode::Open => send(paths, window),
        Mode::Save => {
            if let Some(name) = paths.first().and_then(|p| p.file_name()) {
                session.name.update(cx, |st, cx| {
                    st.set_value(name.to_string_lossy().into_owned(), window, cx);
                    st.focus(window, cx);
                });
            }
        }
        Mode::Folder => {}
    }
}

pub(crate) fn pick_address_file(ws: &mut Workspace, _tab: Entity<FolderView>, path: PathBuf, window: &mut Window, cx: &mut Context<Workspace>) {
    picked(ws, vec![path], window, cx);
}

pub(crate) fn accept(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let paths = selection(ws, cx);
    let Some(session) = ws.picker() else { return };
    if session.req.mode != Mode::Save {
        return send(paths, window);
    }
    let Some(path) = paths.first().cloned() else { return };
    let confirmed = session.req.replace.borrow().as_ref() == Some(&path);
    let probe = path.clone();
    let check = cx.background_spawn(async move { probe.symlink_metadata() });
    cx.spawn_in(window, async move |ws, cx| {
        let info = check.await;
        let _ = ws.update_in(cx, |ws, window, cx| {
            if selection(ws, cx) != paths { return; }
            match info {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => send(paths, window),
                Ok(meta) if meta.is_file() && confirmed => send(paths, window),
                Ok(meta) if meta.is_file() => {
                    if let Some(pk) = ws.picker() { *pk.req.replace.borrow_mut() = Some(path); }
                    cx.notify();
                }
                _ => {}
            }
        });
    }).detach();
}

fn send(paths: Vec<PathBuf>, window: &mut Window) {
    use std::os::unix::ffi::OsStrExt;
    use std::io::Write;
    if paths.is_empty() || paths.len() > 1 && std::env::var_os("FERRON_MULTIPLE").is_none() {
        return;
    }
    // Only an explicit selection writes to the private return socket.
    use std::os::fd::AsFd;
    if let Ok(fd) = std::io::stdin().as_fd().try_clone_to_owned() {
        let mut reply = std::os::unix::net::UnixStream::from(fd);
        let mut data = Vec::new();
        for path in paths {
            data.extend_from_slice(path.as_os_str().as_bytes());
            data.push(0);
        }
        if reply.write_all(&data).is_ok() {
            window.remove_window();
        }
    }
}

pub(crate) fn footer(ws: &mut Workspace, _s: &Rc<PickSession>, p: &Palette, _width: f32, _window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let paths = selection(ws, cx);
    let enabled = !paths.is_empty() && (paths.len() == 1 || std::env::var_os("FERRON_MULTIPLE").is_some());
    let label = std::env::var("FERRON_TITLE").unwrap_or_else(|_| t!("Seç").to_string());
    let replace = paths.first().is_some_and(|path| _s.req.replace.borrow().as_ref() == Some(path));
    let action = match _s.req.mode {
        Mode::Folder => t!("Seç"),
        Mode::Open => t!("Aç"),
        Mode::Save if replace => t!("Değiştir"),
        Mode::Save => t!("Kaydet"),
    };
    let hover = p.hover;
    div().flex().items_center().gap(px(10.)).px(px(16.)).h(px(60.)).flex_shrink_0()
        .border_t_1().border_color(p.border).bg(p.content_bg).text_color(p.text)
        .child(if _s.req.mode == Mode::Save {
            div().flex_1().child(crate::text_menu::input(&_s.name).form(p.hover))
        } else {
            div().flex_1().overflow_hidden().child(label)
        })
        .when(replace, |d| d.child(t!("Bu ad hedefte zaten var").to_string()))
        .child(div().id("cancel").rounded_md().cursor_pointer().px(px(18.)).py(px(7.))
            .hover(move |style| style.bg(hover)).child(t!("İptal").to_string())
            .on_click(cx.listener(|ws, _, window, _| cancel(ws, window))))
        .child(div().id("choose").rounded_md().cursor_pointer().px(px(20.)).py(px(7.))
            .bg(if replace { p.danger } else { p.accent }).text_color(p.accent_text).opacity(if enabled { 1. } else { 0.45 })
            .child(action.to_string())
            .on_click(cx.listener(|ws, _, window, cx| accept(ws, window, cx))))
        .into_any_element()
}
