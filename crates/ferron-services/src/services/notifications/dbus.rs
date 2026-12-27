//! The `org.freedesktop.Notifications` service and the runtime thread that owns it.
//!
//! Pure service/D-Bus logic: never touches Wayland. It mutates the shared queue and
//! invokes the `on_notify` callback; the UI side mutates the same queue and pushes
//! [`CloseRequest`]s back here.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;
use zbus::object_server::SignalEmitter;

use super::{
    hints::{Hints, icon_from},
    icon,
    model::{
        CloseRequest, DEFAULT_TIMEOUT, Dismiss, Notification, REASON_CLOSE_CALL, REASON_DISMISSED,
        Shared,
    },
    sound,
};

pub const BUS_NAME: &str = "org.freedesktop.Notifications";
pub const PATH: &str = "/org/freedesktop/Notifications";

/// The interface behind `ferron-shell --notifications dismiss`, on the same connection
/// but kept off the notification object so the two never have to share a namespace.
pub const CONTROL_INTERFACE: &str = "org.plush.Control";
pub const CONTROL_PATH: &str = "/org/plush/Control";

pub fn request_dismiss(what: Dismiss) -> zbus::Result<()> {
    let method = match what {
        Dismiss::Newest => "Dismiss",
        Dismiss::All => "DismissAll",
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| zbus::Error::Failure(err.to_string()))?;
    runtime.block_on(async {
        let connection = zbus::Connection::session().await?;
        connection
            .call_method(
                Some(BUS_NAME),
                CONTROL_PATH,
                Some(CONTROL_INTERFACE),
                method,
                &(),
            )
            .await?;
        Ok(())
    })
}

struct Control {
    store: Shared,
    on_notify: Arc<dyn Fn() + Send + Sync>,
    closed: mpsc::Sender<CloseRequest>,
}

#[zbus::interface(name = "org.plush.Control")]
impl Control {
    fn dismiss(&self) {
        let newest = self.store.lock().unwrap().items.first().map(|n| n.id);
        self.retire(newest.into_iter().collect());
    }

    fn dismiss_all(&self) {
        let ids = self
            .store
            .lock()
            .unwrap()
            .items
            .iter()
            .map(|n| n.id)
            .collect();
        self.retire(ids);
    }
}

impl Control {
    fn retire(&self, ids: Vec<u32>) {
        if ids.is_empty() {
            return;
        }
        self.store.lock().unwrap().remove_many(&ids);
        for id in ids {
            let _ = self.closed.try_send(CloseRequest {
                activate: false,
                id,
                reason: REASON_DISMISSED,
            });
        }
        (self.on_notify)();
    }
}

struct Notifications {
    store: Shared,
    on_notify: Arc<dyn Fn() + Send + Sync>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    fn get_capabilities(&self) -> Vec<String> {
        vec!["body".to_string()]
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "Ferron".to_string(),
            "Ferron".to_string(),
            env!("CARGO_PKG_VERSION").to_string(),
            "1.2".to_string(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: Hints,
        expire_timeout: i32,
    ) -> u32 {
        self.notify_with_quiet(
            app_name,
            replaces_id,
            app_icon,
            summary,
            body,
            actions,
            hints,
            expire_timeout,
            sound::preference("quiet"),
        )
    }

    async fn close_notification(
        &self,
        id: u32,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        if self.close_stored(id) {
            let _ = emitter.notification_closed(id, REASON_CLOSE_CALL).await;
        }
    }

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, key: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;
}

impl Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify_with_quiet(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: Hints,
        expire_timeout: i32,
        quiet: bool,
    ) -> u32 {
        let timeout = match expire_timeout {
            0 => None,
            ms if ms > 0 => Some(Duration::from_millis(ms as u64)),
            _ => Some(DEFAULT_TIMEOUT),
        };
        let suppressed = hints
            .get("suppress-sound")
            .and_then(|v| bool::try_from(v).ok())
            .unwrap_or(false);
        let desktop = hints
            .get("desktop-entry")
            .and_then(|v| <&str>::try_from(v).ok())
            .unwrap_or_default()
            .trim_end_matches(".desktop");
        let transient = hints
            .get("transient")
            .and_then(|v| bool::try_from(v).ok())
            .unwrap_or(false);
        let sender = if desktop.is_empty() {
            &app_name
        } else {
            desktop
        };
        let (key, label) = match sender.to_lowercase().as_str() {
            "code" | "vscode" | "visual studio code" | "com.visualstudio.code" => {
                ("vscode", "Visual Studio Code")
            }
            "chrome" | "google chrome" | "google-chrome" | "com.google.chrome" => {
                ("google-chrome", "Google Chrome")
            }
            "brave" | "brave browser" | "brave-browser" | "com.brave.browser" => {
                ("brave-browser", "Brave")
            }
            "firefox" | "org.mozilla.firefox" => ("firefox", "Firefox"),
            "chromium" | "org.chromium.chromium" => ("chromium", "Chromium"),
            _ => (
                desktop,
                if app_name.is_empty() {
                    desktop
                } else {
                    &app_name
                },
            ),
        };
        let resolved_icon = icon::device_icon(&app_icon, &app_name, &summary)
            .or_else(|| icon_from(&hints))
            .or_else(|| {
                (!app_icon.is_empty())
                    .then(|| icon::resolve_app_icon(&app_icon, ""))
                    .flatten()
            })
            .or_else(|| icon::resolve_app_icon(key, if key.is_empty() { &app_name } else { key }))
            .or_else(|| {
                if key == "vscode" {
                    icon::resolve_app_icon("code", "Visual Studio Code")
                } else {
                    None
                }
            })
            .or_else(|| Some(icon::resolve(&app_icon, &app_name)));
        let label = label.to_owned();
        let default_action = actions.chunks_exact(2).any(|pair| pair[0] == "default");

        let id = {
            let mut store = self.store.lock().unwrap();
            let id = store.next_id_for(replaces_id);
            let notification = Notification {
                id,
                app_name,
                summary,
                body,
                timeout,
                icon: resolved_icon,
                default_action,
            };
            if quiet {
                let removed_popup = store.dismiss_popup(id);
                store.remember_notification(&notification, &label, transient);
                drop(store);
                if removed_popup {
                    (self.on_notify)();
                }
                return id;
            }
            store.replace(notification);
            store.remember(&label, transient);
            id
        };

        if !suppressed && replaces_id == 0 {
            sound::play();
        }
        (self.on_notify)();
        id
    }

    fn close_stored(&self, id: u32) -> bool {
        let was_shown = self.store.lock().unwrap().remove(id);
        if was_shown {
            (self.on_notify)();
        }
        was_shown
    }
}

/// Starts the D-Bus service thread. The returned sender asks it to emit
/// `NotificationClosed` (and optionally `ActionInvoked`); the UI thread is the only caller.
pub fn spawn<F>(store: Shared, on_notify: F) -> mpsc::Sender<CloseRequest>
where
    F: Fn() + Send + Sync + 'static,
{
    let (tx, rx) = mpsc::channel(32);
    let control = tx.clone();
    let on_notify: Arc<dyn Fn() + Send + Sync> = Arc::new(on_notify);

    std::thread::Builder::new()
        .name("ferron-notifications-dbus".to_string())
        .spawn(move || {
            if let Err(err) = run(store, on_notify, rx, control) {
                eprintln!("ferron-notifications: D-Bus service stopped: {err}");
                // Another notification host must never terminate the desktop shell.
            }
        })
        .expect("spawn notification D-Bus thread");
    tx
}

fn run(
    store: Shared,
    on_notify: Arc<dyn Fn() + Send + Sync>,
    mut closed: mpsc::Receiver<CloseRequest>,
    control: mpsc::Sender<CloseRequest>,
) -> zbus::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| zbus::Error::Failure(err.to_string()))?;

    runtime.block_on(async move {
        let connection = zbus::connection::Builder::session()
            .name(BUS_NAME)
            .serve_at(
                PATH,
                Notifications {
                    store: store.clone(),
                    on_notify: on_notify.clone(),
                },
            )
            .serve_at(
                CONTROL_PATH,
                Control {
                    store,
                    on_notify,
                    closed: control,
                },
            )
            .build()
            .await?;

        let path = PATH.try_into().expect("valid object path");
        let emitter = SignalEmitter::from_parts(connection.clone(), path);

        while let Some(request) = closed.recv().await {
            if request.activate {
                emitter.action_invoked(request.id, "default").await?;
            }
            emitter
                .notification_closed(request.id, request.reason)
                .await?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::notifications::model::shared;
    use zbus::zvariant::Structure;
    use zbus::{OwnedVariant, Variant};

    fn noop() -> Arc<dyn Fn() + Send + Sync> {
        Arc::new(|| {})
    }

    fn control() -> (Control, Shared, mpsc::Receiver<CloseRequest>) {
        let store = shared();
        {
            let mut s = store.lock().unwrap();
            for id in [3, 2, 1] {
                s.items.push(Notification {
                    id,
                    default_action: false,
                    app_name: "app".into(),
                    summary: "summary".into(),
                    body: String::new(),
                    timeout: None,
                    icon: None,
                });
            }
        }
        let (closed, requests) = mpsc::channel(8);
        (
            Control {
                store: store.clone(),
                on_notify: noop(),
                closed,
            },
            store,
            requests,
        )
    }

    fn ids(store: &Shared) -> Vec<u32> {
        store.lock().unwrap().items.iter().map(|n| n.id).collect()
    }

    #[test]
    fn dismiss_takes_the_newest_notification() {
        let (control, store, mut requests) = control();

        control.dismiss();

        assert_eq!(ids(&store), vec![2, 1], "only the top panel goes");
        let request = requests.try_recv().expect("a close was announced");
        assert_eq!(request.id, 3);
        assert_eq!(request.reason, REASON_DISMISSED);
    }

    #[test]
    fn dismiss_all_clears_the_queue() {
        let (control, store, mut requests) = control();

        control.dismiss_all();

        assert!(ids(&store).is_empty());
        let announced: Vec<u32> = std::iter::from_fn(|| requests.try_recv().ok())
            .map(|request| request.id)
            .collect();
        assert_eq!(announced.len(), 3, "every notification is announced");
        assert!(announced.contains(&1) && announced.contains(&2) && announced.contains(&3));
    }

    #[test]
    fn dismissing_an_empty_queue_is_quiet() {
        let store = shared();
        let (closed, mut requests) = mpsc::channel(8);
        let control = Control {
            store,
            on_notify: noop(),
            closed,
        };

        control.dismiss();
        control.dismiss_all();

        assert!(requests.try_recv().is_err(), "nothing to announce");
    }

    fn image_data(
        width: i32,
        height: i32,
        stride: i32,
        has_alpha: bool,
        bits: i32,
        channels: i32,
        data: Vec<u8>,
    ) -> Hints {
        let structure = Structure::from((width, height, stride, has_alpha, bits, channels, data));
        hints("image-data", Variant::Structure(structure))
    }

    fn hints(name: &str, value: Variant<'static>) -> Hints {
        let mut hints = Hints::new();
        hints.insert(
            name.to_string(),
            OwnedVariant::try_from(value).expect("an owned value"),
        );
        hints
    }

    #[test]
    fn a_four_channel_hint_becomes_premultiplied_rgba() {
        let hint = image_data(2, 1, 8, true, 8, 4, vec![10, 20, 30, 40, 50, 60, 70, 80]);
        let icon = icon_from(&hint).expect("a usable hint");
        assert_eq!((icon.width, icon.height), (2, 1));
        assert_eq!(icon.rgba, vec![30, 20, 10, 40, 70, 60, 50, 80]);
    }

    #[test]
    fn a_three_channel_hint_is_opaque() {
        let hint = image_data(2, 1, 6, false, 8, 3, vec![10, 20, 30, 50, 60, 70]);
        let icon = icon_from(&hint).expect("a usable hint");
        assert_eq!(icon.rgba, vec![30, 20, 10, 255, 70, 60, 50, 255]);
    }

    #[test]
    fn a_padded_row_stride_is_respected() {
        let hint = image_data(
            1,
            2,
            8,
            true,
            8,
            4,
            vec![10, 20, 30, 40, 9, 9, 9, 9, 50, 60, 70, 80, 9, 9, 9, 9],
        );
        let icon = icon_from(&hint).expect("a usable hint");
        assert_eq!(icon.rgba, vec![30, 20, 10, 40, 70, 60, 50, 80]);
    }

    #[test]
    fn a_variant_wrapped_hint_is_unwrapped() {
        let structure = Structure::from((1, 1, 4, true, 8, 4, vec![1u8, 2, 3, 4]));
        let wrapped = Variant::Variant(Box::new(Variant::Structure(structure)));
        let icon = icon_from(&hints("image-data", wrapped)).expect("a usable hint");
        assert_eq!(icon.rgba, vec![3, 2, 1, 4]);
    }

    #[test]
    fn hints_that_are_not_an_icon_are_dropped() {
        let good = || vec![1u8, 2, 3, 4];
        let cases: Vec<(&str, Hints)> = vec![
            ("no hint at all", Hints::new()),
            (
                "a hint under another name",
                hints("image-path", Variant::Str("icon.png".into())),
            ),
            (
                "a plain string",
                hints("image-data", Variant::Str("4x4".into())),
            ),
            ("a structure of three fields", {
                let structure = Structure::from((1, 1, 4));
                hints("image-data", Variant::Structure(structure))
            }),
            ("a data array that is not bytes", {
                let structure = Structure::from((1, 1, 4, true, 8, 4, vec![1i32, 2, 3, 4]));
                hints("image-data", Variant::Structure(structure))
            }),
            (
                "16 bits per sample",
                image_data(1, 1, 8, true, 16, 4, good()),
            ),
            ("one channel", image_data(1, 1, 1, false, 8, 1, vec![1])),
            (
                "five channels",
                image_data(1, 1, 5, true, 8, 5, vec![1, 2, 3, 4, 5]),
            ),
            ("no width", image_data(0, 1, 4, true, 8, 4, good())),
            (
                "a negative height",
                image_data(1, -1, 4, true, 8, 4, good()),
            ),
            (
                "a stride narrower than a row",
                image_data(2, 1, 4, true, 8, 4, good()),
            ),
            (
                "a negative stride",
                image_data(2, 1, -8, true, 8, 4, good()),
            ),
            (
                "less data than it claims",
                image_data(4, 4, 16, true, 8, 4, good()),
            ),
            (
                "an image too big to hold",
                image_data(4096, 4096, 16384, true, 8, 4, good()),
            ),
        ];

        for (what, hint) in cases {
            assert!(
                icon_from(&hint).is_none(),
                "{what} should not become an icon"
            );
        }
    }

    #[test]
    fn a_notification_carries_the_icon_it_was_sent() {
        let store = shared();
        let notifications = Notifications {
            store: store.clone(),
            on_notify: noop(),
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let call = |hints: Hints| {
            rt.block_on(notifications.notify(
                "test".into(),
                0,
                String::new(),
                "summary".into(),
                "body".into(),
                Vec::new(),
                hints,
                -1,
            ))
        };

        let id = call(image_data(1, 1, 4, true, 8, 4, vec![1, 2, 3, 4]));
        let id_without_icon = call(hints("image-data", Variant::Str("nope".into())));

        let items = store.lock().unwrap();
        let with_icon = items.items.iter().find(|n| n.id == id).unwrap();
        let without = items
            .items
            .iter()
            .find(|n| n.id == id_without_icon)
            .unwrap();
        assert_eq!(
            with_icon.icon.as_ref().map(|icon| icon.rgba.clone()),
            Some(vec![3, 2, 1, 4])
        );
        assert!(without.icon.is_some(), "fall back to the bell");
        assert_eq!(without.summary, "summary");
    }

    #[test]
    fn a_notification_with_no_timeout_never_expires() {
        let store = shared();
        let notifications = Notifications {
            store: store.clone(),
            on_notify: noop(),
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(notifications.notify(
            "test".into(),
            0,
            String::new(),
            "summary".into(),
            String::new(),
            Vec::new(),
            Hints::new(),
            0,
        ));

        assert_eq!(store.lock().unwrap().items[0].timeout, None);
    }

    fn counting_callback() -> (
        Arc<std::sync::atomic::AtomicUsize>,
        Arc<dyn Fn() + Send + Sync>,
    ) {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = calls.clone();
        let cb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        (calls, cb)
    }

    #[test]
    fn quiet_notifications_are_stored_in_history_without_popups_or_wakeups() {
        let store = shared();
        store.lock().unwrap().keep_history = true;
        let (calls, on_notify) = counting_callback();
        let notifications = Notifications {
            store: store.clone(),
            on_notify,
        };

        let id = notifications.notify_with_quiet(
            "Chat".into(),
            0,
            String::new(),
            "New message".into(),
            "Hello there".into(),
            Vec::new(),
            Hints::new(),
            -1,
            true,
        );

        let guard = store.lock().unwrap();
        assert!(guard.items.is_empty());
        assert_eq!(guard.history.len(), 1);
        assert_eq!(guard.history[0].id, id);
        assert_eq!(guard.history[0].sender, "Chat");
        assert_eq!(guard.history[0].summary, "New message");
        assert_eq!(guard.history[0].body, "Hello there");
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    #[test]
    fn replacing_a_dnd_notification_updates_history_in_place() {
        let store = shared();
        store.lock().unwrap().keep_history = true;
        let (calls, on_notify) = counting_callback();
        let notifications = Notifications {
            store: store.clone(),
            on_notify,
        };

        let first = notifications.notify_with_quiet(
            "Mail".into(),
            0,
            String::new(),
            "First".into(),
            "Old body".into(),
            Vec::new(),
            Hints::new(),
            -1,
            true,
        );
        let second = notifications.notify_with_quiet(
            "Other".into(),
            0,
            String::new(),
            "Second".into(),
            "Other body".into(),
            Vec::new(),
            Hints::new(),
            -1,
            true,
        );
        let replaced = notifications.notify_with_quiet(
            "Mail".into(),
            first,
            String::new(),
            "Updated".into(),
            "New body".into(),
            Vec::new(),
            Hints::new(),
            -1,
            true,
        );

        assert_eq!(replaced, first);
        let guard = store.lock().unwrap();
        assert!(guard.items.is_empty());
        assert_eq!(guard.history.len(), 2);
        assert_eq!(guard.history[0].id, first);
        assert_eq!(guard.history[0].summary, "Updated");
        assert_eq!(guard.history[0].body, "New body");
        assert_eq!(guard.history[1].id, second);
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    #[test]
    fn replacing_an_active_popup_during_dnd_dismisses_popup_and_updates_history() {
        let store = shared();
        store.lock().unwrap().keep_history = true;
        let (calls, on_notify) = counting_callback();
        let notifications = Notifications {
            store: store.clone(),
            on_notify,
        };

        let id = notifications.notify_with_quiet(
            "Mail".into(),
            0,
            String::new(),
            "Initial".into(),
            "Before DND".into(),
            Vec::new(),
            Hints::new(),
            -1,
            false,
        );
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);

        let replaced = notifications.notify_with_quiet(
            "Mail".into(),
            id,
            String::new(),
            "Replaced".into(),
            "During DND".into(),
            Vec::new(),
            Hints::new(),
            -1,
            true,
        );

        assert_eq!(replaced, id);
        let guard = store.lock().unwrap();
        assert!(guard.items.is_empty());
        assert_eq!(guard.history.len(), 1);
        assert_eq!(guard.history[0].id, id);
        assert_eq!(guard.history[0].summary, "Replaced");
        assert_eq!(guard.history[0].body, "During DND");
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 2);
    }

    #[test]
    fn transient_notification_during_dnd_is_not_stored() {
        let store = shared();
        store.lock().unwrap().keep_history = true;
        let (calls, on_notify) = counting_callback();
        let notifications = Notifications {
            store: store.clone(),
            on_notify,
        };

        notifications.notify_with_quiet(
            "App".into(),
            0,
            String::new(),
            "Ephemeral".into(),
            "Skip me".into(),
            Vec::new(),
            hints("transient", Variant::Bool(true)),
            -1,
            true,
        );

        let guard = store.lock().unwrap();
        assert!(guard.items.is_empty());
        assert!(guard.history.is_empty());
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    #[test]
    fn close_notification_removes_dnd_stored_history_entry() {
        let store = shared();
        store.lock().unwrap().keep_history = true;
        let (calls, on_notify) = counting_callback();
        let notifications = Notifications {
            store: store.clone(),
            on_notify,
        };

        let id = notifications.notify_with_quiet(
            "Chat".into(),
            0,
            String::new(),
            "Stored".into(),
            "Body".into(),
            Vec::new(),
            Hints::new(),
            -1,
            true,
        );
        assert!(!notifications.close_stored(id));

        let guard = store.lock().unwrap();
        assert!(guard.items.is_empty());
        assert!(guard.history.is_empty());
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 0);
    }
}
