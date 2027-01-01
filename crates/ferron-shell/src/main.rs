mod lock;
use ferron_shell::{bar::spawn_listener, wayland};

fn main() {
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--claude-status") {
        // Claude Code's settings refer to this stable command. Both extensions provide it.
        use std::os::unix::process::CommandExt;
        if let Some(program) = ["claude-widget", "claude-topbar"]
            .into_iter()
            .find_map(ferron_shell::extension::program)
        {
            let error = std::process::Command::new(program).arg("status").exec();
            eprintln!("Claude status unavailable ({error})");
            std::process::exit(1);
        }
        return;
    }
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--island") {
        if let Err(err) = wayland::toggle_island() {
            eprintln!("Cannot open Ferron AI: {err}");
            std::process::exit(1)
        }
        return;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--notifications")
    {
        ferron_notifications::run();
        return;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--lock")
    {
        if let Err(err) = lock::run() {
            eprintln!("Cannot lock session: {err}");
            std::process::exit(1)
        }
        return;
    }
    let args: Vec<_> = std::env::args_os().collect();
    if args.iter().any(|arg| arg == "--launcher") {
        if args.iter().any(|arg| arg == "--clipboard") {
            ferron_shell::launcher::run_clipboard();
        } else if args.iter().any(|arg| arg == "--applications") {
            ferron_shell::launcher::run_applications();
        } else {
            ferron_shell::launcher::run();
        }
        return;
    }

    ferron_notifications::start();
    ferron_shell::clipboard::start();
    let (battery_tx, battery_rx) = calloop::channel::channel();
    let (wifi_tx, wifi_rx) = calloop::channel::channel();
    let (ethernet_tx, ethernet_rx) = calloop::channel::channel();
    let (tray_tx, tray_rx) = calloop::channel::channel();
    let (actions, requests) = tokio::sync::mpsc::channel(32);
    let (windows_tx, windows_rx) = calloop::channel::channel();
    let (menu_tx, menu_rx) = calloop::channel::channel();

    let (wifi_toggle_result_tx, wifi_toggle_result_rx) = calloop::channel::channel();
    let (wifi_action_result_tx, wifi_action_result_rx) = calloop::channel::channel();
    let (bluetooth_result_tx, bluetooth_result_rx) = calloop::channel::channel();

    let (control_result_tx, control_result_rx) = calloop::channel::channel();
    let (media_tx, media_rx) = calloop::channel::channel();

    let (wifi_toggle_tx, wifi_action_tx, bluetooth_tx, control_tx, media_control_tx) =
        spawn_listener::spawn_system_services(
            battery_tx,
            wifi_tx,
            ethernet_tx,
            wifi_toggle_result_tx,
            wifi_action_result_tx,
            bluetooth_result_tx,
            control_result_tx,
            media_tx,
            menu_tx,
            windows_tx,
            tray_tx,
            requests,
        );

    wayland::run(
        battery_rx,
        menu_rx,
        windows_rx,
        tray_rx,
        actions,
        wifi_rx,
        ethernet_rx,
        wifi_toggle_tx,
        wifi_toggle_result_rx,
        wifi_action_tx,
        wifi_action_result_rx,
        bluetooth_tx,
        bluetooth_result_rx,
        control_tx,
        control_result_rx,
        media_rx,
        media_control_tx,
    );
}

// cargo build --release -p ferron-shell
// sudo install -Dm755 target/release/ferron-shell /usr/local/bin/ferron-shell
// systemctl --user restart ferron-shell.service
// cd /home/jegan/aether && bash crates/ferron-shell/update.sh

// rtk cargo build --release --locked -p ferron-shell --bin ferron-shell
// install -m755 target/release/ferron-shell ~/.local/bin/ferron-shell
// systemctl --user restart ferron-shell
// du -h ~/.local/bin/ferron-shell
