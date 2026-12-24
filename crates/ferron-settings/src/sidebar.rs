use cpui::{Color, CursorIcon, Font, IconName, Key, Rect, Style, Ui};

pub const WIDTH: i32 = 212;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Users,
    Credentials,
    Appearance,
    Wallpaper,
    Display,
    Wifi,
    Ethernet,
    Bluetooth,
    Sound,
    Power,
    Notifications,
    KeyboardShortcuts,
    About,
}

const PAGES: &[(Page, &str, IconName, u32)] = &[
    (Page::Wifi, "Wi-Fi", IconName::Wifi, 0x199df0),
    (Page::Bluetooth, "Bluetooth", IconName::Bluetooth, 0x368bee),
    (Page::Ethernet, "Network", IconName::Globe, 0x3478f6),
    (Page::Power, "Battery", IconName::Battery, 0x48c45c),
    (Page::About, "General", IconName::Settings, 0x858991),
    (Page::Users, "Users & Accounts", IconName::User, 0x858991),
    (Page::Credentials, "Passwords", IconName::Lock, 0x3478f6),
    (Page::Appearance, "Appearance", IconName::Palette, 0x555abb),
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

pub fn show(ui: &mut Ui<'_>, page: &mut Page, search: &mut String) {
    let theme = ui.theme();

    let tint = if theme.is_dark() {
        Color::hex(0x000000).alpha(0.55)
    } else {
        Color::hex(0xffffff).alpha(0.66)
    };

    ui.container(Style::column().w(WIDTH - 1).h_fill().gap(0).bg(tint))
        .children(|ui| {
            ui.container(Style::row().w_fill().h(52).px(8).items_center())
                .children(|ui| {
                    ui.text_input(search)
                        .icon(IconName::Search)
                        .placeholder("Search")
                        .w_fill();
                });

            ui.scroll().fill().px(8).gap(3).children(|ui| {
                let query = normalize(search);
                let mut found = false;

                for &(id, label, icon, color) in PAGES {
                    if !normalize(label).contains(&query)
                        && !(id == Page::Display && "stasis".contains(&query))
                        && !(id == Page::Ethernet && "ethernet".contains(&query))
                        && !(id == Page::KeyboardShortcuts
                            && [
                                "keybinds",
                                "keybindings",
                                "shortcuts",
                                "hotkeys",
                                "keyboard",
                                "keyboardshortcuts",
                            ]
                            .iter()
                            .any(|alias| alias.contains(&query)))
                    {
                        continue;
                    }

                    found = true;

                    if query.is_empty() && matches!(id, Page::About | Page::Notifications) {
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

                                let highlight = if active {
                                    0.20
                                } else if state.hovered() || state.focused() {
                                    0.10
                                } else {
                                    0.
                                };

                                p.rounded(
                                    Rect::new(0., 0., (WIDTH - 17) as f32, 34.),
                                    9.,
                                    if active {
                                        theme.accent.alpha(0.38)
                                    } else {
                                        theme.foreground.alpha(highlight)
                                    },
                                );

                                p.rounded(Rect::new(8., 6., 22., 22.), 6., Color::hex(color));

                                p.icon(icon, Rect::new(11., 9., 16., 16.), Color::hex(0xffffff));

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

    ui.container(Style::column().w(1).h_fill().bg(theme.border))
        .children(|_| {});
}

// make the notification service use the best opensource that is in rust or do the own but do the UI by clean UI with minimal sound with icon check out the ma
