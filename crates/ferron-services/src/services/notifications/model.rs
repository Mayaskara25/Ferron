//! Notification data model and shared store.
//!
//! Pure state/logic: no Wayland, no rendering.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

/// `expire_timeout = -1` on the wire means "pick one for me".
pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(5000);

/// Notification spec closing reasons.
pub const REASON_EXPIRED: u32 = 1;
pub const REASON_DISMISSED: u32 = 2;
pub const REASON_CLOSE_CALL: u32 = 3;

/// An icon decoded/ready to draw (premultiplied RGBA).
#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Notification {
    pub id: u32,
    pub default_action: bool,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    /// `None` means the client asked for a notification that never expires.
    pub timeout: Option<Duration>,
    /// The decoded hint icon, or a resolved fallback icon.
    pub icon: Option<Icon>,
}

/// "This id left the screen, for this reason" — sent UI side to D-Bus side.
#[derive(Clone, Copy, Debug)]
pub struct CloseRequest {
    pub id: u32,
    pub reason: u32,
    pub activate: bool,
}

pub struct HistoryItem {
    pub id: u32,
    pub sender: String,
    pub summary: String,
    pub body: String,
    pub received: std::time::SystemTime,
    pub icon: Option<Icon>,
}

#[derive(Default)]
pub struct Store {
    pub items: Vec<Notification>,
    next_id: u32,
    pub history: Vec<Arc<HistoryItem>>,
    pub center_open: bool,
    pub keep_history: bool,
}

fn push_history(
    history: &mut Vec<Arc<HistoryItem>>,
    keep_history: bool,
    notification: &Notification,
    sender: &str,
    transient: bool,
) {
    history.retain(|item| item.id != notification.id);
    if !keep_history || transient {
        return;
    }
    let preview = |s: &str| {
        s.split_whitespace()
            .take(128)
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(512)
            .collect()
    };
    let icon = notification.icon.as_ref().and_then(|icon| {
        if icon.width.max(icon.height) <= 64 {
            return Some(icon.clone());
        }
        let source = image::RgbaImage::from_raw(icon.width, icon.height, icon.rgba.clone())?;
        let thumb = image::imageops::thumbnail(&source, 64, 64);
        Some(Icon {
            width: 64,
            height: 64,
            rgba: thumb.into_raw(),
        })
    });
    history.insert(
        0,
        Arc::new(HistoryItem {
            id: notification.id,
            sender: preview(sender),
            summary: preview(&notification.summary),
            body: preview(&notification.body),
            received: std::time::SystemTime::now(),
            icon,
        }),
    );
    history.truncate(64);
}

impl Store {
    pub fn next_id_for(&mut self, replaces_id: u32) -> u32 {
        if replaces_id != 0
            && (self.items.iter().any(|n| n.id == replaces_id)
                || self.history.iter().any(|n| n.id == replaces_id))
        {
            replaces_id
        } else {
            self.next_id = self.next_id.wrapping_add(1);
            self.next_id
        }
    }

    pub fn replace(&mut self, notification: Notification) {
        self.items.retain(|n| n.id != notification.id);
        self.items.insert(0, notification);
    }

    // Banners expire separately. Store only short previews and small thumbnails.
    pub fn remember(&mut self, sender: &str, transient: bool) {
        let Some(n) = self.items.first() else { return };
        push_history(&mut self.history, self.keep_history, n, sender, transient);
    }

    pub fn remember_notification(
        &mut self,
        notification: &Notification,
        sender: &str,
        transient: bool,
    ) {
        push_history(
            &mut self.history,
            self.keep_history,
            notification,
            sender,
            transient,
        );
    }

    pub fn dismiss_popup(&mut self, id: u32) -> bool {
        let before = self.items.len();
        self.items.retain(|n| n.id != id);
        self.items.len() != before
    }

    pub fn remove(&mut self, id: u32) -> bool {
        self.history.retain(|n| n.id != id);
        self.dismiss_popup(id)
    }

    pub fn remove_many(&mut self, ids: &[u32]) {
        self.history.retain(|n| !ids.contains(&n.id));
        self.items.retain(|n| !ids.contains(&n.id));
    }
}

/// The single source of truth for what should be on screen.
pub type Shared = Arc<Mutex<Store>>;

pub fn shared() -> Shared {
    Arc::new(Mutex::new(Store::default()))
}

/// What `dismiss` was asked to take off the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dismiss {
    /// The newest one, which is the panel on top of the stack.
    Newest,
    /// Everything currently shown.
    All,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notification(id: u32, summary: &str) -> Notification {
        Notification {
            id,
            default_action: false,
            app_name: "app".into(),
            summary: summary.into(),
            body: "body".into(),
            timeout: None,
            icon: None,
        }
    }

    #[test]
    fn remember_notification_stores_without_active_popup_and_respects_flags() {
        let mut store = Store::default();
        store.remember_notification(&notification(1, "ignored"), "App", false);
        assert!(store.history.is_empty(), "keep_history defaults to false");

        store.keep_history = true;
        store.remember_notification(&notification(1, "first"), "App", false);
        assert!(store.items.is_empty());
        assert_eq!(store.history.len(), 1);
        assert_eq!(store.history[0].id, 1);
        assert_eq!(store.history[0].summary, "first");

        store.remember_notification(&notification(2, "second"), "App", false);
        assert_eq!(store.history[0].id, 2);
        assert_eq!(store.history[1].id, 1);

        // Replacing an existing entry moves the updated preview to index 0 without duplicating it.
        store.remember_notification(&notification(1, "updated"), "App", false);
        assert_eq!(store.history.len(), 2);
        assert_eq!(store.history[0].id, 1);
        assert_eq!(store.history[0].summary, "updated");
        assert_eq!(store.history[1].id, 2);

        // Transient notification is skipped and removes any prior history entry for the same id.
        store.remember_notification(&notification(1, "ephemeral"), "App", true);
        assert_eq!(store.history.len(), 1);
        assert_eq!(store.history[0].id, 2);

        // History stays capped at 64 entries.
        for id in 10..80 {
            store.remember_notification(&notification(id, "burst"), "App", false);
        }
        assert_eq!(store.history.len(), 64);
        assert_eq!(store.history[0].id, 79);
    }

    #[test]
    fn next_id_for_reuses_ids_in_items_or_history() {
        let mut store = Store::default();
        store.keep_history = true;

        let popup_id = store.next_id_for(0);
        store.replace(notification(popup_id, "popup"));
        assert_eq!(store.next_id_for(popup_id), popup_id);

        let history_id = store.next_id_for(0);
        store.remember_notification(&notification(history_id, "dnd"), "App", false);
        assert_eq!(store.next_id_for(history_id), history_id);

        let fresh = store.next_id_for(999);
        assert_ne!(fresh, 999);
        assert_ne!(fresh, popup_id);
        assert_ne!(fresh, history_id);

        let zero_replacement = store.next_id_for(0);
        assert_ne!(zero_replacement, 0);
        assert_ne!(zero_replacement, fresh);
    }

    #[test]
    fn dismiss_popup_removes_only_from_items() {
        let mut store = Store::default();
        store.keep_history = true;
        let item = notification(7, "hello");
        store.replace(item);
        store.remember("App", false);

        assert!(store.dismiss_popup(7));
        assert!(store.items.is_empty());
        assert_eq!(store.history.len(), 1);
        assert_eq!(store.history[0].id, 7);
        assert!(!store.dismiss_popup(7));
    }
}
