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

#[derive(Default)]
pub struct Store {
    pub items: Vec<Notification>,
    next_id: u32,
}

impl Store {
    pub fn next_id_for(&mut self, replaces_id: u32) -> u32 {
        if replaces_id != 0 && self.items.iter().any(|n| n.id == replaces_id) {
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

    pub fn remove(&mut self, id: u32) -> bool {
        let before = self.items.len();
        self.items.retain(|n| n.id != id);
        self.items.len() != before
    }

    pub fn remove_many(&mut self, ids: &[u32]) {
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
