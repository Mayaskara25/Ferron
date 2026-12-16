use aether_shell::{bar::spawn_listener, wayland};

fn main() {
    let (battery_tx, battery_rx) = calloop::channel::channel();
    let (wifi_tx, wifi_rx) = calloop::channel::channel();
    let (menu_tx, menu_rx) = calloop::channel::channel();
    let (theme_tx, theme_rx) = calloop::channel::channel();

    let (wifi_toggle_result_tx, wifi_toggle_result_rx) = calloop::channel::channel();

    let (control_result_tx, control_result_rx) = calloop::channel::channel();

    let (wifi_toggle_tx, control_tx) = spawn_listener::spawn_system_services(
        battery_tx,
        wifi_tx,
        wifi_toggle_result_tx,
        control_result_tx,
        theme_tx,
        menu_tx,
    );

    wayland::run(
        battery_rx,
        menu_rx,
        theme_rx,
        wifi_rx,
        wifi_toggle_tx,
        wifi_toggle_result_rx,
        control_tx,
        control_result_rx,
    );
}
