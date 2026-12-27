#[path = "../blur.rs"]
mod blur;
use cpui::{App, Appearance, Color, IconName, Options, Style, Ui};
use std::{
    io::Write,
    os::{fd::AsFd, unix::net::UnixStream},
};
use zeroize::Zeroizing;

struct Unlock {
    blur: blur::WindowBlur,
    label: String,
    retry: bool,
    password: Zeroizing<String>,
    reply: Option<UnixStream>,
}

impl App for Unlock {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.blur.install(ui);
        let background = if ui.theme().is_dark() {
            Color::hex(0).alpha(0.76)
        } else {
            Color::hex(0xffffff).alpha(0.88)
        };
        ui.container(
            Style::column()
                .fill()
                .p(24)
                .gap(12)
                .items_center()
                .rounded(22)
                .bg(background),
        )
        .children(|ui| {
            ui.icon(IconName::Lock).size(32);
            ui.heading(format!("Unlock “{}”", self.label)).text_size(19);
            ui.text(if self.retry {
                "Incorrect password. Try again."
            } else {
                "An app needs access to this keyring."
            })
            .muted();
            let submit = ui
                .text_input(&mut self.password)
                .password()
                .placeholder("Keyring password")
                .autofocus()
                .w_fill()
                .submitted();
            ui.spacer();
            ui.container(Style::row().w_fill().gap(12)).children(|ui| {
                if ui.button("Cancel").outline().w_fill().clicked() {
                    ui.close_window();
                    return;
                }
                let clicked = ui
                    .button("Unlock")
                    .disabled(self.password.is_empty())
                    .w_fill()
                    .clicked();
                if (submit || clicked) && !self.password.is_empty() {
                    if let Some(mut reply) = self.reply.take() {
                        if reply.write_all(self.password.as_bytes()).is_err() {
                            std::process::exit(1);
                        }
                    }
                    ui.close_window();
                }
            });
        });
    }
}

fn main() -> Result<(), cpui::Error> {
    let mut args = std::env::args().skip(1);
    let label = args.next().unwrap_or_else(|| "Login".into());
    let retry = args.next().as_deref() == Some("--retry");
    // Only send a response through the daemon's inherited socket, never stdout.
    let reply = std::io::stdin()
        .as_fd()
        .try_clone_to_owned()
        .ok()
        .map(UnixStream::from)
        .filter(|s| s.peer_addr().is_ok());
    cpui::run(
        Options::new("Unlock Keyring")
            .app_id("ferron-keyring")
            .appearance(Appearance::System)
            .size(392, 268)
            .centered()
            .always_on_top(true)
            .resizable(false)
            .decorations(false)
            .transparent(true),
        Unlock {
            blur: Default::default(),
            label: label.chars().filter(|c| !c.is_control()).take(24).collect(),
            retry,
            password: Default::default(),
            reply,
        },
    )
}
