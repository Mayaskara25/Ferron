mod auth;
mod music;
mod view;
use chrono::Timelike;
use ferron_ui::gfx::Canvas;

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_keyboard, delegate_output, delegate_registry, delegate_seat,
    delegate_session_lock, delegate_shm,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
    },
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
        SessionLockSurfaceConfigure,
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_seat, wl_shm, wl_surface},
};
use zeroize::{Zeroize, Zeroizing};

struct Screen {
    output: wl_output::WlOutput,
    surface: SessionLockSurface,
    size: (u32, u32),
    background: Vec<u32>,
}
struct Locker {
    lock: SessionLock,
    screens: Vec<Screen>,
    compositor: CompositorState,
    outputs: OutputState,
    seats: SeatState,
    registry: RegistryState,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    shm: Shm,
    pool: SlotPool,
    view: view::View,
    input: Zeroizing<String>,
    profiles: auth::Profiles,
    finger: Option<Receiver<bool>>,
    checking: Option<Receiver<bool>>,
    retry: Option<Instant>,
    dirty: bool,
    finished: bool,
}
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let user = users::get_current_username()
        .and_then(|s| s.into_string().ok())
        .ok_or("Cannot determine login name")?;
    let (tx, wallpaper) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(view::View::load_wallpaper());
    });
    let view = view::View::new(user);
    if !view.fonts.has_font() {
        return Err("No usable fonts".into());
    }
    // Check the local PAM service before asking the compositor to lock.
    let profiles = auth::Profiles::local();
    profiles.check(&view.user)?;
    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init::<Locker>(&conn)?;
    let qh = queue.handle();
    let mut events = calloop::EventLoop::<Locker>::try_new()?;
    calloop_wayland_source::WaylandSource::new(conn.clone(), queue)
        .insert(events.handle())
        .map_err(|_| "Cannot watch Wayland")?;
    let shm = Shm::bind(&globals, &qh)?;
    let pool = SlotPool::new(4096, &shm)?;
    let mut app = Locker {
        compositor: CompositorState::bind(&globals, &qh)?,
        outputs: OutputState::new(&globals, &qh),
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &qh),
        keyboard: None,
        shm,
        pool,
        view,
        input: Zeroizing::new(String::with_capacity(512)),
        profiles,
        finger: None,
        checking: None,
        retry: None,
        screens: Vec::new(),
        dirty: true,
        finished: false,
        lock: SessionLockState::new(&globals, &qh).lock(&qh)?,
    };
    for output in app.outputs.outputs().collect::<Vec<_>>() {
        app.add(&qh, output);
    }
    conn.flush()?;
    let _media = music::listen(events.handle());
    // Give the first frame a short, bounded window to use the wallpaper.
    // Slow or missing files must never block locking.
    let deadline = Instant::now() + Duration::from_millis(150);
    let mut loading = true;
    let mut minute = chrono::Local::now().minute();
    loop {
        let delay = if loading && Instant::now() < deadline {
            8
        } else if app.checking.is_some() || app.finger.is_some() || loading {
            50
        } else {
            1000
        };
        events.dispatch(Duration::from_millis(delay), &mut app)?;
        if loading {
            match wallpaper.try_recv() {
                Ok(image) => {
                    loading = false;
                    app.view.wallpaper = image;
                    for screen in &mut app.screens {
                        screen.background.clear();
                    }
                    app.dirty = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => loading = false,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if app.finished {
            return Err("Lock request ended by compositor".into());
        }
        let finger = auth::poll(&mut app.finger);
        let typed = auth::poll(&mut app.checking);
        if app.lock.is_locked() && (finger == Some(true) || typed == Some(true)) {
            app.input.zeroize();
            app.lock.unlock();
            conn.roundtrip()?;
            return Ok(());
        }
        if typed == Some(false) {
            app.retry = Some(Instant::now() + Duration::from_secs(2));
        }
        app.dirty |= finger.is_some() || typed.is_some();
        if loading && Instant::now() < deadline {
            continue;
        }
        if app.retry.is_some_and(|t| Instant::now() >= t) {
            app.retry = None;
            app.dirty = true;
        }
        let now = chrono::Local::now().minute();
        if app.dirty || minute != now {
            app.paint();
            minute = now;
        }
    }
}
impl Locker {
    fn add(&mut self, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if self.screens.iter().any(|s| s.output == output) {
            return;
        }
        let surface =
            self.lock
                .create_lock_surface(self.compositor.create_surface(qh), &output, qh);
        self.screens.push(Screen {
            output,
            surface,
            size: (0, 0),
            background: vec![],
        });
    }
    fn paint(&mut self) {
        self.dirty = false;
        let status = if self.checking.is_some() {
            "Verifying…"
        } else if self.retry.is_some() {
            "Could not unlock. Try again."
        } else if self.finger.is_some() {
            "Touch the sensor or enter your PIN"
        } else if self.profiles.supports_fingerprint() && self.input.is_empty() {
            "Enter PIN or press Enter to retry fingerprint"
        } else {
            "Press Enter to unlock"
        };
        for screen in &mut self.screens {
            let (w, h) = screen.size;
            if w == 0 || h == 0 {
                continue;
            }
            if screen.background.is_empty() {
                screen.background = self.view.background(w, h);
            }
            let Ok((buffer, bytes)) =
                self.pool
                    .create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Xrgb8888)
            else {
                self.dirty = true;
                continue;
            };
            // SAFETY: SlotPool provides 4-byte aligned XRGB storage for exactly w*h pixels.
            let pixels = unsafe {
                std::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast::<u32>(), bytes.len() / 4)
            };
            pixels.copy_from_slice(&screen.background);
            self.view.draw(
                &mut Canvas::new(pixels, w as i32, h as i32),
                self.input.chars().count(),
                status,
            );
            let surface = screen.surface.wl_surface();
            surface.damage_buffer(0, 0, w as i32, h as i32);
            if buffer.attach_to(surface).is_ok() {
                surface.commit();
            } else {
                self.dirty = true;
            }
        }
    }
    fn handle_key_event(&mut self, event: KeyEvent) {
        if !self.lock.is_locked() || self.checking.is_some() || self.retry.is_some() {
            return;
        }
        match event.keysym {
            Keysym::Return | Keysym::KP_Enter if !self.input.is_empty() => {
                let input =
                    std::mem::replace(&mut self.input, Zeroizing::new(String::with_capacity(512)));
                self.checking = Some(self.profiles.password(self.view.user.clone(), input));
            }
            Keysym::Return | Keysym::KP_Enter if self.finger.is_none() => {
                self.finger = self.profiles.fingerprint(self.view.user.clone());
            }
            Keysym::BackSpace => {
                self.input.pop();
            }
            Keysym::Escape => self.input.zeroize(),
            _ => {
                if let Some(text) = event.utf8.filter(|s| {
                    !s.chars().any(char::is_control) && self.input.len() + s.len() <= 512
                }) {
                    self.input.push_str(&text);
                }
            }
        }
        self.dirty = true;
    }
}
impl SessionLockHandler for Locker {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.finger = self.profiles.fingerprint(self.view.user.clone());
        self.dirty = true;
    }
    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.finished = true;
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        config: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        if let Some(s) = self
            .screens
            .iter_mut()
            .find(|s| s.surface.wl_surface() == surface.wl_surface())
        {
            s.size = config.new_size;
            s.background.clear();
            self.dirty = true;
        }
    }
}
impl CompositorHandler for Locker {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
        self.dirty = true;
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wayland_client::protocol::wl_output::Transform,
    ) {
        self.dirty = true;
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wayland_client::protocol::wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wayland_client::protocol::wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Locker {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.add(qh, output);
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        self.screens.retain(|s| s.output != output);
    }
}
impl ShmHandler for Locker {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Locker {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

impl SeatHandler for Locker {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seats.get_keyboard(qh, &seat, None).ok();
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            if let Some(keyboard) = self.keyboard.take() {
                keyboard.release();
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for Locker {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.handle_key_event(event);
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        if event.keysym == Keysym::BackSpace {
            self.handle_key_event(event);
        }
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
    }
}

delegate_compositor!(Locker);
delegate_output!(Locker);
delegate_registry!(Locker);
delegate_shm!(Locker);
delegate_keyboard!(Locker);
delegate_seat!(Locker);
delegate_session_lock!(Locker);
