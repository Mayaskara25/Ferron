use futures::StreamExt;
use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use zbus::{OwnedObjectPath, Proxy};
const NAME: &str = "org.freedesktop.secrets";
struct Ring {
    path: OwnedObjectPath,
    locked: bool,
    count: usize,
}
type Reply = Result<Vec<Ring>, String>;
#[derive(Default)]
pub struct Credentials {
    rings: Vec<Ring>,
    pending: Option<Receiver<Reply>>,
    last: Option<Instant>,
    error: Option<String>,
}
async fn load(unlock: Option<OwnedObjectPath>) -> zbus::Result<Vec<Ring>> {
    let bus = zbus::Connection::session().await?;
    let service = Proxy::new(
        &bus,
        NAME,
        "/org/freedesktop/secrets",
        "org.freedesktop.Secret.Service",
    )
    .await?;
    if let Some(path) = unlock {
        let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
            service.call("Unlock", &(vec![path],)).await?;
        if prompt.as_str() != "/" {
            let p = Proxy::new(&bus, NAME, prompt, "org.freedesktop.Secret.Prompt").await?;
            let mut done = p.receive_signal("Completed").await?;
            p.call::<_, _, ()>("Prompt", &("",)).await?;
            let _ = futures::future::select(
                done.next(),
                futures_timer::Delay::new(Duration::from_secs(120)),
            )
            .await;
        }
    }
    let paths: Vec<OwnedObjectPath> = service.get_property("Collections").await?;
    let mut rings = vec![];
    for path in paths {
        if path.as_str().ends_with("/session") {
            continue;
        }
        let collection = Proxy::new(
            &bus,
            NAME,
            path.clone(),
            "org.freedesktop.Secret.Collection",
        )
        .await?;
        let locked = collection.get_property("Locked").await?;
        let items: Vec<OwnedObjectPath> = collection.get_property("Items").await?;
        rings.push(Ring {
            path,
            locked,
            count: items.len(),
        });
    }
    Ok(rings)
}
impl Credentials {
    fn refresh(&mut self, path: Option<OwnedObjectPath>) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(
                futures::executor::block_on(load(path))
                    .map_err(|_| "Cannot reach the password service.".into()),
            );
        });
    }
    pub fn show(&mut self, ui: &mut cpui::Ui<'_>) {
        if self.pending.is_none()
            && self
                .last
                .is_none_or(|t| t.elapsed() > Duration::from_secs(10))
        {
            self.refresh(None)
        }
        if let Some(rx) = &self.pending {
            if let Ok(result) = rx.try_recv() {
                self.pending = None;
                self.last = Some(Instant::now());
                match result {
                    Ok(rings) => {
                        self.rings = rings;
                        self.error = None
                    }
                    Err(e) => {
                        self.rings.clear();
                        self.error = Some(e)
                    }
                }
            }
        }
        ui.request_repaint_after(if self.pending.is_some() {
            Duration::from_millis(150)
        } else {
            Duration::from_secs(10)
        });
        ui.heading("Ferron Passwords");
        ui.text("Encrypted keyrings · oo7").muted();
        ui.text("Password sign-in unlocks keyrings that use your login password.")
            .muted();
        let mut selected = None;
        for ring in &self.rings {
            ui.separator();
            let name = if ring.path.as_str().ends_with("/login") {
                "Login"
            } else {
                "Imported passwords"
            };
            ui.heading(name);
            ui.text(format!(
                "{} saved items  ·  {}",
                ring.count,
                if ring.locked { "Locked" } else { "Unlocked" }
            ));
            if ring.locked
                && self.pending.is_none()
                && ui.key(ring.path.as_str(), |ui| ui.button("Unlock").clicked())
            {
                selected = Some(ring.path.clone())
            }
        }
        ui.separator();
        if let Some(error) = &self.error {
            ui.text(error);
        }
        if self.pending.is_some() {
            ui.text("Waiting for the password service…");
        } else if selected.is_some() || ui.button("Refresh").outline().clicked() {
            self.refresh(selected)
        }
        ui.text("Web logins saved by a browser are managed in its password manager.")
            .muted();
    }
}
