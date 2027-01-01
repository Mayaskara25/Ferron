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
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const CUSTOM: &str = "@custom-api";
const SAMPLE: &str = "Hi, I'm Aether. This is how your answers will sound.";

/// A `ferron-ai` command. Dropping it stops the command.
struct Task {
    input: ChildStdin,
    events: Receiver<serde_json::Value>,
}

impl Task {
    fn start(args: &[&str], line: Option<serde_json::Value>) -> Result<Self, String> {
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
            let _ = writeln!(input, "{line}");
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
        Ok(Self { input, events })
    }
}

/// A running test of a model that may not be saved yet.
struct Test {
    task: Task,
    started: Instant,
    /// Whether sound was played or the recording ended.
    stage: Stage,
}

#[derive(PartialEq)]
enum Stage {
    /// Waiting for speech, or for the voice.
    Ready,
    Hearing,
    Working,
    Playing,
}

/// Fields of the custom API form.
#[derive(Default)]
struct Form {
    name: String,
    endpoint: String,
    model: String,
    voice: String,
    key: Zeroizing<String>,
    /// The saved API being edited.
    editing: Option<String>,
}

pub struct Section {
    kind: Kind,
    /// What the assistant uses.
    saved: Engine,
    apis: Vec<Engine>,
    selected: String,
    installed: Vec<String>,
    form: Form,
    muted: bool,
    confirm: bool,
    message: String,
    saving: Option<Job<(Engine, Vec<Engine>)>>,
    /// The model being downloaded and how much is done.
    download: Option<(String, Task, f64)>,
    test: Option<Test>,
    /// What the last test heard or why it failed.
    result: String,
}

/// Stores the active choice and the saved APIs of one kind.
fn save(
    kind: Kind,
    active: Engine,
    apis: Vec<Engine>,
    key: Option<Zeroizing<String>>,
    removed: Option<String>,
) -> Result<(Engine, Vec<Engine>), &'static str> {
    if let Some(key) = key {
        ai::store_key(&active.endpoint, &key)?;
    }
    let ai = ai_config::path().map_err(|_| "No settings directory.")?;
    // Read again, because the other section saves to the same file.
    let mut voice = voices::read(&ai).map_err(|_| "Could not read voice settings.")?;
    *voice.engine_mut(kind) = active.clone();
    *voice.apis_mut(kind) = apis.clone();
    let path = voices::path(&ai);
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir).map_err(|_| "Could not create settings directory.")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "Cannot write settings.")?;
    serde_json::to_writer(&mut file, &voice).map_err(|_| "Cannot write settings.")?;
    file.persist(path).map_err(|_| "Cannot save settings.")?;
    if let Some(endpoint) = removed {
        // Speech and chat models at the same URL share one key.
        let speech = voice.listen_apis.iter().chain(&voice.speak_apis).any(|a| a.endpoint == endpoint);
        let chat = ai_config::read().map_or(true, |c| {
            c.is_some_and(|c| c.endpoint == endpoint || c.profiles.iter().any(|p| p.endpoint == endpoint))
        });
        if !speech && !chat && !ai::clear_key(&endpoint) {
            return Err("Removed. Could not clear its key from Passwords.");
        }
    }
    Ok((active, apis))
}

fn api_id(name: &str) -> String {
    format!("@api:{name}")
}

fn selection(engine: &Engine) -> String {
    if engine.custom { api_id(&engine.name) } else { engine.local.clone() }
}

fn host(endpoint: &str) -> String {
    if voices::nvidia_function(endpoint).is_some() {
        return "NVIDIA".into();
    }
    url::Url::parse(endpoint)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Adds the API, or replaces the one being edited.
fn remember(apis: &[Engine], api: &Engine, editing: Option<&str>) -> Result<Vec<Engine>, &'static str> {
    let mut apis = apis.to_vec();
    if apis.iter().any(|a| a.name == api.name && Some(a.name.as_str()) != editing) {
        return Err("This name is already used. Choose another one.");
    }
    match apis.iter_mut().find(|a| Some(a.name.as_str()) == editing) {
        Some(old) => *old = api.clone(),
        None => apis.push(api.clone()),
    }
    Ok(apis)
}

/// Recommended models first, then anything else found on this computer.
fn options(kind: Kind, installed: &[String], apis: &[Engine]) -> Vec<(String, String)> {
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
    for api in apis {
        options.push((api_id(&api.name), format!("{} · {}", api.name, host(&api.endpoint))));
    }
    options.push((CUSTOM.into(), "Add custom API…".into()));
    options
}

impl Section {
    pub fn load(kind: Kind) -> Self {
        let voice = ai_config::path().and_then(|path| voices::read(&path));
        let message = if voice.is_err() { "Could not read voice settings." } else { "" };
        let voice = voice.unwrap_or_default();
        let saved = voice.engine(kind).clone();
        Self {
            kind,
            selected: selection(&saved),
            apis: voice.apis(kind).to_vec(),
            installed: Self::scan(kind),
            form: Form::default(),
            muted: dynamic_island::muted(),
            confirm: false,
            message: message.into(),
            saved,
            saving: None,
            download: None,
            test: None,
            result: String::new(),
        }
    }

    fn scan(kind: Kind) -> Vec<String> {
        if voices::runtime_ready() { voices::installed(kind) } else { Vec::new() }
    }

    fn dialog(&self) -> &'static str {
        match self.kind {
            Kind::Listen => "save-speech-to-text",
            Kind::Speak => "save-text-to-speech",
        }
    }

    fn apply(&mut self, engine: Engine, apis: Vec<Engine>, key: Option<Zeroizing<String>>, removed: Option<String>) {
        let kind = self.kind;
        self.message.clear();
        self.stop_test();
        self.saving = Some(ai::spawn(move || save(kind, engine, apis, key, removed)));
    }

    fn local(&self, id: &str) -> Engine {
        Engine { local: id.into(), ..Engine::default() }
    }

    fn use_local(&mut self, id: &str) {
        self.apply(self.local(id), self.apis.clone(), None, None);
    }

    fn stop_test(&mut self) {
        self.test = None;
        self.result.clear();
    }

    /// Tries a model without saving it.
    fn start_test(&mut self, engine: &Engine, key: &str) {
        self.stop_test();
        let command = match self.kind {
            Kind::Listen => "listen",
            Kind::Speak => "speak",
        };
        let request = serde_json::json!({"engine": engine, "key": key});
        let task = Task::start(&[command, "--test"], Some(request)).and_then(|mut task| {
            if self.kind == Kind::Speak {
                writeln!(task.input, "{}", serde_json::json!(SAMPLE)).map_err(|_| "Could not start the test.")?;
            }
            Ok(task)
        });
        match task {
            Ok(task) => self.test = Some(Test { task, started: Instant::now(), stage: Stage::Ready }),
            Err(error) => self.result = error,
        }
    }

    fn update_test(&mut self) {
        let Some(test) = self.test.as_mut() else { return };
        let mut ended = false;
        for event in test.task.events.try_iter() {
            if let Some(text) = event["partial"].as_str() {
                self.result = text.into();
                test.stage = Stage::Hearing;
            } else if let Some(text) = event["text"].as_str() {
                self.result = if text.is_empty() { "No words were recognized.".into() } else { format!("Heard · {text}") };
            } else if event["transcribing"] == true {
                test.stage = Stage::Working;
                test.started = Instant::now();
            } else if event["speaking"] == true {
                test.stage = Stage::Playing;
            } else if let Some(error) = event["error"].as_str() {
                self.result = error.into();
                ended = true;
            } else if event["done"] == true {
                if self.kind == Kind::Speak {
                    self.result = "The voice works.".into();
                }
                ended = true;
            }
        }
        if ended {
            self.test = None;
        }
    }

    fn update(&mut self, ui: &mut Ui<'_>) {
        if let Some(result) = ai::poll(&mut self.saving) {
            match result {
                Ok((engine, apis)) => {
                    self.selected = selection(&engine);
                    self.saved = engine;
                    self.apis = apis;
                    self.form = Form::default();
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
        self.update_test();
        if self.saving.is_some() || self.download.is_some() || self.test.is_some() {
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
        let options = options(self.kind, &self.installed, &self.apis);
        ui.select(&mut self.selected, &options)
            .w_fill()
            .disabled(self.saving.is_some() || self.download.is_some());
        if before != self.selected {
            self.message.clear();
            self.stop_test();
            self.confirm = false;
            self.form = Form::default();
            if self.installed.contains(&self.selected) {
                let id = self.selected.clone();
                self.use_local(&id);
            } else if let Some(api) = self.selected_api() {
                self.apply(api, self.apis.clone(), None, None);
            }
        }
        if self.selected == CUSTOM {
            self.show_form(ui);
            return;
        }
        if let Some(api) = self.selected_api() {
            self.show_api(ui, &api);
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
            let engine = self.local(&self.selected);
            ui.row().children(|ui| self.test_button(ui, &engine, ""));
            self.show_result(ui);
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

    fn selected_api(&self) -> Option<Engine> {
        self.apis.iter().find(|a| api_id(&a.name) == self.selected).cloned()
    }

    fn show_api(&mut self, ui: &mut Ui<'_>, api: &Engine) {
        ui.text(format!("{} · {}", api.model, host(&api.endpoint))).muted().text_sm();
        ui.row().gap(10).children(|ui| {
            if self.confirm {
                if ui.button("Confirm removal").clicked() {
                    self.confirm = false;
                    let mut apis = self.apis.clone();
                    apis.retain(|a| a.name != api.name);
                    let local = voices::DOWNLOADS.iter().find(|d| d.kind == self.kind).unwrap().id;
                    let local = self.installed.first().map_or(local, String::as_str);
                    let engine = self.local(local);
                    self.apply(engine, apis, None, api.has_key.then(|| api.endpoint.clone()));
                }
                if ui.button("Cancel").clicked() {
                    self.confirm = false;
                }
                return;
            }
            self.test_button(ui, api, "");
            let idle = self.test.is_none() && self.saving.is_none();
            if ui.button("Edit").disabled(!idle).clicked() {
                self.stop_test();
                self.message.clear();
                self.form = Form {
                    name: api.name.clone(),
                    endpoint: api.endpoint.clone(),
                    model: api.model.clone(),
                    voice: api.voice.clone(),
                    key: Zeroizing::default(),
                    editing: Some(api.name.clone()),
                };
                self.selected = CUSTOM.into();
            }
            if ui.button("Remove").disabled(!idle).clicked() {
                self.confirm = true;
            }
        });
        self.show_result(ui);
    }

    fn form_engine(&self) -> Engine {
        let endpoint = self.form.endpoint.trim().to_owned();
        Engine {
            custom: true,
            name: self.form.name.trim().into(),
            model: self.form.model.trim().into(),
            voice: self.form.voice.trim().into(),
            has_key: !self.form.key.trim().is_empty()
                || self.apis.iter().any(|a| a.has_key && a.endpoint == endpoint),
            endpoint,
            ..self.local(&self.saved.local)
        }
    }

    fn show_form(&mut self, ui: &mut Ui<'_>) {
        let provider = voices::provider(&self.form.endpoint);
        let (model, hint) = match self.kind {
            Kind::Listen => ("whisper-1", "Recordings go to this provider while you speak."),
            Kind::Speak => ("tts-1", "Answers go to this provider when they are read aloud."),
        };
        ui.text("Name");
        ui.text_input(&mut self.form.name).placeholder("Shown in the list").w_fill();
        ui.text("API base or full URL");
        let before = self.form.endpoint.clone();
        ui.text_input(&mut self.form.endpoint).placeholder("https://provider.example/v1").w_fill();
        if before != self.form.endpoint {
            self.form.key = Zeroizing::default();
        }
        ui.text("Model ID");
        ui.text_input(&mut self.form.model).placeholder(model).w_fill();
        if self.kind == Kind::Speak {
            ui.text("Voice");
            ui.text_input(&mut self.form.voice)
                .placeholder(provider.voice_hint())
                .w_fill();
        }
        ui.text("API key");
        let engine = self.form_engine();
        let kept = engine.has_key && self.form.key.trim().is_empty();
        ui.text_input(&mut *self.form.key)
            .password()
            .placeholder(if kept { "Saved in Passwords · leave blank to keep" } else { "Optional for local servers" })
            .w_fill();
        ui.text(hint).muted().text_sm();
        ui.text("Works with OpenAI-compatible APIs such as Groq, and with Fish Audio, ElevenLabs, Deepgram, Cartesia, Gemini and NVIDIA.")
            .muted()
            .text_sm();
        ui.row().gap(10).children(|ui| {
            if ui.button("Save").primary().disabled(self.saving.is_some()).clicked() {
                self.stop_test();
                let checked = if engine.name.is_empty() {
                    Err("Enter a name for this model.")
                } else if engine.model.is_empty() {
                    Err("Enter the provider model ID.")
                } else {
                    ai::check_endpoint(&engine.endpoint)
                        .and_then(|_| remember(&self.apis, &engine, self.form.editing.as_deref()).map(drop))
                };
                match checked {
                    Ok(()) => {
                        self.message.clear();
                        ui.open_dialog(self.dialog());
                    }
                    Err(error) => self.message = error.into(),
                }
            }
            if self.form.editing.is_some() && ui.button("Cancel").clicked() {
                self.form = Form::default();
                self.message.clear();
                self.selected = selection(&self.saved);
            }
        });
        self.show_dialog(ui, &engine);
    }

    /// Lets the user try the model before it is added to the list.
    fn show_dialog(&mut self, ui: &mut Ui<'_>, engine: &Engine) {
        let id = self.dialog();
        ui.dialog(id).title(format!("Save “{}”?", engine.name)).children(|ui| {
            ui.text(match self.kind {
                Kind::Listen => "Test it by saying a sentence, or save it now.",
                Kind::Speak => "Test it by hearing a sentence, or save it now.",
            })
            .muted()
            .text_sm()
            .w_fill();
            self.show_result(ui);
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                let key = self.form.key.clone();
                self.test_button(ui, engine, &key);
                ui.spacer();
                if ui.button("Cancel").clicked() {
                    self.stop_test();
                    ui.close_dialog(id);
                }
                if ui.button("Save").primary().clicked() {
                    ui.close_dialog(id);
                    match remember(&self.apis, engine, self.form.editing.as_deref()) {
                        Ok(apis) => {
                            let key = (!key.trim().is_empty()).then_some(key);
                            self.apply(engine.clone(), apis, key, None);
                        }
                        Err(error) => self.message = error.into(),
                    }
                }
            });
        });
        if ui.dialog_dismissed(id) {
            self.stop_test();
        }
    }

    fn test_button(&mut self, ui: &mut Ui<'_>, engine: &Engine, key: &str) {
        let running = self.test.is_some();
        let label = if running { "Stop" } else { "Test" };
        if ui.button(label).disabled(self.saving.is_some()).clicked() {
            self.message.clear();
            if running {
                self.stop_test();
            } else {
                self.start_test(engine, key);
            }
        }
    }

    fn show_result(&mut self, ui: &mut Ui<'_>) {
        if let Some(test) = &self.test {
            let seconds = test.started.elapsed().as_secs();
            let status = match (self.kind, &test.stage) {
                (Kind::Listen, Stage::Ready) => "Listening. Say something…".into(),
                (Kind::Listen, Stage::Hearing) => "Listening…".into(),
                (Kind::Speak, Stage::Playing) => "Playing…".into(),
                _ if seconds < 3 => "Waiting for the model…".into(),
                _ => format!("Waiting for the model… {seconds} s"),
            };
            ui.text(status).muted().text_sm();
        }
        if !self.result.is_empty() {
            ui.text(&self.result).text_sm().w_fill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn api(name: &str, endpoint: &str) -> Engine {
        Engine { custom: true, name: name.into(), endpoint: endpoint.into(), ..Engine::default() }
    }
    #[test]
    fn saved_apis_are_added_renamed_and_kept_unique() {
        let (one, two) = (api("One", "https://a.test"), api("Two", "https://b.test"));
        let apis = remember(&[], &one, None).unwrap();
        let apis = remember(&apis, &two, None).unwrap();
        assert_eq!(apis.len(), 2);
        assert!(remember(&apis, &two, None).is_err());
        assert!(remember(&apis, &api("Two", "https://c.test"), Some("One")).is_err());
        let apis = remember(&apis, &api("New", "https://c.test"), Some("One")).unwrap();
        assert_eq!((apis[0].name.as_str(), apis.len()), ("New", 2));
    }
    #[test]
    fn lists_downloads_local_folders_and_custom_api() {
        let known = voices::DOWNLOADS[0].id.to_owned();
        let options = options(
            Kind::Listen,
            &[known.clone(), "my-whisper".into()],
            &[api("Work", "https://x.test/v1")],
        );
        let find = |id: &str| options.iter().find(|(i, _)| i == id).map(|(_, l)| l.as_str());
        assert_eq!(find(&known), Some("Moonshine Base · On this computer"));
        assert!(find(voices::DOWNLOADS[1].id).unwrap().ends_with("MB download"));
        assert_eq!(find("my-whisper"), Some("my-whisper · On this computer"));
        assert_eq!(find("@api:Work"), Some("Work · x.test"));
        assert_eq!(options.last().unwrap().0, CUSTOM);
        assert!(!options.iter().any(|(id, _)| id.contains("piper")));
    }
}
