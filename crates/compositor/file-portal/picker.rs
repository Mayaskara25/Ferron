// Included inside the Linux picker module of the dedicated portal build.
use crate::t;
pub fn begin(folder: String, cx: &mut App) {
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
            req: Request { mode: Mode::Folder },
            name: cx.new(|cx| InputState::new(window, cx)),
            filter_ix: Cell::new(0),
            touched: Cell::new(false),
            ok_at: Rc::new(Cell::new(None)),
        });
        let ws = cx.new(|cx| Workspace::new(start.into(), None, window, cx));
        ws.update(cx, |ws, cx| {
            ws.set_picker(session, window, cx);
            ws.focus_active(window, cx);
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

fn folders(ws: &Workspace, cx: &App) -> Vec<PathBuf> {
    let view = ws.active_view();
    let view = view.read(cx);
    if !view.selected.is_empty() {
        return view.selection_with_kind().into_iter()
            .filter_map(|(path, folder)| folder.then_some(path)).collect();
    }
    match view.location() {
        rf_core::Location::Path(path) => vec![path.clone()],
        _ => Vec::new(),
    }
}

pub(crate) fn accept(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    use std::os::unix::ffi::OsStrExt;
    use std::io::Write;
    let paths = folders(ws, cx);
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
    let paths = folders(ws, cx);
    let enabled = !paths.is_empty() && (paths.len() == 1 || std::env::var_os("FERRON_MULTIPLE").is_some());
    let label = std::env::var("FERRON_TITLE").unwrap_or_else(|_| t!("Seç").to_string());
    let hover = p.hover;
    div().flex().items_center().gap(px(10.)).px(px(16.)).h(px(60.)).flex_shrink_0()
        .border_t_1().border_color(p.border).bg(p.content_bg).text_color(p.text)
        .child(div().flex_1().overflow_hidden().child(label))
        .child(div().id("cancel").rounded_md().cursor_pointer().px(px(18.)).py(px(7.))
            .hover(move |style| style.bg(hover)).child(t!("İptal").to_string())
            .on_click(cx.listener(|ws, _, window, _| cancel(ws, window))))
        .child(div().id("choose").rounded_md().cursor_pointer().px(px(20.)).py(px(7.))
            .bg(p.accent).text_color(p.accent_text).opacity(if enabled { 1. } else { 0.45 })
            .child(t!("Seç").to_string())
            .on_click(cx.listener(|ws, _, window, cx| accept(ws, window, cx))))
        .into_any_element()
}
