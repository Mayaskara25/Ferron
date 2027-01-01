//! Lists, installs and updates the extensions built by GitHub Actions.
use crate::extension::{self, Manifest};
use cpui::{Bitmap, Ui};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    env, fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const URL: &str = "https://ferronos.github.io/ferron-extension/v2";
const MAX_CATALOG: usize = 1024 * 1024;
const MAX_PROGRAM: usize = 32 * 1024 * 1024;
const MAX_PREVIEW: usize = 512 * 1024;
const INTERVAL: Duration = Duration::from_secs(900);
const RETRY: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Asset {
    path: String,
    sha256: String,
    size: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Previews {
    dark: Asset,
    light: Asset,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    #[serde(flatten)]
    manifest: Manifest,
    /// Programs by target, such as x86_64-linux.
    files: HashMap<String, Asset>,
    previews: Previews,
}

fn text(value: &str, limit: usize) -> bool {
    (1..=limit).contains(&value.len()) && !value.chars().any(char::is_control)
}

fn valid(entry: &Entry) -> bool {
    let m = &entry.manifest;
    let prefix = format!("files/{}/{}/", m.id, m.version);
    let asset = |asset: &Asset, limit: usize| {
        asset
            .path
            .strip_prefix(&prefix)
            .is_some_and(|name| {
                text(name, 48)
                    && !name.starts_with('.')
                    && name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            })
            && asset.sha256.len() == 64
            && asset.sha256.bytes().all(|c| c.is_ascii_hexdigit())
            && (1..=limit).contains(&asset.size)
    };
    let key = |key: &str| {
        text(key, 32)
            && key
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    };
    m.schema == 2
        && extension::valid_id(&m.id)
        && m.id.ends_with(&format!("-{}", m.kind))
        && text(&m.name, 48)
        && text(&m.description, 240)
        && version(&m.version).is_some()
        && m.keywords.len() <= 16
        && m.settings.len() <= 8
        && m.settings.iter().all(|s| key(&s.key) && text(&s.label, 48))
        && m.actions.len() <= 8
        && m.actions.iter().all(|a| key(&a.id) && text(&a.label, 48))
        && entry.files.values().all(|f| asset(f, MAX_PROGRAM))
        && asset(&entry.previews.dark, MAX_PREVIEW)
        && asset(&entry.previews.light, MAX_PREVIEW)
}

fn version(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = text
        .split('.')
        .map(|n| {
            (1..=5)
                .contains(&n.len())
                .then(|| n.parse().ok())
                .flatten()
        })
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn parse(bytes: &[u8]) -> Option<Vec<Entry>> {
    let entries: Vec<Entry> = serde_json::from_slice(bytes).ok()?;
    let ids: HashSet<&str> = entries.iter().map(|e| e.manifest.id.as_str()).collect();
    ((1..=256).contains(&entries.len())
        && ids.len() == entries.len()
        && entries.iter().all(valid))
    .then_some(entries)
}

/// Reads a published file. FERRON_CATALOG_DIR selects a local build instead.
fn fetch(path: &str, limit: usize) -> Result<Vec<u8>, String> {
    let data = if let Some(dir) = env::var_os("FERRON_CATALOG_DIR") {
        fs::read(Path::new(&dir).join(path)).map_err(|e| e.to_string())?
    } else {
        let output = Command::new("curl")
            .args(["-q", "--fail", "--silent", "--proto", "=https"])
            .args(["--connect-timeout", "8", "--max-time", "120"])
            .args(["--max-filesize", &limit.to_string()])
            .arg(format!("{URL}/{path}"))
            .output()
            .map_err(|e| format!("Could not run curl ({e})"))?;
        if !output.status.success() {
            return Err("Download failed. Check your connection and try again.".into());
        }
        output.stdout
    };
    if data.len() > limit {
        return Err("The download is too large.".into());
    }
    Ok(data)
}

fn fetch_asset(asset: &Asset) -> Result<Vec<u8>, String> {
    let data = fetch(&asset.path, asset.size)?;
    let hash: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if data.len() != asset.size || !hash.eq_ignore_ascii_case(&asset.sha256) {
        return Err("The download does not match its checksum. Try again later.".into());
    }
    Ok(data)
}

fn cache() -> Option<PathBuf> {
    env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .map(|dir| dir.join("ferron/extensions"))
}

fn store(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    io::Write::write_all(&mut tmp, data)?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

fn fetch_catalog() -> Option<Vec<Entry>> {
    let data = fetch("catalog.json", MAX_CATALOG).ok()?;
    let entries = parse(&data)?;
    if let Some(dir) = cache() {
        let _ = store(&dir.join("catalog.json"), &data);
    }
    Some(entries)
}

fn fetch_preview(asset: &Asset) -> Option<Bitmap> {
    // Content-addressed, so a cached file never goes stale.
    let file = cache()?.join(format!("{}.png", asset.sha256.to_lowercase()));
    let data = fs::read(&file).ok().or_else(|| {
        let data = fetch_asset(asset).ok()?;
        let _ = store(&file, &data);
        Some(data)
    })?;
    Bitmap::from_png(&data).ok()
}

/// Replaces an installed version in one step. The shell notices the new program.
fn install_files(root: &Path, manifest: &Manifest, program: &[u8]) -> io::Result<()> {
    fs::create_dir_all(root)?;
    let stage = tempfile::Builder::new().prefix(".install-").tempdir_in(root)?;
    let new = stage.path().join("new");
    fs::create_dir(&new)?;
    fs::write(new.join("extension"), program)?;
    fs::set_permissions(new.join("extension"), fs::Permissions::from_mode(0o755))?;
    fs::write(new.join("manifest.json"), serde_json::to_vec(manifest)?)?;
    let target = root.join(&manifest.id);
    let old = stage.path().join("old");
    let replaced = match fs::rename(&target, &old) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    fs::rename(&new, &target).inspect_err(|_| {
        if replaced {
            let _ = fs::rename(&old, &target);
        }
    })
}

fn install(entry: &Entry) -> Result<(), String> {
    let target = format!("{}-linux", env::consts::ARCH);
    let asset = entry
        .files
        .get(&target)
        .ok_or_else(|| format!("Not available for {target}."))?;
    let program = fetch_asset(asset)?;
    install_files(&extension::root(), &entry.manifest, &program).map_err(|e| e.to_string())
}

/// Markers written while extensions were part of the shell.
fn legacy(id: &str) -> Option<PathBuf> {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|dir| dir.join("ferron/extensions").join(format!("{id}.json")))
}

enum Done {
    Catalog(Option<Vec<Entry>>),
    Preview(String, bool, Option<Bitmap>),
    Install(String, Result<(), String>),
    Action(Result<String, String>),
    /// All pictures of a theme were sent.
    Loaded,
}

pub struct Market {
    entries: Vec<Entry>,
    installed: HashMap<String, Manifest>,
    previews: HashMap<(String, bool), Option<Bitmap>>,
    installing: HashSet<String>,
    errors: HashMap<String, String>,
    sender: mpsc::Sender<Done>,
    done: mpsc::Receiver<Done>,
    jobs: usize,
    next: Instant,
    offline: bool,
}

impl Default for Market {
    fn default() -> Self {
        let (sender, done) = mpsc::channel();
        let installed = fs::read_dir(extension::root())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|dir| extension::installed(dir.file_name().to_str()?))
            .map(|m| (m.id.clone(), m))
            .collect();
        Self {
            entries: cache()
                .and_then(|dir| fs::read(dir.join("catalog.json")).ok())
                .and_then(|data| parse(&data))
                .unwrap_or_default(),
            installed,
            previews: HashMap::new(),
            installing: HashSet::new(),
            errors: HashMap::new(),
            sender,
            done,
            jobs: 0,
            next: Instant::now(),
            offline: false,
        }
    }
}

impl Market {
    fn spawn(&mut self, job: impl FnOnce(&mpsc::Sender<Done>) + Send + 'static) {
        let sender = self.sender.clone();
        let started = thread::Builder::new()
            .name("extensions".into())
            .spawn(move || job(&sender));
        self.jobs += usize::from(started.is_ok());
    }

    pub fn refresh(&mut self, ui: &mut Ui) {
        while let Ok(done) = self.done.try_recv() {
            match done {
                Done::Preview(id, dark, bitmap) => {
                    self.previews.insert((id, dark), bitmap);
                    continue;
                }
                Done::Catalog(entries) => {
                    self.offline = entries.is_none();
                    if self.offline {
                        self.next = Instant::now() + RETRY;
                    }
                    if let Some(entries) = entries {
                        if entries != self.entries {
                            self.entries = entries;
                            self.previews.clear();
                        }
                        // Retry pictures that failed while offline.
                        self.previews.retain(|_, bitmap| bitmap.is_some());
                        self.restore();
                    }
                }
                Done::Install(id, result) => {
                    self.installing.remove(&id);
                    match result {
                        Ok(()) => {
                            if let Some(path) = legacy(&id) {
                                let _ = fs::remove_file(path);
                            }
                            if let Some(manifest) = extension::installed(&id) {
                                self.installed.insert(id, manifest);
                            }
                        }
                        Err(error) => {
                            self.errors.insert(id, error);
                            // A newer catalog may have replaced the file.
                            self.next = Instant::now();
                        }
                    }
                }
                Done::Loaded => {}
                Done::Action(Ok(message)) => {
                    ui.toast(message).success();
                }
                Done::Action(Err(error)) => {
                    ui.toast("Nothing was changed").description(error).danger();
                }
            }
            self.jobs = self.jobs.saturating_sub(1);
        }
        if Instant::now() >= self.next {
            self.next = Instant::now() + INTERVAL;
            self.spawn(|sender| {
                let _ = sender.send(Done::Catalog(fetch_catalog()));
            });
        }
        ui.request_repaint_after(if self.jobs > 0 {
            Duration::from_millis(200)
        } else {
            self.next.saturating_duration_since(Instant::now())
        });
    }

    /// Downloads extensions that were enabled before they left the shell.
    fn restore(&mut self) {
        let missing: Vec<String> = self
            .entries
            .iter()
            .map(|e| e.manifest.id.clone())
            .filter(|id| !self.installed.contains_key(id) && !self.errors.contains_key(id))
            .filter(|id| legacy(id).is_some_and(|path| path.is_file()))
            .collect();
        for id in missing {
            self.install(&id);
        }
    }

    /// Everything in the catalog, and installed extensions that left it.
    pub fn list(&self, kind: &str, query: &str) -> Vec<Manifest> {
        let listed: HashSet<&str> = self.entries.iter().map(|e| e.manifest.id.as_str()).collect();
        let mut items: Vec<&Manifest> = self
            .entries
            .iter()
            .map(|e| &e.manifest)
            .chain(
                self.installed
                    .values()
                    .filter(|m| !listed.contains(m.id.as_str())),
            )
            .filter(|m| m.kind == kind)
            .filter(|m| {
                [&m.name, &m.description]
                    .into_iter()
                    .chain(&m.keywords)
                    .any(|text| text.to_lowercase().contains(query))
            })
            .collect();
        items.sort_by_key(|m| m.name.to_lowercase());
        items.into_iter().cloned().collect()
    }

    /// The installed version, or the published one.
    pub fn manifest(&self, id: &str) -> Option<&Manifest> {
        self.installed.get(id).or_else(|| {
            self.entries
                .iter()
                .map(|e| &e.manifest)
                .find(|m| m.id == id)
        })
    }

    pub fn installed(&self, id: &str) -> bool {
        self.installed.contains_key(id)
    }

    pub fn installing(&self, id: &str) -> bool {
        self.installing.contains(id)
    }

    pub fn error(&self, id: &str) -> Option<&str> {
        self.errors.get(id).map(String::as_str)
    }

    pub fn update_available(&self, id: &str) -> bool {
        let installed = self.installed.get(id).and_then(|m| version(&m.version));
        let published = self
            .entries
            .iter()
            .find(|e| e.manifest.id == id)
            .and_then(|e| version(&e.manifest.version));
        installed.is_some() && published > installed
    }

    /// Returns None while the picture is loading.
    pub fn preview(&mut self, id: &str, dark: bool) -> Option<&Bitmap> {
        let key = (id.to_owned(), dark);
        if !self.previews.contains_key(&key) {
            // One thread loads all pictures for this theme.
            let mut assets = vec![];
            for entry in &self.entries {
                let id = entry.manifest.id.clone();
                let previews = &entry.previews;
                let asset = if dark { &previews.dark } else { &previews.light };
                self.previews.entry((id.clone(), dark)).or_default();
                assets.push((id, asset.clone()));
            }
            self.previews.entry(key.clone()).or_default();
            self.spawn(move |sender| {
                for (id, asset) in assets {
                    let _ = sender.send(Done::Preview(id, dark, fetch_preview(&asset)));
                }
                // Ends the job.
                let _ = sender.send(Done::Loaded);
            });
        }
        self.previews.get(&key)?.as_ref()
    }

    pub fn status(&mut self, ui: &mut Ui) {
        if self.offline {
            ui.row().items_center().gap(8).children(|ui| {
                ui.text("The online catalog is unavailable. Installed extensions keep working.")
                    .muted()
                    .text_sm();
                if ui.button("Try again").small().clicked() {
                    self.offline = false;
                    self.next = Instant::now();
                    ui.request_repaint();
                }
            });
        } else if self.entries.is_empty() {
            ui.text("Loading extensions…").muted().text_sm();
        }
    }

    /// Installs or updates in the background.
    pub fn install(&mut self, id: &str) {
        let Some(entry) = self.entries.iter().find(|e| e.manifest.id == id).cloned() else {
            return;
        };
        if !self.installing.insert(id.into()) {
            return;
        }
        self.errors.remove(id);
        self.spawn(move |sender| {
            let result = install(&entry);
            let _ = sender.send(Done::Install(entry.manifest.id, result));
        });
    }

    pub fn uninstall(&mut self, id: &str) -> io::Result<()> {
        if !self.installed.contains_key(id) || !extension::valid_id(id) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        match fs::remove_dir_all(extension::root().join(id)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        if let Some(path) = legacy(id) {
            let _ = fs::remove_file(path);
        }
        self.installed.remove(id);
        Ok(())
    }

    /// Runs a button declared by an installed extension.
    pub fn action(&mut self, id: &str, action: &str) {
        let Some(program) = extension::program(id) else {
            return;
        };
        let action = action.to_owned();
        self.spawn(move |sender| {
            let result = Command::new(program)
                .args(["action", &action])
                .output()
                .map_err(|e| e.to_string())
                .and_then(|output| {
                    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
                    if output.status.success() {
                        Ok(text(&output.stdout))
                    } else {
                        Err(text(&output.stderr))
                    }
                });
            let _ = sender.send(Done::Action(result));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> serde_json::Value {
        let asset = |name: &str| {
            serde_json::json!({
                "path": format!("files/demo-widget/1.2.3/{name}"),
                "sha256": "a".repeat(64),
                "size": 10,
            })
        };
        serde_json::json!([{
            "schema": 2, "id": "demo-widget", "name": "Demo", "kind": "widget",
            "version": "1.2.3", "description": "A demo",
            "settings": [{"key": "city", "label": "City", "required": true}],
            "files": {"x86_64-linux": asset("x86_64-linux")},
            "previews": {"dark": asset("dark.png"), "light": asset("light.png")},
        }])
    }

    #[test]
    fn rejects_unsafe_catalogs() {
        let check = |value: &serde_json::Value| parse(&serde_json::to_vec(value).unwrap());
        let good = catalog();
        assert_eq!(check(&good).unwrap()[0].manifest.settings[0].key, "city");
        let mut twice = good.clone();
        twice.as_array_mut().unwrap().push(good[0].clone());
        assert!(check(&twice).is_none());
        for (pointer, value) in [
            ("/0/id", "../demo-widget".into()),
            ("/0/kind", "topbar".into()),
            ("/0/version", "1.2".into()),
            ("/0/schema", 3.into()),
            ("/0/files/x86_64-linux/path", "https://example.com/x".into()),
            ("/0/files/x86_64-linux/path", "files/demo-widget/1.2.3/../x".into()),
            ("/0/files/x86_64-linux/sha256", "abc".into()),
            ("/0/files/x86_64-linux/size", (MAX_PROGRAM + 1).into()),
        ] {
            let mut bad = good.clone();
            *bad.pointer_mut(pointer).unwrap() = value;
            assert!(check(&bad).is_none(), "{pointer}");
        }
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(version("0.10.0") > version("0.9.9"));
        assert!(version("1.0").is_none() && version("1.0.x").is_none());
    }

    #[test]
    fn install_replaces_the_old_version_and_leaves_no_files_behind() {
        let root = tempfile::tempdir().unwrap();
        let entry = parse(&serde_json::to_vec(&catalog()).unwrap()).unwrap().remove(0);
        for program in [b"one", b"two"] {
            install_files(root.path(), &entry.manifest, program).unwrap();
            let file = root.path().join("demo-widget/extension");
            assert_eq!(fs::read(&file).unwrap(), program);
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o755);
            assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
        }
    }
}
