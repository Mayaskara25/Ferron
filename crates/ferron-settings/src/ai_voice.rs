//! Speech to text and text to speech choices for Ferron AI.
use crate::{
    ai::{self, Job},
    ai_config, dynamic_island,
    voice_config::{self as voices, Engine, Kind},
};
use cpui::Ui;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    process::{ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};
use zeroize::Zeroizing;

const CUSTOM: &str = "@custom-api";

/// A `ferron-ai` command. Dropping it stops the command.
struct Task {
    _input: ChildStdin,
    events: Receiver<serde_json::Value>,
}

impl Task {
    fn start(args: &[&str], line: Option<&str>) -> Result<Self, String> {
        let mut child = Command::new(ai::program())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Install ferron-ai to use voice.")?;
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        if let Some(line) = line {
            let _ = writeln!(input, "{}", serde_json::json!(line));
        }
        let (tx, events) = mpsc::channel();
        std::thread::spawn(move || {
            let mut last = serde_json::Value::Null;
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Ok(event) = serde_json::from_str::<serde_json::Value>(&line) {
                    last = event.clone();
                    let _ = tx.send(event);
                }
            }
            let _ = child.wait();
            if last["done"] != true && !last["error"].is_string() {
                let _ = tx.send(serde_json::json!({"error": "Update ferron-ai to use voice."}));
            }
        });
        Ok(Self { _input: input, events })
    }
}

pub struct Section {
    kind: Kind,
    /// What the assistant uses.
    saved: Engine,
    selected: String,
    installed: Vec<String>,
    endpoint: String,
    model: String,
    voice: String,
    key: Zeroizing<String>,
    muted: bool,
    message: String,
    saving: Option<Job<Engine>>,
    /// The model being downloaded and how much is done.
    download: Option<(String, Task, f64)>,
    sample: Option<Task>,
}

fn save(kind: Kind, mut engine: Engine, key: Zeroizing<String>) -> Result<Engine, &'static str> {
    if engine.custom {
        ai::check_endpoint(&engine.endpoint)?;
        if engine.model.is_empty() {
            return Err("Enter the provider model ID.");
        }
        if !key.trim().is_empty() {
            ai::store_key(&engine.endpoint, &key)?;
            engine.has_key = true;
        }
    }
    let ai = ai_config::path().map_err(|_| "No settings directory.")?;
    // Read again, because the other section saves to the same file.
    let mut voice = voices::read(&ai).map_err(|_| "Could not read voice settings.")?;
    *voice.engine_mut(kind) = engine.clone();
    let path = voices::path(&ai);
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir).map_err(|_| "Could not create settings directory.")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "Cannot write settings.")?;
    serde_json::to_writer(&mut file, &voice).map_err(|_| "Cannot write settings.")?;
    file.persist(path).map_err(|_| "Cannot save settings.")?;
    Ok(engine)
}

fn selection(engine: &Engine) -> String {
    if engine.custom { CUSTOM.into() } else { engine.local.clone() }
}

/// Recommended models first, then anything else found on this computer.
fn options(kind: Kind, installed: &[String]) -> Vec<(String, String)> {
    let mut options: Vec<_> = voices::DOWNLOADS
        .iter()
        .filter(|d| d.kind == kind)
        .map(|d| {
            let state = if installed.iter().any(|i| i == d.id) {
                "On this computer".to_owned()
            } else {
                format!("{} MB download", d.megabytes)
            };
            (d.id.to_owned(), format!("{} · {state}", d.name))
        })
        .collect();
    for id in installed.iter().filter(|id| voices::download(id).is_none()) {
        options.push((id.clone(), format!("{id} · On this computer")));
    }
    options.push((CUSTOM.into(), "Custom API".into()));
    options
}

impl Section {
    pub fn load(kind: Kind) -> Self {
        let voice = ai_config::path().and_then(|path| voices::read(&path));
        let message = if voice.is_err() { "Could not read voice settings." } else { "" };
        let saved = voice.unwrap_or_default().engine(kind).clone();
        Self {
            kind,
            selected: selection(&saved),
            installed: Self::scan(kind),
            endpoint: saved.endpoint.clone(),
            model: saved.model.clone(),
            voice: saved.voice.clone(),
            key: Zeroizing::default(),
            muted: dynamic_island::muted(),
            message: message.into(),
            saved,
            saving: None,
            download: None,
            sample: None,
        }
    }

    fn scan(kind: Kind) -> Vec<String> {
        if voices::runtime_ready() { voices::installed(kind) } else { Vec::new() }
    }

    fn apply(&mut self, engine: Engine) {
        let (kind, key) = (self.kind, std::mem::take(&mut self.key));
        self.message.clear();
        self.sample = None;
        self.saving = Some(ai::spawn(move || save(kind, engine, key)));
    }

    fn use_local(&mut self, id: &str) {
        let engine = Engine { custom: false, local: id.into(), ..self.saved.clone() };
        self.apply(engine);
    }

    fn update(&mut self, ui: &mut Ui<'_>) {
        if let Some(result) = ai::poll(&mut self.saving) {
            match result {
                Ok(engine) => {
                    self.saved = engine;
                    self.message = "Saved.".into();
                }
                Err(error) => self.message = error.into(),
            }
        }
        let mut finished = None;
        if let Some((id, task, progress)) = self.download.as_mut() {
            for event in task.events.try_iter() {
                if let Some(value) = event["progress"].as_f64() {
                    *progress = value;
                } else if event["done"] == true {
                    finished = Some(Ok(id.clone()));
                } else if let Some(error) = event["error"].as_str() {
                    finished = Some(Err(error.to_owned()));
                }
            }
        }
        if let Some(result) = finished {
            self.download = None;
            self.installed = Self::scan(self.kind);
            match result {
                Ok(id) => self.use_local(&id),
                Err(error) => self.message = error,
            }
        }
        let events: Vec<_> =
            self.sample.iter().flat_map(|sample| sample.events.try_iter()).collect();
        for event in events {
            if let Some(error) = event["error"].as_str() {
                self.message = error.into();
                self.sample = None;
            } else if event["done"] == true {
                self.sample = None;
            }
        }
        if self.saving.is_some() || self.download.is_some() || self.sample.is_some() {
            ui.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub fn show(&mut self, ui: &mut Ui<'_>) {
        self.update(ui);
        let (key, title, about) = match self.kind {
            Kind::Listen => (
                "speech-to-text",
                "Speech to text",
                "Turns what you say into text. Runs only while the island is open with its microphone on.",
            ),
            Kind::Speak => (
                "text-to-speech",
                "Text to speech",
                "Reads answers aloud. Runs only while the island is open and its volume is on.",
            ),
        };
        ui.key(key, |ui| {
            ui.card().w_fill().gap(10).children(|ui| {
                ui.heading(title).text_size(16);
                ui.text(about).muted().text_sm();
                if self.kind == Kind::Speak {
                    self.show_volume(ui);
                }
                self.show_models(ui);
                if !self.message.is_empty() {
                    ui.text(&self.message).muted().text_sm();
                }
            });
        });
    }

    fn show_volume(&mut self, ui: &mut Ui<'_>) {
        let mut on = !self.muted;
        ui.switch(&mut on, "Speak answers");
        if on == self.muted {
            match dynamic_island::set_muted(!on) {
                Ok(()) => self.muted = !on,
                Err(_) => self.message = "Could not change the volume setting.".into(),
            }
        }
    }

    fn show_models(&mut self, ui: &mut Ui<'_>) {
        let before = self.selected.clone();
        let options = options(self.kind, &self.installed);
        ui.select(&mut self.selected, &options)
            .w_fill()
            .disabled(self.saving.is_some() || self.download.is_some());
        if before != self.selected {
            self.message.clear();
            self.key = Zeroizing::default();
            if self.installed.contains(&self.selected) {
                let id = self.selected.clone();
                self.use_local(&id);
            }
        }
        if self.selected == CUSTOM {
            self.show_custom(ui);
            return;
        }
        let listed = voices::download(&self.selected);
        if let Some(model) = listed {
            ui.text(model.detail).muted().text_sm();
        }
        if let Some((_, _, progress)) = &self.download {
            let progress = *progress;
            let mut cancel = false;
            ui.row().w_fill().items_center().gap(12).children(|ui| {
                ui.progress(progress.clamp(0., 1.));
                ui.text(format!("{:.0}%", progress * 100.)).muted().text_sm();
                cancel = ui.button("Cancel").small().clicked();
            });
            if cancel {
                self.download = None;
            }
        } else if self.installed.contains(&self.selected) {
            self.show_sample(ui);
        } else if let Some(model) = listed {
            let first = if voices::runtime_ready() { 0 } else { voices::RUNTIME_MEGABYTES };
            let label = format!("Download and use · {} MB", model.megabytes + first);
            if ui.button(&label).primary().clicked() {
                self.message.clear();
                match Task::start(&["voice-install", model.id], None) {
                    Ok(task) => self.download = Some((model.id.into(), task, 0.)),
                    Err(error) => self.message = error,
                }
            }
        } else {
            ui.text("This model is no longer on this computer.").muted().text_sm();
        }
    }

    fn show_custom(&mut self, ui: &mut Ui<'_>) {
        let (model, hint) = match self.kind {
            Kind::Listen => ("whisper-1", "Recordings go to this provider when you use the microphone."),
            Kind::Speak => ("tts-1", "Answers go to this provider when they are read aloud."),
        };
        ui.text("API base or full URL");
        let before = self.endpoint.clone();
        ui.text_input(&mut self.endpoint)
            .placeholder("https://provider.example/v1")
            .w_fill();
        if before != self.endpoint {
            self.key = Zeroizing::default();
        }
        ui.text("Model ID");
        ui.text_input(&mut self.model).placeholder(model).w_fill();
        if self.kind == Kind::Speak {
            ui.text("Voice");
            ui.text_input(&mut self.voice).placeholder("alloy").w_fill();
        }
        let endpoint = self.endpoint.trim().to_owned();
        let has_key = self.saved.has_key && self.saved.endpoint == endpoint;
        ui.text("API key");
        ui.text_input(&mut *self.key)
            .password()
            .placeholder(if has_key {
                "Saved in Passwords · leave blank to keep"
            } else {
                "Optional for local servers"
            })
            .w_fill();
        ui.text(hint).muted().text_sm();
        let engine = Engine {
            custom: true,
            local: self.saved.local.clone(),
            endpoint,
            model: self.model.trim().into(),
            voice: self.voice.trim().into(),
            has_key,
        };
        let changed = engine != self.saved || !self.key.is_empty();
        ui.row().gap(10).children(|ui| {
            if ui
                .button("Save and use")
                .primary()
                .disabled(!changed || self.saving.is_some())
                .clicked()
            {
                self.apply(engine);
            }
            if !changed {
                self.show_sample(ui);
            }
        });
    }

    fn show_sample(&mut self, ui: &mut Ui<'_>) {
        if self.kind != Kind::Speak || self.saving.is_some() {
            return;
        }
        let playing = self.sample.is_some();
        if ui.button(if playing { "Stop" } else { "Play sample" }).clicked() {
            self.message.clear();
            self.sample = None;
            if !playing {
                let text = "Hi, I'm Aether. This is how your answers will sound.";
                match Task::start(&["speak"], Some(text)) {
                    Ok(task) => self.sample = Some(task),
                    Err(error) => self.message = error,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lists_downloads_local_folders_and_custom_api() {
        let known = voices::DOWNLOADS[0].id.to_owned();
        let options = options(Kind::Listen, &[known.clone(), "my-whisper".into()]);
        let find = |id: &str| options.iter().find(|(i, _)| i == id).map(|(_, l)| l.as_str());
        assert_eq!(find(&known), Some("Moonshine Base · On this computer"));
        assert!(find(voices::DOWNLOADS[1].id).unwrap().ends_with("MB download"));
        assert_eq!(find("my-whisper"), Some("my-whisper · On this computer"));
        assert_eq!(options.last().unwrap().0, CUSTOM);
        assert!(!options.iter().any(|(id, _)| id.contains("piper")));
    }
}
