mod desktop;
mod session;

fn raster_icon(bytes: &'static [u8], size: i32) -> Pixbuf {
    Pixbuf::from_read(std::io::Cursor::new(bytes))
        .unwrap()
        .scale_simple(size, size, gtk::gdk_pixbuf::InterpType::Bilinear)
        .unwrap()
}

fn icon_button(label: &str, bytes: &'static [u8]) -> gtk::Button {
    let button = gtk::Button::new();
    let row = gtk::Box::new(Orientation::Horizontal, 8);
    let icon = raster_icon(bytes, 20);
    row.add(&gtk::Image::from_pixbuf(Some(&icon)));
    row.add(&gtk::Label::new(Some(label)));
    button.add(&row);
    button
}
macro_rules! icon {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".png")).as_slice()
    };
}

use gtk::{Align, Orientation, gdk, gdk_pixbuf::Pixbuf, glib, prelude::*};
use session::{Event, Input};
use std::{
    env, fs, os::unix::net::UnixStream, path::PathBuf, process::Command, sync::mpsc, time::Duration,
};

fn clock(date: gtk::Label, time: gtk::Label) {
    if let Ok(now) = glib::DateTime::now_local() {
        date.set_text(&now.format("%a %b %-d").unwrap());
        time.set_text(&now.format("%-I:%M").unwrap());
        glib::timeout_add_local_once(Duration::from_secs((60 - now.second()) as u64), move || {
            clock(date, time)
        });
    }
}

fn main() {
    let preview = env::args().nth(1).as_deref() == Some("--preview");
    let base = if preview {
        PathBuf::from(env::args_os().nth(2).expect("preview asset directory"))
    } else {
        PathBuf::from("/var/cache/ferron-greeter/desktop")
    };
    let owner = if preview {
        env::var("USER").unwrap_or_default()
    } else {
        fs::read_to_string("/etc/ferron-login/account")
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    gtk::init().expect("Wayland display unavailable");
    let css = gtk::CssProvider::new();
    css.load_from_data(include_bytes!("style.css")).unwrap();
    gtk::StyleContext::add_provider_for_screen(
        &gdk::Screen::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let win = gtk::Window::new(gtk::WindowType::Toplevel);
    win.set_title("Ferron Login");
    win.set_decorated(false);
    win.set_default_size(960, 640);
    win.fullscreen();
    let overlay = gtk::Overlay::new();
    win.add(&overlay);
    let bg = gtk::DrawingArea::new();
    let image = Pixbuf::from_file(base.join("wallpaper.jpg")).ok();
    bg.connect_draw(move |area, cr| {
        let (w, h) = (
            area.allocated_width() as f64,
            area.allocated_height() as f64,
        );
        if let Some(img) = &image {
            let scale = (w / img.width() as f64).max(h / img.height() as f64);
            cr.save().unwrap();
            cr.translate(
                (w - img.width() as f64 * scale) / 2.,
                (h - img.height() as f64 * scale) / 2.,
            );
            cr.scale(scale, scale);
            cr.set_source_pixbuf(img, 0., 0.);
            let _ = cr.paint();
            cr.restore().unwrap();
        }
        let shade = gtk::cairo::LinearGradient::new(0., 0., 0., h);
        for (y, a) in [(0., 0.32), (0.45, 0.06), (1., 0.55)] {
            shade.add_color_stop_rgba(y, 0.025, 0.05, 0.11, a);
        }
        let _ = cr.set_source(&shade);
        let _ = cr.paint();
        glib::Propagation::Proceed
    });
    overlay.add(&bg);
    let header = gtk::Box::new(Orientation::Vertical, 0);
    header.set_halign(Align::Center);
    header.set_valign(Align::Start);
    let date = gtk::Label::new(None);
    let time = gtk::Label::new(None);
    date.set_widget_name("date");
    time.set_widget_name("clock");
    header.add(&date);
    header.add(&time);
    overlay.add_overlay(&header);
    clock(date, time);
    let login = gtk::Box::new(Orientation::Vertical, 7);
    login.set_valign(Align::End);
    login.set_halign(Align::Center);
    overlay.add_overlay(&login);
    let avatar = gtk::Image::new();
    if let Ok(photo) = Pixbuf::from_file_at_scale(base.join("profile.png"), 64, 64, true) {
        avatar.set_from_pixbuf(Some(&photo));
    }
    login.add(&avatar);
    let name = gtk::Button::with_label(&owner);
    name.set_widget_name("account");
    name.set_tooltip_text(Some("Switch user"));
    login.add(&name);
    let field = gtk::Entry::new();
    field.set_width_chars(19);
    field.set_max_length(512);
    field.set_icon_from_icon_name(gtk::EntryIconPosition::Secondary, Some("go-next-symbolic"));
    field.set_input_hints(gtk::InputHints::NO_SPELLCHECK | gtk::InputHints::NO_EMOJI);
    login.add(&field);
    let sign_in = gtk::Button::with_label("Sign in");
    sign_in.set_no_show_all(true);
    login.add(&sign_in);
    let hint = gtk::Label::new(None);
    hint.set_max_width_chars(40);
    hint.set_ellipsize(gtk::pango::EllipsizeMode::End);
    login.add(&hint);
    let selected = desktop::Selection::default();
    let picker = gtk::Button::new();
    picker.set_halign(Align::Start);
    picker.set_valign(Align::End);
    picker.set_margin_start(18);
    picker.set_margin_bottom(16);
    picker.set_tooltip_text(Some("Choose a desktop session"));
    let row = gtk::Box::new(Orientation::Horizontal, 9);
    let display = gtk::Label::new(Some("Ferron"));
    let logo = gtk::Image::from_pixbuf(Some(&raster_icon(icon!("ferron"), 18)));
    let arrow = gtk::Image::from_pixbuf(Some(&raster_icon(icon!("chevron"), 14)));
    logo.set_valign(Align::Center);
    arrow.set_valign(Align::Center);
    row.add(&logo);
    row.add(&display);
    row.add(&arrow);
    picker.add(&row);
    // Use an in-overlay menu instead of gtk::Popover so the session picker works
    // reliably under single-window kiosk compositors like cage on Wayland.
    let session_menu = gtk::Box::new(Orientation::Vertical, 4);
    session_menu.set_widget_name("session-menu");
    session_menu.set_halign(Align::Start);
    session_menu.set_valign(Align::End);
    session_menu.set_margin_start(18);
    session_menu.set_margin_bottom(62);
    session_menu.set_no_show_all(true);
    for desktop in desktop::Desktop::installed() {
        let option = gtk::Button::with_label(&desktop.name);
        let selection = selected.clone();
        let label = display.clone();
        let logo = logo.clone();
        let menu = session_menu.clone();
        let focus_field = field.clone();
        let focus_sign_in = sign_in.clone();
        option.connect_clicked(move |_| {
            label.set_text(&desktop.name);
            let svg = if desktop.id == "ferron" {
                icon!("ferron")
            } else {
                icon!("session")
            };
            logo.set_from_pixbuf(Some(&raster_icon(svg, 18)));
            *selection.lock().unwrap() = desktop.clone();
            menu.hide();
            if gtk::prelude::WidgetExt::is_visible(&focus_field) {
                focus_field.grab_focus();
            } else if focus_sign_in.is_visible() {
                focus_sign_in.grab_focus();
            }
        });
        option.show();
        session_menu.add(&option);
    }
    let menu_toggle = session_menu.clone();
    picker.connect_clicked(move |_| {
        menu_toggle.set_visible(!menu_toggle.is_visible());
    });
    overlay.add_overlay(&picker);
    overlay.add_overlay(&session_menu);
    let menu_esc = session_menu.clone();
    let esc_field = field.clone();
    let esc_sign_in = sign_in.clone();
    win.connect_key_press_event(move |_, event| {
        if event.keyval() == gdk::keys::constants::Escape && menu_esc.is_visible() {
            menu_esc.hide();
            if gtk::prelude::WidgetExt::is_visible(&esc_field) {
                esc_field.grab_focus();
            } else if esc_sign_in.is_visible() {
                esc_sign_in.grab_focus();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    let actions = gtk::Box::new(Orientation::Horizontal, 8);
    actions.set_halign(Align::End);
    actions.set_valign(Align::End);
    actions.set_margin_end(18);
    actions.set_margin_bottom(16);
    overlay.add_overlay(&actions);
    for (text, operation, svg) in [
        ("Sleep", "suspend", icon!("sleep")),
        ("Restart", "reboot", icon!("restart")),
        ("Shut Down", "poweroff", icon!("shutdown")),
    ] {
        let button = icon_button(text, svg);
        let status = hint.clone();
        button.connect_clicked(move |_| {
            if !preview
                && !Command::new("/usr/bin/systemctl")
                    .args(["--no-ask-password", operation])
                    .status()
                    .is_ok_and(|s| s.success())
            {
                status.set_text("Power action unavailable");
            }
        });
        actions.add(&button);
    }
    bg.connect_size_allocate(move |_, rect| {
        header.set_margin_top((rect.height() / 12).max(12));
        login.set_margin_bottom((rect.height() / 15).max(58));
    });
    win.connect_destroy(|_| gtk::main_quit());
    win.show_all();
    // A saved account is a display preference. Starting PAM here can let
    // a fingerprint reader complete login before the greeter is visible.
    if owner.is_empty() {
        name.hide();
        avatar.hide();
        field.set_placeholder_text(Some("Username"));
        hint.set_text("Enter username");
        field.grab_focus();
    } else {
        field.hide();
        sign_in.show();
        sign_in.grab_focus();
        hint.set_text("Press Enter to sign in");
    }
    if preview {
        field.set_editable(false);
        hint.set_text("Preview · Esc to close");
        win.connect_key_press_event(|_, event| {
            if event.keyval() == gdk::keys::constants::Escape {
                gtk::main_quit();
            }
            glib::Propagation::Proceed
        });
        gtk::main();
        return;
    }

    let socket = UnixStream::connect(env::var_os("GREETD_SOCK").expect("Start with greetd"))
        .expect("Cannot reach greetd");
    let (tx, rx) = mpsc::channel();
    #[allow(deprecated)]
    let (updates, events) = glib::MainContext::channel(glib::Priority::DEFAULT);
    std::thread::spawn(move || {
        if session::run(socket, selected, rx, |event| {
            let _ = updates.send(event);
        })
        .is_err()
        {
            let _ = updates.send(Event::Disconnected);
        }
    });
    let entry = field.clone();
    field.connect_icon_release(move |_, _, _| entry.emit_activate());
    let submit = tx.clone();
    let account = name.clone();
    let pic = avatar.clone();
    let selected = owner.clone();
    field.connect_activate(move |entry| {
        if !entry.is_sensitive() {
            return;
        }
        let value = entry.text().to_string();
        let request = if account.is_visible() {
            if value.is_empty() {
                return;
            }
            Input::Reply(value)
        } else {
            let user = value.trim();
            if user.is_empty() {
                return;
            }
            account.set_label(user);
            account.show();
            pic.set_visible(user == selected);
            Input::Account(user.to_owned())
        };
        entry.set_text("");
        entry.set_sensitive(false);
        account.set_sensitive(false);
        let _ = submit.send(request);
    });
    let sign_in_tx = tx.clone();
    let status = hint.clone();
    let current = name.clone();
    sign_in.connect_clicked(move |btn| {
        btn.set_sensitive(false);
        status.set_text("Authenticating…");
        current.set_sensitive(false);
        let _ = sign_in_tx.send(Input::Account(
            current.label().unwrap_or_default().to_string(),
        ));
    });
    let cancel = tx;
    let action = sign_in.clone();
    let edit = field.clone();
    name.connect_clicked(move |button| {
        button.set_sensitive(false);
        edit.set_sensitive(false);
        action.set_sensitive(false);
        let _ = cancel.send(Input::Cancel);
    });
    events.attach(None, move |event| {
        match event {
            Event::Status(text) => {
                hint.set_text(&text);
                return glib::ControlFlow::Continue;
            }
            Event::Started | Event::Disconnected => {
                gtk::main_quit();
                return glib::ControlFlow::Break;
            }
            Event::Reset(message) => {
                field.set_text("");
                if !message.is_empty() {
                    field.hide();
                    name.set_sensitive(true);
                    sign_in.set_label("Try again");
                    sign_in.set_sensitive(true);
                    sign_in.show();
                    sign_in.grab_focus();
                    hint.set_text(&message);
                    return glib::ControlFlow::Continue;
                }
                sign_in.hide();
                field.show();
                field.set_visibility(true);
                field.set_input_purpose(gtk::InputPurpose::FreeForm);
                field.set_placeholder_text(Some("Username"));
                avatar.hide();
                name.hide();
                hint.set_text("Enter username");
            }
            Event::Prompt(prompt, secret) => {
                sign_in.hide();
                field.show();
                field.set_visibility(!secret);
                field.set_input_purpose(if secret {
                    gtk::InputPurpose::Password
                } else {
                    gtk::InputPurpose::FreeForm
                });
                let prompt = prompt.trim().trim_end_matches(':');
                field.set_placeholder_text(Some(if prompt.eq_ignore_ascii_case("password") {
                    "Enter password"
                } else {
                    prompt
                }));
                name.set_sensitive(true);
                hint.set_text(if prompt.eq_ignore_ascii_case("password") {
                    "Enter password to sign in"
                } else {
                    prompt
                });
            }
        }
        field.set_sensitive(true);
        field.grab_focus();
        glib::ControlFlow::Continue
    });
    gtk::main();
}
