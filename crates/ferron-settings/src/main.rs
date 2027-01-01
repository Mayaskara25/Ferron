#[path = "../../../os/ferron-ai/src/config.rs"]
mod ai_config;
mod ai;
mod ai_voice;
#[path = "../../../os/ferron-ai/src/voice_config.rs"]
mod voice_config;
#[path = "../../ferron-shell/src/agent_config.rs"]
mod agent_config;
#[path = "../../ferron-shell/src/dynamic_island.rs"]
mod dynamic_island;
#[path="../../ferron-shell/src/extension.rs"]
mod extension;
mod market;
mod about;
mod app_icons;
mod appearance;
mod bluetooth;
mod blur;
mod credentials;
mod compositor_config;
mod pointer;
mod desktop_dock;
mod topbar;
mod display;
mod ethernet;
mod gallery;
mod extension_settings;
mod general;
mod keybinds;
mod notifications;
mod power;
mod sidebar;
mod sound;
mod stasis_config;
mod users;
mod widgets;

#[path = "../../ferron-themes/src/wallpaper.rs"]
mod wallpaper;

mod wifi;

use cpui::{App, Appearance, Color, Options, Style, Theme, Ui};
use sidebar::Page;

struct Settings {
    ai: Option<ai::Ai>,
    about: Option<about::About>,
    general: Option<general::General>,
    sound: sound::Sound,
    credentials: credentials::Credentials,
    page: Page,
    search: String,
    appearance: appearance::AppearanceSettings,
    widgets: widgets::Gallery,
    market: market::Market,
    topbar: topbar::TopBar,
    desktop_dock: desktop_dock::DesktopDock,
    display: display::Display,
    gallery: gallery::Gallery,
    wifi: wifi::Wifi,
    ethernet: ethernet::Ethernet,
    bluetooth: bluetooth::Bluetooth,
    power: power::Power,
    pointer: Option<pointer::Pointer>,
    keybinds: keybinds::Keybinds,
    users: users::Users,
    animations: bool,
    notifications: notifications::Preferences,
    blur: blur::WindowBlur,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            about: None,
            ai: None,
            general: None,
            page: Page::Wifi,
            sound: Default::default(),
            credentials: Default::default(),
            search: String::new(),
            appearance: Default::default(),
            display: Default::default(),
            gallery: Default::default(),
            wifi: Default::default(),
            ethernet: Default::default(),
            bluetooth: Default::default(),
            power: Default::default(),
            pointer: None,
            keybinds: Default::default(),
            animations: true,
            notifications: Default::default(),
            widgets: Default::default(),
            market: Default::default(),
            topbar: Default::default(),
            desktop_dock: Default::default(),
            blur: Default::default(),
            users: Default::default(),
        }
    }
}

impl App for Settings {
    fn close_requested(&mut self, _: cpui::Window) -> bool {
        self.wifi.leave();
        self.bluetooth.shutdown();
        self.ethernet.leave();
        self.power.leave();
        self.keybinds.leave();
        self.credentials.leave();
        true
    }
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.blur.install(ui);
        self.market.refresh(ui);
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
                match old {
                    Page::About => self.about = None,
                    Page::Ai => self.ai = None,
                    Page::General => self.general = None,
                    Page::Wifi => self.wifi.leave(),
                    Page::Bluetooth => self.bluetooth.leave(),
                    Page::Ethernet => self.ethernet.leave(),
                    Page::Power => self.power.leave(),
                    Page::Sound => self.sound.leave(),
                    Page::Credentials => self.credentials.leave(),
                    Page::Pointer => self.pointer = None,
                    Page::KeyboardShortcuts => self.keybinds.leave(),
                    _ => {}
                }
                if self.page == Page::Display {
                    self.display.reload();
                } else if self.page == Page::Power {
                    self.power.reload_stasis();
                }
            }

            ui.container(Style::column().fill().gap(0).bg(background))
                .children(|ui| {
                    ui.container(Style::row().w_fill().h(52).px(32).items_center())
                        .children(|ui| {
                            ui.heading(self.page.label()).text_size(17);
                            ui.spacer();
                            match self.page {
                                Page::Wifi => self.wifi.header(ui),
                                Page::Bluetooth => self.bluetooth.header(ui),
                                Page::Ethernet => self.ethernet.header(ui),
                                Page::Power => self.power.header(ui),
                                _ => {}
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
                self.bluetooth.show(ui);
            }

            Page::Ethernet => {
                self.ethernet.show(ui);
            }

            Page::Power => {
                self.power.show(ui);
            }

            Page::Notifications => {
                self.notifications.show(ui);
            }

            Page::Pointer => self.pointer.get_or_insert_with(pointer::Pointer::load).show(ui),
            Page::KeyboardShortcuts => {
                self.keybinds.show(ui);
            }
            Page::TopBar => self.topbar.show(ui, &mut self.market),
            Page::Ai => self.ai.get_or_insert_with(ai::Ai::load).show(ui),
            Page::Widgets => self.widgets.show(ui, &mut self.market),
            Page::DesktopDock => {
                self.desktop_dock.show(ui);
            }
            Page::General => {
                let general = self.general.get_or_insert_with(general::General::load);
                if let Some(next) = general.show(ui) {
                    self.general = None;
                    self.page = next;
                    ui.request_repaint();
                }
            }
            Page::About => self.about.get_or_insert_with(about::About::load).show(ui),
            Page::Sound => self.sound.show(ui),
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
        Some("--about") => Page::About,
        Some("--general") => Page::General,
        Some("--wifi") => Page::Wifi,
        Some("--bluetooth") => Page::Bluetooth,
        Some("--ethernet" | "--network") => Page::Ethernet,
        Some("--power" | "--battery") => Page::Power,
        Some("--notifications") => Page::Notifications,
        Some("--credentials") => Page::Credentials,
        Some("--wallpaper") => Page::Wallpaper,
        Some("--display") => Page::Display,
        Some("--sound" | "--audio") => Page::Sound,
        Some("--appearance") => Page::Appearance,
        Some("--users" | "--accounts") => Page::Users,
        Some("--mouse" | "--trackpad" | "--touchpad" | "--pointer") => Page::Pointer,
        Some("--keybinds" | "--keyboard-shortcuts") => Page::KeyboardShortcuts,
        Some("--desktop-dock" | "--dock") => Page::DesktopDock,
        Some("--topbar" | "--menubar") => Page::TopBar,
        Some("--ai") if ai::visible() => Page::Ai,
        Some("--widgets" | "--plugins") => Page::Widgets,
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