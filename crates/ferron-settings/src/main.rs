mod app_icons;
mod appearance;
mod blur;
mod credentials;
mod desktop_dock;
mod display;
mod gallery;
mod keybinds;
mod notifications;
mod sidebar;
mod sound;
mod users;

#[path = "../../ferron-themes/src/wallpaper.rs"]
mod wallpaper;

mod wifi;

use cpui::{App, Appearance, Color, Options, Style, Theme, Ui};
use sidebar::Page;

struct Settings {
    sound: sound::Sound,
    credentials: credentials::Credentials,
    page: Page,
    search: String,
    appearance: appearance::AppearanceSettings,
    desktop_dock: desktop_dock::DesktopDock,
    display: display::Display,
    gallery: gallery::Gallery,
    wifi: wifi::Wifi,
    keybinds: keybinds::Keybinds,
    bluetooth_enabled: bool,
    users: users::Users,
    animations: bool,
    notifications: notifications::Preferences,
    blur: blur::WindowBlur,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            page: Page::Wifi,
            sound: Default::default(),
            credentials: Default::default(),
            search: String::new(),
            appearance: Default::default(),
            display: Default::default(),
            gallery: Default::default(),
            wifi: Default::default(),
            keybinds: Default::default(),
            bluetooth_enabled: false,
            animations: true,
            notifications: Default::default(),
            desktop_dock: Default::default(),
            blur: Default::default(),
            users: Default::default(),
        }
    }
}

impl App for Settings {
    fn close_requested(&mut self, _: cpui::Window) -> bool {
        self.keybinds.leave();
        self.credentials.leave();
        true
    }
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.blur.install(ui);
        if cpui::raw_window_handle::HasWindowHandle::window_handle(ui).is_ok() {
            self.appearance.sync(ui);
        }
        let background = if ui.theme().is_dark() {
            Color::hex(0x000000).alpha(0.78)
        } else {
            Color::hex(0xffffff).alpha(0.85)
        };

        ui.container(Style::row().fill().gap(0)).children(|ui| {
            let old = self.page;

            sidebar::show(ui, &mut self.page, &mut self.search);

            if old != self.page {
                self.wifi.leave();
                self.credentials.leave();
                self.keybinds.leave();
            }

            ui.container(Style::column().fill().gap(0).bg(background))
                .children(|ui| {
                    ui.container(Style::row().w_fill().h(52).px(32).items_center())
                        .children(|ui| {
                            ui.heading(self.page.label()).text_size(17);
                            ui.spacer();
                            if self.page == Page::Wifi {
                                self.wifi.header(ui);
                            }
                        });
                    ui.separator();
                    ui.key(self.page.label(), |ui| {
                        ui.scroll()
                            .fill()
                            .px(32)
                            .py(20)
                            .gap(16)
                            .children(|ui| self.content(ui));
                    });
                });
        });
    }
}

impl Settings {
    fn content(&mut self, ui: &mut Ui<'_>) {
        match self.page {
            Page::Users => {
                self.users.show(ui);
            }

            Page::Credentials => {
                self.credentials.show(ui);
            }

            Page::Wifi => {
                self.wifi.show(ui);
            }

            Page::Display => {
                self.display.show(ui);
            }

            Page::Wallpaper => {
                self.gallery.show(ui, &mut self.page);
            }

            Page::Appearance => {
                self.appearance.show(ui);
                ui.separator();
                ui.switch(&mut self.animations, "Animations");
            }

            Page::Bluetooth => {
                ui.switch(&mut self.bluetooth_enabled, "Bluetooth");
            }

            Page::Notifications => {
                self.notifications.show(ui);
            }

            Page::KeyboardShortcuts => {
                self.keybinds.show(ui);
            }
            Page::DesktopDock => {
                self.desktop_dock.show(ui);
            }
            Page::About => {
                ui.heading("Ferron Desktop");
                ui.text("Native Wayland desktop").muted();
                ui.text("Built with Rust and CPUI");
            }

            Page::Sound => self.sound.show(ui),
            Page::Ethernet | Page::Power => {
                ui.text("Settings coming soon").muted();
            }
        }
    }
}

fn main() -> Result<(), cpui::Error> {
    let tune = |theme: Theme| {
        theme
            .with_accent(Color::hex(0x3478f6))
            .with_radius(10.)
            .with_font_size(14.)
    };
    let options = Options::new("Ferron Settings")
        .app_id("ferron-settings-cpui")
        .size(920, 640)
        .min_size(680, 440)
        .transparent(true)
        .themes(tune(Theme::light()), tune(Theme::dark()))
        .appearance(Appearance::System);
    let page = match std::env::args().nth(1).as_deref() {
        Some("--notifications") => Page::Notifications,
        Some("--credentials") => Page::Credentials,
        Some("--wallpaper") => Page::Wallpaper,
        Some("--display") => Page::Display,
        Some("--appearance") => Page::Appearance,
        Some("--users" | "--accounts") => Page::Users,
        Some("--keybinds" | "--keyboard-shortcuts") => Page::KeyboardShortcuts,
        Some("--desktop-dock" | "--dock" | "--menubar") => Page::DesktopDock,
        _ => Page::Wifi,
    };
    cpui::run(
        options,
        Settings {
            page,
            ..Settings::default()
        },
    )
}

// cargo build --release --manifest-path crates/ferron-settings/Cargo.toml && install -Dm755 crates/ferron-settings/target/release/ferron-settings ~/.local/bin/ferron-settings && ln -sfn ferron-settings ~/.local/bin/ferron-settings-cpui