use crate::extension::{self, Manifest};
use cpui::Ui;
use std::{
    collections::HashSet,
    fs, io,
    process::Command,
    thread,
    time::{Duration, Instant},
};

const URL: &str = "https://ferronos.github.io/ferron-extension/catalog.json";
const LIMIT: usize = 65536;
const INTERVAL: Duration = Duration::from_secs(900);

macro_rules! manifests {
    ($($id:literal),*) => {[$(include_str!(concat!("../../../../ferron-extension/extensions/crates/",$id,"/manifest.toml"))),*]};
}

fn bundled() -> Vec<Manifest> {
    manifests!(
        "calendar-widget",
        "codex-widget",
        "claude-widget",
        "weather-widget",
        "cpu-topbar",
        "ram-topbar",
        "codex-topbar",
        "claude-topbar"
    )
    .iter()
    .map(|m| toml::from_str(m).expect("Invalid bundled manifest"))
    .collect()
}

fn parse(bytes: &[u8]) -> Option<Vec<Manifest>> {
    if bytes.len() > LIMIT {
        return None;
    }
    let entries: Vec<Manifest> = serde_json::from_slice(bytes).ok()?;
    let mut ids = HashSet::new();
    if !(1..=256).contains(&entries.len()) {
        return None;
    }
    for m in &entries {
        if m.schema != 1
            || !matches!(m.kind.as_str(), "widget" | "topbar")
            || !m.id.ends_with(&format!("-{}", m.kind))
            || !(1..=48).contains(&m.id.len())
            || !m
                .id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            || !ids.insert(m.id.clone())
            || !(1..=48).contains(&m.name.len())
            || !m
                .name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b" .-".contains(&c))
            || m.version.split('.').count() != 3
            || !m
                .version
                .split('.')
                .all(|n| !n.is_empty() && n.len() <= 5 && n.bytes().all(|c| c.is_ascii_digit()))
        {
            return None;
        }
    }
    Some(entries)
}

fn fetch() -> Option<Vec<Manifest>> {
    if let Some(file) = std::env::var_os("FERRON_CATALOG_FILE") {
        return parse(&fs::read(file).ok()?);
    }
    let output = Command::new("curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--proto",
            "=https",
            "--max-time",
            "8",
            "--max-filesize",
            "65536",
            URL,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse(&output.stdout)
}

pub struct Market {
    entries: Vec<Manifest>,
    installed: HashSet<String>,
    pending: Option<thread::JoinHandle<Option<Vec<Manifest>>>>,
    next: Instant,
    extra: Vec<Manifest>,
    offline: bool,
}

impl Default for Market {
    fn default() -> Self {
        let entries = bundled();
        let installed = entries
            .iter()
            .filter(|m| extension::installed(&m.id))
            .map(|m| m.id.clone())
            .collect();
        Self {
            entries,
            installed,
            pending: None,
            next: Instant::now(),
            extra: vec![],
            offline: false,
        }
    }
}

impl Market {
    pub fn refresh(&mut self, ui: &mut Ui) {
        if self.pending.as_ref().is_some_and(|job| job.is_finished()) {
            let result = self.pending.take().unwrap().join().ok().flatten();
            self.offline = result.is_none();
            if let Some(entries) = result {
                self.extra.clear();
                for m in entries {
                    if let Some(local) = self.entries.iter_mut().find(|local| {
                        local.id == m.id && local.kind == m.kind && local.version == m.version
                    }) {
                        *local = m;
                    } else {
                        self.extra.push(m);
                    }
                }
            }
        }
        if self.pending.is_none() && Instant::now() >= self.next {
            self.next = Instant::now() + INTERVAL;
            self.pending = thread::Builder::new()
                .name("extension-catalog".into())
                .spawn(fetch)
                .ok();
            self.offline = self.pending.is_none();
        }
        ui.request_repaint_after(if self.pending.is_some() {
            Duration::from_millis(200)
        } else {
            self.next.saturating_duration_since(Instant::now())
        });
    }

    pub fn additional(&self, ui: &mut Ui, kind: &str, query: &str) -> bool {
        let mut found = false;
        for m in self
            .extra
            .iter()
            .filter(|m| m.kind == kind && m.name.to_lowercase().contains(query))
        {
            found = true;
            ui.text(format!(
                "New · {} {} · Requires a matching Ferron release",
                m.name, m.version
            ))
            .muted()
            .text_sm();
        }
        if self.offline {
            ui.text("Using local extensions · Online catalog unavailable")
                .muted()
                .text_sm();
        }
        found
    }

    pub fn name(&self, id: &str) -> &str {
        &self
            .entries
            .iter()
            .find(|m| m.id == id)
            .expect("Known renderer")
            .name
    }
    pub fn installed(&self, id: &str) -> bool {
        self.installed.contains(id)
    }

    pub fn uninstall(&mut self, id: &str) -> io::Result<()> {
        if !self.installed.contains(id) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        match fs::remove_file(extension::path(id)) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        self.installed.remove(id);
        Ok(())
    }

    pub fn install(&mut self, id: &str) -> io::Result<()> {
        let m = self
            .entries
            .iter()
            .find(|m| m.id == id)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let file = extension::path(&m.id);
        let parent = file.parent().unwrap();
        fs::create_dir_all(parent)?;
        let tmp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(tmp.as_file(), m)?;
        tmp.persist(file).map_err(|e| e.error)?;
        self.installed.insert(m.id.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_duplicate_paths_and_commands() {
        let mut items = bundled();
        assert_eq!(parse(&serde_json::to_vec(&items).unwrap()).unwrap(), items);
        items.push(items[0].clone());
        assert!(parse(&serde_json::to_vec(&items).unwrap()).is_none());
        items.pop();
        items[0].id = "../calendar-widget".into();
        assert!(parse(&serde_json::to_vec(&items).unwrap()).is_none());
        let mut item = serde_json::to_value(&bundled()[0]).unwrap();
        item["exec"] = "sh".into();
        assert!(parse(&serde_json::to_vec(&[item]).unwrap()).is_none());
    }
}
