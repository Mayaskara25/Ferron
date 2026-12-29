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
    scale: i32,
    background: Vec<u32>,
}
struct Locker {
    lock: SessionLock,
    screens: Vec<Screen>,
    compositor: CompositorState,
    outputs: OutputState,
    seats: SeatState,
    registry: RegistryState,
    keyboards: Vec<(wl_seat::WlSeat, wl_keyboard::WlKeyboard)>,
    modifiers: Modifiers,
    shm: Shm,
    pool: SlotPool,
    view: view::View,
    input: Zeroizing<String>,
    profiles: auth::Profiles,
    finger: Option<Receiver<auth::AuthOutcome>>,
    checking: Option<Receiver<auth::AuthOutcome>>,
    fingerprint_unavailable: bool,
    retry: Option<(Instant, &'static str)>,
    was_locked: bool,
    dirty: bool,
    finished: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyAction {
    SubmitPassword,
    RetryFingerprint,
    Mutated,
    Ignored,
}

fn physical_dimensions(size: (u32, u32), scale: i32) -> Option<(u32, u32)> {
    let scale = u32::try_from(scale.max(1)).ok()?;
    let w = size.0.checked_mul(scale)?;
    let h = size.1.checked_mul(scale)?;
    if w == 0 || h == 0 {
        return None;
    }
    let _ = i32::try_from(w).ok()?.checked_mul(4)?;
    let _ = i32::try_from(h).ok()?;
    let _ = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    Some((w, h))
}

fn retry_feedback(outcome: auth::AuthOutcome) -> Option<(Duration, &'static str)> {
    match outcome {
        auth::AuthOutcome::Authenticated => None,
        auth::AuthOutcome::Denied => Some((Duration::from_secs(2), "Could not unlock. Try again.")),
        auth::AuthOutcome::Unavailable => Some((
            Duration::from_secs(4),
            "Authentication service unavailable.",
        )),
        auth::AuthOutcome::Error => {
            Some((Duration::from_secs(3), "Authentication error. Try again."))
        }
    }
}

fn format_status(
    checking: bool,
    retry_message: Option<&'static str>,
    finger_active: bool,
    can_retry_finger: bool,
    caps_lock: bool,
) -> String {
    let base = if checking {
        "Verifying…"
    } else if let Some(message) = retry_message {
        message
    } else if finger_active {
        "Touch the sensor or enter your PIN"
    } else if can_retry_finger {
        "Enter PIN or press Enter to retry fingerprint"
    } else {
        "Press Enter to unlock"
    };
    if caps_lock && !checking {
        format!("Caps Lock is on · {base}")
    } else {
        base.to_owned()
    }
}

fn apply_key_input(
    input: &mut Zeroizing<String>,
    modifiers: Modifiers,
    event: &KeyEvent,
    can_retry_finger: bool,
) -> KeyAction {
    match event.keysym {
        Keysym::Return | Keysym::KP_Enter if !input.is_empty() => KeyAction::SubmitPassword,
        Keysym::Return | Keysym::KP_Enter if can_retry_finger => KeyAction::RetryFingerprint,
        Keysym::Return | Keysym::KP_Enter => KeyAction::Ignored,
        Keysym::BackSpace => {
            input.pop();
            KeyAction::Mutated
        }
        Keysym::Escape => {
            input.zeroize();
            KeyAction::Mutated
        }
        Keysym::u | Keysym::U if modifiers.ctrl => {
            input.zeroize();
            KeyAction::Mutated
        }
        _ if modifiers.ctrl || modifiers.alt || modifiers.logo => KeyAction::Ignored,
        _ => {
            if let Some(text) = event.utf8.as_deref().filter(|s| {
                !s.is_empty() && !s.chars().any(char::is_control) && input.len() + s.len() <= 512
            }) {
                input.push_str(text);
                KeyAction::Mutated
            } else {
                KeyAction::Ignored
            }
        }
    }
}

fn listen_sleep(handle: calloop::LoopHandle<'_, Locker>) {
    let (tx, events) = calloop::channel::channel::<bool>();
    if handle
        .insert_source(events, |event, _, locker| {
            if let calloop::channel::Event::Msg(going_to_sleep) = event {
                locker.handle_sleep_event(going_to_sleep);
            }
        })
        .is_err()
    {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("lock-sleep".into())
        .spawn(move || {
            if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                runtime.block_on(watch_prepare_for_sleep(tx));
            }
        });
}

async fn watch_prepare_for_sleep(tx: calloop::channel::Sender<bool>) {
    use futures::StreamExt;

    let Ok(bus) = zbus::Connection::system().await else {
        return;
    };
    let Ok(proxy) = zbus::Proxy::new(
        &bus,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await
    else {
        return;
    };
    let Ok(mut stream) = proxy.receive_signal("PrepareForSleep").await else {
        return;
    };
    while let Some(signal) = stream.next().await {
        let Ok(going_to_sleep) = signal.body().deserialize::<bool>() else {
            continue;
        };
        if tx.send(going_to_sleep).is_err() {
            break;
        }
    }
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
        keyboards: Vec::new(),
        modifiers: Modifiers::default(),
        shm,
        pool,
        view,
        input: Zeroizing::new(String::with_capacity(512)),
        profiles,
        finger: None,
        checking: None,
        fingerprint_unavailable: false,
        retry: None,
        was_locked: false,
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
    listen_sleep(events.handle());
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
            app.input.zeroize();
            return Err(if app.was_locked {
                "Session lock ended by compositor while locked"
            } else {
                "Compositor refused session lock request"
            }
            .into());
        }
        let finger = auth::poll_outcome(&mut app.finger);
        let typed = auth::poll_outcome(&mut app.checking);
        if app.lock.is_locked()
            && (finger == Some(auth::AuthOutcome::Authenticated)
                || typed == Some(auth::AuthOutcome::Authenticated))
        {
            app.input.zeroize();
            app.lock.unlock();
            conn.roundtrip()?;
            return Ok(());
        }
        if let Some(outcome) = finger {
            if outcome == auth::AuthOutcome::Unavailable {
                app.fingerprint_unavailable = true;
            }
        }
        if let Some(outcome) = typed {
            if let Some((duration, message)) = retry_feedback(outcome) {
                app.retry = Some((Instant::now() + duration, message));
            }
        }
        app.dirty |= finger.is_some() || typed.is_some();
        if loading && Instant::now() < deadline {
            continue;
        }
        if app.retry.is_some_and(|(t, _)| Instant::now() >= t) {
            app.retry = None;
            app.dirty = true;
        }
        let now = chrono::Local::now().minute();
        if app.dirty || minute != now {
            app.paint();
            conn.flush()?;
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
            scale: 1,
            background: vec![],
        });
    }
    fn release_seat_keyboard(&mut self, seat: &wl_seat::WlSeat) {
        let mut i = 0;
        while i < self.keyboards.len() {
            if &self.keyboards[i].0 == seat {
                let (_, keyboard) = self.keyboards.swap_remove(i);
                keyboard.release();
            } else {
                i += 1;
            }
        }
    }
    fn handle_sleep_event(&mut self, going_to_sleep: bool) {
        if going_to_sleep {
            self.input.zeroize();
            self.dirty = true;
        } else {
            self.retry = None;
            self.fingerprint_unavailable = false;
            self.finger = None;
            if self.lock.is_locked() && self.checking.is_none() {
                self.finger = self.profiles.fingerprint_outcome(self.view.user.clone());
            }
            self.dirty = true;
        }
    }
    fn paint(&mut self) {
        self.dirty = false;
        let status = format_status(
            self.checking.is_some(),
            self.retry.map(|(_, message)| message),
            self.finger.is_some(),
            self.profiles.supports_fingerprint()
                && !self.fingerprint_unavailable
                && self.input.is_empty(),
            self.modifiers.caps_lock,
        );
        for screen in &mut self.screens {
            let Some((w, h)) = physical_dimensions(screen.size, screen.scale) else {
                continue;
            };
            let expected_pixels = (w as usize) * (h as usize);
            if screen.background.len() != expected_pixels {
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
                &status,
            );
            let surface = screen.surface.wl_surface();
            surface.set_buffer_scale(screen.scale.max(1));
            surface.damage_buffer(0, 0, w as i32, h as i32);
            if buffer.attach_to(surface).is_ok() {
                surface.commit();
            } else {
                self.dirty = true;
            }
        }
    }
    fn handle_key_event(&mut self, event: KeyEvent) {
        if !self.lock.is_locked() || self.checking.is_some() {
            return;
        }
        let had_retry = self.retry.take().is_some();
        let can_retry_finger = self.finger.is_none() && !self.fingerprint_unavailable;
        match apply_key_input(&mut self.input, self.modifiers, &event, can_retry_finger) {
            KeyAction::SubmitPassword => {
                let input =
                    std::mem::replace(&mut self.input, Zeroizing::new(String::with_capacity(512)));
                self.checking = Some(
                    self.profiles
                        .password_outcome(self.view.user.clone(), input),
                );
                self.dirty = true;
            }
            KeyAction::RetryFingerprint => {
                self.finger = self.profiles.fingerprint_outcome(self.view.user.clone());
                self.dirty = true;
            }
            KeyAction::Mutated => {
                self.dirty = true;
            }
            KeyAction::Ignored => {
                if had_retry {
                    self.dirty = true;
                }
            }
        }
    }
}
impl SessionLockHandler for Locker {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.was_locked = true;
        self.finger = self.profiles.fingerprint_outcome(self.view.user.clone());
        self.dirty = true;
    }
    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.input.zeroize();
        self.finished = true;
        if self.was_locked {
            eprintln!("Ferron lock: session lock ended by compositor while locked");
        } else {
            eprintln!("Ferron lock: compositor refused session lock request before locking");
        }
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
            if s.size != config.new_size {
                s.size = config.new_size;
                s.background.clear();
            }
            self.dirty = true;
        }
    }
}
impl CompositorHandler for Locker {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        let scale = new_factor.max(1);
        if let Some(s) = self
            .screens
            .iter_mut()
            .find(|s| s.surface.wl_surface() == surface)
        {
            if s.scale != scale {
                s.scale = scale;
                s.surface.wl_surface().set_buffer_scale(scale);
                s.background.clear();
                self.dirty = true;
            }
        }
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
        if capability == Capability::Keyboard
            && !self.keyboards.iter().any(|(existing, _)| existing == &seat)
        {
            match self.seats.get_keyboard(qh, &seat, None) {
                Ok(keyboard) => self.keyboards.push((seat, keyboard)),
                Err(err) => eprintln!("Ferron lock: failed to bind seat keyboard: {err}"),
            }
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            self.release_seat_keyboard(&seat);
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.release_seat_keyboard(&seat);
    }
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
        self.modifiers.ctrl = false;
        self.modifiers.alt = false;
        self.modifiers.logo = false;
        self.modifiers.shift = false;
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
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        let caps_changed = self.modifiers.caps_lock != modifiers.caps_lock;
        self.modifiers = modifiers;
        if caps_changed {
            self.dirty = true;
        }
    }
}

delegate_compositor!(Locker);
delegate_output!(Locker);
delegate_registry!(Locker);
delegate_shm!(Locker);
delegate_keyboard!(Locker);
delegate_seat!(Locker);
delegate_session_lock!(Locker);

#[cfg(test)]
mod tests {
    use super::*;

    fn key_event(keysym: Keysym, utf8: Option<&str>) -> KeyEvent {
        KeyEvent {
            time: 0,
            raw_code: 0,
            keysym,
            utf8: utf8.map(str::to_owned),
        }
    }

    #[test]
    fn physical_dimensions_scales_and_guards_overflow() {
        assert_eq!(physical_dimensions((1920, 1080), 2), Some((3840, 2160)));
        assert_eq!(physical_dimensions((1920, 1080), 0), Some((1920, 1080)));
        assert_eq!(physical_dimensions((0, 1080), 2), None);
        assert_eq!(physical_dimensions((u32::MAX, 10), 2), None);
    }

    #[test]
    fn key_input_handles_ctrl_u_and_ignores_shortcut_modifiers() {
        let mut input = Zeroizing::new(String::from("secret"));
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::default()
        };
        let alt = Modifiers {
            alt: true,
            ..Modifiers::default()
        };
        let logo = Modifiers {
            logo: true,
            ..Modifiers::default()
        };

        assert_eq!(
            apply_key_input(&mut input, ctrl, &key_event(Keysym::c, Some("c")), false),
            KeyAction::Ignored
        );
        assert_eq!(
            apply_key_input(&mut input, alt, &key_event(Keysym::a, Some("a")), false),
            KeyAction::Ignored
        );
        assert_eq!(
            apply_key_input(&mut input, logo, &key_event(Keysym::l, Some("l")), false),
            KeyAction::Ignored
        );
        assert_eq!(input.as_str(), "secret");

        assert_eq!(
            apply_key_input(&mut input, ctrl, &key_event(Keysym::u, None), false),
            KeyAction::Mutated
        );
        assert!(input.is_empty());

        assert_eq!(
            apply_key_input(
                &mut input,
                Modifiers::default(),
                &key_event(Keysym::a, Some("a")),
                false
            ),
            KeyAction::Mutated
        );
        assert_eq!(input.as_str(), "a");
        assert_eq!(
            apply_key_input(
                &mut input,
                Modifiers::default(),
                &key_event(Keysym::Return, None),
                false
            ),
            KeyAction::SubmitPassword
        );
    }

    #[test]
    fn status_text_reflects_caps_lock_and_auth_states() {
        assert_eq!(
            format_status(false, None, false, false, true),
            "Caps Lock is on · Press Enter to unlock"
        );
        assert_eq!(format_status(true, None, false, false, true), "Verifying…");
        assert_eq!(
            format_status(
                false,
                Some("Could not unlock. Try again."),
                false,
                false,
                false
            ),
            "Could not unlock. Try again."
        );
    }
}
