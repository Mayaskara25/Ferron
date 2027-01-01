use cpui::{Color, CursorIcon, Font, IconName, Key, Rect, Style, Ui};

pub const WIDTH: i32 = 212;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Ai,
    Users,
    Credentials,
    Appearance,
    DesktopDock,
    TopBar,
    Widgets,
    Wallpaper,
    Display,
    Wifi,
    Ethernet,
    Bluetooth,
    Sound,
    Power,
    Notifications,
    Pointer,
    KeyboardShortcuts,
    General,
    About,
}

const PAGES: &[(Page, &str, IconName, u32)] = &[
    (Page::Wifi, "Wi-Fi", IconName::Wifi, 0x199df0),
    (Page::Bluetooth, "Bluetooth", IconName::Bluetooth, 0x368bee),
    (Page::Ethernet, "Network", IconName::Globe, 0x3478f6),
    (Page::Power, "Battery", IconName::Battery, 0x48c45c),
    (Page::General, "General", IconName::Settings, 0x858991),
    (Page::About, "About", IconName::Info, 0x3478f6),
    (Page::Users, "Users & Accounts", IconName::User, 0x858991),
    (Page::Credentials, "Passwords", IconName::Lock, 0x3478f6),
    (Page::Ai, "Ferron AI", IconName::Cpu, 0x7765dc),
    (Page::Appearance, "Appearance", IconName::Palette, 0x555abb),
    (
        Page::DesktopDock,
        "Desktop & Dock",
        IconName::Monitor,
        0x6865d9,
    ),
    (Page::TopBar, "Top Bar", IconName::GripVertical, 0x536be0),
    (Page::Widgets, "Widgets", IconName::Calendar, 0x9660cc),
    (Page::Display, "Displays", IconName::Monitor, 0x3a9bdd),
    (Page::Wallpaper, "Wallpaper", IconName::Image, 0x4285ee),
    (
        Page::Notifications,
        "Notifications",
        IconName::Bell,
        0xe05556,
    ),
    (
        Page::KeyboardShortcuts,
        "Keyboard Shortcuts",
        IconName::Keyboard,
        0x6865d9,
    ),
    (Page::Pointer, "Mouse & Trackpad", IconName::Mouse, 0x858991),
    (Page::Sound, "Sound", IconName::VolumeHigh, 0xee6269),
];

impl Page {
    pub fn label(self) -> &'static str {
        PAGES.iter().find(|p| p.0 == self).unwrap().1
    }
}

fn normalize(text: &str) -> String {
    text.to_lowercase().replace([' ', '-'], "")
}

fn matches_search(page: Page, label: &str, query: &str) -> bool {
    if query.is_empty() || normalize(label).contains(query) {
        return true;
    }

    let aliases: &[&str] = match page {
        Page::Ai => &["aether", "reasoning", "llama.cpp", "gguf", "api", "models"],
        Page::Users => &[
            "user",
            "account",
            "profile",
            "avatar",
            "profilephoto",
            "profileimage",
            "fingerprint",
            "biometric",
            "authentication",
            "login",
            "changepassword",
        ],

        Page::Credentials => &[
            "passwordmanager",
            "savedpasswords",
            "credentials",
            "keyring",
            "secrets",
        ],

        Page::Sound => &["audio", "volume", "speaker", "microphone", "input", "output", "balance", "mixer", "mute", "headphones"],
        Page::Display => &["aiagentmode", "lid", "stasis", "monitor", "resolution", "brightness", "mirror", "rotation", "scale", "refresh rate", "arrange"],

        Page::Bluetooth => &[
            "bluetooth",
            "wireless",
            "headphones",
            "earbuds",
            "speaker",
            "audio",
            "pair",
            "pairing",
            "devices",
        ],

        Page::Ethernet => &[
            "ethernet",
            "network",
            "wired",
            "lan",
            "cable",
            "ip",
            "ipv4",
            "dhcp",
            "dns",
            "static",
        ],

        Page::Power => &[
            "power",
            "battery",
            "energy",
            "sleep",
            "suspend",
            "lid",
            "performance",
            "balanced",
            "powersaver",
            "charging",
            "stasis",
        ],

        Page::Pointer => &[
            "touchpad", "pointer", "cursor", "tracking speed", "acceleration", "scroll",
            "natural scrolling", "tap to click", "left handed", "drag", "typing",
        ],
        Page::KeyboardShortcuts => &[
            "keybinds",
            "keybindings",
            "shortcuts",
            "hotkeys",
            "keyboard",
        ],

        Page::General => &[
            "storage", "disk", "loginitems", "startup", "autostart", "language",
            "region", "locale", "date", "time", "timezone", "browser", "defaults",
        ],
        Page::Appearance => &[
            "appearance",
            "theme",
            "dark",
            "light",
            "colorscheme",
            "blur",
            "transparency",
            "translucent",
            "opacity",
            "corners",
            "rounded",
            "gaps",
            "shadow",
            "focusring",
            "center",
            "terminal",
            "animations",
            "preset",
        ],
        Page::About => &[
            "about", "system", "information", "devicename", "model", "hardware",
            "software", "storage", "disk", "memory", "ram", "processor", "cpu", "kernel", "version", "os",
        ],

        Page::TopBar => &["topbar","menubar","panel","systemtray","statusbar","clock","icons","extensions","addons","appmenu","appname","ferron","window"],
        Page::Widgets => &["calendar","desktopwidgets","plugins","extensions","marketplace"],
        Page::DesktopDock => &[
            "desktop",
            "dock",
            "taskbar",
            "globalmenu",
            "autohide",
            "size",
            "resize",
            "scale",
            "workspace",
            "hotcorners",
        ],
        _ => &[],
    };

    aliases.iter().any(|alias| alias.contains(query))
}

pub fn show(ui: &mut Ui<'_>, page: &mut Page, search: &mut String) {
    let theme = ui.theme();

    let tint = if theme.is_dark() {
        Color::hex(0x000000).alpha(0.55)
    } else {
        Color::hex(0xffffff).alpha(0.66)
    };

    ui.container(Style::column().w(WIDTH - 1).h_fill().gap(0).bg(tint))
        .children(|ui| {
            // Search bar
            ui.container(Style::row().w_fill().h(52).px(8).items_center())
                .children(|ui| {
                    ui.text_input(search)
                        .icon(IconName::Search)
                        .placeholder("Search")
                        .w_fill();
                });

            // Sidebar pages
            ui.scroll().fill().px(8).gap(3).children(|ui| {
                let query = normalize(search);
                let mut found = false;

                for &(id, label, icon, color) in PAGES {
                    if id == Page::Ai && !crate::ai::visible() { continue; }
                    if !matches_search(id, label, &query) {
                        continue;
                    }

                    found = true;

                    if query.is_empty() && matches!(id, Page::General | Page::Notifications) {
                        ui.container(Style::column().h(12)).children(|_| {});
                    }

                    ui.key(label, |ui| {
                        let active = *page == id;

                        let response = ui
                            .canvas(WIDTH - 17, 34)
                            .focusable()
                            .keys(&[Key::Enter, Key::Space])
                            .aria_label(label)
                            .paint(|p| {
                                let state = p.response();

                                let background = if active {
                                    theme.accent.alpha(0.38)
                                } else if state.hovered() || state.focused() {
                                    theme.foreground.alpha(0.10)
                                } else {
                                    theme.foreground.alpha(0.0)
                                };

                                // Row background
                                p.rounded(
                                    Rect::new(0., 0., (WIDTH - 17) as f32, 34.),
                                    9.,
                                    background,
                                );

                                // Icon background
                                p.rounded(Rect::new(8., 6., 22., 22.), 6., Color::hex(color));

                                // Icon
                                p.icon(icon, Rect::new(11., 9., 16., 16.), Color::hex(0xffffff));

                                // Label
                                p.text(Font::ui(14.), (38., 8.), label, theme.foreground);
                            });

                        if response.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }

                        if response.clicked()
                            || ui.key_pressed_on(&response, Key::Enter)
                            || ui.key_pressed_on(&response, Key::Space)
                        {
                            *page = id;
                            ui.request_repaint();
                        }
                    });
                }

                if !found {
                    ui.text("No matching settings").muted().text_sm();
                }
            });
        });

    // Sidebar border
    ui.container(Style::column().w(1).h_fill().bg(theme.border))
        .children(|_| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search_matches(page: Page, term: &str) -> bool {
        let query = normalize(term);
        matches_search(page, page.label(), &query)
    }

    #[test]
    fn general_and_about_have_separate_destinations() {
        assert!(search_matches(Page::General, "login items"));
        assert!(search_matches(Page::General, "time zone"));
        assert!(!search_matches(Page::General, "About"));
        assert!(search_matches(Page::About, "device name"));
        assert!(!search_matches(Page::About, "General"));
    }

    #[test]
    fn bluetooth_ethernet_and_power_search_aliases() {
        assert!(search_matches(Page::Bluetooth, "bluetooth"));
        assert!(search_matches(Page::Bluetooth, "headphones"));
        assert!(search_matches(Page::Bluetooth, "pairing"));

        assert!(search_matches(Page::Ethernet, "ethernet"));
        assert!(search_matches(Page::Ethernet, "wired"));
        assert!(search_matches(Page::Ethernet, "ipv4"));
        assert!(search_matches(Page::Ethernet, "dhcp"));
        assert!(search_matches(Page::Ethernet, "dns"));

        assert!(search_matches(Page::Power, "power"));
        assert!(search_matches(Page::Power, "battery"));
        assert!(search_matches(Page::Power, "suspend"));
        assert!(search_matches(Page::Power, "lid"));
        assert!(search_matches(Page::Power, "power saver"));
        assert!(search_matches(Page::Power, "performance"));
    }
}
