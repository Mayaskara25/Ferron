use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::store::{self, ClipboardStore, ClipboardSummary};

const MAX_REQUEST_BYTES: u64 = 64 * 1024;
const CLIENT_TIMEOUT: Duration = Duration::from_millis(500);
const SERVER_READ_TIMEOUT: Duration = Duration::from_millis(200);
const SERVER_WRITE_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    List,
    Copy { id: u64 },
    TogglePin { id: u64 },
    Delete { id: u64 },
    ClearUnpinned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    List { entries: Vec<ClipboardSummary> },
    Ok,
    Error { message: String },
}

enum SendError {
    Unavailable(String),
    Failed(String),
}

pub fn default_socket_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        PathBuf::from(dir).join("ferron-clipboard.sock")
    } else {
        PathBuf::from(format!(
            "/tmp/ferron-clipboard-{}.sock",
            users::get_current_uid()
        ))
    }
}

pub fn bind_listener(path: &Path) -> io::Result<UnixListener> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path.exists() {
        if UnixStream::connect(path).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                "clipboard daemon is already running",
            ));
        }
        let _ = fs::remove_file(path);
    }
    let listener = UnixListener::bind(path)?;
    #[cfg(unix)]
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    listener.set_nonblocking(true)?;
    Ok(listener)
}

pub fn read_request(stream: &mut UnixStream) -> io::Result<Option<Request>> {
    stream.set_read_timeout(Some(SERVER_READ_TIMEOUT))?;
    let mut line = String::new();
    let mut reader = BufReader::new(stream.take(MAX_REQUEST_BYTES));
    let n = reader.read_line(&mut line)?;
    if n == 0 || line.trim().is_empty() {
        return Ok(None);
    }
    let request = serde_json::from_str::<Request>(&line)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some(request))
}

pub fn write_response(stream: &mut UnixStream, response: &Response) -> io::Result<()> {
    stream.set_write_timeout(Some(SERVER_WRITE_TIMEOUT))?;
    let mut payload =
        serde_json::to_vec(response).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    payload.push(b'\n');
    stream.write_all(&payload)?;
    stream.flush()
}

pub struct ClipboardClient {
    socket_path: PathBuf,
    data_dir: Option<PathBuf>,
}

impl Default for ClipboardClient {
    fn default() -> Self {
        Self::default_client()
    }
}

impl ClipboardClient {
    pub fn default_client() -> Self {
        Self {
            socket_path: default_socket_path(),
            data_dir: store::default_data_dir().ok(),
        }
    }

    pub fn with_paths(socket_path: PathBuf, data_dir: Option<PathBuf>) -> Self {
        Self {
            socket_path,
            data_dir,
        }
    }

    fn send(&self, request: &Request) -> Result<Response, SendError> {
        let mut stream = UnixStream::connect(&self.socket_path)
            .map_err(|e| SendError::Unavailable(format!("clipboard service unavailable: {e}")))?;
        let _ = stream.set_read_timeout(Some(CLIENT_TIMEOUT));
        let _ = stream.set_write_timeout(Some(CLIENT_TIMEOUT));

        let mut payload = serde_json::to_vec(request)
            .map_err(|e| SendError::Failed(format!("failed to encode request: {e}")))?;
        payload.push(b'\n');
        stream
            .write_all(&payload)
            .and_then(|()| stream.flush())
            .map_err(|e| SendError::Failed(format!("failed to send clipboard request: {e}")))?;

        let mut line = String::new();
        BufReader::new(&mut stream)
            .read_line(&mut line)
            .map_err(|e| SendError::Failed(format!("failed to read clipboard response: {e}")))?;
        if line.trim().is_empty() {
            return Err(SendError::Failed(
                "clipboard service closed connection".to_owned(),
            ));
        }
        serde_json::from_str::<Response>(&line)
            .map_err(|e| SendError::Failed(format!("invalid clipboard response: {e}")))
    }

    pub fn list(&self) -> Result<Vec<ClipboardSummary>, String> {
        match self.send(&Request::List) {
            Ok(Response::List { entries }) => Ok(entries),
            Ok(Response::Error { message }) => Err(message),
            Ok(Response::Ok) => Err("unexpected clipboard response".to_owned()),
            Err(SendError::Failed(err)) => Err(err),
            Err(SendError::Unavailable(err)) => {
                if let Some(dir) = &self.data_dir {
                    Ok(ClipboardStore::load_or_new(dir.clone()).list_summaries())
                } else {
                    Err(err)
                }
            }
        }
    }

    pub fn copy(&self, id: u64) -> Result<(), String> {
        match self.send(&Request::Copy { id }) {
            Ok(Response::Ok) => Ok(()),
            Ok(Response::Error { message }) => Err(message),
            Ok(Response::List { .. }) => Err("unexpected clipboard response".to_owned()),
            Err(SendError::Unavailable(err) | SendError::Failed(err)) => Err(err),
        }
    }

    pub fn toggle_pin(&self, id: u64) -> Result<(), String> {
        match self.send(&Request::TogglePin { id }) {
            Ok(Response::Ok) => Ok(()),
            Ok(Response::Error { message }) => Err(message),
            Ok(Response::List { .. }) => Err("unexpected clipboard response".to_owned()),
            Err(SendError::Failed(err)) => Err(err),
            Err(SendError::Unavailable(err)) => {
                if let Some(dir) = &self.data_dir {
                    let mut store = ClipboardStore::load_or_new(dir.clone());
                    store.toggle_pin(id).map(|_| ())
                } else {
                    Err(err)
                }
            }
        }
    }

    pub fn delete(&self, id: u64) -> Result<(), String> {
        match self.send(&Request::Delete { id }) {
            Ok(Response::Ok) => Ok(()),
            Ok(Response::Error { message }) => Err(message),
            Ok(Response::List { .. }) => Err("unexpected clipboard response".to_owned()),
            Err(SendError::Failed(err)) => Err(err),
            Err(SendError::Unavailable(err)) => {
                if let Some(dir) = &self.data_dir {
                    let mut store = ClipboardStore::load_or_new(dir.clone());
                    store.delete(id).map(|_| ())
                } else {
                    Err(err)
                }
            }
        }
    }

    pub fn clear_unpinned(&self) -> Result<(), String> {
        match self.send(&Request::ClearUnpinned) {
            Ok(Response::Ok) => Ok(()),
            Ok(Response::Error { message }) => Err(message),
            Ok(Response::List { .. }) => Err("unexpected clipboard response".to_owned()),
            Err(SendError::Failed(err)) => Err(err),
            Err(SendError::Unavailable(err)) => {
                if let Some(dir) = &self.data_dir {
                    let mut store = ClipboardStore::load_or_new(dir.clone());
                    store.clear_unpinned().map(|_| ())
                } else {
                    Err(err)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::store::ClipboardKind;
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;

    fn temp_path(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "ferron_clipboard_ipc_{label}_{}_{n}.sock",
            std::process::id()
        ))
    }

    #[test]
    fn json_roundtrip_for_requests_and_responses() {
        let requests = [
            Request::List,
            Request::Copy { id: 7 },
            Request::TogglePin { id: 8 },
            Request::Delete { id: 9 },
            Request::ClearUnpinned,
        ];
        for req in requests {
            let encoded = serde_json::to_string(&req).unwrap();
            let decoded: Request = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, req);
        }

        let summary = ClipboardSummary {
            id: 1,
            kind: ClipboardKind::Text,
            mime: "text/plain;charset=utf-8".to_owned(),
            preview: "hello".to_owned(),
            image_path: None,
            width: None,
            height: None,
            byte_size: 5,
            pinned: true,
            created_at: 1234,
        };
        let responses = [
            Response::List {
                entries: vec![summary],
            },
            Response::Ok,
            Response::Error {
                message: "boom".to_owned(),
            },
        ];
        for resp in responses {
            let encoded = serde_json::to_string(&resp).unwrap();
            let decoded: Response = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, resp);
        }
    }

    #[test]
    fn client_and_server_communicate_over_unix_socket() {
        let sock = temp_path("roundtrip");
        let listener = bind_listener(&sock).unwrap();
        listener.set_nonblocking(false).unwrap();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_request(&mut stream).unwrap().unwrap();
            assert_eq!(req, Request::Copy { id: 42 });
            write_response(&mut stream, &Response::Ok).unwrap();
        });

        let client = ClipboardClient::with_paths(sock.clone(), None);
        assert_eq!(client.copy(42), Ok(()));
        server.join().unwrap();
        let _ = fs::remove_file(&sock);
    }

    #[test]
    fn client_falls_back_to_disk_when_socket_is_absent() {
        let sock = temp_path("absent");
        let dir = std::env::temp_dir().join(format!(
            "ferron_clipboard_ipc_fallback_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let mut store = ClipboardStore::load_or_new(dir.clone());
        let id = store
            .insert_text("offline item", "text/plain")
            .unwrap()
            .unwrap();

        let client = ClipboardClient::with_paths(sock, Some(dir.clone()));
        let entries = client.list().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, id);

        client.toggle_pin(id).unwrap();
        assert!(client.list().unwrap()[0].pinned);

        client.delete(id).unwrap();
        assert!(client.list().unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
