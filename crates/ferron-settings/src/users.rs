mod photo;
use cpui::{FileDialog, FileDialogOutcome, IconName, Style, Ui};

use std::{
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use users::os::unix::UserExt;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::OwnedObjectPath,
};

const ACCOUNTS: &str = "org.freedesktop.Accounts";
const ACCOUNTS_PATH: &str = "/org/freedesktop/Accounts";
const USER_INTERFACE: &str = "org.freedesktop.Accounts.User";

const FPRINT: &str = "net.reactivated.Fprint";
const FPRINT_PATH: &str = "/net/reactivated/Fprint/Manager";
const FPRINT_MANAGER: &str = "net.reactivated.Fprint.Manager";
const FPRINT_DEVICE: &str = "net.reactivated.Fprint.Device";

#[derive(Default, Clone)]
struct Profile {
    username: String,
    full_name: String,
    email: String,
    home: String,
    administrator: Option<bool>,
}

#[derive(Default)]
struct Fingerprints {
    available: bool,
    device: String,
    enrolled: Vec<String>,
}

enum Event {
    Profile(Profile, bool),
    Photo(photo::Photo),
    Fingerprints(Fingerprints),
    Message(String),
    Finished(Result<(), String>),
}

pub struct Users {
    profile: Profile,
    account_service_available: bool,
    photo: Option<photo::Photo>,
    fingerprints: Fingerprints,

    full_name: String,
    email: String,

    loaded: bool,
    loading: bool,
    editing: bool,
    busy: bool,
    show_fingers: bool,
    message: String,

    tx: Sender<Event>,
    rx: Receiver<Event>,
}

impl Default for Users {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();

        Self {
            profile: Profile::default(),
            account_service_available: true,
            photo: None,
            fingerprints: Fingerprints::default(),

            full_name: String::new(),
            email: String::new(),

            loaded: false,
            loading: false,
            editing: false,
            busy: false,
            show_fingers: false,
            message: String::new(),

            tx,
            rx,
        }
    }
}

// --------------------------------------------------
// ACCOUNTS SERVICE
// --------------------------------------------------

fn account_path(connection: &Connection) -> anyhow::Result<OwnedObjectPath> {
    let proxy = Proxy::new(connection, ACCOUNTS, ACCOUNTS_PATH, ACCOUNTS)?;

    let uid = unsafe { libc::getuid() } as i64;

    Ok(proxy.call("FindUserById", &(uid,))?)
}

fn fetch_profile() -> anyhow::Result<Profile> {
    let connection = Connection::system()?;
    let path = account_path(&connection)?;

    let proxy = Proxy::new(&connection, ACCOUNTS, path.as_str(), USER_INTERFACE)?;

    let account_type: i32 = proxy.get_property("AccountType")?;

    Ok(Profile {
        username: proxy.get_property("UserName")?,
        full_name: proxy.get_property("RealName")?,
        email: proxy.get_property("Email")?,
        home: proxy.get_property("HomeDirectory")?,
        administrator: Some(account_type == 1),
    })
}

fn fetch_local_profile() -> anyhow::Result<Profile> {
    let uid = users::get_current_uid();
    let user = users::get_user_by_uid(uid)
        .ok_or_else(|| anyhow::anyhow!("Could not find the current local user account"))?;

    Ok(Profile {
        username: user.name().to_string_lossy().into_owned(),
        full_name: String::new(),
        email: String::new(),
        home: user.home_dir().to_string_lossy().into_owned(),
        administrator: None,
    })
}

fn save_profile(full_name: &str, email: &str) -> anyhow::Result<()> {
    let connection = Connection::system()?;
    let path = account_path(&connection)?;

    let proxy = Proxy::new(&connection, ACCOUNTS, path.as_str(), USER_INTERFACE)?;

    proxy.call::<_, _, ()>("SetRealName", &(full_name,))?;

    proxy.call::<_, _, ()>("SetEmail", &(email,))?;

    Ok(())
}

// --------------------------------------------------
// FINGERPRINT SERVICE
// --------------------------------------------------

fn fingerprint_path(connection: &Connection) -> anyhow::Result<OwnedObjectPath> {
    let manager = Proxy::new(connection, FPRINT, FPRINT_PATH, FPRINT_MANAGER)?;

    Ok(manager.call("GetDefaultDevice", &())?)
}

fn fetch_fingerprints(username: &str) -> anyhow::Result<Fingerprints> {
    let connection = Connection::system()?;
    let path = fingerprint_path(&connection)?;

    let proxy = Proxy::new(&connection, FPRINT, path.as_str(), FPRINT_DEVICE)?;

    let device: String = proxy.get_property("name")?;

    let enrolled = match proxy.call::<_, _, Vec<String>>("ListEnrolledFingers", &(username,)) {
        Ok(fingers) => fingers,

        Err(zbus::Error::MethodError(name, _, _))
            if name.as_str() == "net.reactivated.Fprint.Error.NoEnrolledPrints" =>
        {
            Vec::new()
        }

        Err(error) => return Err(error.into()),
    };

    Ok(Fingerprints {
        available: true,
        device,
        enrolled,
    })
}

fn enroll_fingerprint(username: &str, finger: &str, tx: &Sender<Event>) -> anyhow::Result<()> {
    let connection = Connection::system()?;
    let path = fingerprint_path(&connection)?;

    let proxy = Proxy::new(&connection, FPRINT, path.as_str(), FPRINT_DEVICE)?;

    proxy.call::<_, _, ()>("Claim", &(username,))?;

    let result = (|| -> anyhow::Result<()> {
        let mut signals = proxy.receive_signal("EnrollStatus")?;

        proxy.call::<_, _, ()>("EnrollStart", &(finger,))?;

        let result = (|| -> anyhow::Result<()> {
            for signal in &mut signals {
                let (status, done): (String, bool) = signal.body().deserialize()?;

                let message = match status.as_str() {
                    "enroll-stage-passed" => "Lift your finger and scan again",

                    "enroll-retry-scan" => "Please try again",

                    "enroll-finger-not-centered" => "Center your finger on the sensor",

                    "enroll-remove-and-retry" => "Remove your finger and retry",

                    "enroll-completed" => "Fingerprint added successfully",

                    _ => status.as_str(),
                };

                let _ = tx.send(Event::Message(message.to_owned()));

                if done {
                    if status == "enroll-completed" {
                        return Ok(());
                    }

                    anyhow::bail!("Enrollment failed: {status}");
                }
            }

            anyhow::bail!("Fingerprint connection closed");
        })();

        let stop = proxy.call::<_, _, ()>("EnrollStop", &());

        result?;
        stop?;

        Ok(())
    })();

    let release = proxy.call::<_, _, ()>("Release", &());

    result?;
    release?;

    Ok(())
}

fn delete_fingerprints(username: &str) -> anyhow::Result<()> {
    let connection = Connection::system()?;
    let path = fingerprint_path(&connection)?;

    let proxy = Proxy::new(&connection, FPRINT, path.as_str(), FPRINT_DEVICE)?;

    proxy.call::<_, _, ()>("DeleteEnrolledFingers", &(username,))?;

    Ok(())
}

// --------------------------------------------------
// PASSWORD
// --------------------------------------------------

fn change_password() -> anyhow::Result<()> {
    Command::new("alacritty")
        .args(["--title", "Change Login Password", "-e", "passwd"])
        .spawn()?;

    Ok(())
}

// --------------------------------------------------
// UI HELPERS
// --------------------------------------------------

fn row(ui: &mut Ui<'_>, label: &str, value: &str) {
    ui.container(Style::row().w_fill().items_center().gap(12))
        .children(|ui| {
            ui.text(label);
            ui.spacer();
            ui.text(value).muted();
        });
}

fn finger_label(finger: &str) -> &str {
    match finger {
        "left-thumb" => "Left thumb",
        "left-index-finger" => "Left index finger",
        "left-middle-finger" => "Left middle finger",
        "left-ring-finger" => "Left ring finger",
        "left-little-finger" => "Left little finger",

        "right-thumb" => "Right thumb",
        "right-index-finger" => "Right index finger",
        "right-middle-finger" => "Right middle finger",
        "right-ring-finger" => "Right ring finger",
        "right-little-finger" => "Right little finger",

        _ => finger,
    }
}

const FINGERS: &[&str] = &[
    "right-index-finger",
    "right-thumb",
    "right-middle-finger",
    "right-ring-finger",
    "right-little-finger",
    "left-index-finger",
    "left-thumb",
    "left-middle-finger",
    "left-ring-finger",
    "left-little-finger",
];

// --------------------------------------------------
// USERS STATE
// --------------------------------------------------

impl Users {
    fn load(&mut self) {
        if self.loading || self.busy {
            return;
        }

        self.loading = true;

        let tx = self.tx.clone();

        thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                let (profile, account_service_available) = match fetch_profile() {
                    Ok(profile) => (profile, true),
                    Err(account_error) => match fetch_local_profile() {
                        Ok(profile) => (profile, false),
                        Err(local_error) => {
                            anyhow::bail!(
                                "AccountsService unavailable ({account_error}); local account lookup failed: {local_error}"
                            );
                        }
                    },
                };
                let username = profile.username.clone();
                let _ = tx.send(Event::Photo(photo::current(&username)));

                let _ = tx.send(Event::Profile(profile, account_service_available));

                match fetch_fingerprints(&username) {
                    Ok(fingerprints) => {
                        let _ = tx.send(Event::Fingerprints(fingerprints));
                    }

                    Err(error) => {
                        let _ = tx.send(Event::Fingerprints(Fingerprints::default()));

                        let _ =
                            tx.send(Event::Message(format!("Fingerprint unavailable: {error}")));
                    }
                }

                Ok(())
            })();

            let _ = tx.send(Event::Finished(result.map_err(|error| error.to_string())));
        });
    }

    fn poll(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Photo(photo) => self.photo = Some(photo),
                Event::Profile(profile, account_service_available) => {
                    self.full_name = profile.full_name.clone();
                    self.email = profile.email.clone();
                    self.profile = profile;
                    self.account_service_available = account_service_available;
                }

                Event::Fingerprints(fingerprints) => {
                    self.fingerprints = fingerprints;
                }

                Event::Message(message) => {
                    self.message = message;
                }

                Event::Finished(result) => {
                    self.loading = false;
                    self.busy = false;

                    if let Err(error) = result {
                        self.message = error;
                    }
                }
            }
        }
    }

    fn save(&mut self) {
        if self.busy {
            return;
        }

        self.busy = true;
        self.editing = false;
        self.message.clear();

        let full_name = self.full_name.clone();
        let email = self.email.clone();
        let tx = self.tx.clone();

        thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                save_profile(&full_name, &email)?;

                let profile = fetch_profile()?;

                let _ = tx.send(Event::Profile(profile, true));

                let _ = tx.send(Event::Message("Profile updated successfully".into()));

                Ok(())
            })();

            let _ = tx.send(Event::Finished(result.map_err(|error| error.to_string())));
        });
    }

    fn enroll(&mut self, finger: &'static str) {
        if self.busy {
            return;
        }

        self.busy = true;
        self.show_fingers = false;

        self.message = "Place your finger on the reader".into();

        let username = self.profile.username.clone();
        let tx = self.tx.clone();

        thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                enroll_fingerprint(&username, finger, &tx)?;

                let fingerprints = fetch_fingerprints(&username)?;

                let _ = tx.send(Event::Fingerprints(fingerprints));

                Ok(())
            })();

            let _ = tx.send(Event::Finished(result.map_err(|error| error.to_string())));
        });
    }

    fn remove_all(&mut self) {
        if self.busy {
            return;
        }

        self.busy = true;
        self.message.clear();

        let username = self.profile.username.clone();
        let tx = self.tx.clone();

        thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                delete_fingerprints(&username)?;

                let fingerprints = fetch_fingerprints(&username)?;

                let _ = tx.send(Event::Fingerprints(fingerprints));

                let _ = tx.send(Event::Message("All fingerprints removed".into()));

                Ok(())
            })();

            let _ = tx.send(Event::Finished(result.map_err(|error| error.to_string())));
        });
    }
}

// --------------------------------------------------
// CPUI
// --------------------------------------------------

impl Users {
    fn change_photo(&mut self, source: Option<std::path::PathBuf>) {
        if self.busy || self.loading {
            return;
        }
        self.busy = true;
        self.message.clear();
        let user = self.profile.username.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = photo::change(source.as_deref(), &user).map(|photo| {
                let _ = tx.send(Event::Photo(photo));
            });
            let _ = tx.send(Event::Finished(result.map_err(|err| err.to_string())));
        });
    }

    pub fn show(&mut self, ui: &mut Ui<'_>) {
        if !self.loaded {
            self.loaded = true;
            self.load();
        }

        self.poll();
        match ui.file_dialog_outcome("account-photo") {
            Some(FileDialogOutcome::Chosen(paths)) => {
                if let Some(path) = paths.first() {
                    self.change_photo(Some(path.clone()));
                }
            }
            Some(FileDialogOutcome::Unavailable) => {
                self.message = "File picker unavailable. Check the desktop portal.".into()
            }
            _ => {}
        }

        if self.loading || self.busy {
            ui.request_repaint_after(std::time::Duration::from_millis(80));
        }

        if self.profile.username.is_empty() {
            if self.loading {
                ui.text("Loading user profile...").muted();
            } else {
                ui.text("Could not load user profile.").muted();

                if ui.button("Retry").clicked() {
                    self.load();
                }
            }

            if !self.message.is_empty() {
                ui.text(&self.message).muted();
            }

            return;
        }

        self.profile_card(ui);
        if !self.account_service_available {
            ui.text(
                "AccountsService is unavailable. Showing local account details; profile editing requires this system service.",
            )
            .muted()
            .text_sm();
        }
        if !self.message.is_empty() && self.message != "Confirm removal of all fingerprints" {
            ui.text(&self.message).muted().text_sm();
        }
        if !self.editing {
            self.account_card(ui);
        }
        self.password_card(ui);
        self.fingerprint_card(ui);
    }

    fn profile_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().w_fill().gap(14).children(|ui| {
            let disabled = self.busy || self.loading;
            ui.container(Style::row().w_fill().items_center().gap(16))
                .children(|ui| {
                    if let Some(bitmap) = self.photo.as_ref().and_then(|p| p.preview.as_ref()) {
                        ui.image(bitmap).size(76, 76).alt("Profile photo");
                    } else {
                        ui.icon(IconName::User).size(64);
                    }
                    ui.column().w_fill().gap(4).children(|ui| {
                        let name = if self.profile.full_name.trim().is_empty() {
                            &self.profile.username
                        } else {
                            &self.profile.full_name
                        };
                        ui.heading(name).text_size(21).w_fill().truncate();
                        ui.text(match self.profile.administrator {
                            Some(true) => "Administrator",
                            Some(false) => "Standard account",
                            None => "Account type unavailable",
                        })
                        .muted()
                        .text_sm();
                    });
                    if !self.editing
                        && ui
                            .button("Edit")
                            .outline()
                            .disabled(disabled || !self.account_service_available)
                            .clicked()
                    {
                        self.editing = true;
                    }
                });
            ui.separator();
            ui.container(Style::row().w_fill().items_center().gap(8))
                .children(|ui| {
                    ui.text("Profile photo").muted().text_sm();
                    ui.spacer();
                    let custom = self.photo.as_ref().is_some_and(|p| p.custom);
                    if custom
                        && ui
                            .button("Reset")
                            .outline()
                            .small()
                            .disabled(disabled)
                            .clicked()
                    {
                        self.change_photo(None);
                    }
                    if ui
                        .button(if custom {
                            "Change photo"
                        } else {
                            "Choose photo"
                        })
                        .icon(IconName::Image)
                        .outline()
                        .small()
                        .disabled(disabled)
                        .clicked()
                    {
                        ui.show_file_dialog(
                            "account-photo",
                            FileDialog::open_file()
                                .filter("Images", &["jpg", "jpeg", "png", "webp"]),
                        );
                    }
                });
            if self.editing {
                ui.separator();

                ui.text("Full name");

                ui.text_input(&mut self.full_name)
                    .placeholder("Full name")
                    .w_fill();

                ui.text("Email address");

                ui.text_input(&mut self.email)
                    .placeholder("Email address")
                    .w_fill();

                ui.container(Style::row().w_fill().items_center().gap(8))
                    .children(|ui| {
                        ui.spacer();

                        if ui.button("Cancel").outline().clicked() {
                            self.full_name = self.profile.full_name.clone();

                            self.email = self.profile.email.clone();

                            self.editing = false;
                        }

                        if ui
                            .button("Save")
                            .disabled(self.busy || self.full_name.trim().is_empty())
                            .clicked()
                        {
                            self.save();
                        }
                    });
            }
        });
    }

    fn account_card(&self, ui: &mut Ui<'_>) {
        ui.heading("Account Information").text_size(15);

        ui.card().w_fill().gap(12).children(|ui| {
            row(ui, "Username", &self.profile.username);

            ui.separator();

            row(
                ui,
                "Email",
                if self.profile.email.is_empty() {
                    "Not configured"
                } else {
                    &self.profile.email
                },
            );

            ui.separator();

            row(ui, "Home directory", &self.profile.home);
        });
    }

    fn password_card(&mut self, ui: &mut Ui<'_>) {
        ui.heading("Authentication").text_size(15);

        ui.card().w_fill().gap(12).children(|ui| {
            ui.container(Style::row().w_fill().items_center().gap(12))
                .children(|ui| {
                    ui.container(Style::column().gap(4)).children(|ui| {
                        ui.text("Login password");

                        ui.text("Opens a secure password prompt in Terminal")
                            .muted()
                            .text_sm();
                    });

                    ui.spacer();

                    if ui.button("Change").outline().clicked() {
                        if let Err(error) = change_password() {
                            self.message = error.to_string();
                        }
                    }
                });
        });
    }

    fn fingerprint_card(&mut self, ui: &mut Ui<'_>) {
        ui.card().w_fill().gap(12).children(|ui| {
            ui.container(Style::row().w_fill().items_center().gap(12))
                .children(|ui| {
                    ui.container(Style::column().gap(4)).children(|ui| {
                        ui.text("Fingerprint");

                        if self.fingerprints.available {
                            ui.text(format!(
                                "{} fingerprints registered",
                                self.fingerprints.enrolled.len(),
                            ))
                            .muted()
                            .text_sm();
                        } else {
                            ui.text("Fingerprint reader unavailable").muted().text_sm();
                        }
                    });

                    ui.spacer();

                    if ui
                        .button("Add fingerprint")
                        .outline()
                        .disabled(self.busy || !self.fingerprints.available)
                        .clicked()
                    {
                        self.show_fingers = !self.show_fingers;
                    }
                });

            if !self.fingerprints.available {
                if ui
                    .button("Refresh")
                    .outline()
                    .disabled(self.loading || self.busy)
                    .clicked()
                {
                    self.load();
                }

                return;
            }

            ui.separator();

            row(ui, "Fingerprint reader", &self.fingerprints.device);

            if !self.fingerprints.enrolled.is_empty() {
                ui.separator();

                for finger in &self.fingerprints.enrolled {
                    row(ui, finger_label(finger), "Registered");
                }
            }

            if self.show_fingers {
                ui.separator();

                ui.text("Select a finger to register").muted().text_sm();

                for &finger in FINGERS {
                    let enrolled = self.fingerprints.enrolled.iter().any(|item| item == finger);

                    if enrolled {
                        continue;
                    }

                    ui.key(finger, |ui| {
                        ui.container(Style::row().w_fill().items_center().gap(8))
                            .children(|ui| {
                                ui.text(finger_label(finger));

                                ui.spacer();

                                if ui.button("Add").outline().disabled(self.busy).clicked() {
                                    self.enroll(finger);
                                }
                            });
                    });
                }

                if ui.button("Cancel").outline().clicked() {
                    self.show_fingers = false;
                }
            }

            if !self.fingerprints.enrolled.is_empty() {
                ui.separator();

                if ui
                    .button("Remove All Fingerprints")
                    .outline()
                    .disabled(self.busy)
                    .clicked()
                {
                    self.message = "Confirm removal of all fingerprints".into();
                }

                if self.message == "Confirm removal of all fingerprints" {
                    ui.text("This will remove every registered fingerprint.")
                        .muted();

                    ui.container(Style::row().w_fill().gap(8)).children(|ui| {
                        if ui.button("Cancel").outline().clicked() {
                            self.message.clear();
                        }

                        if ui.button("Confirm Removal").clicked() {
                            self.remove_all();
                        }
                    });
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::fetch_local_profile;

    #[test]
    fn local_profile_fallback_uses_current_account_data() {
        let profile = fetch_local_profile().expect("current local account should be available");

        assert!(!profile.username.is_empty());
        assert_eq!(profile.administrator, None);
    }
}
