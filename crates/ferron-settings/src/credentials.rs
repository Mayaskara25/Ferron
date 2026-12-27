#[path = "../../ferron-shell/src/lock/auth.rs"]
mod auth;
mod icons;
mod store;
use cpui::{Bitmap, IconName, Style, Ui};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use store::{Entry, Ring};
use zeroize::Zeroizing;

const DISPLAY_TIME: Duration = Duration::from_secs(15);
type Value = Zeroizing<String>;
type Reply<T> = Receiver<Result<T, &'static str>>;

fn task<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, &'static str> + Send + 'static,
) -> Reply<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}
fn poll<T>(pending: &mut Option<Reply<T>>) -> Option<Result<T, &'static str>> {
    let result = match pending.as_ref()?.try_recv() {
        Ok(value) => value,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err("The password service stopped responding."),
    };
    *pending = None;
    Some(result)
}

#[derive(Default)]
pub struct Credentials {
    rings: Vec<Ring>,
    icons: HashMap<String, Option<Bitmap>>,
    pending: Option<Reply<Vec<Ring>>>,
    saved: Option<Reply<()>>,
    last: Option<Instant>,
    message: Option<&'static str>,
    search: String,
    selected: Option<Access>,
    adding: bool,
    title: String,
    password: Value,
}

struct Access {
    path: String,
    password: Value,
    verifying: Option<Receiver<bool>>,
    reading: Option<Reply<Value>>,
    visible: Option<(Value, Instant)>,
    finger: bool,
    message: Option<&'static str>,
}
impl Access {
    fn new(entry: &Entry) -> Self {
        Self {
            path: entry.item.path().to_string(),
            password: Value::default(),
            verifying: None,
            reading: None,
            visible: None,
            finger: false,
            message: None,
        }
    }
    fn verify(&mut self, fingerprint: bool) {
        let Some(user) = users::get_user_by_uid(users::get_current_uid())
            .and_then(|u| u.name().to_str().map(str::to_owned))
        else {
            self.message = Some("Cannot identify your account.");
            return;
        };
        let profiles = auth::Profiles::local();
        if !fingerprint && profiles.check(&user).is_err() {
            self.message = Some("Password authentication is unavailable.");
            self.password = Value::default();
            return;
        }
        self.finger = fingerprint;
        self.message = None;
        let input = std::mem::take(&mut self.password);
        self.verifying = if fingerprint {
            profiles.fingerprint(user)
        } else {
            Some(profiles.password(user, input))
        };
    }

    fn show(&mut self, ui: &mut Ui<'_>, entry: &Entry) -> bool {
        if let Some(valid) = auth::poll(&mut self.verifying) {
            if valid {
                let item = Arc::clone(&entry.item);
                let title = entry.title.clone();
                self.reading = Some(task(move || {
                    futures::executor::block_on(store::reveal(item, title))
                }));
            } else {
                self.message = Some("Verification failed. Try again.");
            }
        }
        if let Some(result) = poll(&mut self.reading) {
            match result {
                Ok(secret) => self.visible = Some((secret, Instant::now() + DISPLAY_TIME)),
                Err(message) => self.message = Some(message),
            }
        }
        if let Some((value, until)) = &self.visible {
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return true;
            }
            ui.request_repaint_after(remaining.min(Duration::from_secs(1)));
            ui.text(format!("Hides in {} seconds", remaining.as_secs() + 1))
                .muted()
                .text_sm();
            // Split long unbroken tokens without putting them in a clipboard or input history.
            let mut rest = value.as_str();
            while !rest.is_empty() {
                let end = rest.char_indices().nth(32).map_or(rest.len(), |(i, _)| i);
                ui.text(&rest[..end]);
                rest = &rest[end..];
            }
            return ui.button("Hide").clicked();
        }
        if let Some(message) = self.message {
            ui.text(message).muted().text_sm();
        }
        if self.verifying.is_some() || self.reading.is_some() {
            ui.request_repaint_after(Duration::from_millis(80));
            ui.text(if self.reading.is_some() {
                "Opening item…"
            } else if self.finger {
                "Touch the fingerprint sensor"
            } else {
                "Verifying password…"
            });
            if self.finger && self.verifying.is_some() && ui.button("Use password").clicked() {
                // Ignore late PAM results once the user switches methods.
                self.verifying = None;
                self.finger = false;
                ui.request_repaint();
            }
            return ui.button("Cancel").clicked();
        }
        ui.text("Verify your identity to show this item for 15 seconds.")
            .text_sm()
            .muted();
        let submit = ui
            .text_input(&mut *self.password)
            .password()
            .placeholder("Login password")
            .autofocus()
            .w_fill()
            .submitted();
        let mut close = false;
        ui.container(Style::row().w_fill().gap(8).items_center())
            .children(|ui| {
                let clicked = ui
                    .button("Verify")
                    .disabled(self.password.is_empty())
                    .clicked();
                if auth::Profiles::local().supports_fingerprint()
                    && ui.button("Use fingerprint").outline().clicked()
                {
                    self.verify(true)
                } else if ui.button("Cancel").outline().clicked() {
                    close = true
                } else if (clicked || submit) && !self.password.is_empty() {
                    self.verify(false)
                }
            });
        if close || self.verifying.is_some() {
            ui.request_repaint();
        }
        close
    }
}

impl Credentials {
    pub fn leave(&mut self) {
        *self = Self::default();
    }
    fn refresh(&mut self, unlock: Option<String>) {
        self.selected = None;
        self.message = None;
        self.pending = Some(task(move || {
            futures::executor::block_on(store::list(unlock)).map_err(
                |_| "Could not open oo7. Check the password service or unlock the keyring.",
            )
        }));
    }
    fn add(&mut self, ui: &mut Ui<'_>) {
        ui.card().w_fill().gap(10).children(|ui| {
            ui.heading("New password").text_size(16);
            ui.text("Choose a public label. Only the password is secret.")
                .muted()
                .text_sm();
            ui.text_input(&mut self.title)
                .placeholder("App or website")
                .w_fill();
            ui.text_input(&mut *self.password)
                .password()
                .placeholder("Password")
                .w_fill();
            ui.container(Style::row().gap(8)).children(|ui| {
                if ui
                    .button("Save password")
                    .disabled(self.title.trim().is_empty() || self.password.is_empty())
                    .clicked()
                {
                    let title = std::mem::take(&mut self.title);
                    let password = std::mem::take(&mut self.password);
                    self.saved = Some(task(move || {
                        futures::executor::block_on(store::save(title, password))
                            .map(drop)
                            .map_err(|_| "Could not save the password.")
                    }));
                    self.adding = false;
                    self.search.clear();
                    ui.request_repaint();
                }
                if ui.button("Cancel").outline().clicked() {
                    self.title.clear();
                    self.password = Value::default();
                    self.adding = false;
                    ui.request_repaint();
                }
            });
        });
    }
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        if let Some(result) = poll(&mut self.saved) {
            match result {
                Ok(()) => {
                    ui.toast("Password saved").success();
                    self.refresh(None)
                }
                Err(msg) => self.message = Some(msg),
            }
        }
        if let Some(result) = poll(&mut self.pending) {
            self.last = Some(Instant::now());
            match result {
                Ok(rings) => {
                    self.rings = rings;
                    for e in self.rings.iter().flat_map(|r| &r.entries) {
                        self.icons
                            .entry(e.id.clone())
                            .or_insert_with(|| icons::load(&e.id));
                    }
                }
                Err(msg) => {
                    self.rings.clear();
                    self.message = Some(msg);
                }
            }
        }
        let editing = self.adding || self.selected.is_some();
        if !editing
            && self.saved.is_none()
            && self.pending.is_none()
            && self
                .last
                .is_none_or(|at| at.elapsed() > Duration::from_secs(30))
        {
            self.refresh(None);
        }
        let busy = self.pending.is_some() || self.saved.is_some();
        ui.request_repaint_after(if busy {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(30)
        });
        ui.container(Style::row().w_fill().gap(8).items_center())
            .children(|ui| {
                ui.text_input(&mut self.search)
                    .placeholder("Search apps and saved items")
                    .disabled(editing)
                    .w_fill();
                if ui
                    .button("Refresh")
                    .icon(IconName::Refresh)
                    .outline()
                    .disabled(busy || editing)
                    .clicked()
                {
                    self.refresh(None);
                    ui.request_repaint();
                }
                if ui
                    .button("Add")
                    .icon(IconName::Plus)
                    .disabled(busy || editing)
                    .clicked()
                {
                    self.adding = true;
                    ui.request_repaint();
                }
            });
        if let Some(msg) = self.message {
            ui.text(msg).muted();
        }
        if self.adding {
            self.add(ui);
            return;
        }
        if self.rings.is_empty() {
            ui.text(if busy {
                "Checking oo7…"
            } else {
                "No persistent keyrings found."
            })
            .muted();
            return;
        }
        let query = self.search.trim().to_lowercase();
        let mut unlock = None;
        for ring in &self.rings {
            ui.container(Style::row().w_fill().items_center().gap(10))
                .children(|ui| {
                    ui.heading(&ring.name).text_size(16);
                    ui.spacer();
                    if ring.locked {
                        if ui
                            .button("Unlock keyring")
                            .disabled(busy || editing)
                            .clicked()
                        {
                            unlock = Some(ring.path.clone());
                        }
                    } else {
                        ui.text(format!("{} saved · Unlocked", ring.entries.len()))
                            .text_sm()
                            .muted();
                    }
                });
            if ring.locked {
                continue;
            }
            let mut count = 0;
            ui.card().w_fill().gap(10).children(|ui| {
                for e in &ring.entries {
                    if !e.title.to_lowercase().contains(&query)
                        && !e.app.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    if count > 0 {
                        ui.separator();
                    }
                    count += 1;
                    ui.key(e.item.path().as_str(), |ui| {
                        let active = self
                            .selected
                            .as_ref()
                            .is_some_and(|s| s.path == e.item.path().as_str());
                        ui.container(Style::row().w_fill().items_center().gap(12))
                            .children(|ui| {
                                if let Some(Some(bitmap)) = self.icons.get(&e.id) {
                                    ui.image(bitmap).size(36, 36).alt(&e.app);
                                } else {
                                    ui.icon(IconName::Lock).size(26);
                                }
                                ui.column().w_fill().gap(3).children(|ui| {
                                    ui.text(&e.app).w_fill().truncate();
                                    ui.text(&e.title).text_sm().muted().w_fill().truncate();
                                });
                                if !active
                                    && ui
                                        .button("View")
                                        .outline()
                                        .disabled(busy || self.selected.is_some())
                                        .clicked()
                                {
                                    let mut access = Access::new(e);
                                    if auth::Profiles::local().supports_fingerprint() {
                                        access.verify(true);
                                    }
                                    self.selected = Some(access);
                                    ui.request_repaint();
                                }
                            });
                        if active
                            && let Some(access) = &mut self.selected
                            && access.show(ui, e)
                        {
                            self.selected = None;
                            ui.clear_focus();
                            ui.request_repaint();
                        }
                    });
                }
                if count == 0 {
                    ui.text(if query.is_empty() {
                        "No saved items"
                    } else {
                        "No matching items"
                    })
                    .muted();
                }
            });
        }
        if let Some(path) = unlock {
            self.refresh(Some(path));
            ui.request_repaint();
        }
        ui.text("oo7 stores credentials from compatible apps. Browsers manage individual website passwords separately.").text_sm().muted();
    }
}
