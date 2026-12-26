mod model;
mod monitor;
mod notification;

use std::time::Duration;

use tokio::sync::mpsc;

pub fn start() {
    let (tx, mut rx) = mpsc::channel(64);

    // udev monitor runs on a dedicated blocking thread.
    let result = std::thread::Builder::new()
        .name("ferron-hardware".into())
        .spawn(move || {
            loop {
                if tx.is_closed() {
                    break;
                }

                match monitor::run(tx.clone()) {
                    Ok(()) => break,

                    Err(error) => {
                        eprintln!("Ferron hardware monitor: {error}");

                        std::thread::sleep(Duration::from_secs(5));
                    }
                }
            }
        });

    if let Err(error) = result {
        eprintln!("Cannot start hardware monitor: {error}");

        return;
    }

    // Notification delivery uses the existing Tokio runtime.
    tokio::spawn(async move {
        let mut connection = None;

        while let Some(event) = rx.recv().await {
            if connection.is_none() {
                match zbus::Connection::session().await {
                    Ok(bus) => connection = Some(bus),

                    Err(error) => {
                        eprintln!("Hardware notification bus: {error}");

                        continue;
                    }
                }
            }

            if let Some(bus) = &connection {
                if let Err(error) = notification::send(bus, event).await {
                    eprintln!("Hardware notification: {error}");

                    connection = None;
                }
            }
        }
    });
}
