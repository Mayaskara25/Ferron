use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::io::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use calloop::generic::Generic;
use calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction, RegistrationToken};
use calloop_wayland_source::WaylandSource;
use wayland_client::backend::ObjectId;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

use super::ipc::{self, Request, Response};
use super::store::{self, ClipboardKind, ClipboardStore, MAX_IMAGE_BYTES, MAX_TEXT_BYTES};

const MAX_OFFERED_MIMES: usize = 64;
const INLINE_SEND_THRESHOLD: usize = 32 * 1024;
const INTERNAL_OWNER_MIME: &str = "application/x-ferron-clipboard-owner";

const IMAGE_MIMES: &[&str] = &["image/png", "image/webp", "image/jpeg", "image/jpg"];
const TEXT_MIMES: &[&str] = &[
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "STRING",
    "TEXT",
];

struct SocketCleanupGuard(PathBuf);

impl Drop for SocketCleanupGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct ActiveSelection {
    source: ExtDataControlSourceV1,
    offered_mimes: Vec<String>,
    bytes: Arc<[u8]>,
}

struct InFlightTransfer {
    id: u64,
    token: RegistrationToken,
    offer: ExtDataControlOfferV1,
}

struct ClipboardDaemon {
    store: ClipboardStore,
    conn: Connection,
    manager: ExtDataControlManagerV1,
    device: ExtDataControlDeviceV1,
    loop_handle: LoopHandle<'static, ClipboardDaemon>,
    pending_offers: HashMap<ObjectId, Vec<String>>,
    active_selection: Option<ActiveSelection>,
    active_transfer: Option<InFlightTransfer>,
    next_transfer_id: u64,
    finished: bool,
}

impl ClipboardDaemon {
    fn handle_request(&mut self, request: Request, qh: &QueueHandle<Self>) -> Response {
        match request {
            Request::List => Response::List {
                entries: self.store.list_summaries(),
            },
            Request::Copy { id } => match self.set_selection_from_entry(id, qh) {
                Ok(()) => Response::Ok,
                Err(message) => Response::Error { message },
            },
            Request::TogglePin { id } => match self.store.toggle_pin(id) {
                Ok(Some(_)) => Response::Ok,
                Ok(None) => Response::Error {
                    message: format!("clipboard entry {id} not found"),
                },
                Err(message) => Response::Error { message },
            },
            Request::Delete { id } => match self.store.delete(id) {
                Ok(true) => Response::Ok,
                Ok(false) => Response::Error {
                    message: format!("clipboard entry {id} not found"),
                },
                Err(message) => Response::Error { message },
            },
            Request::ClearUnpinned => match self.store.clear_unpinned() {
                Ok(_) => Response::Ok,
                Err(message) => Response::Error { message },
            },
        }
    }

    fn set_selection_from_entry(&mut self, id: u64, qh: &QueueHandle<Self>) -> Result<(), String> {
        let (mime, bytes) = self
            .store
            .load_payload(id)
            .ok_or_else(|| format!("clipboard entry {id} payload is unavailable"))?;

        let source = self.manager.create_data_source(qh, ());
        let mut offered_mimes = Vec::new();
        if mime.starts_with("text/") {
            for m in ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"] {
                source.offer(m.to_owned());
                offered_mimes.push(m.to_owned());
            }
            if !offered_mimes.iter().any(|m| m == &mime) {
                source.offer(mime.clone());
                offered_mimes.push(mime);
            }
        } else {
            source.offer(mime.clone());
            offered_mimes.push(mime);
        }
        source.offer(INTERNAL_OWNER_MIME.to_owned());

        if let Some(previous) = self.active_selection.take() {
            previous.source.destroy();
        }
        self.device.set_selection(Some(&source));
        let _ = self.conn.flush();

        self.active_selection = Some(ActiveSelection {
            source,
            offered_mimes,
            bytes: Arc::from(bytes),
        });
        Ok(())
    }

    fn cancel_active_transfer(&mut self) {
        if let Some(transfer) = self.active_transfer.take() {
            self.loop_handle.remove(transfer.token);
            transfer.offer.destroy();
        }
    }

    fn begin_receive(&mut self, offer: ExtDataControlOfferV1, mimes: &[String]) {
        if is_sensitive_or_self(mimes) {
            offer.destroy();
            return;
        }
        let Some((kind, receive_mime, store_mime)) = choose_mime(mimes) else {
            offer.destroy();
            return;
        };

        self.cancel_active_transfer();

        let Ok((read_end, write_end)) = UnixStream::pair() else {
            offer.destroy();
            return;
        };
        if read_end.set_nonblocking(true).is_err() {
            offer.destroy();
            return;
        }

        offer.receive(receive_mime, write_end.as_fd());
        let _ = self.conn.flush();
        drop(write_end);

        let transfer_id = self.next_transfer_id;
        self.next_transfer_id = self.next_transfer_id.wrapping_add(1);
        let max_bytes = match kind {
            ClipboardKind::Text => MAX_TEXT_BYTES,
            ClipboardKind::Image => MAX_IMAGE_BYTES,
        };
        let mut buffer = Vec::new();
        let mut aborted = false;

        let source = Generic::new(read_end, Interest::READ, Mode::Level);
        let insert = self
            .loop_handle
            .insert_source(source, move |_, stream, daemon| {
                if daemon.active_transfer.as_ref().map(|t| t.id) != Some(transfer_id) {
                    return Ok(PostAction::Remove);
                }

                let mut reader: &UnixStream = stream;
                let mut chunk = [0u8; 16 * 1024];
                let finished = loop {
                    match reader.read(&mut chunk) {
                        Ok(0) => break true,
                        Ok(n) => {
                            if buffer.len().saturating_add(n) > max_bytes {
                                aborted = true;
                                break true;
                            }
                            buffer.extend_from_slice(&chunk[..n]);
                        }
                        Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                        Err(err) if err.kind() == ErrorKind::WouldBlock => break false,
                        Err(_) => {
                            aborted = true;
                            break true;
                        }
                    }
                };

                if !finished {
                    return Ok(PostAction::Continue);
                }

                if let Some(transfer) = daemon.active_transfer.take() {
                    transfer.offer.destroy();
                }
                let payload = std::mem::take(&mut buffer);
                if !aborted && !payload.is_empty() {
                    match kind {
                        ClipboardKind::Text => {
                            if let Ok(text) = String::from_utf8(payload) {
                                if let Err(err) = daemon.store.insert_text(&text, &store_mime) {
                                    eprintln!("ferron-clipboard: skipped text entry: {err}");
                                }
                            }
                        }
                        ClipboardKind::Image => {
                            if let Err(err) = daemon.store.insert_image(&payload, &store_mime) {
                                eprintln!("ferron-clipboard: skipped image entry: {err}");
                            }
                        }
                    }
                }
                Ok(PostAction::Remove)
            });

        match insert {
            Ok(token) => {
                self.active_transfer = Some(InFlightTransfer {
                    id: transfer_id,
                    token,
                    offer,
                });
            }
            Err(_) => {
                offer.destroy();
            }
        }
    }
}

pub fn start() {
    let result = thread::Builder::new()
        .name("ferron-clipboard".into())
        .spawn(|| {
            if let Err(err) = run_daemon() {
                eprintln!("ferron-clipboard: stopped: {err}");
            }
        });
    if let Err(err) = result {
        eprintln!("ferron-clipboard: failed to start daemon thread: {err}");
    }
}

fn run_daemon() -> Result<(), String> {
    let conn = Connection::connect_to_env()
        .map_err(|e| format!("failed to connect to Wayland display: {e}"))?;
    let (globals, event_queue) = registry_queue_init::<ClipboardDaemon>(&conn)
        .map_err(|e| format!("failed to initialize Wayland registry: {e}"))?;
    let qh = event_queue.handle();

    let manager = globals
        .bind::<ExtDataControlManagerV1, _, _>(&qh, 1..=1, ())
        .map_err(|e| format!("ext_data_control_v1 is unavailable: {e}"))?;
    let seat = globals
        .bind::<wl_seat::WlSeat, _, _>(&qh, 1..=1, ())
        .map_err(|e| format!("wl_seat is unavailable: {e}"))?;
    let device = manager.get_data_device(&seat, &qh, ());

    let data_dir = store::default_data_dir()?;
    let store = ClipboardStore::load_or_new(data_dir);

    let socket_path = ipc::default_socket_path();
    let listener: UnixListener = ipc::bind_listener(&socket_path)
        .map_err(|e| format!("failed to bind {}: {e}", socket_path.display()))?;
    let _cleanup = SocketCleanupGuard(socket_path);

    let mut event_loop: EventLoop<'static, ClipboardDaemon> =
        EventLoop::try_new().map_err(|e| format!("failed to create event loop: {e}"))?;
    let loop_handle = event_loop.handle();

    let mut daemon = ClipboardDaemon {
        store,
        conn: conn.clone(),
        manager,
        device,
        loop_handle: loop_handle.clone(),
        pending_offers: HashMap::new(),
        active_selection: None,
        active_transfer: None,
        next_transfer_id: 1,
        finished: false,
    };

    WaylandSource::new(conn, event_queue)
        .insert(loop_handle.clone())
        .map_err(|e| format!("failed to insert Wayland source: {e}"))?;

    let ipc_qh = qh.clone();
    loop_handle
        .insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            move |_, listener, daemon| {
                loop {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let response = match ipc::read_request(&mut stream) {
                                Ok(Some(req)) => daemon.handle_request(req, &ipc_qh),
                                Ok(None) => continue,
                                Err(err) => Response::Error {
                                    message: format!("invalid request: {err}"),
                                },
                            };
                            let _ = ipc::write_response(&mut stream, &response);
                        }
                        Err(err) if err.kind() == ErrorKind::WouldBlock => break,
                        Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|e| format!("failed to insert IPC source: {e}"))?;

    while !daemon.finished {
        event_loop
            .dispatch(None, &mut daemon)
            .map_err(|e| format!("clipboard event loop failed: {e}"))?;
    }

    daemon.cancel_active_transfer();
    if let Some(active) = daemon.active_selection.take() {
        active.source.destroy();
    }
    daemon.pending_offers.clear();
    daemon.device.destroy();
    daemon.manager.destroy();
    Ok(())
}

fn is_sensitive_or_self(mimes: &[String]) -> bool {
    mimes.iter().any(|mime| {
        let lower = mime.to_ascii_lowercase();
        lower == INTERNAL_OWNER_MIME
            || lower == "x-kde-passwordmanagerhint"
            || lower == "application/x-qt-windows-mime;value=\"excludeclipboardcontentfrommonitorprocessing\""
    })
}

fn choose_mime(mimes: &[String]) -> Option<(ClipboardKind, String, String)> {
    for preferred in IMAGE_MIMES {
        if let Some(found) = mimes.iter().find(|m| m.eq_ignore_ascii_case(preferred)) {
            let canonical = if *preferred == "image/jpg" {
                "image/jpeg"
            } else {
                *preferred
            };
            return Some((ClipboardKind::Image, found.clone(), canonical.to_owned()));
        }
    }
    for preferred in TEXT_MIMES {
        if let Some(found) = mimes.iter().find(|m| m.eq_ignore_ascii_case(preferred)) {
            return Some((
                ClipboardKind::Text,
                found.clone(),
                "text/plain;charset=utf-8".to_owned(),
            ));
        }
    }
    None
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for ClipboardDaemon {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for ClipboardDaemon {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlManagerV1, ()> for ClipboardDaemon {
    fn event(
        _: &mut Self,
        _: &ExtDataControlManagerV1,
        _: <ExtDataControlManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for ClipboardDaemon {
    event_created_child!(ClipboardDaemon, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);

    fn event(
        daemon: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::DataOffer { id } => {
                daemon.pending_offers.insert(id.id(), Vec::new());
            }
            ext_data_control_device_v1::Event::Selection { id } => {
                if let Some(offer) = id {
                    let mimes = daemon
                        .pending_offers
                        .remove(&offer.id())
                        .unwrap_or_default();
                    daemon.begin_receive(offer, &mimes);
                } else {
                    daemon.cancel_active_transfer();
                }
            }
            ext_data_control_device_v1::Event::PrimarySelection { id } => {
                if let Some(offer) = id {
                    daemon.pending_offers.remove(&offer.id());
                    offer.destroy();
                }
            }
            ext_data_control_device_v1::Event::Finished => {
                daemon.finished = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtDataControlOfferV1, ()> for ClipboardDaemon {
    fn event(
        daemon: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            if let Some(mimes) = daemon.pending_offers.get_mut(&offer.id()) {
                if mimes.len() < MAX_OFFERED_MIMES {
                    mimes.push(mime_type);
                }
            }
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for ClipboardDaemon {
    fn event(
        daemon: &mut Self,
        source: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                if mime_type == INTERNAL_OWNER_MIME {
                    return;
                }
                let Some(active) = daemon
                    .active_selection
                    .as_ref()
                    .filter(|active| active.source == *source)
                else {
                    return;
                };
                if !active.offered_mimes.iter().any(|m| m == &mime_type) {
                    return;
                }
                if active.bytes.len() <= INLINE_SEND_THRESHOLD {
                    let mut file = fs::File::from(fd);
                    let _ = file.write_all(&active.bytes);
                } else {
                    let bytes = Arc::clone(&active.bytes);
                    let _ = thread::Builder::new()
                        .name("ferron-clip-send".into())
                        .spawn(move || {
                            let mut file = fs::File::from(fd);
                            let _ = file.write_all(&bytes);
                        });
                }
            }
            ext_data_control_source_v1::Event::Cancelled => {
                if daemon
                    .active_selection
                    .as_ref()
                    .is_some_and(|active| active.source == *source)
                {
                    daemon.active_selection = None;
                }
                source.destroy();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_sensitive_and_internal_owner_mimes() {
        assert!(is_sensitive_or_self(&[
            "text/plain".into(),
            "x-kde-passwordManagerHint".into()
        ]));
        assert!(is_sensitive_or_self(&[
            "text/plain".into(),
            INTERNAL_OWNER_MIME.into()
        ]));
        assert!(is_sensitive_or_self(&[
            "application/x-qt-windows-mime;value=\"ExcludeClipboardContentFromMonitorProcessing\""
                .into()
        ]));
        assert!(!is_sensitive_or_self(&["text/plain;charset=utf-8".into()]));
    }

    #[test]
    fn chooses_preferred_image_and_text_mimes() {
        let mimes = vec![
            "text/plain".to_owned(),
            "image/png".to_owned(),
            "text/html".to_owned(),
        ];
        assert_eq!(
            choose_mime(&mimes),
            Some((
                ClipboardKind::Image,
                "image/png".to_owned(),
                "image/png".to_owned()
            ))
        );

        let text_mimes = vec!["UTF8_STRING".to_owned(), "text/html".to_owned()];
        assert_eq!(
            choose_mime(&text_mimes),
            Some((
                ClipboardKind::Text,
                "UTF8_STRING".to_owned(),
                "text/plain;charset=utf-8".to_owned()
            ))
        );
    }
}
