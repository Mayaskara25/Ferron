//! Welcome preview only. No installer backend or privileges are needed.
mod artwork;

use cpui::{Align, App, Appearance, Bitmap, Color, IconName, Options, Sizing, Style, Theme, Ui};

struct Copy {
    welcome: &'static str,
    subtitle: &'static str,
    install: &'static str,
    live: &'static str,
    preview: &'static str,
    install_note: &'static str,
    live_note: &'static str,
    back: &'static str,
}

const LANGUAGES: &[(usize, &str)] = &[
    (0, "English"),
    (1, "Español"),
    (2, "Français"),
    (3, "Deutsch"),
];
const TEXT: [Copy; 4] = [
    Copy {
        welcome: "Welcome to Ferron OS",
        subtitle: "Try Ferron without installing, or set it up on this computer.",
        install: "Install Ferron OS",
        live: "Try Ferron OS",
        preview: "Welcome preview",
        install_note: "This preview only shows the welcome screen. Installation is unavailable and your disks remain unchanged.",
        live_note: "The live desktop isn’t included in this preview. You can change the language and explore the welcome screen.",
        back: "Back",
    },
    Copy {
        welcome: "Te damos la bienvenida a Ferron OS",
        subtitle: "Prueba Ferron o instálalo en tu equipo.",
        install: "Instalar Ferron OS",
        live: "Probar Ferron OS",
        preview: "Vista previa",
        install_note: "Esta vista previa solo muestra la bienvenida. La instalación no está disponible. Tus discos no se modificarán.",
        live_note: "El escritorio en vivo no está incluido. Puedes cambiar el idioma de la pantalla de bienvenida.",
        back: "Volver",
    },
    Copy {
        welcome: "Bienvenue dans Ferron OS",
        subtitle: "Essayez Ferron ou installez-le sur votre ordinateur.",
        install: "Installer Ferron OS",
        live: "Essayer Ferron OS",
        preview: "Aperçu",
        install_note: "Cet aperçu présente uniquement l’accueil. L’installation est indisponible. Vos disques restent inchangés.",
        live_note: "Le bureau en direct n’est pas inclus. Vous pouvez changer la langue de l’écran d’accueil.",
        back: "Retour",
    },
    Copy {
        welcome: "Willkommen bei Ferron OS",
        subtitle: "Ferron ausprobieren oder auf diesem Computer installieren.",
        install: "Ferron OS installieren",
        live: "Ferron OS testen",
        preview: "Vorschau",
        install_note: "Diese Vorschau zeigt nur den Startbildschirm. Eine Installation ist nicht möglich. Ihre Laufwerke bleiben unverändert.",
        live_note: "Der Live-Desktop ist in dieser Vorschau nicht enthalten. Sie können die Sprache des Startbildschirms ändern.",
        back: "Zurück",
    },
];

struct Welcome {
    language: usize,
    background: Bitmap,
    logo: Bitmap,
    install: bool,
}

impl App for Welcome {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (width, height) = ui.window_size();
        let compact = height < 560. || width < 720.;
        let copy = &TEXT[self.language];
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
                        .p(if compact { 16 } else { 32 })
                        .items_center(),
                )
                .children(|ui| {
                    ui.row().items_center().gap(9).w_fill().children(|ui| {
                        ui.icon(IconName::Globe)
                            .size(17)
                            .text_color(Color::hex(0xd8e3ff));
                        ui.select(&mut self.language, LANGUAGES).w(128);
                        ui.spacer();
                        ui.container(
                            Style::row()
                                .rounded(20)
                                .px(13)
                                .py(6)
                                .bg(Color::hex(0xffffff).alpha(0.08))
                                .border(1, Color::hex(0xffffff).alpha(0.15)),
                        )
                        .children(|ui| {
                            ui.text(copy.preview)
                                .font_medium()
                                .text_size(12)
                                .text_color(Color::hex(0xe1eaff));
                        });
                    });
                    ui.spacer();
                    let side = if compact { 72 } else { 104 };
                    ui.image(&self.logo).size(side, side).alt("Ferron");
                    ui.column()
                        .items_center()
                        .w_fill()
                        .gap(10)
                        .py(if compact { 18 } else { 28 })
                        .children(|ui| {
                            let font = if compact {
                                28
                            } else if self.language == 1 {
                                36
                            } else {
                                44
                            };
                            ui.text(copy.welcome)
                                .w_fill()
                                .text_align(Align::Center)
                                .font_bold()
                                .text_size(font)
                                .text_color(Color::hex(0xffffff));
                            ui.text(copy.subtitle)
                                .w_fill()
                                .text_align(Align::Center)
                                .text_size(if compact { 14 } else { 16 })
                                .text_color(Color::hex(0xc5d2ed));
                        });
                    let buttons = if width < 470. {
                        Style::column()
                    } else {
                        Style::row()
                    };
                    ui.container(buttons.gap(12).items_center()).children(|ui| {
                        if ui
                            .button(copy.live)
                            .icon(IconName::Monitor)
                            .large()
                            .outline()
                            .w(194)
                            .clicked()
                        {
                            self.install = false;
                            ui.open_dialog("preview");
                        }
                        if ui
                            .button(copy.install)
                            .icon(IconName::HardDrive)
                            .large()
                            .primary()
                            .w(194)
                            .clicked()
                        {
                            self.install = true;
                            ui.open_dialog("preview");
                        }
                    });
                    ui.spacer();
                    ui.text(concat!("Ferron OS   ·   ", env!("CARGO_PKG_VERSION")))
                        .text_size(12)
                        .text_color(Color::hex(0xe1e6fa));
                });
            });
        ui.dialog("preview")
            .title(if self.install {
                copy.install
            } else {
                copy.live
            })
            .children(|ui| {
                ui.text(if self.install {
                    copy.install_note
                } else {
                    copy.live_note
                })
                .w_fill();
                ui.row().w_fill().children(|ui| {
                    ui.spacer();
                    if ui.button(copy.back).primary().clicked() {
                        ui.close_dialog("preview");
                    }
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
            language: 0,
            install: false,
            logo: artwork::logo(),
            background: artwork::background(),
        },
    )
}
