use aether_shell::{
    bar::{battery, global_menu},
    wayland,
};
use aether_themes::ThemeKind;

fn main() {
    let (battery_tx, battery_rx) = calloop::channel::channel();
    let (menu_tx, menu_rx) = calloop::channel::channel();
    let (theme_tx, theme_rx) = calloop::channel::channel();
    battery::spawn_listener(battery_tx);
    global_menu::spawn_listener(menu_tx);
    let theme = ThemeKind::load_saved().expect("failed to load saved Aether theme");
    wayland::spawn_theme_listener(theme_tx, theme);
    wayland::run(battery_rx, menu_rx, theme_rx);
}
