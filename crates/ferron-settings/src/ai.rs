use crate::ai_config::{self, AETHER, Config};
use crate::dynamic_island;
pub use crate::dynamic_island::supported as visible;
use cpui::Ui;
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};
use zeroize::Zeroizing;

pub(crate) type Job<T> = Receiver<Result<T, &'static str>>;
pub(crate) fn spawn<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, &'static str> + Send + 'static,
) -> Job<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(job());
    });
    rx
}
pub(crate) fn poll<T>(pending: &mut Option<Job<T>>) -> Option<Result<T, &'static str>> {
    let result = match pending.as_ref()?.try_recv() {
        Ok(r) => r,
        Err(mpsc::TryRecvError::Empty) => return None,
        Err(_) => Err("Background task failed."),
    };
    *pending = None;
    Some(result)
}
fn models() -> Result<Vec<String>, &'static str> {
    let socket = std::path::PathBuf::from(
        std::env::var_os("XDG_RUNTIME_DIR").ok_or("No user runtime directory.")?,
    )
    .join("ferron-llama/server.sock");
    let out = Command::new("curl")
        .args([
            "-q",
            "--noproxy",
            "*",
            "-fsS",
            "--max-time",
            "4",
            "--unix-socket",
        ])
        .arg(socket)
        .arg("http://localhost/v1/models?reload=true")
        .output()
        .map_err(|_| "Unable to run curl.")?;
    let data: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| "Start ferron-llama.service and refresh the model list.")?;
    let mut names: Vec<_> = data["data"]
        .as_array()
        .ok_or("Invalid model list.")?
        .iter()
        .filter_map(|v| v["id"].as_str().map(str::to_owned))
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

pub(crate) fn check_endpoint(endpoint: &str) -> Result<(), &'static str> {
    let url = url::Url::parse(endpoint).map_err(|_| "Enter a full API URL.")?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !(url.scheme() == "https"
            || url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
    {
        return Err("Use HTTPS or local HTTP without credentials or query parameters.");
    }
    Ok(())
}

/// Saves an API key for one endpoint in Passwords.
pub(crate) fn store_key(endpoint: &str, key: &str) -> Result<(), &'static str> {
    let mut child = Command::new("timeout")
        .args([
            "30",
            "secret-tool",
            "store",
            "--label=Ferron AI",
            "application",
            "ferron-ai",
            "endpoint",
            endpoint,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Install secret-tool to save API keys.")?;
    let wrote = child.stdin.take().unwrap().write_all(key.trim().as_bytes());
    if !child.wait().is_ok_and(|s| s.success()) || wrote.is_err() {
        return Err("Unlock Passwords and try saving again.");
    }
    Ok(())
}

pub(crate) fn program() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("ferron-ai")))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| "ferron-ai".into())
}

fn save(
    mut cfg: Config,
    key: Zeroizing<String>,
    deleted: Option<String>,
) -> Result<(Config, String), &'static str> {
    let path = ai_config::path().map_err(|_| "No settings directory.")?;
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir).map_err(|_| "Could not create settings directory.")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "Cannot write settings.")?;
    if cfg.custom {
        check_endpoint(&cfg.endpoint)?;
        if cfg.model.is_empty() {
            return Err("Enter the provider model ID.");
        }
        if !key.trim().is_empty() {
            store_key(&cfg.endpoint, &key)?;
            cfg.has_key = true;
        }
    }
    if cfg.custom {
        cfg.remember();
    }
    serde_json::to_writer(&mut file, &cfg).map_err(|_| "Cannot write settings.")?;
    file.persist(path).map_err(|_| "Cannot save settings.")?;
    let mut status = "Saved. Your next question uses the active model.".to_owned();
    if let Some(endpoint) = deleted {
        if !Command::new("timeout")
            .args([
                "15",
                "secret-tool",
                "clear",
                "application",
                "ferron-ai",
                "endpoint",
                &endpoint,
            ])
            .output()
            .is_ok_and(|o| o.status.success())
        {
            status = "Model removed. Could not clear its key from Passwords.".into();
        }
    }
    Ok((cfg, status))
}

const CUSTOM: &str = "@custom-api";
fn profile_id(i: usize) -> String {
    format!("@profile-{i}")
}
fn active_id(cfg: &Config) -> String {
    if cfg.custom {
        if let Some(i) = cfg
            .profiles
            .iter()
            .position(|p| p.model == cfg.model && p.endpoint == cfg.endpoint)
        {
            return profile_id(i);
        }
    }
    cfg.local.clone()
}

fn test(cfg: Config, prompt: String) -> Result<String, &'static str> {
    let mut child = Command::new(program())
        .arg("test-model")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "Install ferron-ai to test models.")?;
    let wrote = serde_json::to_writer(child.stdin.take().unwrap(), &(cfg, prompt));
    let out = child.wait_with_output().map_err(|_| "Model test failed.")?;
    wrote.map_err(|_| "Could not send test prompt.")?;
    let ok = out.status.success();
    let reply: serde_json::Value =
        serde_json::from_slice(if ok { &out.stdout } else { &out.stderr })
            .map_err(|_| "Check your ferron-ai installation.")?;
    let text = reply[if ok { "answer" } else { "error" }]
        .as_str()
        .ok_or("No response received.")?;
    Ok(if ok {
        format!("Response · {text}")
    } else {
        format!("Test failed · {text}")
    })
}
pub struct Ai {
    island: bool,
    listen: crate::ai_voice::Section,
    speak: crate::ai_voice::Section,
    cfg: Config,
    selected: String,
    models: Vec<String>,
    lookup: Option<Job<Vec<String>>>,
    saving: Option<Job<(Config, String)>>,
    key: Zeroizing<String>,
    message: String,
    endpoint: String,
    model: String,
    confirm: bool,
    prompt: String,
    response: String,
    testing: Option<Job<String>>,
}
impl Ai {
    pub fn load() -> Self {
        let saved = ai_config::read();
        let message = if saved.is_err() {
            "Could not read AI preferences.".into()
        } else {
            String::new()
        };
        let cfg = saved.ok().flatten().unwrap_or_default();
        Self {
            island: dynamic_island::path().is_file(),
            listen: crate::ai_voice::Section::load(crate::voice_config::Kind::Listen),
            speak: crate::ai_voice::Section::load(crate::voice_config::Kind::Speak),
            selected: active_id(&cfg),
            cfg,
            models: vec![],
            lookup: Some(spawn(models)),
            saving: None,
            key: Zeroizing::default(),
            message,
            endpoint: String::new(),
            model: String::new(),
            confirm: false,
            prompt: "What is the capital of France? Answer in one sentence.".into(),
            response: String::new(),
            testing: None,
        }
    }
    fn begin(&mut self, cfg: Config, deleted: Option<String>) {
        let key = std::mem::take(&mut self.key);
        self.saving = Some(spawn(move || save(cfg, key, deleted)));
        self.response.clear();
        self.message.clear();
        self.confirm = false;
    }
    fn show_island(&mut self, ui: &mut Ui<'_>) {
        ui.card().w_fill().gap(6).children(|ui| {
            let before = self.island;
            ui.switch(&mut self.island, "Dynamic Island");
            ui.text("Shows Ferron AI in the center of the top bar. Turn off to use the AI button beside the status icons. Tap Super+Alt to open or close it.")
                .muted()
                .text_sm();
            if before != self.island {
                let path = dynamic_island::path();
                let result = if self.island {
                    fs::create_dir_all(path.parent().unwrap()).and_then(|_| fs::write(path, b""))
                } else {
                    fs::remove_file(path)
                };
                if let Err(error) = result {
                    self.island = before;
                    ui.toast("Could not change Dynamic Island")
                        .description(error.to_string())
                        .danger();
                }
            }
        });
    }
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        if let Some(result) = poll(&mut self.lookup) {
            match result {
                Ok(names) => self.models = names,
                Err(e) => self.message = e.into(),
            }
        }
        if let Some(result) = poll(&mut self.saving) {
            match result {
                Ok((cfg, status)) => {
                    self.selected = active_id(&cfg);
                    self.cfg = cfg;
                    self.message = status;
                    self.model.clear();
                    self.endpoint.clear();
                }
                Err(e) => self.message = e.into(),
            }
        }
        if let Some(result) = poll(&mut self.testing) {
            self.response = result.unwrap_or_else(String::from);
        }
        if self.lookup.is_some() || self.saving.is_some() || self.testing.is_some() {
            ui.request_repaint_after(Duration::from_millis(100));
        }
        self.show_island(ui);
        self.listen.show(ui);
        self.speak.show(ui);
        if self.saving.is_some() {
            ui.text("Saving AI settings…");
            return;
        }
        let action_model = ai_config::action_model();
        ui.card().w_fill().gap(8).children(|ui| {
            ui.row().w_fill().items_center().children(|ui| {
                ui.heading("Computer control").text_size(16).w_fill();
                ui.text(if action_model == AETHER {
                    "Aether v3"
                } else {
                    "Aether v2"
                });
            });
            ui.text("FunctionGemma 270M handles desktop actions locally with llama.cpp.")
                .muted()
                .text_sm();
            if self.lookup.is_none() && !self.models.iter().any(|s| s == action_model) {
                ui.text("Aether is unavailable in llama.cpp.")
                    .muted()
                    .text_sm();
            }
        });
        let active = active_id(&self.cfg);
        let mut options: Vec<_> = self
            .models
            .iter()
            .map(|s| {
                (
                    s.clone(),
                    if s == action_model {
                        "Aether (desktop actions)".to_string()
                    } else {
                        s.clone()
                    },
                )
            })
            .collect();
        if !self.models.contains(&self.cfg.local) {
            options.push((
                self.cfg.local.clone(),
                format!("{} (unavailable)", self.cfg.local),
            ));
        }
        for (i, p) in self.cfg.profiles.iter().enumerate() {
            let host = url::Url::parse(&p.endpoint)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_default();
            options.push((profile_id(i), format!("{} · {host}", p.model)));
        }
        options.push((CUSTOM.into(), "Custom API".into()));
        ui.card().w_fill().gap(10).children(|ui|{
            ui.row().w_fill().items_center().children(|ui|{
                ui.heading("Reasoning").text_size(16).w_fill();
                if ui.button("Refresh").disabled(self.lookup.is_some()).clicked(){
                    self.lookup=Some(spawn(models));
                }
            });
            ui.text(format!("Active · {}",self.cfg.active())).text_sm();
            let previous=self.selected.clone();
            ui.select(&mut self.selected,&options).w_fill();
            if previous!=self.selected{
                self.confirm=false;
                self.key=Zeroizing::default();
                self.message.clear();
                self.model.clear();
                self.endpoint.clear();
            }
            let index=self.cfg.profiles.iter().enumerate().position(|(i,_)|self.selected==profile_id(i));
            if self.selected==AETHER || self.selected==ai_config::PREVIOUS{
                ui.text("Aether is trained for actions. Choose a chat model for general answers.").muted().text_sm();
            }
            if self.selected==CUSTOM{
                ui.text("API base or Chat Completions URL");
                let previous=self.endpoint.clone();
                ui.text_input(&mut self.endpoint).placeholder("https://provider.example/v1").w_fill();
                if previous!=self.endpoint{self.key=Zeroizing::default();}
                ui.text("Model ID");
                ui.text_input(&mut self.model).placeholder("Provider model ID").w_fill();
            }else if let Some(i)=index{
                ui.text(&self.cfg.profiles[i].endpoint).muted().text_sm();
            }
            let mut cfg=self.cfg.clone();
            cfg.custom=self.selected==CUSTOM || index.is_some();
            if cfg.custom{
                if let Some(i)=index{
                    cfg.endpoint=cfg.profiles[i].endpoint.clone();
                    cfg.model=cfg.profiles[i].model.clone();
                }else{
                    cfg.endpoint=self.endpoint.trim().into();
                    cfg.model=self.model.trim().into();
                }
                cfg.has_key=cfg.profiles.iter().any(|p|p.endpoint==cfg.endpoint && p.has_key);
                ui.text("API key");
                ui.text_input(&mut *self.key).password().placeholder(if cfg.has_key{"Saved in Passwords · leave blank to keep"}else{"Optional for local servers"}).w_fill();
                ui.text("Models at this URL share a key. Chat sends up to four previous exchanges to this provider.").muted().text_sm();
            }else{cfg.local=self.selected.clone();}
            ui.row().w_fill().gap(10).children(|ui|{
                if self.confirm{
                    if ui.button("Confirm deletion").clicked(){
                        let mut next=self.cfg.clone();
                        let deleted=next.remove(index.unwrap());
                        self.key=Zeroizing::default();
                        self.begin(next,deleted);
                    }
                    if ui.button("Cancel").clicked(){self.confirm=false;}
                }else{
                    if ui.button(if self.selected==active{"Save changes"}else{"Save and activate"}).disabled(self.testing.is_some()).clicked(){
                        self.begin(cfg,None);
                    }
                    if index.is_some() && ui.button("Delete model").disabled(self.testing.is_some()).clicked(){self.confirm=true;}
                }
            });
            if self.confirm && self.selected==active{
                ui.text(format!("Deleting this model will activate {}.",self.cfg.local)).muted().text_sm();
            }
            if !self.message.is_empty(){ui.text(&self.message).muted().text_sm();}
        });
        if self.saving.is_some() {
            ui.request_repaint();
            return;
        }
        if self.selected == active {
            ui.card().w_fill().gap(10).children(|ui| {
                ui.heading("Test active model").text_size(16);
                ui.text("Only this prompt goes to the saved model. No desktop actions run.")
                    .muted()
                    .text_sm();
                ui.text_input(&mut self.prompt).w_fill();
                if ui
                    .button(if self.testing.is_some() {
                        "Waiting for response…"
                    } else {
                        "Test model"
                    })
                    .disabled(
                        self.testing.is_some()
                            || self.prompt.trim().is_empty()
                            || !self.key.is_empty(),
                    )
                    .clicked()
                {
                    let cfg = self.cfg.clone();
                    let prompt = self.prompt.clone();
                    self.response.clear();
                    self.testing = Some(spawn(move || test(cfg, prompt)));
                    ui.request_repaint();
                }
                if !self.response.is_empty() {
                    ui.text(&self.response).text_sm();
                }
            });
        }
    }
}
