//! Welcome preview only. No installer backend or privileges are needed.
mod artwork;

use cpui::{Align, App, Appearance, Bitmap, Color, IconName, Options, Sizing, Style, Theme, Ui};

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

enum Page {
    Welcome,
    Keyboard,
}

struct Welcome {
    page: Page,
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
                .bg(Color::hex(0x080d21).alpha(0.76))
                .border(1, Color::hex(0xffffff).alpha(0.14)),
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
                                    Color::hex(0x3156a3)
                                } else {
                                    Color::hex(0x28324a)
                                }),
                        )
                        .children(|ui| {
                            ui.text(letter.to_string())
                                .w_fill()
                                .text_align(Align::Center)
                                .text_size(13)
                                .text_color(Color::hex(0xf3f6ff));
                        });
                    }
                });
            }
        });
        if ui.button("Back").outline().w(120).clicked() {
            self.page = Page::Welcome;
        }
    }
}

impl App for Welcome {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (width, height) = ui.window_size();
        let compact = height < 560. || width < 720.;

        ui.container(Style::column().w_fill().h_fill().bg(Color::hex(0x080b18)))
            .children(|ui| {
                ui.container(Style::column().absolute().inset(0))
                    .children(|ui| {
                        ui.image(&self.background)
                            .size(Sizing::Percent(1.), Sizing::Percent(1.))
                            .alt("");
                    });
                ui.container(
                    Style::column()
                        .absolute()
                        .inset(0)
                        .items_center()
                        .p(if compact { 16 } else { 32 })
                        .gap(if compact { 12 } else { 22 }),
                )
                .children(|ui| {
                    ui.spacer();
                    let welcome = matches!(self.page, Page::Welcome);
                    if welcome {
                        let side = if compact { 72 } else { 104 };
                        ui.image(&self.logo).size(side, side).alt("Ferron");
                    }
                    ui.text(if welcome {
                        "Welcome to Ferron OS"
                    } else {
                        "Keyboard layout"
                    })
                    .w_fill()
                    .text_align(Align::Center)
                    .font_bold()
                    .text_size(if compact { 28 } else { 44 })
                    .text_color(Color::hex(0xffffff));
                    if welcome {
                        if ui
                            .button("Install Ferron OS")
                            .icon(IconName::HardDrive)
                            .large()
                            .primary()
                            .w(220)
                            .clicked()
                        {
                            self.page = Page::Keyboard;
                        }
                    } else {
                        self.keyboard(ui, compact);
                    }
                    ui.spacer();
                    ui.text(concat!("Ferron OS   ·   ", env!("CARGO_PKG_VERSION")))
                        .text_size(12)
                        .text_color(Color::hex(0xe1e6fa));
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
            Theme::dark()
                .with_radius(12.)
                .with_font_size(14.)
                .with_accent(Color::hex(0x387afa)),
        )
        .appearance(Appearance::Dark);
    cpui::run(
        options,
        Welcome {
            page: Page::Welcome,
            layout: Layout::Us,
            logo: artwork::logo(),
            background: artwork::background(),
        },
    )
}
