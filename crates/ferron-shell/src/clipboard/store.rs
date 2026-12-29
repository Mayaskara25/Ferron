use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Cursor, Write};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use image::{ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};

pub const MAX_UNPINNED: usize = 100;
pub const INLINE_TEXT_LIMIT: usize = 4096;
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;
pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const PREVIEW_MAX_CHARS: usize = 160;
const INDEX_FILE: &str = "history.json";
const IMAGES_DIR: &str = "images";
const BLOBS_DIR: &str = "blobs";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardKind {
    Text,
    Image,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub id: u64,
    pub kind: ClipboardKind,
    pub hash: String,
    pub mime: String,
    pub preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    pub byte_size: u64,
    pub pinned: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardSummary {
    pub id: u64,
    pub kind: ClipboardKind,
    pub mime: String,
    pub preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    pub byte_size: u64,
    pub pinned: bool,
    pub created_at: i64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedIndex {
    next_id: u64,
    entries: Vec<ClipboardEntry>,
}

pub struct ClipboardStore {
    dir: PathBuf,
    next_id: u64,
    entries: Vec<ClipboardEntry>,
}

impl ClipboardStore {
    pub fn load_or_new(dir: PathBuf) -> Self {
        if let Err(err) = ensure_dir_0700(&dir) {
            eprintln!(
                "ferron-clipboard: could not create data directory {}: {err}",
                dir.display()
            );
        }

        let index_path = dir.join(INDEX_FILE);
        let parsed = match fs::read(&index_path) {
            Ok(bytes) => match serde_json::from_slice::<PersistedIndex>(&bytes) {
                Ok(index) => index,
                Err(err) => {
                    eprintln!(
                        "ferron-clipboard: ignoring corrupt history index {}: {err}",
                        index_path.display()
                    );
                    PersistedIndex::default()
                }
            },
            Err(err) if err.kind() == io::ErrorKind::NotFound => PersistedIndex::default(),
            Err(err) => {
                eprintln!(
                    "ferron-clipboard: could not read history index {}: {err}",
                    index_path.display()
                );
                PersistedIndex::default()
            }
        };

        let max_id = parsed.entries.iter().map(|e| e.id).max().unwrap_or(0);
        let mut store = Self {
            dir,
            next_id: parsed.next_id.max(max_id.saturating_add(1)).max(1),
            entries: parsed.entries,
        };
        store.sort_entries();
        store
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn entries(&self) -> &[ClipboardEntry] {
        &self.entries
    }

    pub fn insert_text(&mut self, text: &str, mime: &str) -> Result<Option<u64>, String> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        if text.len() > MAX_TEXT_BYTES {
            return Err(format!("text entry exceeds {} byte limit", MAX_TEXT_BYTES));
        }

        let hash = sha256_hex(text.as_bytes());
        let now = unix_time();
        let canonical_mime = if mime.trim().is_empty() {
            "text/plain;charset=utf-8"
        } else {
            mime
        };

        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.kind == ClipboardKind::Text && e.hash == hash)
        {
            let mut entry = self.entries.remove(pos);
            entry.created_at = now;
            entry.mime = canonical_mime.to_owned();
            if text.len() > INLINE_TEXT_LIMIT {
                let rel = format!("{BLOBS_DIR}/{hash}.txt");
                let full_path = self.dir.join(&rel);
                if !full_path.is_file() {
                    write_atomic_0600(&full_path, text.as_bytes())
                        .map_err(|e| format!("failed to write clipboard text blob: {e}"))?;
                }
                entry.inline_text = None;
                entry.blob_file = Some(rel);
            }
            let id = entry.id;
            self.entries.insert(0, entry);
            self.sort_entries();
            self.persist()?;
            return Ok(Some(id));
        }

        let (inline_text, blob_file) = if text.len() <= INLINE_TEXT_LIMIT {
            (Some(text.to_owned()), None)
        } else {
            let rel = format!("{BLOBS_DIR}/{hash}.txt");
            let full_path = self.dir.join(&rel);
            write_atomic_0600(&full_path, text.as_bytes())
                .map_err(|e| format!("failed to write clipboard text blob: {e}"))?;
            (None, Some(rel))
        };

        let id = self.allocate_id();
        let entry = ClipboardEntry {
            id,
            kind: ClipboardKind::Text,
            hash,
            mime: canonical_mime.to_owned(),
            preview: make_text_preview(text),
            inline_text,
            blob_file,
            width: None,
            height: None,
            byte_size: text.len() as u64,
            pinned: false,
            created_at: now,
        };
        self.entries.insert(0, entry);
        let removed_blobs = self.evict_unpinned();
        self.sort_entries();
        self.persist()?;
        self.remove_unreferenced_blobs(removed_blobs);
        Ok(Some(id))
    }

    pub fn insert_image(&mut self, bytes: &[u8], mime: &str) -> Result<Option<u64>, String> {
        if bytes.is_empty() {
            return Ok(None);
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(format!(
                "image entry exceeds {} byte limit",
                MAX_IMAGE_BYTES
            ));
        }

        let (format, ext, canonical_mime) = image_format_and_ext(mime, bytes)
            .ok_or_else(|| format!("unsupported image format: {mime}"))?;
        let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
            .into_dimensions()
            .map_err(|e| format!("invalid image data: {e}"))?;
        if width == 0 || height == 0 {
            return Err("image has zero dimensions".to_owned());
        }

        let hash = sha256_hex(bytes);
        let now = unix_time();
        let rel = format!("{IMAGES_DIR}/{hash}.{ext}");
        let full_path = self.dir.join(&rel);

        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.kind == ClipboardKind::Image && e.hash == hash)
        {
            let mut entry = self.entries.remove(pos);
            entry.created_at = now;
            if !full_path.is_file() {
                write_atomic_0600(&full_path, bytes)
                    .map_err(|e| format!("failed to write clipboard image: {e}"))?;
                entry.blob_file = Some(rel);
            }
            let id = entry.id;
            self.entries.insert(0, entry);
            self.sort_entries();
            self.persist()?;
            return Ok(Some(id));
        }

        if !full_path.is_file() {
            write_atomic_0600(&full_path, bytes)
                .map_err(|e| format!("failed to write clipboard image: {e}"))?;
        }

        let id = self.allocate_id();
        let entry = ClipboardEntry {
            id,
            kind: ClipboardKind::Image,
            hash,
            mime: canonical_mime.to_owned(),
            preview: format!("Image ({width}×{height})"),
            inline_text: None,
            blob_file: Some(rel),
            width: Some(width),
            height: Some(height),
            byte_size: bytes.len() as u64,
            pinned: false,
            created_at: now,
        };
        self.entries.insert(0, entry);
        let removed_blobs = self.evict_unpinned();
        self.sort_entries();
        self.persist()?;
        self.remove_unreferenced_blobs(removed_blobs);
        Ok(Some(id))
    }

    pub fn load_payload(&self, id: u64) -> Option<(String, Vec<u8>)> {
        let entry = self.entries.iter().find(|e| e.id == id)?;
        if let Some(text) = &entry.inline_text {
            return Some((entry.mime.clone(), text.as_bytes().to_vec()));
        }
        let rel = entry.blob_file.as_deref()?;
        let path = self.safe_blob_path(rel)?;
        let bytes = fs::read(path).ok()?;
        Some((entry.mime.clone(), bytes))
    }

    pub fn toggle_pin(&mut self, id: u64) -> Result<Option<bool>, String> {
        let Some(pos) = self.entries.iter().position(|e| e.id == id) else {
            return Ok(None);
        };
        let mut entry = self.entries.remove(pos);
        entry.pinned = !entry.pinned;
        let pinned = entry.pinned;
        self.entries.insert(0, entry);
        self.sort_entries();
        self.persist()?;
        Ok(Some(pinned))
    }

    pub fn delete(&mut self, id: u64) -> Result<bool, String> {
        let Some(pos) = self.entries.iter().position(|e| e.id == id) else {
            return Ok(false);
        };
        let removed = self.entries.remove(pos);
        self.persist()?;
        if let Some(blob) = removed.blob_file {
            self.remove_unreferenced_blobs(vec![blob]);
        }
        Ok(true)
    }

    pub fn clear_unpinned(&mut self) -> Result<usize, String> {
        let before = self.entries.len();
        let mut removed_blobs = Vec::new();
        self.entries.retain(|entry| {
            if entry.pinned {
                true
            } else {
                if let Some(blob) = &entry.blob_file {
                    removed_blobs.push(blob.clone());
                }
                false
            }
        });
        let removed = before - self.entries.len();
        if removed > 0 {
            self.persist()?;
            self.remove_unreferenced_blobs(removed_blobs);
        }
        Ok(removed)
    }

    pub fn list_summaries(&self) -> Vec<ClipboardSummary> {
        self.entries
            .iter()
            .map(|entry| {
                let image_path = if entry.kind == ClipboardKind::Image {
                    entry
                        .blob_file
                        .as_deref()
                        .and_then(|rel| self.safe_blob_path(rel))
                } else {
                    None
                };
                ClipboardSummary {
                    id: entry.id,
                    kind: entry.kind,
                    mime: entry.mime.clone(),
                    preview: entry.preview.clone(),
                    image_path,
                    width: entry.width,
                    height: entry.height,
                    byte_size: entry.byte_size,
                    pinned: entry.pinned,
                    created_at: entry.created_at,
                }
            })
            .collect()
    }

    fn allocate_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    fn sort_entries(&mut self) {
        self.entries.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.created_at.cmp(&a.created_at))
        });
    }

    fn evict_unpinned(&mut self) -> Vec<String> {
        self.sort_entries();
        let mut unpinned_seen = 0usize;
        let mut removed_blobs = Vec::new();
        self.entries.retain(|entry| {
            if entry.pinned {
                return true;
            }
            unpinned_seen += 1;
            if unpinned_seen <= MAX_UNPINNED {
                true
            } else {
                if let Some(blob) = &entry.blob_file {
                    removed_blobs.push(blob.clone());
                }
                false
            }
        });
        removed_blobs
    }

    fn remove_unreferenced_blobs(&self, candidates: Vec<String>) {
        if candidates.is_empty() {
            return;
        }
        let referenced: HashSet<&str> = self
            .entries
            .iter()
            .filter_map(|e| e.blob_file.as_deref())
            .collect();
        for rel in candidates {
            if !referenced.contains(rel.as_str()) {
                if let Some(path) = self.safe_blob_path(&rel) {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }

    fn safe_blob_path(&self, rel: &str) -> Option<PathBuf> {
        let rel_path = Path::new(rel);
        if rel_path.is_absolute() {
            return None;
        }
        if rel_path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return None;
        }
        Some(self.dir.join(rel_path))
    }

    fn persist(&self) -> Result<(), String> {
        let index = PersistedIndex {
            next_id: self.next_id,
            entries: self.entries.clone(),
        };
        let bytes = serde_json::to_vec(&index)
            .map_err(|e| format!("failed to serialize clipboard history: {e}"))?;
        let path = self.dir.join(INDEX_FILE);
        write_atomic_0600(&path, &bytes)
            .map_err(|e| format!("failed to save clipboard history: {e}"))
    }
}

pub fn default_data_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .map(|home| home.join(".local/share"))
        })
        .ok_or_else(|| "neither XDG_DATA_HOME nor HOME is set".to_owned())?;
    Ok(base.join("ferron/clipboard"))
}

pub fn unix_time() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn ensure_dir_0700(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn write_atomic_0600(path: &Path, data: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    ensure_dir_0700(parent)?;

    let mut tmp_name = OsString::from(path.as_os_str());
    tmp_name.push(format!(".tmp.{}", std::process::id()));
    let tmp_path = PathBuf::from(tmp_name);

    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    options.mode(0o600);

    let write_res = (|| -> io::Result<()> {
        let mut file = options.open(&tmp_path)?;
        #[cfg(unix)]
        fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))?;
        file.write_all(data)?;
        file.flush()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

fn image_format_and_ext(
    mime: &str,
    bytes: &[u8],
) -> Option<(ImageFormat, &'static str, &'static str)> {
    match mime.trim().to_ascii_lowercase().as_str() {
        "image/png" => Some((ImageFormat::Png, "png", "image/png")),
        "image/webp" => Some((ImageFormat::WebP, "webp", "image/webp")),
        "image/jpeg" | "image/jpg" => Some((ImageFormat::Jpeg, "jpg", "image/jpeg")),
        _ => match image::guess_format(bytes).ok()? {
            ImageFormat::Png => Some((ImageFormat::Png, "png", "image/png")),
            ImageFormat::WebP => Some((ImageFormat::WebP, "webp", "image/webp")),
            ImageFormat::Jpeg => Some((ImageFormat::Jpeg, "jpg", "image/jpeg")),
            _ => None,
        },
    }
}

fn make_text_preview(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut pending_space = false;
    let mut truncated = false;

    for ch in text.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            if count >= PREVIEW_MAX_CHARS {
                truncated = true;
                break;
            }
            out.push(' ');
            count += 1;
            pending_space = false;
        }
        if count >= PREVIEW_MAX_CHARS {
            truncated = true;
            break;
        }
        out.push(ch);
        count += 1;
    }

    if truncated {
        out.push('…');
    }
    out
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

const SHA256_H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

pub fn sha256_hex(data: &[u8]) -> String {
    let mut state = SHA256_H0;
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.chunks_exact(64) {
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    let mut hex = String::with_capacity(64);
    for word in state {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{word:08x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "ferron_clipboard_store_{label}_{}_{n}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tiny_png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(width, height, image::Rgba(color));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn inserts_deduplicates_and_preserves_pin() {
        let tmp = TempDir::new("dedup");
        let mut store = ClipboardStore::load_or_new(tmp.0.clone());

        assert_eq!(store.insert_text("   \n\t ", "text/plain").unwrap(), None);
        let first = store
            .insert_text("alpha", "text/plain;charset=utf-8")
            .unwrap()
            .unwrap();
        let second = store
            .insert_text("beta", "text/plain;charset=utf-8")
            .unwrap()
            .unwrap();
        assert_eq!(store.toggle_pin(first).unwrap(), Some(true));

        let dup = store
            .insert_text("alpha", "text/plain;charset=utf-8")
            .unwrap()
            .unwrap();
        assert_eq!(dup, first);
        assert_eq!(store.entries().len(), 2);
        assert_eq!(store.entries()[0].id, first);
        assert!(store.entries()[0].pinned);
        assert_eq!(store.entries()[1].id, second);

        let third = store.insert_text("gamma", "text/plain").unwrap().unwrap();
        assert_eq!(store.entries()[0].id, first);
        assert_eq!(store.entries()[1].id, third);
        assert_eq!(store.entries()[2].id, second);
    }

    #[test]
    fn large_text_spills_to_disk_and_loads_on_demand() {
        let tmp = TempDir::new("spill");
        let mut store = ClipboardStore::load_or_new(tmp.0.clone());
        let large = "x".repeat(INLINE_TEXT_LIMIT + 512);

        let id = store
            .insert_text(&large, "text/plain;charset=utf-8")
            .unwrap()
            .unwrap();
        let entry = &store.entries()[0];
        assert!(entry.inline_text.is_none());
        let blob = entry.blob_file.as_ref().unwrap().clone();
        assert!(blob.starts_with("blobs/"));
        assert!(tmp.0.join(&blob).is_file());

        let (mime, payload) = store.load_payload(id).unwrap();
        assert_eq!(mime, "text/plain;charset=utf-8");
        assert_eq!(payload, large.as_bytes());

        assert!(store.delete(id).unwrap());
        assert!(!tmp.0.join(&blob).exists());
    }

    #[test]
    fn inserts_image_probes_dimensions_and_cleans_up_on_delete() {
        let tmp = TempDir::new("image");
        let mut store = ClipboardStore::load_or_new(tmp.0.clone());
        let png = tiny_png(4, 2, [255, 0, 0, 255]);

        let id = store.insert_image(&png, "image/png").unwrap().unwrap();
        let summary = &store.list_summaries()[0];
        assert_eq!(summary.kind, ClipboardKind::Image);
        assert_eq!(summary.width, Some(4));
        assert_eq!(summary.height, Some(2));
        let path = summary.image_path.clone().unwrap();
        assert!(path.is_file());

        let (mime, loaded) = store.load_payload(id).unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(loaded, png);

        assert!(store.delete(id).unwrap());
        assert!(!path.exists());
    }

    #[test]
    fn evicts_unpinned_entries_keeping_pinned_and_removing_orphan_blobs() {
        let tmp = TempDir::new("evict");
        let mut store = ClipboardStore::load_or_new(tmp.0.clone());

        let pinned_id = store.insert_text("keep me", "text/plain").unwrap().unwrap();
        store.toggle_pin(pinned_id).unwrap();

        let mut spilled_paths = Vec::new();
        for i in 0..(MAX_UNPINNED + 5) {
            let text = format!("{i:04}{}", "a".repeat(INLINE_TEXT_LIMIT));
            store.insert_text(&text, "text/plain").unwrap().unwrap();
            if i == 0 {
                let rel = store
                    .entries()
                    .iter()
                    .find(|e| e.preview.starts_with("0000"))
                    .unwrap()
                    .blob_file
                    .clone()
                    .unwrap();
                spilled_paths.push(tmp.0.join(rel));
            }
        }

        assert_eq!(
            store.entries().iter().filter(|e| !e.pinned).count(),
            MAX_UNPINNED
        );
        assert!(
            store
                .entries()
                .iter()
                .any(|e| e.id == pinned_id && e.pinned)
        );
        for path in spilled_paths {
            assert!(!path.exists());
        }
    }

    #[test]
    fn clear_unpinned_preserves_pinned_entries() {
        let tmp = TempDir::new("clear");
        let mut store = ClipboardStore::load_or_new(tmp.0.clone());

        let p = store.insert_text("pinned", "text/plain").unwrap().unwrap();
        store.toggle_pin(p).unwrap();
        let png = tiny_png(2, 2, [0, 255, 0, 255]);
        store.insert_image(&png, "image/png").unwrap().unwrap();
        let img_path = store
            .list_summaries()
            .into_iter()
            .find(|s| s.kind == ClipboardKind::Image)
            .unwrap()
            .image_path
            .unwrap();

        assert_eq!(store.clear_unpinned().unwrap(), 1);
        assert_eq!(store.entries().len(), 1);
        assert_eq!(store.entries()[0].id, p);
        assert!(!img_path.exists());
    }

    #[test]
    fn reload_roundtrip_and_corrupt_json_recovery() {
        let tmp = TempDir::new("reload");
        let id = {
            let mut store = ClipboardStore::load_or_new(tmp.0.clone());
            let id = store
                .insert_text("persisted", "text/plain")
                .unwrap()
                .unwrap();
            store.toggle_pin(id).unwrap();
            id
        };

        let reloaded = ClipboardStore::load_or_new(tmp.0.clone());
        assert_eq!(reloaded.entries().len(), 1);
        assert_eq!(reloaded.entries()[0].id, id);
        assert!(reloaded.entries()[0].pinned);

        fs::write(tmp.0.join(INDEX_FILE), b"{not valid json").unwrap();
        let recovered = ClipboardStore::load_or_new(tmp.0.clone());
        assert!(recovered.entries().is_empty());
    }

    #[test]
    fn enforces_size_caps() {
        let tmp = TempDir::new("caps");
        let mut store = ClipboardStore::load_or_new(tmp.0.clone());
        let too_big_text = "x".repeat(MAX_TEXT_BYTES + 1);
        assert!(store.insert_text(&too_big_text, "text/plain").is_err());
        let too_big_image = vec![0u8; MAX_IMAGE_BYTES + 1];
        assert!(store.insert_image(&too_big_image, "image/png").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn creates_dir_and_files_with_private_permissions() {
        let tmp = TempDir::new("perms");
        let mut store = ClipboardStore::load_or_new(tmp.0.clone());
        let large = "z".repeat(INLINE_TEXT_LIMIT + 16);
        store.insert_text(&large, "text/plain").unwrap().unwrap();

        let dir_mode = fs::metadata(&tmp.0).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);

        let index_mode = fs::metadata(tmp.0.join(INDEX_FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(index_mode, 0o600);

        let blob = store.entries()[0].blob_file.as_ref().unwrap();
        let blob_mode = fs::metadata(tmp.0.join(blob)).unwrap().permissions().mode() & 0o777;
        assert_eq!(blob_mode, 0o600);
    }

    #[test]
    fn preview_collapses_whitespace_and_truncates_utf8_safely() {
        let input = format!("hello   \n\t world {}", "é".repeat(PREVIEW_MAX_CHARS + 10));
        let preview = make_text_preview(&input);
        assert!(preview.starts_with("hello world "));
        assert!(preview.ends_with('…'));
        assert!(preview.chars().count() <= PREVIEW_MAX_CHARS + 1);
    }
}
