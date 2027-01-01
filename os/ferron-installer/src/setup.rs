use super::{LAYOUTS, Page, Welcome};
use cpui::{Align, Color, Style, Ui};

const AVATARS: [(&str, u32); 4] = [
    ("Ocean", 0x2467cb),
    ("Forest", 0x137654),
    ("Plum", 0x8851b8),
    ("Sunset", 0xbb4931),
];

#[derive(Default)]
struct Profile {
    name: String,
    avatar: usize,
}

#[derive(Default)]
struct Mail {
    email: String,
    incoming: String,
    outgoing: String,
}

fn host(value: &str) -> bool {
    value.len() <= 253
        && value.contains('.')
        && value.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

impl Mail {
    fn valid(&self) -> bool {
        self.email
            .trim()
            .split_once('@')
            .is_some_and(|(user, domain)| {
                !user.is_empty() && !user.chars().any(char::is_whitespace) && host(domain)
            })
            && [&self.incoming, &self.outgoing]
                .iter()
                .all(|s| s.trim().is_empty() || host(s.trim()))
    }

    fn summary(&self) -> String {
        if self.email.is_empty() {
            return "Skipped".into();
        }
        let mut value = self.email.trim().to_string();
        for (protocol, server) in [("IMAP", &self.incoming), ("SMTP", &self.outgoing)] {
            if !server.trim().is_empty() {
                value.push_str(&format!("\n{protocol} · {}", server.trim()));
            }
        }
        value
    }
}

#[derive(Default)]
pub(super) struct Setup {
    dark: bool,
    zones: Vec<(String, String)>,
    zone: String,
    profile: Profile,
    mail: Mail,
}

fn theme(ui: &mut Ui<'_>, dark: bool, selected: &mut bool, compact: bool) {
    let width = if compact { 142 } else { 180 };
    let (name, bg, line) = if dark {
        ("Dark", 0x202531, 0x434b5c)
    } else {
        ("Light", 0xffffff, 0xdce4f2)
    };
    ui.column().gap(8).items_center().children(|ui| {
        ui.container(
            Style::column()
                .w(width)
                .p(12)
                .rounded(14)
                .gap(6)
                .bg(Color::hex(if dark { 0x324268 } else { 0xb5d8fb }))
                .border(
                    2,
                    Color::hex(if *selected == dark {
                        0x1465db
                    } else {
                        0xe2e7ef
                    }),
                ),
        )
        .children(|ui| {
            ui.container(
                Style::column()
                    .w_fill()
                    .rounded(8)
                    .p(10)
                    .gap(6)
                    .bg(Color::hex(bg)),
            )
            .children(|ui| {
                for (w, color) in [(38, 0x397bf1), (80, line), (66, line)] {
                    ui.container(Style::row().w(w).h(6).rounded(3).bg(Color::hex(color)))
                        .children(|_| {});
                }
            });
            ui.container(Style::row().w(64).h(8).rounded(4).bg(Color::hex(bg)))
                .children(|_| {});
        });
        let button = ui.button(name).w(width);
        let button = if *selected == dark {
            button.primary()
        } else {
            button.outline()
        };
        if button.clicked() {
            *selected = dark;
        }
    });
}

impl Setup {
    fn time_zone(&mut self, ui: &mut Ui<'_>) {
        if self.zones.is_empty() {
            let data = std::fs::read_to_string("/usr/share/zoneinfo/zone.tab").unwrap_or_default();
            let mut zones: Vec<_> = data
                .lines()
                .filter(|l| !l.starts_with('#'))
                .filter_map(|l| l.split('\t').nth(2))
                .collect();
            zones.sort_unstable();
            zones.dedup();
            self.zone = "UTC".into();
            self.zones.push(("UTC".into(), "UTC".into()));
            self.zones.extend(
                zones
                    .into_iter()
                    .map(|z| (z.to_string(), z.replace('_', " "))),
            );
            if let Ok(path) = std::fs::canonicalize("/etc/localtime") {
                if let Ok(local) = path.strip_prefix("/usr/share/zoneinfo") {
                    if let Some((zone, _)) = self
                        .zones
                        .iter()
                        .find(|(z, _)| Some(z.as_str()) == local.to_str())
                    {
                        self.zone = zone.clone();
                    }
                }
            }
        }
        ui.combobox(&mut self.zone, &self.zones).w_fill();
        if self.zones.len() == 1 {
            ui.text("Time zone data unavailable. Using UTC.")
                .muted()
                .text_size(13);
        } else {
            ui.text(format!("Selected · {}", self.zone))
                .muted()
                .text_size(13);
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui<'_>, page: Page, compact: bool) -> Page {
        let (back, forward) = match page {
            Page::Appearance => (Page::Account, Page::Timezone),
            Page::Timezone => (Page::Appearance, Page::Profile),
            Page::Profile => (Page::Timezone, Page::Mail),
            Page::Mail => (Page::Profile, Page::Review),
            _ => return page,
        };
        let mut next = page;
        let optional = matches!(page, Page::Profile | Page::Mail);
        let mut valid = true;
        ui.key(page, |ui| {
            ui.container(panel(compact)).children(|ui| match page {
                Page::Appearance => {
                    ui.row().gap(14).children(|ui| {
                        theme(ui, false, &mut self.dark, compact);
                        theme(ui, true, &mut self.dark, compact);
                    });
                }
                Page::Timezone => self.time_zone(ui),
                Page::Profile => {
                    let initials: String = self
                        .profile
                        .name
                        .split_whitespace()
                        .take(2)
                        .filter_map(|w| w.chars().next())
                        .collect::<String>()
                        .to_uppercase();
                    ui.container(
                        Style::column()
                            .w(54)
                            .h(54)
                            .rounded(27)
                            .justify_center()
                            .bg(Color::hex(AVATARS[self.profile.avatar].1)),
                    )
                    .children(|ui| {
                        ui.text(if initials.is_empty() { "F" } else { &initials })
                            .w_fill()
                            .text_align(Align::Center)
                            .font_bold()
                            .text_size(18)
                            .text_color(Color::hex(0xffffff));
                    });
                    ui.text_input(&mut self.profile.name)
                        .placeholder("Display name")
                        .max_length(48)
                        .w_fill();
                    ui.select(
                        &mut self.profile.avatar,
                        &[(0, "Ocean"), (1, "Forest"), (2, "Plum"), (3, "Sunset")],
                    )
                    .w_fill();
                    valid = !self.profile.name.trim().is_empty();
                }
                Page::Mail => {
                    ui.text_input(&mut self.mail.email)
                        .placeholder("Email address")
                        .max_length(254)
                        .w_fill();
                    ui.text_input(&mut self.mail.incoming)
                        .placeholder("IMAP server (optional)")
                        .max_length(253)
                        .w_fill();
                    ui.text_input(&mut self.mail.outgoing)
                        .placeholder("SMTP server (optional)")
                        .max_length(253)
                        .w_fill();
                    valid = self.mail.valid();
                    let hint = if !valid && !self.mail.email.is_empty() {
                        "Check the address and server hostnames."
                    } else {
                        "No sign-in or mail connection is made."
                    };
                    ui.text(hint).muted().text_size(13);
                }
                _ => {}
            });
            ui.row().gap(8).children(|ui| {
                if ui.button("Back").outline().w(90).clicked() {
                    next = back;
                }
                if optional && ui.button("Skip").outline().w(86).clicked() {
                    if page == Page::Profile {
                        self.profile = Profile::default();
                    } else {
                        self.mail = Mail::default();
                    }
                    next = forward;
                }
                if ui
                    .button(if page == Page::Mail {
                        "Review"
                    } else {
                        "Continue"
                    })
                    .primary()
                    .w(126)
                    .disabled(!valid)
                    .clicked()
                {
                    next = forward;
                }
            });
        });
        next
    }
}

fn panel(compact: bool) -> Style {
    Style::column()
        .w(if compact { 362 } else { 456 })
        .p(if compact { 12 } else { 18 })
        .gap(10)
        .items_center()
        .rounded(18)
        .bg(Color::hex(0xf4f6fa))
        .border(1, Color::hex(0xe1e6ee))
}

impl Welcome {
    pub(super) fn review(&mut self, ui: &mut Ui<'_>, compact: bool) {
        let profile = &self.setup.profile;
        let nickname = if profile.name.is_empty() {
            "Skipped".to_string()
        } else {
            format!("{} · {}", profile.name.trim(), AVATARS[profile.avatar].0)
        };
        let keyboard = LAYOUTS
            .iter()
            .find(|(layout, _)| *layout == self.layout)
            .unwrap()
            .1;
        let rows = [
            ("Keyboard", keyboard.to_string(), Page::Keyboard),
            ("Wi-Fi", self.wifi.summary().to_string(), Page::Wifi),
            ("Disk plan", self.disk.summary(), Page::Disk),
            ("Account", self.account.summary(), Page::Account),
            (
                "Appearance",
                if self.setup.dark { "Dark" } else { "Light" }.to_string(),
                Page::Appearance,
            ),
            ("Time zone", self.setup.zone.clone(), Page::Timezone),
            ("Profile", nickname, Page::Profile),
            ("Mail", self.setup.mail.summary(), Page::Mail),
        ];
        ui.container(panel(compact)).children(|ui| {
            ui.scroll()
                .w_fill()
                .h(if compact { 192 } else { 306 })
                .gap(8)
                .children(|ui| {
                    for (index, (name, value, page)) in rows.into_iter().enumerate() {
                        if index > 0 {
                            ui.separator();
                        }
                        ui.key(name, |ui| {
                            ui.row().w_fill().gap(8).items_center().children(|ui| {
                                ui.column().w_fill().gap(3).children(|ui| {
                                    ui.text(name).text_size(12).muted();
                                    ui.text(value).w_fill().font_medium().text_size(14);
                                });
                                if ui.button("Edit").small().outline().clicked() {
                                    self.editing = true;
                                    self.page = page;
                                }
                            });
                        });
                    }
                });
        });
        if ui.button("Back").outline().w(112).clicked() {
            self.page = Page::Mail;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_mail_hosts_are_checked_locally() {
        let mut mail = Mail {
            email: "a@example.com".into(),
            ..Default::default()
        };
        assert!(mail.valid());
        mail.incoming = "https://example.com".into();
        assert!(!mail.valid());
        mail.incoming = "imap.example.com".into();
        assert!(mail.valid());
    }
}
