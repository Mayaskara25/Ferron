//! Welcome preview only. No installer backend or privileges are needed.
mod account;
mod artwork;
mod disk;
mod setup;
mod wifi;

use cpui::{Align, App, Appearance, Bitmap, Color, Options, Style, Theme, Ui};

#[derive(Clone, Copy, PartialEq)]
enum Layout {
    Us,
    Uk,
    Dvorak,
    Colemak,
}

const LAYOUTS: &[(Layout, &str)] = &[
    (Layout::Us, "English (US)"),
    (Layout::Uk, "English (UK)"),
    (Layout::Dvorak, "English (US, Dvorak)"),
    (Layout::Colemak, "English (US, Colemak)"),
];

impl Layout {
    fn rows(self) -> [&'static str; 3] {
        match self {
            Self::Us => ["QWERTYUIOP[]\\", "ASDFGHJKL;'", "ZXCVBNM,./"],
            Self::Uk => ["QWERTYUIOP[]", "ASDFGHJKL;'#", "\\ZXCVBNM,./"],
            Self::Dvorak => ["',.PYFGCRL/=\\", "AOEUIDHTNS-", ";QJKXBMWVZ"],
            Self::Colemak => ["QWFPGJLUY;[]\\", "ARSTDHNEIO'", "ZXCVBKM,./"],
        }
    }
}

#[derive(Clone, Copy, PartialEq, PartialOrd, Hash)]
enum Page {
    Welcome,
    Keyboard,
    Wifi,
    Disk,
    Account,
    Appearance,
    Timezone,
    Profile,
    Mail,
    Review,
}

struct Welcome {
    page: Page,
    editing: bool,
    wifi: wifi::Wifi,
    disk: disk::Disks,
    account: account::Account,
    setup: setup::Setup,
    layout: Layout,
    background: Bitmap,
    logo: Bitmap,
}

impl Welcome {
    fn keyboard(&mut self, ui: &mut Ui<'_>, compact: bool) {
        ui.select(&mut self.layout, LAYOUTS).large().w(320);
        let key = if compact { 24 } else { 34 };
        ui.container(
            Style::column()
                .items_center()
                .gap(5)
                .p(12)
                .rounded(16)
                .bg(Color::hex(0xeff2f7))
                .border(1, Color::hex(0xdfe4ed)),
        )
        .children(|ui| {
            for row in self.layout.rows() {
                ui.row().gap(5).children(|ui| {
                    for letter in row.chars() {
                        let home = matches!(letter, 'F' | 'J')
                            && matches!(self.layout, Layout::Us | Layout::Uk);
                        ui.container(
                            Style::column()
                                .w(key)
                                .py(if compact { 4 } else { 8 })
                                .rounded(6)
                                .bg(if home {
                                    Color::hex(0xcddfff)
                                } else {
                                    Color::hex(0xffffff)
                                }),
                        )
                        .children(|ui| {
                            ui.text(letter.to_string())
                                .w_fill()
                                .text_align(Align::Center)
                                .text_size(13)
                                .text_color(Color::hex(0x253044));
                        });
                    }
                });
            }
        });
        ui.row().gap(12).children(|ui| {
            if ui.button("Back").outline().w(120).clicked() {
                self.page = Page::Welcome;
            }
            if ui.button("Continue").primary().w(140).clicked() {
                self.page = Page::Wifi;
                if !self.editing {
                    self.wifi.scan();
                }
            }
        });
    }
}

impl App for Welcome {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (width, height) = ui.window_size();
        let side = (width.min(height) - 32.).clamp(388., 576.);
        let compact = side < 560.;
        let (w, h) = self.background.size();
        let scale = (width / w as f32).max(height / h as f32);
        let (bw, bh) = (w as f32 * scale, h as f32 * scale);
        ui.container(Style::column().w_fill().h_fill().overflow_hidden())
            .children(|ui| {
                ui.container(
                    Style::column()
                        .absolute()
                        .left((width - bw) / 2.)
                        .top((height - bh) / 2.)
                        .w(bw)
                        .h(bh),
                )
                .children(|ui| {
                    ui.image(&self.background).size(bw, bh).alt("");
                });
                ui.container(
                    Style::column()
                        .absolute()
                        .inset(0)
                        .items_center()
                        .justify_center()
                        .bg(Color::hex(0x10172a).alpha(0.22)),
                )
                .children(|ui| {
                    ui.container(
                        Style::column()
                            .w(side)
                            .h(side)
                            .items_center()
                            .justify_center()
                            .gap(if compact { 12 } else { 22 })
                            .rounded(if compact { 22 } else { 32 })
                            .bg(Color::hex(0xffffff))
                            .shadow(38, 12, Color::hex(0x0a1020).alpha(0.24)),
                    )
                    .children(|ui| {
                        let welcome = matches!(self.page, Page::Welcome);
                        if welcome {
                            let size = if compact { 76 } else { 108 };
                            ui.image(&self.logo)
                                .size(size, size * 15 / 16)
                                .alt("Ferron");
                        }
                        let (title, subtitle) = match self.page {
                            Page::Welcome => (
                                "Welcome to Ferron OS",
                                "Personalize your Ferron OS preview.",
                            ),
                            Page::Keyboard => (
                                "Keyboard layout",
                                "Choose the layout that matches your keyboard.",
                            ),
                            Page::Wifi => ("Wi-Fi", "Connect to a network or continue offline."),
                            Page::Disk => (
                                "Disk configuration",
                                "Preview only. No changes will be written.",
                            ),
                            Page::Account => {
                                ("Create account", "Preview only. Use a test password.")
                            }
                            Page::Appearance => ("Appearance", "Choose a look for your desktop."),
                            Page::Timezone => ("Time zone", "Search by city or region."),
                            Page::Profile => {
                                ("Profile", "Optional · Choose a display name and avatar.")
                            }
                            Page::Mail => ("Mail", "Optional · Preview your email settings."),
                            Page::Review => (
                                "Review your setup",
                                "Preview only. Nothing will be installed.",
                            ),
                        };
                        ui.column().items_center().gap(8).w_fill().children(|ui| {
                            ui.text(title)
                                .w_fill()
                                .text_align(Align::Center)
                                .font_bold()
                                .text_size(if compact { 28 } else { 36 })
                                .text_color(Color::hex(0x151923));
                            ui.text(subtitle)
                                .w_fill()
                                .text_align(Align::Center)
                                .text_size(if compact { 14 } else { 16 })
                                .text_color(Color::hex(0x606a7d));
                        });
                        let previous = self.page;
                        match self.page {
                            Page::Welcome => {
                                if ui
                                    .button("Install Ferron OS")
                                    .large()
                                    .primary()
                                    .w(220)
                                    .clicked()
                                {
                                    self.page = Page::Keyboard;
                                }
                            }
                            Page::Keyboard => self.keyboard(ui, compact),
                            Page::Wifi => {
                                if let Some(next) = self.wifi.show(ui, compact) {
                                    if matches!(next, Page::Disk)
                                        && !self.editing
                                        && !self.disk.scanned()
                                    {
                                        self.disk.scan();
                                    }
                                    self.page = next;
                                }
                            }
                            Page::Disk => {
                                if let Some(next) = self.disk.show(ui, compact) {
                                    self.page = next;
                                }
                            }
                            Page::Account => {
                                if let Some(next) = self.account.show(ui, compact) {
                                    self.page = next;
                                }
                            }
                            Page::Review => self.review(ui, compact),
                            page => self.page = self.setup.show(ui, page, compact),
                        }
                        // Continue from a review edit goes straight back to the summary.
                        // Back resumes the normal ordered wizard, including validation.
                        if self.editing && previous != Page::Review && previous != self.page {
                            if self.page > previous {
                                self.page = Page::Review;
                            }
                            self.editing = false;
                        }
                    });
                });
            });
    }
}

fn main() -> Result<(), cpui::Error> {
    let fullscreen = std::env::args().any(|arg| arg == "--fullscreen");
    let options = Options::new("Ferron OS")
        .app_id("ferron-installer")
        .size(1080, 680)
        .min_size(460, 420)
        .fullscreen(fullscreen)
        .decorations(!fullscreen)
        .theme(
            Theme::light()
                .with_radius(12.)
                .with_font_size(14.)
                .with_accent(Color::hex(0x1365dd)),
        )
        .appearance(Appearance::Light);
    cpui::run(
        options,
        Welcome {
            page: Page::Welcome,
            editing: false,
            wifi: wifi::Wifi::default(),
            disk: disk::Disks::default(),
            account: account::Account::default(),
            setup: setup::Setup::default(),
            layout: Layout::Us,
            logo: artwork::logo(),
            background: artwork::background(),
        },
    )
}
