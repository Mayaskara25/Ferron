use cpui::{Appearance, IconName, Ui, Waker};
use futures::StreamExt;
use std::{
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
};

#[derive(Default)]
pub struct AppearanceSettings {
    choice: Appearance,
    system: Appearance,
    changes: Option<Receiver<Appearance>>,
    requests: Option<Sender<Appearance>>,
    results: Option<Receiver<Result<(), String>>>,
    error: Option<String>,
}

impl AppearanceSettings {
    pub fn sync(&mut self, ui: &mut Ui<'_>) {
        let changes = self.changes.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let waker = ui.waker();
            std::thread::spawn(move || {
                let _ = futures::executor::block_on(watch(tx, waker));
            });
            rx
        });
        if let Some(next) = changes.try_iter().last() {
            self.system = next;
            if self.choice == Appearance::System {
                ui.set_appearance(next);
            }
        }
        if let Some(result) = self.results.as_ref().and_then(|rx| rx.try_iter().last()) {
            self.error = result.err();
        }
    }
    fn apply(&mut self, ui: &mut Ui<'_>) {
        self.error = None;
        if self.choice == Appearance::System {
            ui.set_appearance(self.system);
            return;
        }
        ui.set_appearance(self.choice);
        // Serialize writes so rapidly changing the setting cannot leave the
        // shell and the desktop portal on different preferences.
        let requests = self.requests.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let (done, results) = mpsc::channel();
            self.results = Some(results);
            let wake = ui.waker();
            std::thread::spawn(move || {
                while let Ok(choice) = rx.recv() {
                    let latest = rx.try_iter().last().unwrap_or(choice);
                    if done
                        .send(futures::executor::block_on(set_desktop(latest)))
                        .is_err()
                    {
                        break;
                    }
                    wake.wake();
                }
            });
            tx
        });
        if requests.send(self.choice).is_err() {
            self.error = Some("Could not start the desktop theme update.".into());
        }
    }
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        ui.heading("Color scheme");
        if ui
            .segmented(&mut self.choice)
            .aria_label("Color scheme")
            .children(|choices| {
                choices
                    .item(Appearance::System, "System")
                    .icon(IconName::Monitor);
                choices.item(Appearance::Light, "Light").icon(IconName::Sun);
                choices.item(Appearance::Dark, "Dark").icon(IconName::Moon);
            })
        {
            self.apply(ui);
        }
        ui.text("Light and Dark change Ferron and apps that follow the desktop color scheme. System follows Ferron.").text_sm().muted();
        if let Some(error) = &self.error {
            let color = ui.theme().danger;
            ui.text(error).text_color(color);
        }
    }
}

async fn proxy() -> zbus::Result<zbus::Proxy<'static>> {
    let conn = zbus::Connection::session().await?;
    zbus::Proxy::new(
        &conn,
        "org.ferron.Service",
        "/org/ferron/Appearance",
        "org.ferron.Appearance",
    )
    .await
}

async fn set_desktop(choice: Appearance) -> Result<(), String> {
    let (name, scheme, gtk) = match choice {
        Appearance::Dark => ("Black", "prefer-dark", "Adwaita-dark"),
        Appearance::Light => ("White", "prefer-light", "Adwaita"),
        Appearance::System => return Ok(()),
    };
    let shell = async { proxy().await?.call::<_, _, ()>("SetTheme", &(name,)).await }.await;
    // The GTK portal publishes color-scheme to browser and sandboxed clients.
    // Keep third-party GTK themes intact.
    let schema = "org.gnome.desktop.interface";
    let set = |key: &str, value: &str| {
        Command::new("gsettings")
            .args(["set", schema, key, value])
            .output()
            .is_ok_and(|o| o.status.success())
    };
    let desktop = set("color-scheme", scheme);
    let gtk_ok = match Command::new("gsettings")
        .args(["get", schema, "gtk-theme"])
        .output()
    {
        Ok(output)
            if matches!(
                String::from_utf8_lossy(&output.stdout).trim(),
                "'Adwaita'" | "'Adwaita-dark'"
            ) =>
        {
            set("gtk-theme", gtk)
        }
        _ => true,
    };
    if !desktop || !gtk_ok {
        return Err("Could not update the desktop color scheme. Check GSettings.".into());
    }
    shell.map_err(|err| format!("Could not update Ferron. {err}"))
}

async fn watch(tx: Sender<Appearance>, waker: Waker) -> zbus::Result<()> {
    let proxy = proxy().await?;
    let mut changes = proxy.receive_signal("ThemeChanged").await?;
    let mut name: String = proxy.call("GetTheme", &()).await?;
    loop {
        let appearance = match name.to_ascii_lowercase().as_str() {
            "black" => Appearance::Dark,
            "white" => Appearance::Light,
            _ => Appearance::System,
        };
        if tx.send(appearance).is_err() {
            break;
        }
        waker.wake();
        let Some(msg) = changes.next().await else {
            break;
        };
        name = msg.body().deserialize()?;
    }
    Ok(())
}

#[cfg(test)]
mod integration {
    use super::*;
    fn portal() -> String {
        let output = Command::new("busctl")
            .args([
                "--user",
                "call",
                "org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Settings",
                "Read",
                "ss",
                "org.freedesktop.appearance",
                "color-scheme",
            ])
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap().trim().into()
    }
    #[test]
    #[ignore = "changes the live desktop color scheme and restores Dark"]
    fn desktop_roundtrip() {
        futures::executor::block_on(async {
            let service = proxy().await.unwrap();
            assert_eq!(
                service.call::<_, _, String>("GetTheme", &()).await.unwrap(),
                "Black"
            );
            assert_eq!(portal(), "v v u 1");
            let light = set_desktop(Appearance::Light).await;
            std::thread::sleep(std::time::Duration::from_millis(650));
            let white = service.call::<_, _, String>("GetTheme", &()).await;
            let light_portal = portal();
            let dark = set_desktop(Appearance::Dark).await;
            std::thread::sleep(std::time::Duration::from_millis(650));
            let black = service.call::<_, _, String>("GetTheme", &()).await;
            let dark_portal = portal();
            light.unwrap();
            dark.unwrap();
            assert_eq!(white.unwrap(), "White");
            assert_eq!(black.unwrap(), "Black");
            assert_eq!(dark_portal, "v v u 1");
            assert_eq!(light_portal, "v v u 2");
        });
    }
}
