use anyhow::{Result, bail};
use cpui::{
    Ui,
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle},
};
use std::os::unix::fs::FileExt;
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_keyboard::{self, KeyState, WlKeyboard},
        wl_registry,
        wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::client::{
    zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1 as Manager,
    zwp_keyboard_shortcuts_inhibitor_v1::ZwpKeyboardShortcutsInhibitorV1 as Inhibitor,
};
use xkbcommon::xkb;

pub struct Recorder {
    queue: EventQueue<Keys>,
    state: Keys,
    keyboard: WlKeyboard,
    seat: WlSeat,
    inhibitor: Inhibitor,
}

#[derive(Default)]
struct Keys {
    state: Option<xkb::State>,
    mods: Vec<&'static str>,
    chord: Chord,
    cancelled: bool,
}

#[derive(Default)]
pub(super) struct Chord {
    pub held: Option<(u32, String)>,
    pub finished: bool,
}
impl Chord {
    pub fn press(&mut self, key: u32, name: &str, mods: &[&str]) {
        if self.held.is_some()
            || name.is_empty()
            || matches!(
                name,
                "NoSymbol"
                    | "Super_L"
                    | "Super_R"
                    | "Alt_L"
                    | "Alt_R"
                    | "Control_L"
                    | "Control_R"
                    | "Shift_L"
                    | "Shift_R"
                    | "ISO_Level3_Shift"
                    | "Meta_L"
                    | "Meta_R"
            )
        {
            return;
        }
        let mut parts = mods.to_vec();
        parts.push(name);
        self.held = Some((key, parts.join("+")));
    }
    pub fn release(&mut self, key: u32) {
        if self.held.as_ref().is_some_and(|(code, _)| *code == key) {
            self.finished = true;
        }
    }
}
impl Recorder {
    pub fn start(ui: &Ui<'_>) -> Result<Self> {
        let window = ui.window_handle()?;
        let display = ui.display_handle()?;
        let (RawWindowHandle::Wayland(w), RawDisplayHandle::Wayland(d)) =
            (window.as_raw(), display.as_raw())
        else {
            bail!("Recording requires Wayland")
        };
        // Settings owns one window. Cancel on close and page change before winit
        // tears down the display. This queue only handles the recorder's proxies.
        let conn = Connection::from_backend(unsafe {
            Backend::from_foreign_display(d.display.as_ptr().cast())
        });
        // The surface belongs to the same live display supplied by CPUI.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), w.surface.as_ptr().cast()) }?;
        let surface = WlSurface::from_id(&conn, id)?;
        let (globals, queue) = registry_queue_init::<Keys>(&conn)?;
        let qh = queue.handle();
        let seat = globals.bind::<WlSeat, _, _>(&qh, 5..=7, ())?;
        let manager = globals.bind::<Manager, _, _>(&qh, 1..=1, ())?;
        let inhibitor = manager.inhibit_shortcuts(&surface, &seat, &qh, ());
        manager.destroy();
        let keyboard = seat.get_keyboard(&qh, ());
        let mut recorder = Self {
            queue,
            state: Keys::default(),
            keyboard,
            seat,
            inhibitor,
        };
        recorder.queue.roundtrip(&mut recorder.state)?;
        if recorder.state.state.is_none() {
            bail!("No keyboard layout available")
        }
        Ok(recorder)
    }
    pub fn poll(&mut self) -> Result<Option<String>> {
        self.queue.dispatch_pending(&mut self.state)?;
        if self.state.cancelled {
            bail!("Recording cancelled")
        }
        Ok(self
            .state
            .chord
            .held
            .as_ref()
            .filter(|_| self.state.chord.finished)
            .map(|(_, keys)| keys.clone()))
    }
    pub fn preview(&self) -> String {
        self.state
            .chord
            .held
            .as_ref()
            .map(|(_, s)| s.clone())
            .unwrap_or_else(|| self.state.mods.join("+"))
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.inhibitor.destroy();
        self.keyboard.release();
        self.seat.release();
        let _ = self.queue.flush();
    }
}

impl Dispatch<WlKeyboard, ()> for Keys {
    fn event(
        this: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap { fd, size, .. } => {
                // The compositor may share one file description across keyboards.
                // Positional reads leave its offset untouched on every recording.
                let mut bytes = vec![0; size as usize];
                if std::fs::File::from(fd).read_exact_at(&mut bytes, 0).is_ok()
                    && let Ok(mut data) = String::from_utf8(bytes)
                {
                    if data.ends_with('\0') {
                        data.pop();
                    }
                    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
                    this.state = xkb::Keymap::new_from_string(
                        &context,
                        data,
                        xkb::KEYMAP_FORMAT_TEXT_V1,
                        xkb::KEYMAP_COMPILE_NO_FLAGS,
                    )
                    .map(|map| xkb::State::new(&map));
                }
            }
            wl_keyboard::Event::Leave { .. } => this.cancelled = true,
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if let Some(state) = this.state.as_mut() {
                    state.update_mask(mods_depressed, mods_latched, mods_locked, 0, 0, group);
                    this.mods = [
                        ("Mod4", "Super"),
                        ("Control", "Ctrl"),
                        ("Mod1", "Alt"),
                        ("Shift", "Shift"),
                    ]
                    .into_iter()
                    .filter_map(|(name, label)| {
                        state
                            .mod_name_is_active(name, xkb::STATE_MODS_EFFECTIVE)
                            .then_some(label)
                    })
                    .collect();
                }
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(KeyState::Pressed),
                ..
            } => {
                let Some(state) = &this.state else { return };
                let code = xkb::Keycode::new(key + 8);
                let map = state.get_keymap();
                if let Some(sym) = map
                    .key_get_syms_by_level(code, state.key_get_layout(code), 0)
                    .first()
                {
                    let mut name = xkb::keysym_get_name(*sym);
                    if name == "Escape" && this.mods.is_empty() {
                        this.cancelled = true;
                        return;
                    }
                    if name.len() == 1 {
                        name.make_ascii_uppercase();
                    }
                    this.chord.press(key, &name, &this.mods);
                }
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(KeyState::Released),
                ..
            } => this.chord.release(key),
            _ => {}
        }
    }
}
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Keys {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Keys: ignore WlSeat);
delegate_noop!(Keys: ignore Manager);
delegate_noop!(Keys: ignore Inhibitor);
